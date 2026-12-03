//! A capture's word-timed transcription on the dictation engine's warm
//! model (the `capture` experiment), chunked on quiet spans so a cut never
//! lands mid-word. MAI-Transcribe's word times come from the API's answer:
//! unlike a local model artifact, nothing here measures or corrects a lag —
//! the spans are only clamped onto the clip's timeline.

use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use color_eyre::eyre::{Result, eyre};

use super::{DictationInference, dictation_busy};
use crate::transcription::engine::TranscriptionEngine;

/// The longest audio the capture path hands the engine as one foreground
/// request, shared with `pieces::PIECE_SAMPLES`. Azure takes the whole
/// piece as one request; longer captures are consecutive requests with
/// their times offset.
pub(super) const WORD_CHUNK_SAMPLES: usize = crate::transcription::pieces::PIECE_SAMPLES;
/// How long a capture chunk waits for dictation to go idle before it is
/// queued anyway; the engine still never runs it inside a live stream.
const WORD_DICTATION_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Transcribes a capture's 16 kHz audio with word timestamps on the engine's
/// warm model (the `capture` experiment). Before each chunk it waits while
/// dictation is busy (from the shortcut press through inference); each chunk
/// is then a foreground request: after the dictation already sent, before
/// meeting chunks, and never inside a dictation live stream, which finishes
/// first. No second client is opened, and only a weak reference to the
/// engine is kept between chunks. Quitting stops it between chunks. Every
/// chunk runs on `selection`.
pub fn transcribe_with_words(
    engine: &std::sync::Weak<TranscriptionEngine>,
    selection: &crate::transcription::models::TranscriptionSelection,
    samples: Vec<f32>,
) -> Result<crate::transcription::Transcript> {
    if samples.is_empty() {
        return Ok(crate::transcription::Transcript::default());
    }
    transcribe_in_chunks(samples, WORD_CHUNK_SAMPLES, |chunk| {
        wait_for_dictation_idle()?;
        let selection = selection.clone();
        let (send, transcript) = mpsc::sync_channel(1);
        let offline: crate::transcription::engine::Offline = Box::new(move |model, samples| {
            let _busy = DictationInference::begin();
            let transcriber = model
                .activate(&selection)
                .map_err(|error| format!("{error:#}"))?;
            // A complete clip with the API's own word times; Azure needs no
            // chunk-size cap or edge trimming of its own here because the
            // piece was already cut to size before the request.
            let result = transcriber
                .transcribe_timed(samples)
                .map_err(|error| format!("{error:#}"))?;
            let text = result.text.clone();
            let _ = send.send(result);
            Ok(text)
        });
        let pending = engine
            .upgrade()
            .ok_or_else(|| eyre!("the transcription engine stopped"))?
            .foreground(chunk, offline)?;
        pending.wait().map_err(|error| eyre!(error))?;
        transcript
            .try_recv()
            .map_err(|_| eyre!("the transcription returned no words"))
    })
}

fn wait_for_dictation_idle() -> Result<()> {
    let started = Instant::now();
    while dictation_busy()
        && !crate::desktop::process_exit::quitting()
        && started.elapsed() < WORD_DICTATION_WAIT
    {
        thread::sleep(std::time::Duration::from_millis(50));
    }
    if crate::desktop::process_exit::quitting() {
        return Err(eyre!("Hex is quitting"));
    }
    Ok(())
}

