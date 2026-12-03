//! ElevenLabs Scribe, the default speech-to-text service.
//!
//! [`ScribeTranscriber`] holds no weights: a selection is a language, a
//! whole clip is one HTTPS request ([`client`], `scribe_v3`), and a live
//! stream is one WebSocket session ([`live`], `scribe_v3_live`). Audio
//! leaves this computer for ElevenLabs on every transcription made with it;
//! nothing is transcribed locally.

pub mod client;
mod error;
pub mod live;

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use client::NumbersFormat;

use crate::transcription::api_key;
use crate::transcription::cancel::{CancelToken, job_cancel};
use crate::transcription::engine::StreamFeed;
use crate::transcription::error::{Failure, TranscribeError};
use crate::transcription::http;
use crate::transcription::models::{AUTO_LANGUAGE, TranscriptionSelection};
use crate::transcription::provider::Provider;
use crate::transcription::transcript::Transcript;

/// Which model's text a dictation pastes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinalText {
    /// The whole clip, transcribed by `scribe_v3` at release: the most
    /// accurate. A live session, when one runs, only shows provisional words.
    #[default]
    Batch,
    /// The live session's committed text: the fastest, and no second upload.
    /// The whole clip is still used when the session fails.
    Live,
}

impl FinalText {
    pub const ALL: [Self; 2] = [Self::Batch, Self::Live];
}

/// Settings › General › Transcription (`scribe` in `settings.json`). Filler
/// words and Final text apply to MAI-Transcribe too; numbers are Scribe's.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct ScribeSettings {
    /// Leave out filler words, false starts, and non-speech sounds.
    pub no_verbatim: bool,
    /// Whether numbers are written as digits or words.
    pub numbers_format: NumbersFormat,
    pub final_text: FinalText,
}

static NO_VERBATIM: AtomicBool = AtomicBool::new(false);
static NUMBERS: AtomicU8 = AtomicU8::new(0);
static FINAL_FROM_LIVE: AtomicBool = AtomicBool::new(false);

/// Called by `AppSettings` whenever settings load or save, so the next
/// request uses them.
pub(crate) fn apply(settings: ScribeSettings) {
    NO_VERBATIM.store(settings.no_verbatim, Ordering::Relaxed);
    let numbers = NumbersFormat::ALL
        .iter()
        .position(|format| *format == settings.numbers_format)
        .unwrap_or(0);
    NUMBERS.store(numbers as u8, Ordering::Relaxed);
    FINAL_FROM_LIVE.store(settings.final_text == FinalText::Live, Ordering::Relaxed);
}

/// Whether filler words, false starts, and non-speech sounds are left out.
pub(crate) fn no_verbatim() -> bool {
    NO_VERBATIM.load(Ordering::Relaxed)
}

fn options() -> client::Options {
    client::Options {
        no_verbatim: NO_VERBATIM.load(Ordering::Relaxed),
        numbers: NumbersFormat::ALL
            .get(usize::from(NUMBERS.load(Ordering::Relaxed)))
            .copied()
            .unwrap_or_default(),
    }
}

/// Whether a dictation pastes its live session's text.
pub(crate) fn final_from_live() -> bool {
    FINAL_FROM_LIVE.load(Ordering::Relaxed)
}

/// Where requests go: `HEX_ELEVENLABS_URL`, else ElevenLabs' own API.
pub fn base_url() -> String {
    std::env::var(client::BASE_ENVIRONMENT)
        .ok()
        .map(|base| base.trim().trim_end_matches('/').to_string())
        .filter(|base| base.starts_with("https://") || base.starts_with("http://"))
        .unwrap_or_else(|| client::DEFAULT_BASE.to_string())
}

/// Scribe for one language selection.
pub struct ScribeTranscriber {
    selection: TranscriptionSelection,
    agent: ureq::Agent,
    base: String,
}

impl ScribeTranscriber {
    /// A transcriber for `selection`. Nothing is sent and no key is needed
    /// yet: the key is read for each request, so one saved later applies to
    /// the next dictation.
    pub(crate) fn new(selection: TranscriptionSelection) -> Self {
        Self::at(selection, &base_url())
    }

