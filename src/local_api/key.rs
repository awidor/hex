//! Whether the local API can send audio to Azure: the API key and an
//! endpoint are set. A request that would
//! send audio is refused at its headers while there is none, before any
//! audio is uploaded. The key itself never passes through here or into a
//! response.

use super::HttpResponse;
use crate::transcription::models::TranscriptionModelId;

/// Whether this local API can send audio for a model. Read per request, so
/// a key saved while Hex runs applies to the next one.
#[derive(Clone, Copy)]
pub struct KeyGate {
    set: fn(TranscriptionModelId) -> bool,
}

impl Default for KeyGate {
    fn default() -> Self {
        Self {
            set: crate::transcription::models::is_ready,
        }
    }
}

impl KeyGate {
    /// Under another answer, so route tests need neither a key nor a
    /// service.
    #[cfg(test)]
    pub(crate) fn gated(set: fn(TranscriptionModelId) -> bool) -> Self {
        Self { set }
    }

    pub(super) fn is_set(self, model: TranscriptionModelId) -> bool {
        (self.set)(model)
    }

    /// `409 api-key-missing` while `model`'s service can't be asked.
    pub(super) fn gate(self, model: TranscriptionModelId) -> Result<(), HttpResponse> {
        if self.is_set(model) {
            return Ok(());
        }
        Err(HttpResponse::refusal(409, "api-key-missing", MISSING))
    }
}

/// What a request is told while Azure can't be asked.
const MISSING: &str = "MAI-Transcribe needs an Azure API key and endpoint; set them in \
     Settings, or with `hex key set` and `hex settings set mai.endpoint <url>`";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_without_a_key_is_told_how_to_set_one() {
        let mai = TranscriptionModelId::MaiTranscribe;
        assert!(KeyGate::gated(|_| true).gate(mai).is_ok());
        let refusal = KeyGate::gated(|_| false).gate(mai).unwrap_err();
        assert_eq!(refusal.status, 409);
        let body: serde_json::Value = serde_json::from_slice(&refusal.body).unwrap();
        assert_eq!(body["code"], "api-key-missing");
        let message = body["message"].as_str().unwrap();
        assert!(
            message.contains("hex key set") && message.contains("mai.endpoint"),
            "{body}"
        );
    }

    #[test]
    fn unit_tests_have_no_key() {
        let gate = KeyGate::default();
        assert!(!gate.is_set(TranscriptionModelId::MaiTranscribe));
    }
}
