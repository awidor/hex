//! MAI-Transcribe on Microsoft Azure, the transcription service every
//! transcript comes from.
//!
//! A clip is one HTTPS request to the resource's fast transcription API
//! ([`client`], `MAI-Transcribe-2.5`); a live session is one WebSocket to the
//! resource's deployment of `MAI-Transcribe-2-Streaming` ([`live`]), which
//! has no 2.5 yet and takes 60 of the batch model's 65 languages. The
//! endpoint and the deployment are settings and the key is
//! [`api_key::AZURE`]; all are read for each request, so a change applies to
//! the next dictation without a restart. Audio leaves this computer for
//! Microsoft on every transcription made with this model.

pub mod client;
pub mod endpoint;
mod error;
pub mod live;
pub mod long_audio;

use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::transcription::api_key;
use crate::transcription::cancel::{CancelToken, job_cancel};
use crate::transcription::engine::StreamFeed;
use crate::transcription::error::{Failure, TranscribeError};
use crate::transcription::http;
use crate::transcription::models::{AUTO_LANGUAGE, TranscriptionSelection};
use crate::transcription::transcript::Transcript;
pub use endpoint::Endpoint;

/// The service as errors, logs, and Settings name it.
pub const SERVICE: &str = "Azure";
/// Who receives the audio, as privacy copy names them.
pub const COMPANY: &str = "Microsoft";
/// Where a person gets the key and endpoint: the Azure portal's form for the
/// Microsoft Foundry resource whose Keys and Endpoint page then holds both.
pub const KEY_PAGE: &str = "https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry";
/// The batch model's name, as requests give it and Settings shows it. The
/// wire id stays `mai_transcribe`, so a newer model is this one constant.
pub const MODEL: &str = "MAI-Transcribe-2.5";
/// The live model, and the deployment name Hex expects unless another is set.
pub const STREAMING_MODEL: &str = "MAI-Transcribe-2-Streaming";
/// The languages MAI-Transcribe-2.5 added, which the live model (with
/// MAI-Transcribe-2's 60) doesn't take: a dictation in one of them opens no
/// live session, and the whole clip decides.
pub(crate) const BATCH_ONLY_LANGUAGES: &[&str] = &["cy", "hr", "jv", "my", "sr"];
/// Overrides the saved endpoint, under the name Microsoft's examples use.
pub const ENDPOINT_ENVIRONMENT: &str = "AZURE_SPEECH_ENDPOINT";

/// The `mai` object in `settings.json`.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct MaiSettings {
    /// The Azure resource's endpoint or name; empty until one is saved.
    pub endpoint: String,
    /// The name of the live model's deployment on the resource; empty means
    /// [`STREAMING_MODEL`].
    pub streaming_deployment: String,
}

static SETTINGS: RwLock<MaiSettings> = RwLock::new(MaiSettings {
    endpoint: String::new(),
    streaming_deployment: String::new(),
});

/// Called by `AppSettings` whenever settings load or save, so the next
/// request uses them.
pub(crate) fn apply(settings: &MaiSettings) {
    SETTINGS
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .clone_from(settings);
}

