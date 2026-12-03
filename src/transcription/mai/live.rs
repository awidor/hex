//! A realtime session with MAI-Transcribe-2-Streaming: Microsoft's protocol
//! for the shared [`realtime`](crate::transcription::realtime) session, which
//! owns the socket, the commits, and the text.
//!
//! The session connects to the resource's own endpoint
//! (`wss://<name>.services.ai.azure.com/mai/v1/realtime?intent=transcription`)
//! with the key in an `api-key` header, and names the resource's deployment
//! of the live model. Before any audio it waits for `session.created`,
//! configures transcription (16 kHz PCM, the language, no turn detection, so
//! only Hex commits), and waits for `session.updated`: settings can't change
//! once audio is sent.
//!
//! Finalized text arrives as deltas, kept exactly as sent; provisional text
//! (`intermediate`) replaces the last; each commit completes a segment. The
//! live model takes no phrase list and has no clean style, so its text is
//! verbatim and unbiased by the vocabulary.

use std::time::Instant;

use base64::Engine as _;

use crate::transcription::cancel::CancelToken;
use crate::transcription::http::pcm_s16le;
use crate::transcription::realtime::{self, Session, Socket, State};

const PATH: &str = "/mai/v1/realtime";
/// MAI refuses to commit an (almost) empty buffer.
const MIN_COMMIT_SAMPLES: usize = 1_600;
/// The prefix of every transcription event.
const EVENT: &str = "conversation.item.input_audio_transcription.";

/// How to open a session.
pub struct Config {
    /// The resource's realtime base, `wss://<name>.services.ai.azure.com`
    /// (`ws://` only on loopback).
    pub base: String,
    pub key: String,
    /// The resource's deployment of the live model.
    pub deployment: String,
    /// The locale to expect; `None` lets MAI detect it.
    pub language: Option<String>,
    /// Whether the session's text is only shown, never the transcript.
    pub provisional: bool,
}

/// Starts connecting in the background and returns at once. Audio fed
/// meanwhile is sent once the session is configured.
pub fn open(config: Config, cancel: &CancelToken) -> Result<Session, String> {
    let provisional = config.provisional;
    Session::open(Mai(config), provisional, cancel)
}

/// Microsoft's realtime protocol, as the session thread speaks it.
pub(crate) struct Mai(Config);

impl Mai {
    /// The session thread's name.
    pub(crate) const THREAD: &'static str = "mai-live";
    /// The least uncommitted audio MAI takes a commit of. A finish with less
    /// sends no commit: the commits already answered are the text.
    pub(crate) const MIN_COMMIT_SAMPLES: usize = MIN_COMMIT_SAMPLES;

    pub(crate) fn url(&self) -> Result<url::Url, String> {
        let base = self.0.base.trim_end_matches('/');
        if !(base.starts_with("wss://") || base.starts_with("ws://")) {
            return Err("the Azure live address is not wss://".into());
        }
        url::Url::parse(&format!("{base}{PATH}?intent=transcription"))
            .map_err(|_| "the Azure live address is not a URL".to_string())
    }

    pub(crate) fn key(&self) -> (&'static str, &str) {
        ("api-key", &self.0.key)
    }

    pub(crate) fn refused(&self, status: u16) -> String {
        match status {
            401 | 403 => "Azure refused the API key".to_string(),
            404 => format!(
                "Azure found no live model here: check that the resource has a deployment \
                 named {} (HTTP 404)",
                self.0.deployment
            ),
            status => format!("Azure refused the live session (HTTP {status})"),
        }
    }

    pub(crate) fn start(&self, socket: &mut Socket) -> Result<(), String> {
        let deadline = Instant::now() + realtime::CONNECT_TIMEOUT;
        wait_for(socket, "session.created", deadline)?;
        realtime::send(socket, &configure(&self.0))?;
        wait_for(socket, "session.updated", deadline)
    }

    pub(crate) fn audio(&self, samples: &[f32]) -> String {
        serde_json::json!({
            "type": "input_audio_buffer.append",
            "audio": base64::engine::general_purpose::STANDARD.encode(pcm_s16le(samples)),
        })
        .to_string()
    }

    pub(crate) fn commit(&self) -> String {
        serde_json::json!({"type": "input_audio_buffer.commit"}).to_string()
    }

    pub(in crate::transcription) fn receive(
        &self,
        message: &serde_json::Value,
        state: &mut State,
    ) -> Result<(), String> {
        let kind = message["type"].as_str().unwrap_or_default();
        let field = |name: &str| message[name].as_str().unwrap_or_default();
        match kind.strip_prefix(EVENT) {
            Some("delta") => state.finalize(field("delta")),
            Some("intermediate") => state.show(field("intermediate")),
            Some("completed") => state.completed(field("transcript")),
            Some("failed") => return Err(failure(message)),
            _ if is_empty_commit(message) => state.nothing_committed(),
            _ if kind == "error" => return Err(failure(message)),
            _ => {}
        }
        Ok(())
    }
}

/// The configuration sent once, before any audio.
fn configure(config: &Config) -> String {
    serde_json::json!({
        "type": "session.update",
        "event_id": "configure-1",
        "session": {
            "type": "transcription",
            "audio": {
                "input": {
                    "format": {"type": "audio/pcm", "rate": 16_000},
                    "transcription": {
                        "model": config.deployment,
                        "language": config.language,
                    },
                    "turn_detection": null,
                    "noise_reduction": null,
                },
            },
        },
    })
    .to_string()
}

/// Reads the handshake until `kind` arrives; an error event ends it.
fn wait_for(socket: &mut Socket, kind: &str, deadline: Instant) -> Result<(), String> {
    loop {
        let message = realtime::next_message(socket, deadline)?;
        let got = message["type"].as_str().unwrap_or_default();
        if got == kind {
            return Ok(());
        }
        if got == "error" || got.ends_with(".failed") {
            return Err(failure(&message));
        }
    }
}

/// A commit of a buffer with nothing in it is answered with an error, which
/// means there was nothing to commit rather than a failed session.
fn is_empty_commit(message: &serde_json::Value) -> bool {
    message["type"] == "error"
        && message["error"]["code"]
            .as_str()
            .is_some_and(|code| code.contains("commit_empty") || code.contains("buffer_too_small"))
}

/// Why an `error` or `failed` event ended the session, without anything it
/// might echo of the request.
fn failure(message: &serde_json::Value) -> String {
    let error = &message["error"];
    let code = error["code"]
        .as_str()
        .or_else(|| error["type"].as_str())
        .unwrap_or_default();
    let detail = error["message"].as_str().unwrap_or_default().trim();
    let lower = format!("{code} {detail}").to_ascii_lowercase();
    if ["unauthorized", "invalid_api_key", "authentication", "401"]
        .iter()
        .any(|word| lower.contains(word))
    {
        return "Azure refused the API key".into();
    }
    match (code.is_empty(), detail.is_empty()) {
        (true, true) => "Azure ended the live session".into(),
        (false, true) => format!("Azure ended the live session ({code})"),
        (true, false) => format!("Azure ended the live session: {detail}"),
        (false, false) => format!("Azure ended the live session ({code}: {detail})"),
    }
}

#[cfg(test)]
mod tests;
