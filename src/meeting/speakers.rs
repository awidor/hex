//! The voices of a diarized meeting: who they are, what they are called,
//! and how long each spoke.

use std::path::Path;

use color_eyre::eyre::{Result, eyre};
use serde::{Deserialize, Serialize};

use super::write::MeetingWrite;
use super::{MeetingManifest, MeetingSource, MeetingStatus, TranscriptEntry, transcript};

/// The longest name a voice keeps.
const MAX_NAME_CHARS: usize = 60;

/// One voice the final pass told apart.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MeetingSpeaker {
    /// What its lines carry as `speaker`, numbered by when it first speaks.
    pub id: u16,
    /// The track it was heard on.
    pub source: MeetingSource,
    /// What the user named it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The person at this computer, shown as `You`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_you: bool,
    /// A name the notes writer read in the transcript, offered until the
    /// user names the voice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested: Option<String>,
}

impl MeetingSpeaker {
    /// The name the user gave it, if any.
    pub fn name(&self) -> Option<&str> {
        self.name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }
}

/// Whether the final pass told the voices apart.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Diarization {
    /// Not yet, or never: a meeting from before diarization, or one whose
    /// final pass is still to come.
    #[default]
    NotRun,
    /// The final pass is telling the voices apart now.
    Running,
    Done,
    /// The diarized request failed and the transcript fell back to the
    /// chunked one, with `You` and `Them` by track.
    Failed {
        error: String,
    },
}

impl Diarization {
    pub fn is_not_run(&self) -> bool {
        *self == Self::NotRun
    }
}

/// Names voice `speaker` of finished meeting `id`, or clears its name with
/// `None`, then republishes its transcript files and the Markdown copy
/// while Hex still wrote it.
pub fn name_speaker(id: &str, speaker: u16, name: Option<&str>) -> Result<MeetingManifest> {
    let name = name
        .map(|name| {
            name.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(MAX_NAME_CHARS)
                .collect::<String>()
        })
        .filter(|name| !name.is_empty());
    edit_in(&super::root()?, id, |speakers| {
        voice(speakers, speaker)?.name = name;
        Ok(())
    })
}

/// Makes voice `speaker` of finished meeting `id` the person here (`You`),
/// and no other.
pub fn mark_you(id: &str, speaker: u16) -> Result<MeetingManifest> {
    edit_in(&super::root()?, id, |speakers| {
        voice(speakers, speaker)?;
        for voice in speakers {
            voice.is_you = voice.id == speaker;
        }
        Ok(())
    })
}

fn voice(speakers: &mut [MeetingSpeaker], speaker: u16) -> Result<&mut MeetingSpeaker> {
    speakers
        .iter_mut()
        .find(|voice| voice.id == speaker)
        .ok_or_else(|| eyre!("This meeting has no speaker {speaker}"))
}

/// Edits the voices of finished meeting `id` under `root` and republishes
/// what prints them.
pub(super) fn edit_in(
    root: &Path,
    id: &str,
    edit: impl FnOnce(&mut Vec<MeetingSpeaker>) -> Result<()>,
) -> Result<MeetingManifest> {
    let directory = finished(root, id)?;
    let entries = super::read_ndjson::<TranscriptEntry>(&directory.join("transcript.ndjson"))?;
    let (manifest, ()) = MeetingWrite::claim(&directory)?.update(|manifest| {
        if manifest.status != MeetingStatus::Complete {
            return Err(eyre!("Wait for the transcript to finish"));
        }
        edit(&mut manifest.speakers)?;
        republish(&directory, manifest, &entries)
    })?;
    tracing::info!(meeting = id, "updated the meeting's speakers");
    Ok(manifest)
}

/// The folder of a meeting whose final transcript is published and that
/// nothing records or transcribes.
fn finished(root: &Path, id: &str) -> Result<std::path::PathBuf> {
    if !super::delete::plausible_id(id) || !root.join(id).join("manifest.json").is_file() {
        return Err(eyre!("No meeting has that id"));
    }
    let directory = root.join(id);
    match super::meeting_is_active(&directory) {
        Some(false) => {}
        Some(true) => return Err(eyre!("Wait for the meeting to finish")),
        None => return Err(eyre!("Hex is still working on this meeting")),
    }
    if !super::final_transcript_exists(&directory)
        || directory.join(super::FINAL_PENDING_FILE).exists()
    {
        return Err(eyre!("Wait for the transcript to finish"));
    }
    Ok(directory)
}