fn settings() -> MaiSettings {
    SETTINGS
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// The endpoint the environment names, which wins over the saved one.
pub fn environment_endpoint() -> Option<String> {
    // Unit tests never read this computer's endpoint.
    if cfg!(test) {
        return None;
    }
    std::env::var(ENDPOINT_ENVIRONMENT)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Where requests go: the environment's endpoint, else the saved one.
pub fn endpoint() -> Result<Endpoint, TranscribeError> {
    endpoint_for(&settings())
}

/// Where requests go under `settings`, for a process that read settings
/// without applying them (`hex model status`).
pub fn endpoint_for(settings: &MaiSettings) -> Result<Endpoint, TranscribeError> {
    match environment_endpoint() {
        Some(text) => resolve(&text),
        None => resolve(&settings.endpoint),
    }
}

/// The live model's deployment on the resource.
pub(crate) fn streaming_deployment() -> String {
    let saved = settings().streaming_deployment;
    let saved = saved.trim();
    if saved.is_empty() {
        STREAMING_MODEL.to_owned()
    } else {
        saved.to_owned()
    }
}

fn resolve(text: &str) -> Result<Endpoint, TranscribeError> {
    if text.trim().is_empty() {
        return Err(TranscribeError::new(Failure::MissingEndpoint));
    }
    endpoint::parse(text).map_err(|why| TranscribeError::new(Failure::BadEndpoint(why.into())))
}

/// Why a request can't be made at all: no key, or no usable endpoint.
pub fn unready() -> Option<TranscribeError> {
    if !api_key::AZURE.is_set() {
        return Some(TranscribeError::new(Failure::MissingKey));
    }
    endpoint().err()
}

/// The locale a request names for `language`; `None` lets MAI detect it.
fn locale(language: &str) -> Option<&str> {
    match language {
        "" | AUTO_LANGUAGE => None,
        // MAI names Norwegian by its written standard.
        "no" => Some("nb"),
        language => Some(language),
    }
}

/// Diarized requests for a whole recording (a meeting's final pass, an
/// imported file), with word times. They go out on an agent of their own,
/// never through the dictation engine: one request can upload and run for
/// minutes, and a dictation meanwhile is sent on its own connection.
pub struct Diarizer {
    agent: ureq::Agent,
    base: String,
    key: String,
    locale: Option<String>,
    phrases: Vec<String>,
    diarize: client::Diarize,
}

impl Diarizer {
    /// Reads the key and endpoint now; `language` and `max_speakers` hold
    /// for every request, and `phrases` join the vocabulary's.
    pub fn new(
        language: &str,
        max_speakers: Option<u8>,
        phrases: &[String],
    ) -> Result<Self, TranscribeError> {
        let key = api_key::AZURE
            .current()
            .ok_or_else(|| TranscribeError::new(Failure::MissingKey))?;
        let endpoint = endpoint()?;
        let mut terms = phrases.to_vec();
        for term in crate::dictation::vocabulary::phrases() {
            if !terms.iter().any(|seen| seen.eq_ignore_ascii_case(&term)) {
                terms.push(term);
            }
        }
        let terms = client::phrases(&terms).map(str::to_string).collect();
        Ok(Self {
            agent: http::own_agent(&endpoint.batch),
            base: endpoint.batch,
            key: key.secret,
            locale: locale(language).map(str::to_string),
            phrases: terms,
            diarize: client::Diarize { max_speakers },
        })
    }

    /// One window: 16 kHz 16-bit PCM in, its diarized transcript out.
    pub fn send(&self, pcm: &[u8]) -> Result<Transcript, TranscribeError> {
        client::transcribe(
            &self.agent,
            &self.base,
            &self.key,
            &client::Clip {
                pcm,
                locale: self.locale.as_deref(),
                phrases: &self.phrases,
                word_times: true,
                clean: crate::transcription::settings::clean(),
                diarize: Some(self.diarize),
            },
            None,
        )
    }
}

/// MAI-Transcribe for one language selection.
pub struct MaiTranscriber {
    selection: TranscriptionSelection,
}

impl MaiTranscriber {
    pub(crate) fn new(selection: TranscriptionSelection) -> Self {
        Self { selection }
    }

    pub(crate) fn selection(&self) -> &TranscriptionSelection {
        &self.selection
    }

    /// The locale sent with a request; `None` lets MAI detect the language.
    fn locale(&self) -> Option<&str> {
        locale(&self.selection.language)
    }

    pub(crate) fn request(
        &mut self,
        samples: &[f32],
        word_times: bool,
    ) -> Result<Transcript, TranscribeError> {
        let key = api_key::AZURE
            .current()
            .ok_or_else(|| TranscribeError::new(Failure::MissingKey))?;
        let endpoint = endpoint()?;
        self.request_with(
            &http::agent_for(&endpoint.batch),
            &endpoint.batch,
            &key.secret,
            samples,
            word_times,
        )
    }

    fn request_with(
        &mut self,
        agent: &ureq::Agent,
        base: &str,
        key: &str,
        samples: &[f32],
        word_times: bool,
    ) -> Result<Transcript, TranscribeError> {
        let phrases = crate::dictation::vocabulary::phrases();
        let pcm = http::pcm_s16le(samples);
        let clip = client::Clip {
            pcm: &pcm,
            locale: self.locale(),
            phrases: &phrases,
            word_times,
            clean: crate::transcription::settings::clean(),
            diarize: None,
        };
        let cancel = job_cancel();
        client::transcribe(agent, base, key, &clip, cancel.as_ref())
    }

    /// Opens a live session on the resource's deployment of the live model
    /// and hands it to `drive`. `provisional` sessions only show their text.
    pub(crate) fn with_stream<R>(
        &mut self,
        cancel: &CancelToken,
        provisional: bool,
        drive: impl FnOnce(&mut dyn StreamFeed) -> R,
    ) -> Result<R, String> {
        if let Some(language) = self
            .locale()
            .filter(|language| BATCH_ONLY_LANGUAGES.contains(language))
        {
            return Err(format!(
                "{STREAMING_MODEL} doesn't take {}, so there is no live text",
                crate::transcription::models::language_name(language)
            ));
        }
        let key = api_key::AZURE
            .current()
            .ok_or_else(|| TranscribeError::new(Failure::MissingKey).to_string())?;
        let base = endpoint()
            .map_err(|error| error.to_string())?
            .realtime
            .ok_or_else(|| LIVE_NEEDS_RESOURCE.to_string())?;
        let mut session = live::open(
            live::Config {
                base,
                key: key.secret,
                deployment: streaming_deployment(),
                language: self.locale().map(str::to_string),
                provisional,
            },
            cancel,
        )?;
        Ok(drive(&mut session))
    }
}

/// Why a regional endpoint has no live text.
const LIVE_NEEDS_RESOURCE: &str = "live text needs the resource's own endpoint \
     (https://<name>.cognitiveservices.azure.com), not a regional one";

/// Whether live sessions can be opened: a key, and an endpoint that names
/// the resource rather than a region.
pub(crate) fn streams() -> bool {
    unready().is_none() && endpoint().is_ok_and(|endpoint| endpoint.realtime.is_some())
}

/// Checks `secret` against `endpoint` without sending audio. See
/// [`client::check_key`].
pub fn check_key_at(endpoint: &Endpoint, secret: &str) -> Result<(), TranscribeError> {
    let agent = crate::net::agent(&endpoint.batch, |config| {
        config
            .http_status_as_error(false)
            .timeout_connect(Some(http::CONNECT_TIMEOUT))
            .timeout_global(Some(std::time::Duration::from_secs(15)))
    });
    client::check_key(&agent, &endpoint.batch, secret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcription::models::TranscriptionModelId;
    use crate::transcription::test_server::{agent, serve};

    fn transcriber(language: &str) -> MaiTranscriber {
        MaiTranscriber::new(TranscriptionSelection {
            model: TranscriptionModelId::MaiTranscribe,
            language: language.into(),
        })
    }

    #[test]
    fn a_selection_is_a_locale_and_auto_sends_none() {
        assert_eq!(transcriber("de").locale(), Some("de"));
        assert_eq!(transcriber("no").locale(), Some("nb"));
        assert_eq!(transcriber("auto").locale(), None);
    }

    #[test]
    fn a_language_only_the_batch_model_takes_opens_no_live_session() {
        let error = transcriber("cy")
            .with_stream(&CancelToken::new(), true, |_| ())
            .unwrap_err();
        assert!(
            error.contains(STREAMING_MODEL) && error.contains("Welsh"),
            "{error}"
        );
        // Every batch-only language is one the batch model takes.
        let mai = crate::transcription::models::definition(TranscriptionModelId::MaiTranscribe);
        assert!(
            BATCH_ONLY_LANGUAGES
                .iter()
                .all(|code| mai.supports_language(code))
        );
    }

    #[test]
    fn nothing_is_sent_without_a_key() {
        let error = transcriber("en")
            .request(&[0.0; 16_000], false)
            .unwrap_err();
        assert_eq!(error.failure, Failure::MissingKey);
    }

    #[test]
    fn an_endpoint_is_missing_usable_or_refused_with_why() {
        assert_eq!(resolve("  ").unwrap_err().failure, Failure::MissingEndpoint);
        assert_eq!(
            resolve("my-hex").unwrap().batch,
            "https://my-hex.cognitiveservices.azure.com"
        );
        let refused = resolve("http://example.com").unwrap_err();
        assert!(
            matches!(refused.failure, Failure::BadEndpoint(_)),
            "{refused:?}"
        );
        assert!(refused.to_string().contains("https://"), "{refused}");
    }

    #[test]
    fn a_request_carries_the_selection() {
        let (base, server) = serve(vec![(
            200,
            r#"{"durationMilliseconds":1000,"combinedPhrases":[{"text":"Hallo."}]}"#.into(),
        )]);

        let transcript = transcriber("de")
            .request_with(&agent(), &base, "az_test", &[0.0; 16_000], false)
            .unwrap();

        assert_eq!(transcript.text, "Hallo.");
        let received = server.join().unwrap();
        let definition: serde_json::Value =
            serde_json::from_str(&received[0].field("definition").unwrap()).unwrap();
        assert_eq!(definition["locales"], serde_json::json!(["de"]));
    }
}
