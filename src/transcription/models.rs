//! What a transcription is asked for: a model and a language.
//!
//! There is one cloud model, MAI-Transcribe-2.5 on the person's Azure
//! resource, and nothing to download or install. The type names and wire
//! names stay stable so `settings.json`, the CLI, and the local API keep one
//! vocabulary; a setting that names another model (Scribe, which this fork
//! used before, or a local model upstream Hex had) loads as MAI-Transcribe
//! with its language kept.

use std::str::FromStr;

use color_eyre::eyre::{Result, bail, eyre};
use serde::{Deserialize, Serialize};

pub use super::languages::{LANGUAGES, language_name};

/// The model a transcript comes from. Saved as its wire name
/// (`mai_transcribe`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum TranscriptionModelId {
    #[default]
    MaiTranscribe,
}

impl Serialize for TranscriptionModelId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TranscriptionModelId {
    /// Any other saved name loads as MAI-Transcribe: settings written before
    /// name Scribe (`scribe_v3`), and settings written by upstream Hex name
    /// local models (`parakeet_v3`, `custom-…`). Requests that name a model
    /// are checked with [`FromStr`] instead.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(name.parse().unwrap_or_default())
    }
}

impl TranscriptionModelId {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::MaiTranscribe => "mai_transcribe",
        }
    }
}

impl std::fmt::Display for TranscriptionModelId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for TranscriptionModelId {
    type Err = color_eyre::Report;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "mai_transcribe" => Ok(Self::MaiTranscribe),
            _ => Err(eyre!("unknown transcription model: {value}")),
        }
    }
}

/// The model and the language it is told to expect.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct TranscriptionSelection {
    pub model: TranscriptionModelId,
    /// An ISO 639-1 or 639-3 code, or [`AUTO_LANGUAGE`].
    pub language: String,
}

impl Default for TranscriptionSelection {
    fn default() -> Self {
        Self {
            model: TranscriptionModelId::default(),
            language: AUTO_LANGUAGE.into(),
        }
    }
}

/// What Hex knows about a model.
pub struct ModelDefinition {
    pub id: TranscriptionModelId,
    pub name: &'static str,
    /// The realtime model its live sessions use.
    pub live: &'static str,
    /// The language codes it takes.
    languages: &'static [&'static str],
}

impl ModelDefinition {
    /// The model detects the language when given none.
    pub fn supports_language(&self, language: &str) -> bool {
        language == AUTO_LANGUAGE || self.languages.contains(&language)
    }

    /// The languages Settings offers, Auto first, in [`LANGUAGES`] order.
    /// Any other code the model takes can still be set from the CLI.
    pub fn language_choices(&self) -> Vec<&'static str> {
        LANGUAGES
            .iter()
            .map(|(code, _)| *code)
            .filter(|code| self.supports_language(code))
            .collect()
    }

    pub fn default_language(&self) -> &'static str {
        AUTO_LANGUAGE
    }

    /// `language` when it is one the model can be told, else Auto.
    pub fn language_for<'a>(&self, language: &'a str) -> &'a str {
        if self.supports_language(language) {
            language
        } else {
            self.default_language()
        }
    }

    /// How many of `entries`, first in list order, a transcription is biased
    /// toward as a phrase list (`dictation::vocabulary::phrases`).
    pub fn vocabulary_terms_read(
        &self,
        entries: &[crate::dictation::vocabulary::VocabularyEntry],
    ) -> usize {
        crate::dictation::vocabulary::phrases_of(entries).len()
    }
}

pub const MAI_TRANSCRIBE: ModelDefinition = ModelDefinition {
    id: TranscriptionModelId::MaiTranscribe,
    name: crate::transcription::mai::MODEL,
    live: crate::transcription::mai::STREAMING_MODEL,
    languages: MAI_LANGUAGES,
};

/// The 65 languages Microsoft documents for MAI-Transcribe-2.5, and `no`,
/// which is sent as its `nb`. Five of them have no live text
/// (`mai::BATCH_ONLY_LANGUAGES`).
const MAI_LANGUAGES: &[&str] = &[
    "af", "ar", "as", "az", "bg", "bn", "bs", "ca", "cs", "cy", "da", "de", "el", "en", "es", "et",
    "fa", "fi", "fil", "fr", "gl", "gu", "he", "hi", "hr", "hu", "hy", "id", "is", "it", "ja",
    "jv", "kk", "kn", "ko", "lt", "lv", "mk", "ml", "mr", "ms", "my", "nb", "ne", "nl", "no", "or",
    "pa", "pl", "pt", "ro", "ru", "sk", "sl", "sr", "sv", "sw", "ta", "te", "th", "tr", "uk", "ur",
    "vi", "yue", "zh",
];

