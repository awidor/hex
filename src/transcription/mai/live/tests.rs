use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use tungstenite::{Message, WebSocket};

use super::*;
use crate::transcription::engine::{Partial, StreamFeed};
use crate::transcription::realtime::PROVISIONAL;

/// A fake realtime endpoint on loopback: `script` drives one accepted
/// WebSocket, given the request's target and key, and returns what it wants
/// checked.
// The handshake callback's error type is tungstenite's to choose.
#[allow(clippy::result_large_err)]
fn serve<R: Send + 'static>(
    script: impl FnOnce(&mut WebSocket<TcpStream>, String) -> R + Send + 'static,
) -> (String, std::thread::JoinHandle<R>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}", listener.local_addr().unwrap());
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
                        .get("api-key")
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
        key: "az_live_test".into(),
        deployment: "my-live".into(),
        language: Some("de".into()),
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

/// The server's half of the handshake; returns the configuration it got.
fn handshake(socket: &mut WebSocket<TcpStream>) -> serde_json::Value {
    say(socket, serde_json::json!({"type": "session.created"}));
    let configure = next_json(socket);
    say(socket, serde_json::json!({"type": "session.updated"}));
    configure
}

fn event(kind: &str, field: &str, text: &str) -> serde_json::Value {
    serde_json::json!({"type": format!("{EVENT}{kind}"), "item_id": "item-1", field: text})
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

/// A tone, as speech.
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
        if message["type"] == "input_audio_buffer.commit" {
            return samples;
        }
        assert_eq!(message["type"], "input_audio_buffer.append");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(message["audio"].as_str().unwrap())
            .unwrap();
        samples += bytes.len() / 2;
    }
}

#[test]
fn the_session_is_configured_before_audio_and_a_commit_returns_the_text() {
    let (base, server) = serve(|socket, target| {
        // Audio fed while connecting must wait for the configuration: the
        // first message is the session's update.
        let configure = handshake(socket);
        let audio = next_json(socket);
        say(socket, event("delta", "delta", "Hallo"));
        say(socket, event("delta", "delta", " Wel"));
        say(socket, event("intermediate", "intermediate", "t, wie"));
        let commit = next_json(socket);
        say(
            socket,
            serde_json::json!({"type": "input_audio_buffer.committed"}),
        );
        say(
            socket,
            event("completed", "transcript", "Hallo Welt, wie geht's?"),
        );
        (target, configure, audio, commit)
    });
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();

    session.feed(&vec![0.5; 6_400]).unwrap();
    let partial = wait_for(&session, |partial| !partial.tentative.is_empty());
    assert_eq!(partial.stable, "Hallo Wel");
    assert_eq!(partial.tentative, "t, wie");
    assert_eq!(session.finalize().unwrap(), "Hallo Welt, wie geht's?");

    let (target, configure, audio, commit) = server.join().unwrap();
    assert_eq!(
        target,
        "/mai/v1/realtime?intent=transcription key=az_live_test"
    );
    assert_eq!(
        configure,
        serde_json::json!({
            "type": "session.update",
            "event_id": "configure-1",
            "session": {
                "type": "transcription",
                "audio": {"input": {
                    "format": {"type": "audio/pcm", "rate": 16_000},
                    "transcription": {"model": "my-live", "language": "de"},
                    "turn_detection": null,
                    "noise_reduction": null,
                }},
            },
        })
    );
    assert_eq!(audio["type"], "input_audio_buffer.append");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(audio["audio"].as_str().unwrap())
        .unwrap();
    assert_eq!(bytes.len(), 6_400 * 2);
    assert_eq!(&bytes[..2], &16_384i16.to_le_bytes());
    assert_eq!(
        commit,
        serde_json::json!({"type": "input_audio_buffer.commit"})
    );
}

#[test]
fn auto_detection_sends_no_language() {
    let (base, server) = serve(|socket, _| handshake(socket));
    let cancel = CancelToken::new();
    let session = open(
        Config {
            language: None,
            ..config(&base, false)
        },
        &cancel,
    )
    .unwrap();
    let configure = server.join().unwrap();
    drop(session);
    assert!(configure["session"]["audio"]["input"]["transcription"]["language"].is_null());
}

#[test]
fn a_long_segment_is_committed_at_its_next_pause() {
    let (base, server) = serve(|socket, _| {
        handshake(socket);
        let first = audio_until_commit(socket);
        say(socket, event("completed", "transcript", "Erster Teil."));
        say(socket, event("intermediate", "intermediate", "zweiter"));
        let second = audio_until_commit(socket);
        say(socket, event("completed", "transcript", "Zweiter Teil."));
        (first, second)
    });
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();

    let mut clip = vec![0.0; 8_000];
    clip.extend(speech(16 * 16_000));
    clip.extend(vec![0.0; 8_000]);
    clip.extend(speech(2 * 16_000));
    for chunk in clip.chunks(1_600) {
        session.feed(chunk).unwrap();
    }
    let partial = wait_for(&session, |partial| !partial.tentative.is_empty());
    assert_eq!(partial.stable, "Erster Teil.");
    assert_eq!(partial.tentative, " zweiter");
    assert_eq!(session.finalize().unwrap(), "Erster Teil. Zweiter Teil.");

    let (first, second) = server.join().unwrap();
    assert_eq!(
        first,
        8_000 + 16 * 16_000 + crate::transcription::realtime::COMMIT_PAUSE_SAMPLES
    );
    assert_eq!(first + second, clip.len());
}

