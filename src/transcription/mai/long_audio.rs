//! A whole recording through MAI-Transcribe with diarization: one request
//! while the audio fits, else windows that overlap, whose speakers are
//! matched across each overlap by the speech they share there.
//!
//! Speaker numbers only hold within one request, so a speaker in the next
//! window is the one who spoke at the same times in the overlap. Each
//! window's answer is saved as it arrives (owner-only), so a pass cut short
//! by a quit or a crash resumes without sending that audio again.

use std::path::Path;

use color_eyre::eyre::{Result, WrapErr, eyre};
use serde::{Deserialize, Serialize};

use crate::transcription::error::TranscribeError;
use crate::transcription::http::pcm_s16le;
use crate::transcription::transcript::{Transcript, TranscriptSegment};

/// 16-bit 16 kHz mono: bytes of PCM in one millisecond.
const BYTES_PER_MS: usize = 32;
/// A speaker in a later window is an earlier one only when they share at
/// least this much speech in the overlap...
const MATCH_MIN_MS: i64 = 2_000;

/// How a recording is cut into requests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Layout {
    /// The most audio one request carries.
    pub window_ms: u64,
    /// How much of a window the next one hears again.
    pub overlap_ms: u64,
}

impl Layout {
    /// Azure diarized 120 minutes (230 MB) in one request on 2026-12-03 and
    /// refuses 2 hours or 250 MB, so a window is 110 minutes; 2 minutes of
    /// overlap give speakers enough shared speech to be matched.
    pub const AZURE: Self = Self {
        window_ms: 110 * 60_000,
        overlap_ms: 2 * 60_000,
    };
}

/// One request's span of the recording.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Window {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Where a pass keeps each window's answer: `<folder>/<name>-<index>.json`.
#[derive(Clone, Copy, Debug)]
pub struct Saved<'a> {
    pub folder: &'a Path,
    pub name: &'a str,
}

/// A window's answer as saved, its times relative to the window.
#[derive(Deserialize, Serialize)]
struct SavedWindow {
    window: Window,
    transcript: Transcript,
}

impl Saved<'_> {
    fn path(&self, index: usize) -> std::path::PathBuf {
        self.folder.join(format!("{}-{index}.json", self.name))
    }

    /// The answer saved for `window`, if one was and it is for this window.
    fn load(&self, index: usize, window: Window) -> Option<Transcript> {
        let data = std::fs::read(self.path(index)).ok()?;
        let saved: SavedWindow = serde_json::from_slice(&data).ok()?;
        (saved.window == window).then_some(saved.transcript)
    }

    fn save(&self, index: usize, window: Window, transcript: &Transcript) -> Result<()> {
        std::fs::create_dir_all(self.folder)
            .wrap_err_with(|| format!("could not create {}", self.folder.display()))?;
        let data = serde_json::to_vec(&SavedWindow {
            window,
            transcript: transcript.clone(),
        })?;
        let path = self.path(index);
        crate::durable::write_private(&path, &data)
            .wrap_err_with(|| format!("could not save {}", path.display()))
    }
}

