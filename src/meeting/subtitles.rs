//! Timed subtitles of a meeting's transcript, for `hex meetings show
//! --srt|--vtt`, Save subtitles…, and the subtitled copy of a video. Cues
//! come from the final pass's word times when it kept them: at most two
//! lines of 42 columns and 7 s, at least 1 s on screen, broken at sentence
//! ends, pauses, and speaker changes. A meeting without word times gets
//! one cue per line, split the same way by length.

use std::path::Path;

use color_eyre::eyre::{Result, WrapErr};

use super::transcript::TimedWord;
use super::{Label, Labels, TranscriptEntry};

/// The widest line, in columns; a wide (CJK) character takes two.
const MAX_LINE_COLUMNS: usize = 42;
const MAX_LINES: usize = 2;
const MAX_CUE_MS: u64 = 7_000;
const MIN_CUE_MS: u64 = 1_000;
/// A pause this long between words starts a new cue.
const PAUSE_MS: u64 = 600;

/// A timed subtitle format.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubtitleFormat {
    Srt,
    Vtt,
}

impl SubtitleFormat {
    pub fn from_flags(srt: bool, vtt: bool) -> Option<Self> {
        match (srt, vtt) {
            (true, _) => Some(Self::Srt),
            (false, true) => Some(Self::Vtt),
            (false, false) => None,
        }
    }

    /// WebVTT for a `.vtt` file, else SubRip.
    pub fn for_path(path: &Path) -> Self {
        match path.extension().and_then(|extension| extension.to_str()) {
            Some(extension) if extension.eq_ignore_ascii_case("vtt") => Self::Vtt,
            _ => Self::Srt,
        }
    }
}

/// One subtitle: its span on the meeting's timeline, who speaks, and its
/// one or two lines.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub label: Label,
    pub lines: Vec<String>,
}

/// The cues of `entries`, each line on its own: from its words among
/// `words` (a deleted line takes its words with it), else from its text. Two
/// voices talking at once get overlapping cues, as players stack them.
pub(in crate::meeting) fn cues(
    entries: &[TranscriptEntry],
    words: &[TimedWord],
    labels: &Labels,
) -> Vec<Cue> {
    let mut taken = vec![false; words.len()];
    let mut cues = Vec::new();
    for entry in entries {
        let mut own: Vec<&TimedWord> = Vec::new();
        for (index, word) in words.iter().enumerate() {
            let inside = entry.source == word.source
                && entry.speaker == word.speaker
                && (entry.start_ms..=entry.end_ms).contains(&word.start_ms);
            if inside && !taken[index] && !word.text.trim().is_empty() {
                taken[index] = true;
                own.push(word);
            }
        }
        if own.is_empty() {
            cues.extend(line_cues(entry, labels));
        } else {
            own.sort_by_key(|word| word.start_ms);
            cues.extend(word_cues(&own, labels));
        }
    }
    cues.sort_by_key(|cue| cue.start_ms);
    // At least a second on screen, never over the next cue.
    for index in 0..cues.len() {
        let next = cues.get(index + 1).map(|cue| cue.start_ms);
        let cue = &mut cues[index];
        let wanted = cue.end_ms.max(cue.start_ms + MIN_CUE_MS);
        cue.end_ms = next.map_or(wanted, |next| wanted.min(next).max(cue.end_ms));
    }
    cues
}

/// A cue being filled with words.
struct Building {
    start_ms: u64,
    end_ms: u64,
    label: Label,
    words: Vec<String>,
}

impl Building {
    fn ends_sentence(&self) -> bool {
        self.words
            .last()
            .is_some_and(|word| word.ends_with(['.', '?', '!', '。', '？', '！']))
    }

    fn cue(self) -> Cue {
        Cue {
            start_ms: self.start_ms,
            end_ms: self.end_ms,
            label: self.label,
            lines: wrap(&self.words).unwrap_or_default(),
        }
    }
}

fn word_cues(words: &[&TimedWord], labels: &Labels) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut building: Option<Building> = None;
    for word in words {
        let label = word
            .speaker
            .and_then(|id| labels.voice(id).cloned())
            .unwrap_or_else(|| labels.track(word.source));
        let text = word.text.trim().to_string();
        let joins = building.as_ref().is_some_and(|cue| {
            cue.label == label
                && word.start_ms.saturating_sub(cue.end_ms) < PAUSE_MS
                && !cue.ends_sentence()
                && word.end_ms.saturating_sub(cue.start_ms) <= MAX_CUE_MS
                && wrap(&[cue.words.as_slice(), std::slice::from_ref(&text)].concat()).is_some()
        });
        match &mut building {
            Some(cue) if joins => {
                cue.end_ms = cue.end_ms.max(word.end_ms);
                cue.words.push(text);
            }
            _ => {
                cues.extend(building.take().map(Building::cue));
                building = Some(Building {
                    start_ms: word.start_ms,
                    end_ms: word.end_ms.max(word.start_ms),
                    label,
                    words: vec![text],
                });
            }
        }
    }
    cues.extend(building.map(Building::cue));
    cues
}

