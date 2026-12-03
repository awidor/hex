//! Speech to text: the engine thread, the transcriber it owns (ElevenLabs
//! Scribe or Microsoft's MAI-Transcribe), and the audio preparation every
//! caller shares.

pub(crate) mod api_key;
pub(crate) mod app_model_switching;
pub(crate) mod background_priority;
pub(crate) mod cancel;
pub(crate) mod cjk_spacing;
pub(crate) mod engine;
pub(crate) mod error;
pub(crate) mod failed_clips;
pub(crate) mod file_transcript;
mod http;
pub(crate) mod keyboard_model_switching;
pub(crate) mod languages;
pub(crate) mod mai;
pub(crate) mod models;
pub(crate) mod other_model;
pub(crate) mod pause_segmenter;
pub(crate) mod pieces;
pub(crate) mod provider;
pub(crate) mod realtime;
pub(crate) mod scribe;
pub(crate) mod service;
pub(crate) mod stream;
#[cfg(test)]
mod test_server;
pub(crate) mod transcriber;
pub(crate) mod transcript;

#[cfg(target_os = "macos")]
pub use crate::transcription::transcript::{Transcript, TranscriptSegment};