    fn at(selection: TranscriptionSelection, base: &str) -> Self {
        Self {
            selection,
            agent: http::agent_for(base),
            base: base.to_string(),
        }
    }

    pub(crate) fn selection(&self) -> &TranscriptionSelection {
        &self.selection
    }

    /// The language sent with a request; `None` lets Scribe detect it.
    fn language(&self) -> Option<&str> {
        let language = self.selection.language.as_str();
        (language != AUTO_LANGUAGE && !language.is_empty()).then_some(language)
    }

    pub(crate) fn request(
        &mut self,
        samples: &[f32],
        word_times: bool,
    ) -> Result<Transcript, TranscribeError> {
        let key = api_key::ELEVENLABS
            .current()
            .ok_or_else(|| Provider::ElevenLabs.error(Failure::MissingKey))?;
        self.request_with(&key.secret, samples, word_times)
    }

    fn request_with(
        &mut self,
        key: &str,
        samples: &[f32],
        word_times: bool,
    ) -> Result<Transcript, TranscribeError> {
        let keyterms = crate::dictation::vocabulary::keyterms();
        let clip = client::Clip {
            samples,
            language: self.language(),
            keyterms: &keyterms,
            word_times,
            options: options(),
        };
        let cancel = job_cancel();
        client::transcribe(&self.agent, &self.base, key, &clip, cancel.as_ref())
    }

    /// Opens a live session and hands it to `drive`. `provisional` sessions
    /// only show their text: their finish reports [`live::PROVISIONAL`].
    pub(crate) fn with_stream<R>(
        &mut self,
        cancel: &CancelToken,
        provisional: bool,
        drive: impl FnOnce(&mut dyn StreamFeed) -> R,
    ) -> Result<R, String> {
        let key = api_key::ELEVENLABS
            .current()
            .ok_or_else(|| Provider::ElevenLabs.error(Failure::MissingKey).to_string())?;
        let mut session = live::open(
            live::Config {
                base: self.base.clone(),
                key: key.secret,
                language: self.language().map(str::to_string),
                keyterms: crate::dictation::vocabulary::keyterms(),
                no_verbatim: no_verbatim(),
                provisional,
            },
            cancel,
        )?;
        Ok(drive(&mut session))
    }
}

/// Checks a key against ElevenLabs without sending audio or spending quota:
/// a Speech to Text request with no file. ElevenLabs authenticates the key
/// and its permissions first, so an unknown or restricted key is refused as
/// such, and a usable one is refused only for the missing audio. (Account
/// endpoints are no test: a key restricted to Speech to Text cannot read
/// them.)
pub fn check_key(secret: &str) -> Result<(), TranscribeError> {
    let base = base_url();
    let agent = crate::net::agent(&base, |config| {
        config
            .http_status_as_error(false)
            .timeout_connect(Some(http::CONNECT_TIMEOUT))
            .timeout_global(Some(Duration::from_secs(15)))
    });
    check_key_at(&agent, &base, secret)
}