/// Transcribes `samples` in quiet-cut chunks of at most `chunk_samples`,
/// offsetting each chunk's segment and word times by where its range starts.
pub(super) fn transcribe_in_chunks(
    samples: Vec<f32>,
    chunk_samples: usize,
    mut transcribe: impl FnMut(Vec<f32>) -> Result<crate::transcription::Transcript>,
) -> Result<crate::transcription::Transcript> {
    use crate::transcription::{Transcript, TranscriptSegment};
    let shift = |spans: Vec<TranscriptSegment>, offset_ms: i64| {
        spans.into_iter().filter_map(move |span| {
            let text = span.text.trim();
            let start_ms = span.start_ms.max(0);
            (!text.is_empty()).then(|| TranscriptSegment {
                start_ms: start_ms + offset_ms,
                end_ms: span.end_ms.max(start_ms) + offset_ms,
                text: text.to_string(),
                speaker: span.speaker,
            })
        })
    };
    let mut merged = Transcript::default();
    let mut texts = Vec::new();
    for range in chunk_ranges(&samples, chunk_samples.max(1)) {
        let offset_ms = sample_offset_ms(range.start);
        let result = transcribe(samples[range].to_vec())?;
        let text = result.text.trim();
        if !text.is_empty() {
            texts.push(text.to_string());
        }
        merged.segments.extend(shift(result.segments, offset_ms));
        merged.words.extend(shift(result.words, offset_ms));
    }
    merged.text = texts.join(" ");
    Ok(merged)
}

/// The quietest 100 ms inside the search window.
const QUIET_SPAN_SAMPLES: usize = 1_600;
/// How much of a window's end the cut searches: five seconds, or half the
/// window when that is shorter.
const QUIET_SEARCH_SAMPLES: usize = 5 * 16_000;

/// Where a window is cut into the next one: the middle of the quietest 100 ms
/// in its last five seconds (or its last half, when that is shorter), never
/// its first sample. `samples` must hold at least `max_samples`, and only
/// those are read.
fn quiet_cut(samples: &[f32], max_samples: usize) -> usize {
    let max_samples = max_samples.max(1);
    let search = QUIET_SEARCH_SAMPLES.min(max_samples / 2).max(1);
    let span = QUIET_SPAN_SAMPLES.min(search);
    let quiet =
        max_samples - search + quietest_span(&samples[max_samples - search..max_samples], span);
    quiet.max(1)
}

/// Splits a clip into consecutive ranges of at most `max_samples`, cutting
/// each window at the middle of the quietest 100 ms in its last five seconds
/// (or half the window, when that is shorter). An exact sample cut lands
/// mid-word, and each slice starts a fresh sentence with a capital and a
/// closing full stop, so a long capture reads as many sentences instead of
/// one. Each cut is [`quiet_cut`]'s.
///
/// Every sample is covered exactly once by a non-empty range. Ties pick the
/// latest span, so the ranges are deterministic. The search is energy-based,
/// so continuous speech with no quieter stretch there still cuts at its
/// quietest point, which can land inside a word.
fn chunk_ranges(samples: &[f32], max_samples: usize) -> Vec<std::ops::Range<usize>> {
    let max_samples = max_samples.max(1);
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < samples.len() {
        if samples.len() - start <= max_samples {
            ranges.push(start..samples.len());
            break;
        }
        let cut = start + quiet_cut(&samples[start..], max_samples);
        ranges.push(start..cut);
        start = cut;
    }
    ranges
}

/// The midpoint of the quietest `span` samples, the latest one on a tie.
fn quietest_span(samples: &[f32], span: usize) -> usize {
    if samples.is_empty() {
        return 0;
    }
    let span = span.clamp(1, samples.len());

    let sample_energy = |sample: f32| f64::from(sample) * f64::from(sample);
    let mut energy = samples[..span]
        .iter()
        .copied()
        .map(sample_energy)
        .sum::<f64>();
    let mut quietest = energy;
    let mut quietest_start = 0;
    for next in 1..=samples.len() - span {
        let leaving = sample_energy(samples[next - 1]);
        let entering = sample_energy(samples[next + span - 1]);
        energy += entering - leaving;
        // Ties keep the latest span.
        if energy <= quietest {
            quietest = energy;
            quietest_start = next;
        }
    }
    quietest_start + span / 2
}

/// Where `sample` sits in the clip, in whole milliseconds.
fn sample_offset_ms(sample: usize) -> i64 {
    i64::try_from(sample / 16).unwrap_or(i64::MAX)
}
