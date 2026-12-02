//! One line of a meeting transcript, how it is identified, and what it is
//! called where a reader sees it.

use serde::{Deserialize, Serialize};

/// One transcribed line: the track it was heard on, its span on the
/// recording's clock, and its words.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct TranscriptEntry {
    pub source: MeetingSource,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

impl TranscriptEntry {
    /// A line as transcription hears it.
    pub fn new(source: MeetingSource, start_ms: u64, end_ms: u64, text: impl Into<String>) -> Self {
        Self {
            source,
            start_ms,
            end_ms,
            text: text.into(),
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tracks {
    Call,
    Imported,
}

/// What one transcript line is called.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Label {
    /// The local microphone.
    You,
    /// Remote speech: everyone else on the call.
    Them,
    /// The single track of an imported audio file.
    Speaker,
}

impl Label {
    /// The rule. An imported file's one track is `Speaker`; otherwise the
    /// microphone is `You` and remote speech is `Them`.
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
        if rendered == Self::You.as_str() {
            MeetingSource::Microphone
        } else {
            MeetingSource::System
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::You => "You",
            Self::Them => "Them",
            Self::Speaker => "Speaker",
        }
    }
}

impl std::fmt::Display for Label {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// What the lines of one meeting are called. Everything that prints a
/// transcript asks here.
#[derive(Clone, Copy, Debug)]
pub struct Labels {
    tracks: Tracks,
}

impl Labels {
    /// `You` and `Them` by track: what prompts, subtitles and the meeting
    /// folder's own `transcript.md` have always said.
    pub fn by_track() -> Self {
        Self {
            tracks: Tracks::Call,
        }
    }

    /// An imported audio file's labels: its one track is `Speaker`.
    pub fn imported() -> Self {
        Self {
            tracks: Tracks::Imported,
        }
    }

    pub fn of(self, entry: &TranscriptEntry) -> Label {
        Label::of(entry.source, self.tracks)
    }

    /// What a track's lines are called.
    pub fn track(self, source: MeetingSource) -> Label {
        Label::of(source, self.tracks)
    }

    /// Every label a reader of this meeting can meet.
    pub fn everyone(self) -> impl Iterator<Item = &'static str> {
        let tracks: &[Label] = match self.tracks {
            Tracks::Imported => &[Label::Speaker],
            Tracks::Call => &[Label::You, Label::Them],
        };
        tracks.iter().map(|label| label.as_str())
    }
}

impl Default for Labels {
    /// By track: a recording still under way, and the chapter prompts, where
    /// a track is all a line is ever called.
    fn default() -> Self {
        Self::by_track()
    }
}

impl super::MeetingManifest {
    /// What this meeting's lines are called where the user reads them:
    /// `Speaker` for an imported file's one track, `You` and `Them` for a call.
    pub fn labels(&self) -> Labels {
        if self.imported {
            Labels::imported()
        } else {
            Labels::by_track()
        }
    }
}