/// One line's cues without word times: its words in cues that fit, each
/// given a share of the line's span by its length.
fn line_cues(entry: &TranscriptEntry, labels: &Labels) -> Vec<Cue> {
    let text = entry.text.replace("-->", "->");
    let words: Vec<String> = pieces(&text);
    if words.is_empty() {
        return Vec::new();
    }
    let mut groups: Vec<Vec<String>> = vec![Vec::new()];
    for word in words {
        let group = groups.last_mut().expect("never empty");
        let mut longer = group.clone();
        longer.push(word.clone());
        if group.is_empty() || wrap(&longer).is_some() {
            *group = longer;
        } else {
            groups.push(vec![word]);
        }
    }
    let total: usize = groups.iter().map(|group| columns(&group.concat())).sum();
    let span = entry.end_ms.saturating_sub(entry.start_ms);
    let mut start_ms = entry.start_ms;
    let mut done = 0;
    groups
        .into_iter()
        .map(|group| {
            done += columns(&group.concat());
            let end_ms = entry.start_ms + span * done as u64 / total.max(1) as u64;
            let cue = Cue {
                start_ms,
                end_ms: end_ms.max(start_ms),
                label: labels.of(entry),
                lines: wrap(&group).unwrap_or_else(|| vec![group.concat()]),
            };
            start_ms = end_ms;
            cue
        })
        .collect()
}

/// A line's words: split at spaces, and wide (CJK) text, which has none,
/// one character at a time.
fn pieces(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        if word.chars().any(is_wide) {
            let mut latin = String::new();
            for character in word.chars() {
                if is_wide(character) {
                    if !latin.is_empty() {
                        words.push(std::mem::take(&mut latin));
                    }
                    words.push(character.to_string());
                } else {
                    latin.push(character);
                }
            }
            if !latin.is_empty() {
                words.push(latin);
            }
        } else {
            words.push(word.to_string());
        }
    }
    words
}

/// `words` as at most [`MAX_LINES`] lines of [`MAX_LINE_COLUMNS`], or
/// `None` when they don't fit. A word wider than a line takes one alone.
fn wrap(words: &[String]) -> Option<Vec<String>> {
    let mut lines: Vec<Vec<&str>> = Vec::new();
    for word in words {
        let fits = lines.last().is_some_and(|line| {
            let mut longer = line.clone();
            longer.push(word);
            columns(&join(&longer)) <= MAX_LINE_COLUMNS
        });
        match lines.last_mut() {
            Some(line) if fits => line.push(word),
            _ => lines.push(vec![word]),
        }
        if lines.len() > MAX_LINES {
            return None;
        }
    }
    Some(lines.iter().map(|line| join(line)).collect())
}

fn join(words: &[&str]) -> String {
    crate::transcription::cjk_spacing::join_pieces(words.iter().copied())
}

fn columns(text: &str) -> usize {
    text.chars()
        .map(|character| if is_wide(character) { 2 } else { 1 })
        .sum()
}

/// CJK ideographs, kana, Hangul, and full-width forms.
fn is_wide(character: char) -> bool {
    matches!(character as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6)
}

/// `cues` as SubRip or WebVTT. SubRip names the speaker when it changes;
/// WebVTT gives every cue its voice.
pub fn render(cues: &[Cue], format: SubtitleFormat) -> String {
    let escaped = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut out = String::new();
    if format == SubtitleFormat::Vtt {
        out.push_str("WEBVTT\n\n");
    }
    let mut previous: Option<&Label> = None;
    for (index, cue) in cues.iter().enumerate() {
        let text = cue.lines.join("\n").replace("-->", "->");
        match format {
            SubtitleFormat::Srt => {
                let named = if previous == Some(&cue.label) {
                    text
                } else {
                    format!("{}: {text}", cue.label)
                };
                out.push_str(&format!(
                    "{}\n{} --> {}\n{named}\n\n",
                    index + 1,
                    subtitle_time(cue.start_ms, ','),
                    subtitle_time(cue.end_ms, ',')
                ));
            }
            SubtitleFormat::Vtt => out.push_str(&format!(
                "{} --> {}\n<v {}>{}\n\n",
                subtitle_time(cue.start_ms, '.'),
                subtitle_time(cue.end_ms, '.'),
                escaped(&cue.label.to_string()),
                escaped(&text)
            )),
        }
        previous = Some(&cue.label);
    }
    out
}

/// `HH:MM:SS,mmm` (SRT) or `HH:MM:SS.mmm` (VTT); hours grow past 99.
pub fn subtitle_time(ms: u64, separator: char) -> String {
    let hours = ms / 3_600_000;
    let minutes = ms / 60_000 % 60;
    let seconds = ms / 1_000 % 60;
    let millis = ms % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02}{separator}{millis:03}")
}

/// The subtitles of meeting `directory`'s `entries` under `labels`.
pub fn render_meeting(
    directory: &Path,
    entries: &[TranscriptEntry],
    labels: &Labels,
    format: SubtitleFormat,
) -> String {
    render(
        &cues(entries, &super::transcript::read_words(directory), labels),
        format,
    )
}

/// The subtitles of an audio or video file diarized with no meeting record
/// (`hex transcribe --srt|--vtt`), and the language MAI heard most.
pub fn render_file(
    file: &Path,
    language: &str,
    format: SubtitleFormat,
) -> Result<(String, Option<String>)> {
    let diarized = super::transcript::diarize_file(file, language)?;
    let labels = Labels::diarized(super::entry::Tracks::Imported, &diarized.speakers);
    Ok((
        render(&cues(&diarized.entries, &diarized.words, &labels), format),
        diarized.locale,
    ))
}

/// Saves finished meeting `id`'s subtitles at `path`, WebVTT for a `.vtt`
/// file and SubRip otherwise (Save subtitles… on the detail card).
pub fn save(id: &str, path: &Path) -> Result<()> {
    let root = super::root()?;
    let meeting = super::query::Library::new(&root).meeting(id)?;
    let text = render_meeting(
        &root.join(&meeting.id),
        &meeting.entries,
        &meeting.manifest.labels(),
        SubtitleFormat::for_path(path),
    );
    crate::durable::write(path, text.as_bytes())
        .wrap_err_with(|| format!("could not save {}", path.display()))?;
    tracing::info!(meeting = id, "saved meeting subtitles");
    Ok(())
}

#[cfg(test)]
mod tests;