fn check_key_at(agent: &ureq::Agent, base: &str, secret: &str) -> Result<(), TranscribeError> {
    const BOUNDARY: &str = "hex-scribe-key-check";
    let body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"model_id\"\r\n\r\n{}\r\n--{BOUNDARY}--\r\n",
        client::MODEL
    );
    let request = ureq::http::Request::builder()
        .method("POST")
        .uri(format!("{base}/v1/speech-to-text"))
        .header("xi-api-key", secret)
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .header("accept", "application/json")
        .body(body.into_bytes())
        .map_err(|_| Provider::ElevenLabs.error(Failure::InvalidKey))?;
    let mut response = agent.run(request).map_err(|error| {
        Provider::ElevenLabs.error(Failure::Unreachable(crate::net::reason(&error)))
    })?;
    let status = response.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .unwrap_or_default();
    let error = error::from_response(status, &body);
    match error.failure {
        // Authenticated and permitted; only the audio is missing.
        Failure::Rejected {
            status: 400 | 422, ..
        } => Ok(()),
        _ => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::client::tests::HELLO;
    use super::*;
    use crate::transcription::models::TranscriptionModelId;
    use crate::transcription::test_server::{agent, serve};

    fn transcriber(base: &str, language: &str) -> ScribeTranscriber {
        let selection = TranscriptionSelection {
            model: TranscriptionModelId::ScribeV3,
            language: language.into(),
        };
        let mut transcriber = ScribeTranscriber::at(selection, base);
        transcriber.agent = agent();
        transcriber
    }

    #[test]
    fn a_selection_is_a_language_and_auto_sends_none() {
        assert_eq!(
            transcriber("http://127.0.0.1:9", "de").language(),
            Some("de")
        );
        assert_eq!(transcriber("http://127.0.0.1:9", "auto").language(), None);
    }

    /// What ElevenLabs answers a Speech to Text request that has no file.
    const NO_FILE: &str = r#"{"detail":{"type":"validation_error","code":"invalid_parameters","message":"Must provide either file or a URL parameter.","status":"invalid_parameters","param":"file"}}"#;

    #[test]
    fn a_key_is_checked_without_audio() {
        let (base, server) = serve(vec![(400, NO_FILE.into())]);

        check_key_at(&agent(), &base, "sk_ok").unwrap();

        let received = server.join().unwrap();
        assert!(received[0].head.starts_with("POST /v1/speech-to-text "));
        assert_eq!(received[0].header("xi-api-key").as_deref(), Some("sk_ok"));
        assert_eq!(received[0].field("model_id").as_deref(), Some("scribe_v3"));
        assert!(
            !String::from_utf8_lossy(&received[0].body).contains("name=\"file\""),
            "no audio is sent"
        );
    }

    #[test]
    fn an_unknown_key_and_a_restricted_key_are_each_named() {
        let agent = agent();
        let (base, server) = serve(vec![(
            401,
            r#"{"detail":{"status":"invalid_api_key","message":"Invalid API key"}}"#.into(),
        )]);
        assert_eq!(
            check_key_at(&agent, &base, "sk_bad"),
            Err(Provider::ElevenLabs.error(Failure::InvalidKey))
        );
        server.join().unwrap();

        let (base, server) = serve(vec![(
            401,
            r#"{"detail":{"status":"missing_permissions","message":"The API key you used is missing the permission speech_to_text to execute this operation."}}"#.into(),
        )]);
        let error = check_key_at(&agent, &base, "sk_scoped").unwrap_err();
        assert!(
            matches!(error.failure, Failure::MissingPermission(_)),
            "{error:?}"
        );
        assert!(error.to_string().contains("speech_to_text"), "{error}");
        server.join().unwrap();
    }

    #[test]
    fn settings_reach_the_next_request() {
        apply(ScribeSettings {
            no_verbatim: true,
            numbers_format: NumbersFormat::Words,
            final_text: FinalText::Live,
        });
        assert_eq!(
            options(),
            client::Options {
                no_verbatim: true,
                numbers: NumbersFormat::Words
            }
        );
        assert!(final_from_live());
        apply(ScribeSettings::default());
        assert_eq!(options(), client::Options::default());
        assert!(!final_from_live());
    }

    #[test]
    fn words_come_back_as_spans_for_a_capture() {
        let (base, server) = serve(vec![(200, HELLO.into())]);
        let mut transcriber = transcriber(&base, "en");

        let transcript = transcriber
            .request_with("sk_test", &vec![0.0; 16_000], true)
            .unwrap();

        assert_eq!(transcript.text, "Hello there. How are you?");
        assert_eq!(transcript.words.len(), 5);
        assert_eq!(transcript.segments.len(), 2);
        let request = server.join().unwrap().remove(0);
        assert_eq!(request.field("language_code").as_deref(), Some("en"));
        assert_eq!(
            request.field("timestamps_granularity").as_deref(),
            Some("word")
        );
    }
}
