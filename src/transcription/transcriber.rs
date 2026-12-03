//! The engine's model: MAI-Transcribe for one language selection. It holds
//! no weights; every transcript is a request to the Azure resource.

use color_eyre::eyre::{Result, eyre};

use crate::transcription::cancel::CancelToken;
use crate::transcription::engine::StreamFeed;
use crate::transcription::error::TranscribeError;
use crate::transcription::http;
use crate::transcription::mai::{self, MaiTranscriber};
use crate::transcription::models::{
    TranscriptionModelId, TranscriptionSelection, is_ready, validate,
};
use crate::transcription::transcript::{TimestampLevel, Transcript};

/// A word or segment's start and end (ms from the clip's start) and text.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub type TimedSpan = (i64, i64, String);

/// The transcriber for one model and language.
pub struct Transcriber(MaiTranscriber);

impl Transcriber {
    /// A transcriber for `selection`. Nothing is sent and no key is needed
    /// yet: the key is read for each request, so one saved later applies to
    /// the next dictation.
    pub fn load(selection: &TranscriptionSelection) -> Result<Self> {
        validate(selection)?;
        Ok(Self(MaiTranscriber::new(selection.clone())))
    }

    pub(crate) fn selection(&self) -> &TranscriptionSelection {
        self.0.selection()
    }

    pub(crate) fn matches_selection(&self, selection: &TranscriptionSelection) -> bool {
        self.selection() == selection
    }

    /// The transcriber for `selection`: this one, or a new one in its place
    /// when the selection differs. macOS activates each job's own selection.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn activate(&mut self, selection: &TranscriptionSelection) -> Result<&mut Self> {
        if !self.matches_selection(selection) {
            *self = Self::load(selection)?;
        }
        Ok(self)
    }

    fn request(
        &mut self,
        samples: &[f32],
        word_times: bool,
    ) -> std::result::Result<Transcript, TranscribeError> {
        self.0.request(samples, word_times)
    }

    /// Transcribes 16 kHz mono `samples` to text.
    pub fn transcribe(&mut self, samples: &[f32]) -> Result<String> {
        Ok(self.request(samples, false)?.text)
    }

    /// Transcribes a complete 16 kHz clip. The service needs no padding, so
    /// this is [`Self::transcribe`] for callers that own the clip.
    pub(crate) fn transcribe_clip(&mut self, samples: Vec<f32>) -> Result<String> {
        self.transcribe(&samples)
    }

    /// A complete clip with its word times and the sentences they form.
    pub(crate) fn transcribe_timed(&mut self, samples: Vec<f32>) -> Result<Transcript> {
        Ok(self.request(&samples, true)?)
    }

    /// One meeting chunk with segment and word times.
    pub(crate) fn transcribe_segments(&mut self, samples: Vec<f32>) -> Result<Transcript> {
        Ok(self.request(&samples, true)?)
    }

    /// Text and word times (ms from the clip's start) for a capture.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn transcribe_words(&mut self, samples: &[f32]) -> Result<(String, Vec<TimedSpan>)> {
        let transcript = self.request(samples, true)?;
        let words = transcript
            .words
            .into_iter()
            .map(|word| (word.start_ms, word.end_ms, word.text))
            .collect();
        Ok((transcript.text, words))
    }

    /// MAI times every word.
    pub(crate) fn timestamps(&self) -> TimestampLevel {
        TimestampLevel::Word
    }

    /// Whether a live session can be opened at all. Whether a dictation
    /// wants one is [`stream_wanted`].
    pub(crate) fn streams(&self) -> bool {
        true
    }

    /// Opens a live session and hands it to `drive`. `provisional` sessions
    /// only show their text, and their finish says so.
    pub(crate) fn with_stream<R>(
        &mut self,
        cancel: &CancelToken,
        provisional: bool,
        drive: impl FnOnce(&mut dyn StreamFeed) -> R,
    ) -> std::result::Result<R, String> {
        self.0.with_stream(cancel, provisional, drive)
    }
}

/// A transcriber for whichever selection was asked for last, for callers
/// that take a selection with each request (the local API, History).
#[derive(Default)]
pub(crate) struct WarmTranscriber {
    active: Option<Transcriber>,
}

impl WarmTranscriber {
    /// The transcriber for `selection`, replacing one for another selection.
    pub(crate) fn activate(
        &mut self,
        selection: &TranscriptionSelection,
    ) -> Result<&mut Transcriber> {
        if !self
            .active
            .as_ref()
            .is_some_and(|model| model.matches_selection(selection))
        {
            self.active = Some(Transcriber::load(selection)?);
        }
        self.active
            .as_mut()
            .ok_or_else(|| eyre!("the transcriber is unavailable"))
    }
}

/// Whether a dictation with `model` opens a live session: only when its text
/// is shown (`live_text`) or pasted, since a session is billed for all it
/// hears, and only when the endpoint has a live address.
pub(crate) fn stream_wanted(model: TranscriptionModelId, live_text: bool) -> bool {
    (live_text || crate::transcription::settings::final_from_live())
        && is_ready(model)
        && mai::streams()
}

/// Opens the HTTPS connection to `model`'s service ahead of a clip, in the
/// background. Called as a capture starts. It sends no audio and no key, and
/// does nothing when the clip could not be sent anyway or when warmed
/// moments ago.
pub(crate) fn warm(model: TranscriptionModelId) {
    // Unit tests never reach a service. A recording asks on every pass of
    // its loop, so the cheap answers come first.
    if cfg!(test) || http::warmed_recently() || !is_ready(model) {
        return;
    }
    if let Ok(endpoint) = mai::endpoint() {
        http::warm(endpoint.batch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(language: &str) -> TranscriptionSelection {
        TranscriptionSelection {
            model: TranscriptionModelId::MaiTranscribe,
            language: language.into(),
        }
    }

    #[test]
    fn a_change_of_language_replaces_the_transcriber() {
        let english = selection("en");
        let mut transcriber = Transcriber::load(&english).unwrap();
        assert!(transcriber.matches_selection(&english));
        let german = selection("de");
        assert!(!transcriber.matches_selection(&german));
        transcriber.activate(&german).unwrap();
        assert!(transcriber.matches_selection(&german));
    }

    #[test]
    fn a_language_the_model_cannot_be_told_does_not_load() {
        assert!(Transcriber::load(&selection("mt")).is_err());
    }
}