pub const MODELS: &[ModelDefinition] = &[MAI_TRANSCRIBE];

pub const AUTO_LANGUAGE: &str = "auto";

pub fn definition(id: TranscriptionModelId) -> &'static ModelDefinition {
    match id {
        TranscriptionModelId::MaiTranscribe => &MODELS[0],
    }
}

pub fn all_models() -> Vec<&'static ModelDefinition> {
    MODELS.iter().collect()
}

/// Whether a saved selection can be used as it is.
pub fn validate_saved(selection: &TranscriptionSelection) -> Result<()> {
    validate(selection).map(drop)
}

pub fn validate(selection: &TranscriptionSelection) -> Result<&'static ModelDefinition> {
    let model = definition(selection.model);
    if !model.supports_language(&selection.language) {
        bail!(
            "{} is not a language code {} takes (use `auto`, or a code like `en` or `yue`)",
            selection.language,
            model.name
        );
    }
    Ok(model)
}

/// Whether a transcription with `model` can be asked for: the API key is
/// set, and an endpoint it can be sent to. Nothing else needs preparing.
pub fn is_ready(model: TranscriptionModelId) -> bool {
    unready(model).is_none()
}

/// What stops a transcription with `model` before anything is sent.
pub fn unready(
    model: TranscriptionModelId,
) -> Option<crate::transcription::error::TranscribeError> {
    match model {
        TranscriptionModelId::MaiTranscribe => crate::transcription::mai::unready(),
    }
}

/// Nothing is downloaded or installed: the model is a cloud API. This
/// only reports whether the selection itself is usable; whether a
/// transcription can actually run is [`is_ready`].
pub fn is_installed(model: &ModelDefinition, language: &str) -> bool {
    model.supports_language(language)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_saves_and_loads_by_its_wire_name() {
        let selection = TranscriptionSelection {
            model: TranscriptionModelId::MaiTranscribe,
            language: "de".into(),
        };
        let saved = serde_json::to_value(&selection).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"model": "mai_transcribe", "language": "de"})
        );
        assert_eq!(
            serde_json::from_value::<TranscriptionSelection>(saved).unwrap(),
            selection
        );
        assert_eq!(
            serde_json::to_value(TranscriptionSelection::default()).unwrap(),
            serde_json::json!({"model": "mai_transcribe", "language": "auto"})
        );
    }

    #[test]
    fn the_model_takes_its_own_languages() {
        let mai = definition(TranscriptionModelId::MaiTranscribe);
        // MAI-Transcribe-2.5 added cy, hr, jv, my, and sr.
        for language in ["auto", "en", "no", "yue", "fil", "hr", "cy", "sr"] {
            assert!(mai.supports_language(language), "{language}");
        }
        for language in ["mt", "km", "lb", "EN", "", "en-US"] {
            assert!(!mai.supports_language(language), "{language:?}");
        }
        assert_eq!(mai.language_for("mt"), AUTO_LANGUAGE);
        assert_eq!(mai.language_for("pl"), "pl");
        let choices = mai.language_choices();
        assert_eq!(choices[0], AUTO_LANGUAGE);
        assert!(choices.contains(&"no") && choices.contains(&"hr") && !choices.contains(&"mt"));
        assert_eq!(MAI_LANGUAGES.len(), 66, "65 documented languages and no");
    }

    #[test]
    fn a_selection_saved_for_another_model_keeps_its_language() {
        for model in [
            "scribe_v3",
            "parakeet_v3",
            "apple_speech",
            "custom-0123456789abcdef",
        ] {
            let saved = serde_json::json!({"model": model, "language": "de"});
            let selection: TranscriptionSelection = serde_json::from_value(saved).unwrap();
            assert_eq!(selection.model, TranscriptionModelId::MaiTranscribe);
            assert_eq!(selection.language, "de");
        }
    }

    #[test]
    fn a_request_naming_another_model_is_refused() {
        for name in ["scribe_v3", "parakeet_v3", ""] {
            assert!(name.parse::<TranscriptionModelId>().is_err(), "{name:?}");
        }
    }

    #[test]
    fn auto_and_the_model_s_codes_validate_and_anything_else_does_not() {
        let with = |language: &str| TranscriptionSelection {
            model: TranscriptionModelId::MaiTranscribe,
            language: language.into(),
        };
        for language in ["auto", "en", "yue", "fil"] {
            assert!(validate(&with(language)).is_ok(), "{language}");
        }
        for language in ["", "EN", "english", "e", "en-US", "zh_cn", "mt"] {
            assert!(validate(&with(language)).is_err(), "{language:?}");
            assert!(validate_saved(&with(language)).is_err(), "{language:?}");
        }
    }
}
