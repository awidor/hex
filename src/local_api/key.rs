//! Whether the local API can send audio to a model's service: its API key is
//! set (and, for MAI-Transcribe, an Azure endpoint). A request that would
//! send audio is refused at its headers while there is none, before any
//! audio is uploaded. The key itself never passes through here or into a
//! response.

use super::HttpResponse;
use crate::transcription::models::TranscriptionModelId;
use crate::transcription::provider::Provider;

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
        Err(HttpResponse::refusal(
            409,
            "api-key-missing",
            &missing(model.provider()),
        ))
    }
}

/// What a request that needs `provider` is told while it can't be asked.
fn missing(provider: Provider) -> String {
    match provider {
        Provider::ElevenLabs => "no ElevenLabs API key is set; save one in Settings or with \
             `hex key set`, or set ELEVENLABS_API_KEY"
            .into(),
        Provider::Azure => "MAI-Transcribe needs an Azure API key and endpoint; set them in \
             Settings, or with `hex key set --provider azure` and \
             `hex settings set mai.endpoint <url>`"
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_without_a_key_is_told_how_to_set_one() {
        let scribe = TranscriptionModelId::ScribeV3;
        assert!(KeyGate::gated(|_| true).gate(scribe).is_ok());
        for (model, advice) in [
            (scribe, "hex key set"),
            (TranscriptionModelId::MaiTranscribe2, "--provider azure"),
        ] {
            let refusal = KeyGate::gated(|_| false).gate(model).unwrap_err();
            assert_eq!(refusal.status, 409);
            let body: serde_json::Value = serde_json::from_slice(&refusal.body).unwrap();
            assert_eq!(body["code"], "api-key-missing");
            assert!(body["message"].as_str().unwrap().contains(advice), "{body}");
        }
    }

    #[test]
    fn unit_tests_have_no_key() {
        let gate = KeyGate::default();
        assert!(!gate.is_set(TranscriptionModelId::ScribeV3));
        assert!(!gate.is_set(TranscriptionModelId::MaiTranscribe2));
    }
}
