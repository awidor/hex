//! A realtime Speech to Text session (`scribe_v3_live`): ElevenLabs'
//! protocol for the shared [`realtime`](crate::transcription::realtime)
//! session, which owns the socket, the commits, and the text.
//!
//! ElevenLabs commits on its own after about 35 s of audio, mid-word, and
//! against the real service the commit that followed such an automatic one
//! came back empty: the words after it were lost. So every answer to a commit
//! Hex did not send makes the session unusable, and the whole clip decides.

use base64::Engine as _;

use super::client::keyterm_ok;
use crate::transcription::cancel::CancelToken;
use crate::transcription::http::pcm_s16le;
use crate::transcription::provider::Provider;
use crate::transcription::realtime::{Protocol, Session, State};

/// The realtime model.
pub const MODEL: &str = "scribe_v3_live";
const PATH: &str = "/v1/speech-to-text/realtime";
/// Realtime keyterm limits (the keyterm prompting guide).
const MAX_KEYTERMS: usize = 50;
const MAX_KEYTERM_CHARS: usize = 20;
/// ElevenLabs refuses a commit of less uncommitted audio than this.
const MIN_COMMIT_SAMPLES: usize = 4_800;

/// How to open a session.
pub struct Config {
    /// `https://api.elevenlabs.io` or another base; `http` becomes `ws`.
    pub base: String,
    pub key: String,
    pub language: Option<String>,
    pub keyterms: Vec<String>,
    pub no_verbatim: bool,
    /// Whether the session's text is only shown, never the transcript.
    pub provisional: bool,
}

/// Starts connecting in the background and returns at once. Audio fed
/// meanwhile is sent once the session is up.
pub fn open(config: Config, cancel: &CancelToken) -> Result<Session, String> {
    let provisional = config.provisional;
    Session::open(Scribe(config), provisional, cancel)
}

struct Scribe(Config);

impl Protocol for Scribe {
    const PROVIDER: Provider = Provider::ElevenLabs;
    const THREAD: &'static str = "scribe-live";
    const MIN_COMMIT_SAMPLES: usize = MIN_COMMIT_SAMPLES;

    fn url(&self) -> Result<url::Url, String> {
        url(&self.0)
    }

    fn key(&self) -> (&'static str, &str) {
        ("xi-api-key", &self.0.key)
    }

    fn refused(&self, status: u16) -> String {
        match status {
            401 | 403 => "ElevenLabs refused the API key".to_string(),
            status => format!("ElevenLabs refused the live session (HTTP {status})"),
        }
    }

    fn audio(&self, samples: &[f32]) -> String {
        audio_message(samples, false)
    }

    fn commit(&self) -> String {
        audio_message(&[], true)
    }

    fn receive(&self, message: &serde_json::Value, state: &mut State) -> Result<(), String> {
        receive(message, state)
    }
}

/// One `input_audio_chunk` message.
fn audio_message(samples: &[f32], commit: bool) -> String {
    serde_json::json!({
        "message_type": "input_audio_chunk",
        "audio_base_64": base64::engine::general_purpose::STANDARD.encode(pcm_s16le(samples)),
        "commit": commit,
        "sample_rate": 16_000,
    })
    .to_string()
}

/// Applies one server message. A message that ends the session is an error.
fn receive(message: &serde_json::Value, state: &mut State) -> Result<(), String> {
    let kind = message["message_type"].as_str().unwrap_or_default();
    let body = |field: &str| message[field].as_str().unwrap_or_default().trim();
    match kind {
        "partial_transcript" => state.show(body("text")),
        "committed_transcript" | "committed_transcript_with_timestamps" => {
            state.answer(Some(body("text")));
        }
        // A commit with nothing said answers with one of these and no text.
        "insufficient_audio_activity" | "commit_throttled" => state.answer(None),
        "session_started" | "warning" | "" => {}
        "auth_error" => return Err("ElevenLabs refused the API key".into()),
        "quota_exceeded" => {
            return Err("the ElevenLabs account has no transcription quota left".into());
        }
        "rate_limited" | "queue_overflow" | "resource_exhausted" => {
            return Err("ElevenLabs is rate-limiting this account".into());
        }
        "unaccepted_terms" => {
            return Err("the ElevenLabs account has not accepted the terms for this model".into());
        }
        other if other.ends_with("error") || other.contains("exceeded") => {
            let detail = body("error");
            return Err(if detail.is_empty() {
                format!("ElevenLabs ended the live session ({other})")
            } else {
                format!("ElevenLabs ended the live session ({other}: {detail})")
            });
        }
        _ => {}
    }
    Ok(())
}

