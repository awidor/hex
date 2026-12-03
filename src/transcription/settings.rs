//! How a transcript is written and which text a dictation pastes: the
//! `transcript` object in `settings.json` (Settings › General ›
//! Transcription). Read for each request, so a change applies to the next
//! dictation without a restart.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// Which model's text a dictation pastes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinalText {
    /// The whole clip, transcribed by the batch model at release: the most
    /// accurate. A live session, when one runs, only shows provisional words.
    #[default]
    Batch,
    /// The live session's committed text: the fastest, and no second upload.
    /// The whole clip is still used when the session fails.
    Live,
}

impl FinalText {
    pub const ALL: [Self; 2] = [Self::Batch, Self::Live];
}

/// The `transcript` object in `settings.json`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct TranscriptSettings {
    /// Leave out filler words and false starts (MAI's `clean` style; batch
    /// requests only).
    pub clean: bool,
    pub final_text: FinalText,
}

static CLEAN: AtomicBool = AtomicBool::new(false);
static FINAL_FROM_LIVE: AtomicBool = AtomicBool::new(false);

/// Called by `AppSettings` whenever settings load or save, so the next
/// request uses them.
pub(crate) fn apply(settings: TranscriptSettings) {
    CLEAN.store(settings.clean, Ordering::Relaxed);
    FINAL_FROM_LIVE.store(settings.final_text == FinalText::Live, Ordering::Relaxed);
}

/// Whether filler words and false starts are left out.
pub(crate) fn clean() -> bool {
    CLEAN.load(Ordering::Relaxed)
}

/// Whether a dictation pastes its live session's text.
pub(crate) fn final_from_live() -> bool {
    FINAL_FROM_LIVE.load(Ordering::Relaxed)
}
