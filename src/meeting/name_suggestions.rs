//! Names for a diarized meeting's numbered voices, suggested by the notes
//! writer from how people address each other ("Speaker 3 → Karen?"). The
//! pane shows each as a suggestion; it becomes the voice's name only when
//! the user clicks it.

use std::path::Path;
use std::time::Duration;

use super::generator::{self, GenerationError};
use super::{Diarization, Label, Labels, MeetingManifest, MeetingSpeaker, TranscriptEntry};

const INSTRUCTIONS: &str = "You read a meeting transcript whose voices are labelled Speaker 1, \
Speaker 2, and so on. Name a voice only when the transcript makes it clear: another speaker \
addresses it by name just before it answers, or it introduces itself. Never guess from topics, \
roles, or people who are only mentioned. Answer with one entry per voice you can name, separated \
by semicolons, like: Speaker 2: Maria; Speaker 3: Dev. Use the name as it is spoken. Answer none \
when no voice can be named.";
/// The longest name kept.
const MAX_NAME_CHARS: usize = 40;
const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// The excerpt the writer reads.
const EXCERPT_CHARS: usize = 24_000;

/// After the notes: asks the writer which numbered voices the transcript
/// names, and keeps the answers as suggestions. Best effort; the manifest
/// comes back unchanged when there is nothing to ask or the writer fails.
pub(super) fn after_notes(
    directory: &Path,
    manifest: MeetingManifest,
    entries: &[TranscriptEntry],
) -> MeetingManifest {
    let wanted = manifest.diarization == Diarization::Done
        && manifest
            .speakers
            .iter()
            .any(|voice| !voice.is_you && voice.name().is_none() && voice.suggested.is_none());
    if !wanted {
        return manifest;
    }
    let labels = manifest.labels();
    let excerpt = super::notes::excerpt(entries, &labels, EXCERPT_CHARS);
    let prompt = format!("Meeting transcript:\n\n{}", excerpt.text);
    let answer = match generator::generate_text(INSTRUCTIONS, &prompt, CALL_TIMEOUT) {
        Ok(answer) => answer,
        Err(error) => {
            log_failure(&manifest.id, &error);
            return manifest;
        }
    };
    let suggestions = parse(&answer, &labels, &manifest.speakers);
    tracing::info!(
        meeting = manifest.id,
        suggested = suggestions.len(),
        "asked for the meeting's speaker names"
    );
    if suggestions.is_empty() {
        return manifest;
    }
    let updated = super::write::MeetingWrite::claim(directory).and_then(|mut write| {
        write.update(|stored| {
            for (id, name) in &suggestions {
                if let Some(voice) = stored.speakers.iter_mut().find(|voice| voice.id == *id) {
                    voice.suggested = Some(name.clone());
                }
            }
            Ok(())
        })
    });
    match updated {
        Ok((manifest, ())) => manifest,
        Err(error) => {
            tracing::warn!(%error, meeting = manifest.id, "could not keep speaker name suggestions");
            manifest
        }
    }
}

fn log_failure(id: &str, error: &GenerationError) {
    tracing::warn!(meeting = id, %error, "could not ask for the meeting's speaker names");
}

/// The `(voice, name)` pairs in `answer` for voices labelled `Speaker N`
/// that have no name yet. A name given to two voices names neither.
pub(super) fn parse(
    answer: &str,
    labels: &Labels,
    speakers: &[MeetingSpeaker],
) -> Vec<(u16, String)> {
    let mut found: Vec<(u16, String)> = Vec::new();
    for entry in answer.split([';', '\n']) {
        let Some((number, name)) = entry_parts(entry) else {
            continue;
        };
        let Some(voice) = speakers.iter().find(|voice| {
            !voice.is_you
                && voice.name().is_none()
                && labels.voice(voice.id) == Some(&Label::Numbered(number))
        }) else {
            continue;
        };
        if !found.iter().any(|(id, _)| *id == voice.id) {
            found.push((voice.id, name));
        }
    }
    let twice = |name: &str| {
        found
            .iter()
            .filter(|(_, other)| other.eq_ignore_ascii_case(name))
            .count()
            > 1
    };
    found
        .iter()
        .filter(|(_, name)| !twice(name))
        .cloned()
        .collect()
}

/// `Speaker 3: Karen` (or `→`, `->`, `-`, `=`) as `(3, "Karen")`.
fn entry_parts(entry: &str) -> Option<(u16, String)> {
    let entry = entry.trim().trim_start_matches(['-', '*', '•', ' ']);
    let lower = entry.to_lowercase();
    let at = lower.find("speaker")?;
    let rest = &entry[at + "speaker".len()..];
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let number: u16 = digits.parse().ok()?;
    let after = rest.trim_start()[digits.len()..].trim_start();
    let name = ["→", "->", ":", "-", "=", "is"]
        .iter()
        .find_map(|separator| after.strip_prefix(separator))?;
    let name = name
        .trim()
        .trim_matches(|character: char| {
            matches!(
                character,
                '"' | '\'' | '“' | '”' | '?' | '.' | '!' | ',' | '*'
            )
        })
        .trim();
    let words: Vec<&str> = name.split_whitespace().collect();
    let plausible = (1..=3).contains(&words.len())
        && name.chars().count() <= MAX_NAME_CHARS
        && words
            .iter()
            .all(|word| word.chars().next().is_some_and(char::is_alphabetic))
        && !matches!(
            name.to_lowercase().as_str(),
            "none" | "unknown" | "unclear" | "n/a" | "speaker" | "you"
        );
    plausible.then(|| (number, words.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::MeetingSource;
    use crate::meeting::entry::Tracks;

    fn voices() -> Vec<MeetingSpeaker> {
        let voice = |id, is_you, name: Option<&str>| MeetingSpeaker {
            id,
            source: if is_you {
                MeetingSource::Microphone
            } else {
                MeetingSource::System
            },
            name: name.map(str::to_string),
            is_you,
            suggested: None,
        };
        vec![
            voice(0, false, None),
            voice(1, true, None),
            voice(2, false, None),
            voice(3, false, Some("Ana")),
        ]
    }

    #[test]
    fn names_follow_the_numbered_voices_and_skip_what_isn_t_one() {
        let speakers = voices();
        let labels = Labels::diarized(Tracks::Call, &speakers);
        // Speaker 1 is voice 0 and Speaker 2 voice 2; voice 3 is named.
        let answer = "- Speaker 2 → \"Karen\"?\n* speaker 1: Dev Patel; Speaker 3: Bo; \
                      Speaker 9: Zed; Speaker 1: none";
        assert_eq!(
            parse(answer, &labels, &speakers),
            [(2, "Karen".to_string()), (0, "Dev Patel".to_string())]
        );
        assert!(parse("none", &labels, &speakers).is_empty());
        assert!(
            parse(
                "Speaker 1: the project lead who joined late",
                &labels,
                &speakers
            )
            .is_empty(),
            "a description is not a name"
        );
    }

    #[test]
    fn a_name_given_to_two_voices_names_neither() {
        let speakers = voices();
        let labels = Labels::diarized(Tracks::Call, &speakers);
        assert!(parse("Speaker 1: Maria; Speaker 2: maria", &labels, &speakers).is_empty());
    }
}