/// The session's URL: the base with a WebSocket scheme, and its options.
fn url(config: &Config) -> Result<url::Url, String> {
    let base = config.base.trim_end_matches('/');
    let base = match base.split_once("://") {
        Some(("https", rest)) => format!("wss://{rest}"),
        Some(("http", rest)) => format!("ws://{rest}"),
        _ => return Err("the ElevenLabs address is not http or https".into()),
    };
    let mut url = url::Url::parse(&format!("{base}{PATH}"))
        .map_err(|_| "the ElevenLabs address is not a URL".to_string())?;
    {
        let mut query = url.query_pairs_mut();
        query
            .append_pair("model_id", MODEL)
            .append_pair("audio_format", "pcm_16000")
            .append_pair("commit_strategy", "manual");
        if let Some(language) = &config.language {
            query.append_pair("language_code", language);
        }
        if config.no_verbatim {
            query.append_pair("no_verbatim", "true");
        }
        for term in config
            .keyterms
            .iter()
            .map(|term| term.trim())
            .filter(|term| keyterm_ok(term, MAX_KEYTERM_CHARS))
            .take(MAX_KEYTERMS)
        {
            query.append_pair("keyterms", term);
        }
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    use tungstenite::{Message, WebSocket};

    use super::*;
    use crate::transcription::engine::{Partial, StreamFeed};
    use crate::transcription::realtime::{COMMIT_PAUSE_SAMPLES, PROVISIONAL};

    /// A fake realtime endpoint on loopback: `script` drives one accepted
    /// WebSocket and returns what it wants checked.
    // The handshake callback's error type is tungstenite's to choose.
    #[allow(clippy::result_large_err)]
    fn serve<R: Send + 'static>(
        script: impl FnOnce(&mut WebSocket<TcpStream>, String) -> R + Send + 'static,
    ) -> (String, std::thread::JoinHandle<R>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut target = String::new();
            let mut socket = tungstenite::accept_hdr(
                stream,
                |request: &tungstenite::handshake::server::Request, response| {
                    target = format!(
                        "{} key={}",
                        request.uri(),
                        request
                            .headers()
                            .get("xi-api-key")
                            .and_then(|value| value.to_str().ok())
                            .unwrap_or_default()
                    );
                    Ok(response)
                },
            )
            .unwrap();
            script(&mut socket, target)
        });
        (base, server)
    }

    fn config(base: &str, provisional: bool) -> Config {
        Config {
            base: base.to_string(),
            key: "sk_live_test".into(),
            language: Some("en".into()),
            keyterms: vec![
                "Hex".into(),
                "a term far longer than twenty characters".into(),
            ],
            no_verbatim: true,
            provisional,
        }
    }

    fn next_json(socket: &mut WebSocket<TcpStream>) -> serde_json::Value {
        loop {
            if let Message::Text(text) = socket.read().unwrap() {
                return serde_json::from_str(text.as_str()).unwrap();
            }
        }
    }

    fn say(socket: &mut WebSocket<TcpStream>, value: serde_json::Value) {
        socket.send(Message::text(value.to_string())).unwrap();
    }

    fn wait_for(session: &Session, ready: impl Fn(&Partial) -> bool) -> Partial {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let partial = session.partial();
            if ready(&partial) {
                return partial;
            }
            assert!(Instant::now() < deadline, "no partial in time: {partial:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn audio_goes_up_partials_come_back_and_a_commit_returns_the_text() {
        let (base, server) = serve(|socket, target| {
            say(
                socket,
                serde_json::json!({"message_type": "session_started"}),
            );
            let audio = next_json(socket);
            say(
                socket,
                serde_json::json!({"message_type": "partial_transcript", "text": "hello wor"}),
            );
            let commit = next_json(socket);
            say(
                socket,
                serde_json::json!({"message_type": "committed_transcript", "text": " Hello world. "}),
            );
            (target, audio, commit)
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();

        session.feed(&vec![0.5; 6_400]).unwrap();
        let partial = wait_for(&session, |partial| !partial.tentative.is_empty());
        assert_eq!(partial.stable, "");
        assert_eq!(partial.tentative, "hello wor");
        assert_eq!(session.finalize().unwrap(), "Hello world.");

        let (target, audio, commit) = server.join().unwrap();
        assert!(
            target.starts_with("/v1/speech-to-text/realtime?"),
            "{target}"
        );
        for expected in [
            "model_id=scribe_v3_live",
            "audio_format=pcm_16000",
            "commit_strategy=manual",
            "language_code=en",
            "no_verbatim=true",
            "keyterms=Hex",
            "key=sk_live_test",
        ] {
            assert!(
                target.contains(expected),
                "{expected} missing from {target}"
            );
        }
        assert!(!target.contains("twenty"), "an overlong keyterm was sent");
        assert_eq!(audio["message_type"], "input_audio_chunk");
        assert_eq!(audio["commit"], false);
        assert_eq!(audio["sample_rate"], 16_000);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(audio["audio_base_64"].as_str().unwrap())
            .unwrap();
        assert_eq!(bytes.len(), 6_400 * 2);
        assert_eq!(commit["commit"], true);
        assert_eq!(commit["audio_base_64"], "");
    }

    /// A tone with a quiet stretch, as a sentence, a pause, and another.
    fn speech(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|index| (index as f32 * 0.05).sin() * 0.3)
            .collect()
    }

    /// Reads audio messages until a commit arrives; returns the samples seen.
    fn audio_until_commit(socket: &mut WebSocket<TcpStream>) -> usize {
        let mut samples = 0;
        loop {
            let message = next_json(socket);
            if message["commit"] == true {
                return samples;
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(message["audio_base_64"].as_str().unwrap())
                .unwrap();
            samples += bytes.len() / 2;
        }
    }

    #[test]
    fn a_long_segment_is_committed_at_its_next_pause() {
        let (base, server) = serve(|socket, _| {
            let first = audio_until_commit(socket);
            say(
                socket,
                serde_json::json!({"message_type": "committed_transcript", "text": "First part."}),
            );
            say(
                socket,
                serde_json::json!({"message_type": "partial_transcript", "text": "second"}),
            );
            let second = audio_until_commit(socket);
            say(
                socket,
                serde_json::json!({"message_type": "committed_transcript", "text": "Second part."}),
            );
            (first, second)
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();

        // Quiet first, as a capture's pre-roll is, so the noise floor starts
        // low. Then 16 s of speech, a 0.5 s pause, and 2 s more: the pause is
        // where the long segment is committed, with no finish asked yet.
        let mut clip = vec![0.0; 8_000];
        clip.extend(speech(16 * 16_000));
        clip.extend(vec![0.0; 8_000]);
        clip.extend(speech(2 * 16_000));
        for chunk in clip.chunks(1_600) {
            session.feed(chunk).unwrap();
        }
        let partial = wait_for(&session, |partial| !partial.tentative.is_empty());
        assert_eq!(partial.stable, "First part.");
        assert_eq!(partial.tentative, " second");
        assert_eq!(session.finalize().unwrap(), "First part. Second part.");

        let (first, second) = server.join().unwrap();
        // Committed inside the pause: after the speech and 0.3 s of quiet.
        assert_eq!(first, 8_000 + 16 * 16_000 + COMMIT_PAUSE_SAMPLES);
        assert_eq!(first + second, clip.len());
    }

    #[test]
    fn a_session_elevenlabs_committed_on_its_own_is_not_trusted() {
        let (base, server) = serve(|socket, _| {
            next_json(socket);
            // Nothing asked for this one.
            say(
                socket,
                serde_json::json!({"message_type": "committed_transcript", "text": "First part-"}),
            );
            next_json(socket);
            say(
                socket,
                serde_json::json!({"message_type": "committed_transcript", "text": ""}),
            );
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();

        session.feed(&speech(6_400)).unwrap();
        wait_for(&session, |partial| !partial.stable.is_empty());
        let error = session.finalize().unwrap_err();
        assert_eq!(error, "ElevenLabs committed the live session on its own");
        server.join().unwrap();
    }

    #[test]
    fn a_finish_that_returns_nothing_for_shown_words_is_not_trusted() {
        let (base, server) = serve(|socket, _| {
            next_json(socket);
            say(
                socket,
                serde_json::json!({"message_type": "partial_transcript", "text": "the last words"}),
            );
            next_json(socket);
            say(
                socket,
                serde_json::json!({"message_type": "committed_transcript", "text": ""}),
            );
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();

        session.feed(&speech(6_400)).unwrap();
        wait_for(&session, |partial| !partial.tentative.is_empty());
        let error = session.finalize().unwrap_err();
        assert_eq!(
            error,
            "the live session returned no text for its last words"
        );
        server.join().unwrap();
    }

    #[test]
    fn a_finish_with_almost_no_new_audio_sends_no_commit() {
        // ElevenLabs refuses a commit of under 0.3 s of audio.
        let (base, server) = serve(|socket, _| {
            next_json(socket);
            // The session ends without a commit: the next read is its close.
            matches!(socket.read(), Ok(Message::Text(_)))
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();

        session.feed(&speech(1_600)).unwrap();
        assert_eq!(session.finalize().unwrap(), "");
        drop(session);
        assert!(!server.join().unwrap(), "no commit was sent");
    }

    #[test]
    fn a_provisional_session_never_gives_the_transcript() {
        let (base, server) = serve(|socket, _| {
            next_json(socket);
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, true), &cancel).unwrap();

        session.feed(&vec![0.1; 800]).unwrap();
        assert_eq!(session.finalize().unwrap_err(), PROVISIONAL);
        server.join().unwrap();
    }

    #[test]
    fn a_refused_key_fails_the_next_feed() {
        let (base, server) = serve(|socket, _| {
            say(
                socket,
                serde_json::json!({"message_type": "auth_error", "error": "bad key"}),
            );
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();
        server.join().unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        let error = loop {
            match session.feed(&[0.0; 160]) {
                Err(error) => break error,
                Ok(()) => assert!(Instant::now() < deadline, "the failure never surfaced"),
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(error, "ElevenLabs refused the API key");
        assert_eq!(session.finalize().unwrap_err(), error);
    }

    #[test]
    fn a_host_that_is_down_fails_the_session_not_the_caller() {
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();

        let error = session.finalize().unwrap_err();
        assert!(error.starts_with("couldn't reach ElevenLabs"), "{error}");
    }

    #[test]
    fn a_cancelled_finish_stops_waiting() {
        let (base, server) = serve(|socket, _| {
            // Never answers the commit.
            audio_until_commit(socket);
            let _ = socket.read();
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();
        session.feed(&speech(6_400)).unwrap();
        let canceller = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            canceller.cancel();
        });

        let error = session.finalize().unwrap_err();
        assert_eq!(error, "the live session was cancelled");
        drop(session);
        server.join().unwrap();
    }

    /// The one test that opens a real session, and so the only check of the
    /// realtime protocol as ElevenLabs speaks it. It is billed (about three
    /// seconds of audio) and runs only when asked:
    /// `ELEVENLABS_API_KEY=… cargo test --bin hex the_real_live_api -- --ignored --nocapture`.
    #[test]
    #[ignore = "streams three seconds of audio to ElevenLabs with ELEVENLABS_API_KEY"]
    fn the_real_live_api_streams_partials_and_commits_the_text() {
        let key = std::env::var("ELEVENLABS_API_KEY").expect("ELEVENLABS_API_KEY is set");
        // "Send the patch to OpenCode for review.", or the 16 kHz mono WAV
        // HEX_LIVE_TEST_WAV names (a long one crosses ElevenLabs' own commit
        // at about 36 s; its text is then only printed).
        let own = std::env::var("HEX_LIVE_TEST_WAV").ok();
        let wav = own.clone().unwrap_or_else(|| {
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/vocabulary/audio/term-opencode-2.wav"
            )
            .to_string()
        });
        let samples: Vec<f32> = hound::WavReader::open(wav)
            .unwrap()
            .samples::<i16>()
            .map(|sample| f32::from(sample.unwrap()) / f32::from(i16::MAX))
            .collect();
        let cancel = CancelToken::new();
        let mut session = open(
            Config {
                base: crate::transcription::scribe::client::DEFAULT_BASE.into(),
                key: key.trim().into(),
                language: Some("en".into()),
                keyterms: vec!["OpenCode".into()],
                no_verbatim: false,
                provisional: false,
            },
            &cancel,
        )
        .unwrap();

        // At speaking pace, as a held shortcut feeds it.
        let mut heard_partial = false;
        for chunk in samples.chunks(1_600) {
            session.feed(chunk).expect("the session takes audio");
            std::thread::sleep(Duration::from_millis(100));
            let partial = session.partial();
            heard_partial |= !partial.stable.is_empty() || !partial.tentative.is_empty();
        }
        let committed = Instant::now();
        let text = session.finalize().expect("the commit is answered");
        println!(
            "text: {text:?}; partial while speaking: {heard_partial}; commit answered in {} ms",
            committed.elapsed().as_millis()
        );
        assert!(
            own.is_some() || text.to_lowercase().contains("patch"),
            "{text:?}"
        );
    }

    #[test]
    fn a_commit_with_nothing_said_returns_no_text() {
        let (base, server) = serve(|socket, _| {
            audio_until_commit(socket);
            say(
                socket,
                serde_json::json!({"message_type": "insufficient_audio_activity", "error": "quiet"}),
            );
        });
        let cancel = CancelToken::new();
        let mut session = open(config(&base, false), &cancel).unwrap();

        session.feed(&vec![0.0; 6_400]).unwrap();
        assert_eq!(session.finalize().unwrap(), "");
        server.join().unwrap();
    }
}
