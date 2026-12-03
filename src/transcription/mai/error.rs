//! Azure's error answers, read into [`TranscribeError`].

use crate::transcription::error::{Failure, TranscribeError, clip_message};
use crate::transcription::provider::Provider;

/// The error Azure answered with `status` and `body`.
pub(super) fn from_response(status: u16, body: &str) -> TranscribeError {
    let (code, message) = detail(body);
    let said = format!("{code} {message}").to_ascii_lowercase();
    let detail = if message.is_empty() { code } else { message };
    let failure = match status {
        401 => Failure::InvalidKey,
        402 => Failure::QuotaExceeded,
        // Spent free-tier volume arrives as a 403 that says so.
        403 if said.contains("quota") => Failure::QuotaExceeded,
        403 => Failure::MissingPermission(detail),
        404 => Failure::NotFound(detail),
        429 => Failure::RateLimited,
        500.. => Failure::Server { status },
        _ => Failure::Rejected { status, detail },
    };
    Provider::Azure.error(failure)
}

/// The code and message of an Azure error body, whichever shape it takes:
/// `{"error": {…}}`, a bare `{"code": …, "message": …}`, either with a more
/// specific `innerError`, or API Management's `{"statusCode": …, "message": …}`.
fn detail(body: &str) -> (String, String) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return (String::new(), String::new());
    };
    let error = if value["error"].is_object() {
        &value["error"]
    } else {
        &value
    };
    let inner = &error["innerError"];
    let text = |name: &str| {
        inner[name]
            .as_str()
            .or_else(|| error[name].as_str())
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    };
    (text("code"), clip_message(&text("message")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(status: u16, body: &str) -> Failure {
        from_response(status, body).failure
    }

    #[test]
    fn a_refused_key_a_spent_quota_and_a_forbidden_resource_are_told_apart() {
        assert_eq!(
            failure(
                401,
                r#"{"error":{"code":"401","message":"Access denied due to invalid subscription key or wrong API endpoint."}}"#
            ),
            Failure::InvalidKey
        );
        assert_eq!(
            failure(
                403,
                r#"{"error":{"code":"403","message":"Out of call volume quota. Quota will be replenished in 2 days."}}"#
            ),
            Failure::QuotaExceeded
        );
        assert_eq!(
            failure(
                403,
                r#"{"error":{"code":"403","message":"Public access is disabled."}}"#
            ),
            Failure::MissingPermission("Public access is disabled.".into())
        );
        assert_eq!(failure(429, ""), Failure::RateLimited);
        assert_eq!(failure(503, "<html>"), Failure::Server { status: 503 });
    }

    #[test]
    fn the_most_specific_message_is_kept() {
        assert_eq!(
            failure(
                400,
                r#"{"code":"InvalidRequest","message":"The request is invalid.","innerError":{"code":"InvalidLocale","message":"The locale is not supported."}}"#
            ),
            Failure::Rejected {
                status: 400,
                detail: "The locale is not supported.".into()
            }
        );
        assert_eq!(
            failure(404, r#"{"statusCode":404,"message":"Resource not found"}"#),
            Failure::NotFound("Resource not found".into())
        );
    }
}