/// Transcribes `blocks`, 16 kHz mono audio in blocks of any length, through
/// `send`, one call per window with speech, and returns one transcript in
/// milliseconds from the first sample, its speakers numbered across windows.
/// A window without speech is not sent. With `saved`, a window answered
/// before is read back instead of sent, and each new answer is saved.
pub fn transcribe(
    blocks: impl Iterator<Item = Result<Vec<f32>>>,
    layout: Layout,
    saved: Option<Saved<'_>>,
    mut send: impl FnMut(Window, &[u8]) -> std::result::Result<Transcript, TranscribeError>,
) -> Result<Transcript> {
    let window_bytes = layout.window_ms as usize * BYTES_PER_MS;
    let overlap_bytes = layout.overlap_ms.min(layout.window_ms / 2) as usize * BYTES_PER_MS;
    let mut merged = Merged::default();
    let mut pcm: Vec<u8> = Vec::new();
    // Where `pcm` starts on the recording, how much of it the previous
    // window already heard, and which byte ranges of it reach speech.
    let mut start_ms = 0;
    let mut carried = 0;
    let mut speech: Vec<std::ops::Range<usize>> = Vec::new();
    let mut index = 0;
    let mut finish = |pcm: &[u8],
                      start_ms: u64,
                      carried: usize,
                      speech: &[std::ops::Range<usize>],
                      index: usize|
     -> Result<()> {
        let window = Window {
            start_ms,
            end_ms: start_ms + (pcm.len() / BYTES_PER_MS) as u64,
        };
        let transcript = match saved.and_then(|saved| saved.load(index, window)) {
            Some(transcript) => transcript,
            // Nothing the previous window didn't hear reaches speech.
            None if !speech.iter().any(|range| range.end > carried) => return Ok(()),
            None => {
                let transcript = send(window, pcm).map_err(|error| eyre!(error))?;
                if let Some(saved) = saved {
                    saved.save(index, window, &transcript)?;
                }
                transcript
            }
        };
        merged.add(window, transcript);
        Ok(())
    };
    for block in blocks {
        let block = block?;
        let mut rest = block.as_slice();
        while !rest.is_empty() {
            let room = (window_bytes - pcm.len()) / 2;
            let (now, later) = rest.split_at(room.min(rest.len()));
            let at = pcm.len();
            pcm.extend_from_slice(&pcm_s16le(now));
            if !crate::transcription::pause_segmenter::below_speech_level(now) {
                speech.push(at..pcm.len());
            }
            rest = later;
            if pcm.len() == window_bytes {
                finish(&pcm, start_ms, carried, &speech, index)?;
                index += 1;
                let keep_from = pcm.len() - overlap_bytes;
                pcm.drain(..keep_from);
                speech.retain(|range| range.end > keep_from);
                for range in &mut speech {
                    *range = range.start.saturating_sub(keep_from)..range.end - keep_from;
                }
                start_ms += (keep_from / BYTES_PER_MS) as u64;
                carried = pcm.len();
            }
        }
    }
    // The last window, unless the previous one already heard all of it.
    if pcm.len() > carried {
        finish(&pcm, start_ms, carried, &speech, index)?;
    }
    Ok(merged.finish())
}

/// The transcript so far, in recording milliseconds, with speakers numbered
/// across windows.
#[derive(Default)]
struct Merged {
    segments: Vec<TranscriptSegment>,
    words: Vec<TranscriptSegment>,
    texts: Vec<String>,
    /// How long each locale's windows were heard, for the main one.
    locales: Vec<(String, u64)>,
    /// The end of the last window added.
    end_ms: Option<u64>,
    next_speaker: u16,
    windows: usize,
}

impl Merged {
    fn add(&mut self, window: Window, transcript: Transcript) {
        self.windows += 1;
        if let Some(locale) = transcript.locale.clone() {
            let heard = transcript
                .segments
                .iter()
                .map(|segment| (segment.end_ms - segment.start_ms).max(0) as u64)
                .sum::<u64>();
            match self.locales.iter_mut().find(|(seen, _)| *seen == locale) {
                Some((_, total)) => *total += heard,
                None => self.locales.push((locale, heard)),
            }
        }
        let offset = window.start_ms as i64;
        let shift = |spans: Vec<TranscriptSegment>| {
            spans
                .into_iter()
                .map(|span| TranscriptSegment {
                    start_ms: span.start_ms + offset,
                    end_ms: span.end_ms + offset,
                    ..span
                })
                .collect::<Vec<_>>()
        };
        let mut segments = shift(transcript.segments);
        let mut words = shift(transcript.words);
        if segments.is_empty() {
            // Nothing heard: the earlier window keeps the overlap.
            return;
        }
        let Some(previous_end) = self.end_ms.filter(|end| *end > window.start_ms) else {
            // The first window, or one after a gap: its speakers are new.
            let renumber = self.renumber_all_new(&segments);
            relabel(&mut segments, &renumber);
            relabel(&mut words, &renumber);
            self.texts.push(transcript.text);
            self.segments.extend(segments);
            self.words.extend(words);
            self.end_ms = Some(window.end_ms);
            return;
        };
        let overlap = (window.start_ms as i64, previous_end as i64);
        let renumber = self.match_speakers(&segments, overlap);
        relabel(&mut segments, &renumber);
        relabel(&mut words, &renumber);
        // Spliced at the overlap's middle: the earlier window keeps what
        // starts before it, and the later one what starts after the last
        // sentence the earlier one kept.
        let middle = (overlap.0 + overlap.1) / 2;
        self.segments.retain(|segment| segment.start_ms < middle);
        let cut = self
            .segments
            .last()
            .map_or(middle, |segment| segment.end_ms.max(middle));
        self.words.retain(|word| word.start_ms < cut);
        self.segments.extend(
            segments
                .into_iter()
                .filter(|segment| segment.start_ms >= cut),
        );
        self.words
            .extend(words.into_iter().filter(|word| word.start_ms >= cut));
        self.end_ms = Some(window.end_ms);
    }