/// Rewrites `transcript.md` and the Markdown copy (only while Hex still
/// wrote it) under the manifest's labels.
fn republish(
    directory: &Path,
    manifest: &mut MeetingManifest,
    entries: &[TranscriptEntry],
) -> Result<()> {
    super::publish_transcript_files(directory, manifest, entries)?;
    if let Err(error) = super::notes::rewrite_export_transcript(manifest, entries) {
        tracing::warn!(%error, meeting = manifest.id, "could not update meeting Markdown");
        manifest.export_error = Some(error.to_string());
    }
    Ok(())
}

/// Tells the voices of finished meeting `id` apart again from its kept
/// audio, after a final pass whose diarization failed. Runs on the caller's
/// thread; the pane says Identifying speakers… meanwhile. A failure keeps
/// the transcript as it is and records why. Lines deleted since come back,
/// as the transcript is rebuilt from the audio.
pub fn identify_speakers(id: &str) -> Result<MeetingManifest> {
    let root = super::root()?;
    let directory = finished(&root, id)?;
    let Some(_active) = super::ActiveMeeting::try_acquire(&directory)? else {
        return Err(eyre!("Hex is still working on this meeting"));
    };
    let mut write = MeetingWrite::claim(&directory)?;
    let (manifest, ()) = write.update(|manifest| {
        if manifest.audio_removed_at_ms.is_some() {
            return Err(eyre!("This meeting's audio was deleted"));
        }
        manifest.diarization = Diarization::Running;
        Ok(())
    })?;
    let (_, selection) = crate::app_settings::transcription_selection();
    let diarized = transcript::rediarize(&directory, &manifest, &selection);
    let (manifest, ()) = write.update(|manifest| match diarized {
        Ok(diarized) => {
            manifest.speakers = diarized.speakers;
            manifest.diarization = Diarization::Done;
            manifest.locale = diarized.locale;
            manifest.echo_suppressed_utterances = diarized.echo_suppressed;
            transcript::publish_words(&directory, &diarized.words)?;
            republish(&directory, manifest, &diarized.entries)
        }
        Err(error) => {
            tracing::warn!(meeting = manifest.id, %error, "could not identify the meeting's speakers");
            manifest.diarization = Diarization::Failed {
                error: format!("{error:#}"),
            };
            Ok(())
        }
    })?;
    transcript::remove_saved(&directory);
    Ok(manifest)
}

