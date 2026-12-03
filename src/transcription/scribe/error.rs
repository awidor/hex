//! ElevenLabs' error answers, read into [`TranscribeError`].

use crate::transcription::error::{Failure, TranscribeError, clip_message};
use crate::transcription::provider::Provider;

/// The error ElevenLabs answered with `status` and `body`.
pub(super) fn from_response(status: u16, body: &str) -> TranscribeError {
    Provider::ElevenLabs.error(failure(status, body))
}

fn failure(status: u16, body: &str) -> Failure {
    let (code, message) = detail(body);
    let code = code.to_ascii_lowercase();
    // ElevenLabs answers spent quota with HTTP 401 too, so the body's
    // status is read before the HTTP status names the key.
    if code.contains("quota") || status == 402 {
        return Failure::QuotaExceeded;
    }
    // A restricted key is also answered with HTTP 401, with its own status.
    if code.contains("missing_permission") {
        return Failure::MissingPermission(message);
    }
    if status == 401 || code.contains("invalid_api_key") || code.contains("missing_api_key") {
        return Failure::InvalidKey;
    }
    if status == 429 || code.contains("rate_limit") || code.contains("too_many") {
        return Failure::RateLimited;
    }
    if status >= 500 {
        return Failure::Server { status };
    }
    let detail = match (code.is_empty(), message.is_empty()) {
        (_, false) => message,
        (false, true) => code,
        (true, true) => String::new(),
    };
    Failure::Rejected { status, detail }
}

/// The `status` code and message of an ElevenLabs error body:
/// `{"detail": {"status": "...", "message": "..."}}`, a plain string detail,
/// or FastAPI's list of validation errors. Unknown shapes give empty strings.
fn detail(body: &str) -> (String, String) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return (String::new(), String::new());
    };
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().trim().to_string();
    match &value["detail"] {
        serde_json::Value::String(message) => (String::new(), clip_message(message.trim())),
        serde_json::Value::Object(detail) => {
            let code = detail.get("status").map(text).unwrap_or_default();
            let message = detail.get("message").map(text).unwrap_or_default();
            (code, clip_message(&message))
        }
        serde_json::Value::Array(errors) => {
            let message = errors
                .iter()
                .filter_map(|error| error.get("msg").and_then(serde_json::Value::as_str))
                .collect::<Vec<_>>()
                .join("; ");
            (String::new(), clip_message(&message))
        }
        _ => (String::new(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_key_is_named_whatever_the_body_says() {
        assert_eq!(failure(401, "nope"), Failure::InvalidKey);
        assert_eq!(
            failure(
                400,
                r#"{"detail":{"status":"invalid_api_key","message":"Invalid API key"}}"#
            ),
            Failure::InvalidKey
        );
    }

    #[test]
    fn a_restricted_key_is_told_apart_from_an_unknown_one() {
        // Both arrive as HTTP 401; these bodies are ElevenLabs' own.
        let restricted = from_response(
            401,
            r#"{"detail":{"type":"authentication_error","code":"unauthorized","message":"The API key you used is missing the permission speech_to_text to execute this operation.","status":"missing_permissions"}}"#,
        );
        let Failure::MissingPermission(detail) = &restricted.failure else {
            panic!("{restricted:?}");
        };
        assert!(detail.contains("speech_to_text"), "{detail}");
        assert!(!restricted.retryable());
        assert!(
            restricted.worth_retrying_later(),
            "a new key can send the clip"
        );
        assert_eq!(
            failure(
                401,
                r#"{"detail":{"type":"authentication_error","code":"unauthorized","message":"Invalid API key","status":"invalid_api_key"}}"#,
            ),
            Failure::InvalidKey
        );
    }

    #[test]
    fn spent_quota_and_rate_limits_are_told_apart() {
        // Spent quota arrives as HTTP 401 with its own status in the body.
        for status in [400, 401] {
            assert_eq!(
                failure(
                    status,
                    r#"{"detail":{"status":"quota_exceeded","message":"You have 0 credits"}}"#
                ),
                Failure::QuotaExceeded
            );
        }
        assert_eq!(failure(429, ""), Failure::RateLimited);
        assert!(from_response(429, "").retryable());
        assert!(
            !from_response(402, "").retryable(),
            "spent quota stays spent"
        );
    }

    #[test]
    fn a_rejected_request_keeps_the_servers_reason() {
        let error = from_response(
            422,
            r#"{"detail":[{"loc":["body","model_id"],"msg":"field required"}]}"#,
        );
        assert_eq!(
            error.failure,
            Failure::Rejected {
                status: 422,
                detail: "field required".into()
            }
        );
        assert_eq!(
            error.to_string(),
            "ElevenLabs refused the request (HTTP 422): field required"
        );
        assert!(!error.retryable());
        assert!(!error.worth_retrying_later());
    }

    #[test]
    fn a_server_failure_is_retried_and_its_audio_kept() {
        let error = from_response(503, "<html>");
        assert_eq!(error.failure, Failure::Server { status: 503 });
        assert!(error.retryable());
        assert!(error.worth_retrying_later());
    }

    #[test]
    fn a_long_server_message_is_clipped() {
        let body = format!(r#"{{"detail":"{}"}}"#, "x".repeat(500));
        let Failure::Rejected { detail, .. } = failure(400, &body) else {
            panic!("a 400 is a rejection");
        };
        assert_eq!(detail.chars().count(), 201);
    }
}
