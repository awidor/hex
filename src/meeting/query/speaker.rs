//! Whose lines `get_transcript` and `hex meetings show --speaker` show: the
//! person here, everyone on the call's side, or one voice by its label.

use color_eyre::eyre::{Result, eyre};

use super::fold;
use crate::meeting::{Label, Labels, MeetingSource, TranscriptEntry};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum SpeakerFilter {
    /// The person here: the microphone, or its voice marked as them.
    You,
    /// Everyone on the call's side: the computer's audio.
    Them,
    /// One voice, by what the meeting calls it (`Speaker 2`, a name).
    Voice(String),
}

impl SpeakerFilter {
    /// `None` shows everyone. Any other word may name a voice; whether this
    /// meeting has it is [`Self::check`]'s question.
    pub(super) fn parse(speaker: &str) -> Option<Self> {
        match fold(speaker.trim()).as_str() {
            "" | "all" | "both" | "any" | "everyone" => None,
            "you" | "me" | "microphone" | "mic" | "local" => Some(Self::You),
            "them" | "others" | "other" | "remote" | "system" | "computer" => Some(Self::Them),
            other => Some(Self::Voice(normalized(other))),
        }
    }

    /// Refuses a voice this meeting doesn't have, naming the ones it does.
    pub(super) fn check(&self, labels: &Labels) -> Result<()> {
        let Self::Voice(voice) = self else {
            return Ok(());
        };
        let everyone = labels.everyone();
        if everyone
            .iter()
            .any(|label| normalized(&fold(label)) == *voice)
        {
            return Ok(());
        }
        Err(eyre!(
            "Unknown speaker {voice:?}; use \"you\", \"them\", \"all\", or one of: {}.",
            everyone.join(", ")
        ))
    }

    pub(super) fn matches(&self, labels: &Labels, entry: &TranscriptEntry) -> bool {
        match self {
            Self::You => labels.of(entry) == Label::You,
            Self::Them => entry.source == MeetingSource::System,
            Self::Voice(voice) => normalized(&fold(&labels.of(entry).to_string())) == *voice,
        }
    }

    /// What the shown lines are, for the transcript's heading.
    pub(super) fn describe(&self, labels: &Labels) -> String {
        match self {
            Self::You => Label::You.to_string(),
            Self::Them => labels.track(MeetingSource::System).to_string(),
            Self::Voice(voice) => labels
                .everyone()
                .into_iter()
                .find(|label| normalized(&fold(label)) == *voice)
                .unwrap_or_else(|| voice.clone()),
        }
    }
}

/// `speaker-2`, `Speaker_2`, and `speaker 2` are the same voice.
fn normalized(folded: &str) -> String {
    folded
        .split(|character: char| character.is_whitespace() || matches!(character, '-' | '_'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::MeetingSpeaker;
    use crate::meeting::entry::Tracks;

    fn diarized() -> Labels {
        let speaker = |id, source, name: Option<&str>, is_you| MeetingSpeaker {
            id,
            source,
            name: name.map(str::to_string),
            is_you,
            suggested: None,
        };
        Labels::diarized(
            Tracks::Call,
            &[
                speaker(0, MeetingSource::System, None, false),
                speaker(1, MeetingSource::Microphone, None, true),
                speaker(2, MeetingSource::System, Some("Zoë"), false),
            ],
        )
    }

    fn line(source: MeetingSource, speaker: u16) -> TranscriptEntry {
        TranscriptEntry {
            speaker: Some(speaker),
            ..TranscriptEntry::new(source, 0, 1, "words")
        }
    }

    #[test]
    fn a_voice_is_found_by_its_number_or_name_in_any_spelling() {
        let labels = diarized();
        let first = line(MeetingSource::System, 0);
        let zoe = line(MeetingSource::System, 2);
        let mine = line(MeetingSource::Microphone, 1);
        for spelling in ["speaker-1", "Speaker 1", "SPEAKER_1"] {
            let filter = SpeakerFilter::parse(spelling).unwrap();
            filter.check(&labels).unwrap();
            assert!(filter.matches(&labels, &first) && !filter.matches(&labels, &zoe));
            assert_eq!(filter.describe(&labels), "Speaker 1");
        }
        let filter = SpeakerFilter::parse("zoe").unwrap();
        assert!(filter.matches(&labels, &zoe));
        assert_eq!(filter.describe(&labels), "Zoë");
        let you = SpeakerFilter::parse("you").unwrap();
        assert!(you.matches(&labels, &mine) && !you.matches(&labels, &first));
        let them = SpeakerFilter::parse("them").unwrap();
        assert!(them.matches(&labels, &first) && them.matches(&labels, &zoe));
        assert_eq!(SpeakerFilter::parse("all"), None);
    }

    #[test]
    fn a_voice_the_meeting_lacks_is_refused_with_the_ones_it_has() {
        let error = SpeakerFilter::parse("speaker 9")
            .unwrap()
            .check(&diarized())
            .unwrap_err()
            .to_string();
        assert!(error.contains("Speaker 1, You, Zoë"), "{error}");
        let by_track = SpeakerFilter::parse("Bob")
            .unwrap()
            .check(&Labels::by_track());
        assert!(by_track.is_err());
    }
}
