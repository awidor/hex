//! The voices of a diarized meeting as `hex meetings` JSON reports them.

use serde::Serialize;

use crate::meeting::query::Meeting;

/// One voice: what entries' `speaker` carries, what the transcript calls
/// it, and how long it spoke.
#[derive(Serialize)]
pub(super) struct SpeakerJson<'a> {
    id: u16,
    label: String,
    source: crate::meeting::MeetingSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    is_you: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested: Option<&'a str>,
    talk_ms: u64,
}

/// Every voice of `meeting` in the order they first speak; `None` until
/// the final pass told them apart, so the field stays absent.
pub(super) fn speakers(meeting: &Meeting) -> Option<Vec<SpeakerJson<'_>>> {
    let manifest = &meeting.manifest;
    if manifest.speakers.is_empty() {
        return None;
    }
    let labels = manifest.labels();
    let mut voices: Vec<SpeakerJson> = manifest
        .speakers
        .iter()
        .map(|speaker| SpeakerJson {
            id: speaker.id,
            label: labels
                .voice(speaker.id)
                .map(ToString::to_string)
                .unwrap_or_default(),
            source: speaker.source,
            name: speaker.name(),
            is_you: speaker.is_you,
            suggested: speaker
                .suggested
                .as_deref()
                .filter(|_| speaker.name().is_none()),
            talk_ms: meeting
                .entries
                .iter()
                .filter(|entry| entry.speaker == Some(speaker.id))
                .map(|entry| entry.end_ms.saturating_sub(entry.start_ms))
                .sum(),
        })
        .collect();
    voices.sort_by_key(|voice| voice.id);
    Some(voices)
}
