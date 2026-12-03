//! One line of a meeting transcript, how it is identified, and what it is
//! called where a reader sees it.

use serde::{Deserialize, Serialize};

/// One transcribed line: the track it was heard on, its span on the
/// recording's clock, its words, and, once the meeting was diarized, the
/// voice that said it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct TranscriptEntry {
    pub source: MeetingSource,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// The voice, numbered across the meeting as its manifest's `speakers`
    /// lists them; none before or without diarization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<u16>,
}

impl TranscriptEntry {
    /// A line as transcription hears it.
    pub fn new(source: MeetingSource, start_ms: u64, end_ms: u64, text: impl Into<String>) -> Self {
        Self {
            source,
            start_ms,
            end_ms,
            text: text.into(),
            speaker: None,
        }
    }
}

/// Identifies one published transcript line by its track and exact span,
/// not its text: the Meetings pane carries these keys so an edit deletes the
/// lines it showed even if the words were rewritten meanwhile.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct TranscriptEntryKey {
    pub source: MeetingSource,
    pub start_ms: u64,
    pub end_ms: u64,
}

impl TranscriptEntryKey {
    pub fn of(entry: &TranscriptEntry) -> Self {
        Self {
            source: entry.source,
            start_ms: entry.start_ms,
            end_ms: entry.end_ms,
        }
    }

    pub fn matches(self, entry: &TranscriptEntry) -> bool {
        self.source == entry.source
            && self.start_ms == entry.start_ms
            && self.end_ms == entry.end_ms
    }
}

/// The track a line was heard on: everyone else on the call, or the local
/// microphone. What a line is called is [`Labels`]' business.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingSource {
    System,
    Microphone,
}

/// How a recording's tracks are called: a call has `You` and `Them`, and an
/// imported audio file has one track, `Speaker`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tracks {
    #[default]
    Call,
    Imported,
}

/// What one transcript line is called.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Label {
    /// The local microphone, or the voice on it that is the person here.
    You,
    /// Remote speech: everyone else on the call.
    Them,
    /// The single track of an imported audio file nobody diarized.
    Speaker,
    /// A diarized voice, numbered from 1 by when it first speaks.
    Numbered(u16),
    /// A voice the user named.
    Named(String),
}

impl Label {
    /// The rule by track. An imported file's one track is `Speaker`;
    /// otherwise the microphone is `You` and remote speech is `Them`.
    pub fn of(source: MeetingSource, tracks: Tracks) -> Self {
        match (source, tracks) {
            (_, Tracks::Imported) => Self::Speaker,
            (MeetingSource::Microphone, Tracks::Call) => Self::You,
            (MeetingSource::System, Tracks::Call) => Self::Them,
        }
    }

    /// The track a rendered label, such as a Markdown turn heading, was
    /// heard on: `You` is the microphone, and everything else is remote
    /// speech.
    #[cfg(any(debug_assertions, test))]
    pub fn heard_on(rendered: &str) -> MeetingSource {
        if rendered == "You" {
            MeetingSource::Microphone
        } else {
            MeetingSource::System
        }
    }
}

impl std::fmt::Display for Label {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::You => formatter.write_str("You"),
            Self::Them => formatter.write_str("Them"),
            Self::Speaker => formatter.write_str("Speaker"),
            Self::Numbered(number) => write!(formatter, "Speaker {number}"),
            Self::Named(name) => formatter.write_str(name),
        }
    }
}

/// What the lines of one meeting are called. Everything that prints a
/// transcript asks here.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Labels {
    tracks: Tracks,
    /// Each diarized voice's label, in the order they first speak.
    voices: Vec<(u16, Label)>,
}

impl Labels {
    /// `You` and `Them` by track: a recording still under way, the chapter
    /// prompts, and the meeting folder's own `transcript.md`.
    #[cfg(test)]
    pub fn by_track() -> Self {
        Self::default()
    }

    /// An imported audio file's labels before diarization: its one track
    /// is `Speaker`.
    #[cfg(test)]
    pub fn imported() -> Self {
        Self {
            tracks: Tracks::Imported,
            voices: Vec::new(),
        }
    }

    /// Labels for a diarized meeting: the person here is `You`, a voice the
    /// user named is its name, and every other voice is `Speaker N`, in the
    /// order of `speakers`' numbers (the order they first speak). Numbers
    /// count named voices too, so naming one never renumbers another.
    pub fn diarized(tracks: Tracks, speakers: &[super::MeetingSpeaker]) -> Self {
        let mut speakers: Vec<&super::MeetingSpeaker> = speakers.iter().collect();
        speakers.sort_by_key(|speaker| speaker.id);
        let mut number = 0;
        let voices = speakers
            .into_iter()
            .map(|speaker| {
                if !speaker.is_you {
                    number += 1;
                }
                let label = match speaker.name() {
                    Some(name) => Label::Named(name.to_string()),
                    None if speaker.is_you => Label::You,
                    None => Label::Numbered(number),
                };
                (speaker.id, label)
            })
            .collect();
        Self { tracks, voices }
    }

    pub fn of(&self, entry: &TranscriptEntry) -> Label {
        entry
            .speaker
            .and_then(|id| self.voice(id))
            .cloned()
            .unwrap_or_else(|| self.track(entry.source))
    }

    /// What a track's lines are called when no voice says otherwise.
    pub fn track(&self, source: MeetingSource) -> Label {
        Label::of(source, self.tracks)
    }

    /// What voice `id` is called.
    pub fn voice(&self, id: u16) -> Option<&Label> {
        self.voices
            .iter()
            .find(|(voice, _)| *voice == id)
            .map(|(_, label)| label)
    }

    /// Every label a reader of this meeting can meet, once each.
    pub fn everyone(&self) -> Vec<String> {
        let labels: Vec<Label> = if self.voices.is_empty() {
            match self.tracks {
                Tracks::Imported => vec![Label::Speaker],
                Tracks::Call => vec![Label::You, Label::Them],
            }
        } else {
            self.voices.iter().map(|(_, label)| label.clone()).collect()
        };
        let mut names: Vec<String> = Vec::new();
        for label in labels {
            let name = label.to_string();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
}

impl super::MeetingManifest {
    /// What this meeting's lines are called where the user reads them:
    /// its voices once diarized, else `Speaker` for an imported file's one
    /// track and `You` and `Them` for a call.
    pub fn labels(&self) -> Labels {
        let tracks = if self.imported {
            Tracks::Imported
        } else {
            Tracks::Call
        };
        Labels::diarized(tracks, &self.speakers)
    }
}