    /// Numbers for a window's speakers when none of them can be matched.
    fn renumber_all_new(&mut self, segments: &[TranscriptSegment]) -> Vec<(u16, u16)> {
        let mut renumber = Vec::new();
        for speaker in segments.iter().filter_map(|segment| segment.speaker) {
            if !renumber.iter().any(|(local, _)| *local == speaker) {
                renumber.push((speaker, self.next_speaker));
                self.next_speaker += 1;
            }
        }
        renumber
    }

    /// Which earlier speaker each of a later window's speakers is, by the
    /// speech they share in `overlap`: greedily, the pair sharing the most
    /// first, and only when they share at least [`MATCH_MIN_MS`] and at
    /// least half of what the later speaker said there. Anyone else is new.
    fn match_speakers(
        &mut self,
        segments: &[TranscriptSegment],
        overlap: (i64, i64),
    ) -> Vec<(u16, u16)> {
        let within = |segment: &TranscriptSegment| {
            (segment.end_ms.min(overlap.1) - segment.start_ms.max(overlap.0)).max(0)
        };
        let mut pairs: Vec<(i64, u16, u16)> = Vec::new();
        let mut spoken: Vec<(u16, i64)> = Vec::new();
        for later in segments.iter().filter(|segment| within(segment) > 0) {
            let Some(local) = later.speaker else { continue };
            match spoken.iter_mut().find(|(speaker, _)| *speaker == local) {
                Some((_, total)) => *total += within(later),
                None => spoken.push((local, within(later))),
            }
            for earlier in self.segments.iter().filter(|segment| within(segment) > 0) {
                let Some(global) = earlier.speaker else {
                    continue;
                };
                let shared = (later.end_ms.min(earlier.end_ms).min(overlap.1)
                    - later.start_ms.max(earlier.start_ms).max(overlap.0))
                .max(0);
                if shared == 0 {
                    continue;
                }
                match pairs
                    .iter_mut()
                    .find(|(_, l, g)| *l == local && *g == global)
                {
                    Some((total, _, _)) => *total += shared,
                    None => pairs.push((shared, local, global)),
                }
            }
        }
        pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut renumber: Vec<(u16, u16)> = Vec::new();
        for (shared, local, global) in pairs {
            let said = spoken
                .iter()
                .find(|(speaker, _)| *speaker == local)
                .map_or(0, |(_, total)| *total);
            let taken = renumber.iter().any(|(l, g)| *l == local || *g == global);
            if !taken && shared >= MATCH_MIN_MS && shared * 2 >= said {
                renumber.push((local, global));
            }
        }
        for speaker in segments.iter().filter_map(|segment| segment.speaker) {
            if !renumber.iter().any(|(local, _)| *local == speaker) {
                renumber.push((speaker, self.next_speaker));
                self.next_speaker += 1;
            }
        }
        renumber
    }

    fn finish(self) -> Transcript {
        let text = if self.windows <= 1 {
            self.texts.into_iter().next().unwrap_or_default()
        } else {
            self.segments
                .iter()
                .map(|segment| segment.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        Transcript {
            text,
            segments: self.segments,
            words: self.words,
            locale: self
                .locales
                .into_iter()
                .max_by_key(|(_, heard)| *heard)
                .map(|(locale, _)| locale),
        }
    }
}

/// Gives each span its speaker's number across windows.
fn relabel(spans: &mut [TranscriptSegment], renumber: &[(u16, u16)]) {
    for span in spans {
        span.speaker = span.speaker.and_then(|local| {
            renumber
                .iter()
                .find(|(from, _)| *from == local)
                .map(|(_, to)| *to)
        });
    }
}

#[cfg(test)]
mod tests;