/// MAI commits only when asked (no turn detection), and a segment it
/// completes on its own loses no words, so its text simply stands.
#[test]
fn a_segment_completed_unasked_still_counts() {
    let (base, server) = serve(|socket, _| {
        handshake(socket);
        next_json(socket);
        say(socket, event("completed", "transcript", "Eins."));
        audio_until_commit(socket);
        say(socket, event("completed", "transcript", "Zwei."));
    });
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();

    session.feed(&speech(6_400)).unwrap();
    wait_for(&session, |partial| !partial.stable.is_empty());
    assert_eq!(session.finalize().unwrap(), "Eins. Zwei.");
    server.join().unwrap();
}

#[test]
fn a_commit_of_nothing_returns_no_text() {
    let (base, server) = serve(|socket, _| {
        handshake(socket);
        audio_until_commit(socket);
        say(
            socket,
            serde_json::json!({"type": "error", "error": {
                "code": "input_audio_buffer_commit_empty", "message": "buffer is empty"}}),
        );
    });
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();

    session.feed(&vec![0.0; 6_400]).unwrap();
    assert_eq!(session.finalize().unwrap(), "");
    server.join().unwrap();
}

#[test]
fn a_provisional_session_never_gives_the_transcript() {
    let (base, server) = serve(|socket, _| {
        handshake(socket);
        next_json(socket);
    });
    let cancel = CancelToken::new();
    let mut session = open(config(&base, true), &cancel).unwrap();

    session.feed(&vec![0.1; 800]).unwrap();
    assert_eq!(session.finalize().unwrap_err(), PROVISIONAL);
    server.join().unwrap();
}

/// A fake endpoint that refuses the WebSocket upgrade with HTTP `status`.
// The handshake callback's error type is tungstenite's to choose.
#[allow(clippy::result_large_err)]
fn refuse(status: u16) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let _ =
            tungstenite::accept_hdr(stream, |_: &tungstenite::handshake::server::Request, _| {
                Err(tungstenite::http::Response::builder()
                    .status(status)
                    .body(None)
                    .unwrap())
            });
    });
    (base, server)
}

fn feed_until_failure(session: &mut Session) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match session.feed(&[0.0; 160]) {
            Err(error) => return error,
            Ok(()) => assert!(Instant::now() < deadline, "the failure never surfaced"),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_refused_key_fails_the_next_feed() {
    // Refused at the upgrade.
    let (base, server) = refuse(401);
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();
    server.join().unwrap();
    let error = feed_until_failure(&mut session);
    assert_eq!(error, "Azure refused the API key");
    assert_eq!(session.finalize().unwrap_err(), error);

    // Refused by an error event during the handshake.
    let (base, server) = serve(|socket, _| {
        say(
            socket,
            serde_json::json!({"type": "error", "error": {
                "type": "invalid_request_error", "code": "unauthorized",
                "message": "Access denied due to invalid subscription key"}}),
        );
    });
    let mut session = open(config(&base, false), &cancel).unwrap();
    server.join().unwrap();
    assert_eq!(
        feed_until_failure(&mut session),
        "Azure refused the API key"
    );
}

#[test]
fn a_missing_deployment_is_named() {
    let (base, server) = refuse(404);
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();
    server.join().unwrap();
    let error = feed_until_failure(&mut session);
    assert!(error.contains("my-live"), "{error}");
}

#[test]
fn a_failed_segment_ends_the_session() {
    let (base, server) = serve(|socket, _| {
        handshake(socket);
        next_json(socket);
        say(
            socket,
            serde_json::json!({"type": format!("{EVENT}failed"), "error": {
                "code": "server_error", "message": "transcription failed"}}),
        );
    });
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();
    session.feed(&speech(6_400)).unwrap();
    server.join().unwrap();
    assert_eq!(
        feed_until_failure(&mut session),
        "Azure ended the live session (server_error: transcription failed)"
    );
}

#[test]
fn a_session_that_is_never_configured_fails() {
    let (base, server) = serve(|socket, _| {
        // Never sends session.created; holds the socket past the deadline.
        let _ = socket.read();
    });
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();
    let error = session.finalize().unwrap_err();
    assert_eq!(error, "Azure did not start the live session in time");
    drop(session);
    server.join().unwrap();
}

#[test]
fn a_host_that_is_down_fails_the_session_not_the_caller() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}", closed.local_addr().unwrap());
    drop(closed);
    let cancel = CancelToken::new();
    let mut session = open(config(&base, false), &cancel).unwrap();

    let error = session.finalize().unwrap_err();
    assert!(error.starts_with("couldn't reach Azure"), "{error}");
}

#[test]
fn a_cancelled_finish_stops_waiting() {
    let (base, server) = serve(|socket, _| {
        handshake(socket);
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

#[test]
fn only_a_secure_live_address_is_used() {
    let refused = Mai(config("https://my-hex.services.ai.azure.com", false))
        .url()
        .unwrap_err();
    assert!(refused.contains("wss://"), "{refused}");
    let url = Mai(config("wss://my-hex.services.ai.azure.com/", false))
        .url()
        .unwrap();
    assert_eq!(
        url.as_str(),
        "wss://my-hex.services.ai.azure.com/mai/v1/realtime?intent=transcription"
    );
}
