//! The two cloud services a transcript can come from.

use serde::{Deserialize, Serialize};

use crate::transcription::api_key::{self, KeyStore};
use crate::transcription::error::{Failure, TranscribeError};

/// Who transcribes: the company the audio is sent to. Replies and
/// `hex key --provider` name it `elevenlabs` or `azure`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// ElevenLabs Scribe, the default.
    #[default]
    #[value(name = "elevenlabs")]
    ElevenLabs,
    /// MAI-Transcribe on a Microsoft Azure resource.
    #[value(name = "azure")]
    Azure,
}

impl Provider {
    /// The flag `hex key` commands for this service take, if any: the
    /// default service needs none.
    pub const fn key_flag(self) -> &'static str {
        match self {
            Self::ElevenLabs => "",
            Self::Azure => " --provider azure",
        }
    }

    /// The service as errors and logs name it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ElevenLabs => "ElevenLabs",
            Self::Azure => "Azure",
        }
    }

    /// Who receives the audio, as privacy copy names them.
    pub const fn company(self) -> &'static str {
        match self {
            Self::ElevenLabs => "ElevenLabs",
            Self::Azure => "Microsoft",
        }
    }

    /// Where a person gets this service's API key: ElevenLabs' API keys page,
    /// or the Azure portal's form for the Microsoft Foundry resource whose
    /// Keys and Endpoint page then holds both the key and the endpoint.
    pub const fn key_page(self) -> &'static str {
        match self {
            Self::ElevenLabs => "https://elevenlabs.io/app/settings/api-keys",
            Self::Azure => "https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry",
        }
    }

    /// Where this service's API key is read from and saved.
    pub fn keys(self) -> &'static KeyStore {
        match self {
            Self::ElevenLabs => &api_key::ELEVENLABS,
            Self::Azure => &api_key::AZURE,
        }
    }

    /// `failure` as this service's error.
    pub fn error(self, failure: Failure) -> TranscribeError {
        TranscribeError {
            provider: self,
            failure,
        }
    }
}