/// [`identify_speakers`] on a thread of its own, at background priority.
pub fn spawn_identify_speakers(id: String) {
    let spawned = std::thread::Builder::new()
        .name("meeting-speakers".into())
        .spawn(move || {
            crate::transcription::background_priority::deprioritize_background_thread();
            if let Err(error) = identify_speakers(&id) {
                tracing::warn!(meeting = id, %error, "could not identify the meeting's speakers");
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start identifying a meeting's speakers");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::entry::Tracks;
    use crate::meeting::{Label, Labels};

    fn speaker(id: u16, source: MeetingSource) -> MeetingSpeaker {
        MeetingSpeaker {
            id,
            source,
            name: None,
            is_you: false,
            suggested: None,
        }
    }

    fn said(source: MeetingSource, start_ms: u64, end_ms: u64, voice: u16) -> TranscriptEntry {
        TranscriptEntry {
            speaker: Some(voice),
            ..TranscriptEntry::new(source, start_ms, end_ms, "words")
        }
    }

    /// A copy of the fixture meeting, diarized: its computer's lines are
    /// voice 0 and its microphone's voice 1, the person here.
    fn diarized_meeting(name: &str) -> (std::path::PathBuf, String) {
        let root = std::env::temp_dir().join(format!(
            "hex-speakers-{name}-{}-{}",
            std::process::id(),
            crate::desktop::events::now_ms()
        ));
        let id = format!("1790000000000-{name}");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/meetings/1790000000000-1001");
        let directory = root.join(&id);
        std::fs::create_dir_all(&directory).unwrap();
        for file in ["manifest.json", "transcript.ndjson", "transcript.md"] {
            std::fs::copy(source.join(file), directory.join(file)).unwrap();
        }
        let mut manifest = super::super::read_manifest(&directory).unwrap();
        manifest.id = id.clone();
        manifest.speakers = vec![
            speaker(0, MeetingSource::System),
            MeetingSpeaker {
                is_you: true,
                ..speaker(1, MeetingSource::Microphone)
            },
        ];
        manifest.diarization = Diarization::Done;
        // The Markdown copy Hex wrote, untouched since.
        let export = root.join(format!("{name}.md"));
        std::fs::write(&export, "# Weekly sync\n").unwrap();
        manifest.export_sha256 = super::super::file_sha256(&export);
        manifest.export_path = Some(export);
        super::super::write_manifest(&directory, &manifest).unwrap();
        let entries: Vec<TranscriptEntry> =
            super::super::read_ndjson::<TranscriptEntry>(&directory.join("transcript.ndjson"))
                .unwrap()
                .into_iter()
                .map(|entry| TranscriptEntry {
                    speaker: Some(u16::from(entry.source == MeetingSource::Microphone)),
                    ..entry
                })
                .collect();
        super::super::publish_transcript_files(&directory, &manifest, &entries).unwrap();
        (root, id)
    }

    #[test]
    fn naming_a_voice_and_moving_you_rewrite_what_prints_them() {
        let (root, id) = diarized_meeting("name");
        let directory = root.join(&id);
        let markdown = || std::fs::read_to_string(directory.join("transcript.md")).unwrap();
        assert!(
            markdown().contains("Speaker 1**  Hey Kit"),
            "{}",
            markdown()
        );

        let manifest = edit_in(&root, &id, |speakers| {
            voice(speakers, 0)?.name = Some("Dax".into());
            Ok(())
        })
        .unwrap();
        assert_eq!(manifest.speakers[0].name.as_deref(), Some("Dax"));
        assert!(markdown().contains("Dax**  Hey Kit"), "{}", markdown());
        assert!(markdown().contains("You**  Sure."), "{}", markdown());
        let export = manifest.export_path.clone().unwrap();
        let copy = std::fs::read_to_string(&export).unwrap();
        assert!(copy.contains("Dax"), "the copy Hex wrote follows: {copy}");

        // An edited copy stays as the user left it.
        std::fs::write(&export, "my notes").unwrap();

        edit_in(&root, &id, |speakers| {
            voice(speakers, 0)?;
            for voice in speakers.iter_mut() {
                voice.is_you = voice.id == 0;
            }
            Ok(())
        })
        .unwrap();
        assert!(markdown().contains("Speaker 1**  Sure."), "{}", markdown());
        assert_eq!(std::fs::read_to_string(&export).unwrap(), "my notes");
        assert!(edit_in(&root, &id, |speakers| voice(speakers, 9).map(|_| ())).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn voices_are_you_their_names_or_numbered_by_first_words() {
        let mut speakers = vec![
            speaker(2, MeetingSource::System),
            speaker(0, MeetingSource::System),
            MeetingSpeaker {
                is_you: true,
                ..speaker(1, MeetingSource::Microphone)
            },
            MeetingSpeaker {
                name: Some(" Ana ".into()),
                ..speaker(3, MeetingSource::System)
            },
        ];
        let labels = Labels::diarized(Tracks::Call, &speakers);
        assert_eq!(labels.voice(0), Some(&Label::Numbered(1)));
        assert_eq!(labels.voice(1), Some(&Label::You));
        assert_eq!(labels.voice(2), Some(&Label::Numbered(2)));
        assert_eq!(labels.voice(3), Some(&Label::Named("Ana".into())));
        assert_eq!(labels.everyone(), ["Speaker 1", "You", "Speaker 2", "Ana"]);

        // Naming a voice renumbers no other.
        speakers[1].name = Some("Bo".into());
        let named = Labels::diarized(Tracks::Call, &speakers);
        assert_eq!(named.voice(2), Some(&Label::Numbered(2)));
    }

    #[test]
    fn lines_without_a_voice_keep_their_track_label() {
        let labels = Labels::diarized(Tracks::Call, &[speaker(0, MeetingSource::System)]);
        let plain = TranscriptEntry::new(MeetingSource::Microphone, 0, 1, "hi");
        assert_eq!(labels.of(&plain), Label::You);
        assert_eq!(
            labels.of(&said(MeetingSource::System, 0, 1, 0)),
            Label::Numbered(1)
        );
        assert_eq!(Labels::imported().everyone(), ["Speaker"]);
        assert_eq!(Labels::by_track().everyone(), ["You", "Them"]);
    }
}
