use super::*;
use crate::meeting::echo::tests::{bleed, speech};
use crate::meeting::{Label, MeetingStatus};

/// Windows far longer than a test's audio: one request per track.
const WHOLE: Layout = Layout {
    window_ms: 600_000,
    overlap_ms: 60_000,
};

struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "hex-diarized-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// A meeting whose tracks are `system` and `microphone`, 16 kHz.
    fn meeting(&self, system: &[f32], microphone: &[f32]) -> MeetingManifest {
        for (file, samples) in [("system.wav", system), ("microphone.wav", microphone)] {
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 16_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            let mut writer = hound::WavWriter::create(self.0.join(file), spec).unwrap();
            for sample in samples {
                writer.write_sample(*sample).unwrap();
            }
            writer.finalize().unwrap();
        }
        let mut manifest = crate::meeting::tests::retention_manifest(
            "1790000000000-1",
            MeetingStatus::Transcribing,
            1_790_000_000_000,
            None,
        );
        manifest.system.file = "system.wav".into();
        manifest.microphone.file = "microphone.wav".into();
        manifest
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An answer in Azure's shape: each phrase's words spread over its span,
/// the phrase's speaker on every word.
fn answer(phrases: &[(i64, i64, u16, &str)]) -> Transcript {
    let mut transcript = Transcript::default();
    for (start, end, speaker, text) in phrases {
        let words: Vec<&str> = text.split_whitespace().collect();
        let step = (end - start) / words.len() as i64;
        for (index, word) in words.iter().enumerate() {
            let at = start + step * index as i64;
            transcript.words.push(TranscriptSegment {
                start_ms: at,
                end_ms: at + step - 20,
                text: (*word).into(),
                speaker: Some(*speaker),
            });
        }
        transcript.segments.push(TranscriptSegment {
            start_ms: *start,
            end_ms: *end,
            text: (*text).into(),
            speaker: Some(*speaker),
        });
    }
    transcript.text = phrases
        .iter()
        .map(|phrase| phrase.3)
        .collect::<Vec<_>>()
        .join(" ");
    transcript
}

fn labelled(manifest: &MeetingManifest, diarized: &Diarized) -> Vec<(String, String)> {
    let mut manifest = manifest.clone();
    manifest.speakers = diarized.speakers.clone();
    let labels = manifest.labels();
    diarized
        .entries
        .iter()
        .map(|entry| (labels.of(entry).to_string(), entry.text.clone()))
        .collect()
}

#[test]
fn the_microphone_s_most_talkative_voice_is_you_and_voices_count_from_first_words() {
    let folder = Folder::new("voices");
    let manifest = folder.meeting(&speech(20.0, 11), &speech(20.0, 23));
    let mut send = |source: MeetingSource, _: Window, _: &[u8]| {
        Ok(match source {
            MeetingSource::System => answer(&[
                (0, 4_000, 0, "Shall we start the review now."),
                (5_000, 9_000, 1, "Yes, I have the numbers ready."),
                (10_000, 14_000, 0, "Great, go ahead please."),
            ]),
            MeetingSource::Microphone => answer(&[
                (15_000, 16_000, 0, "Okay."),
                (2_000, 4_800, 1, "I think the second quarter looked better."),
            ]),
        })
    };

    let diarized = diarize(&folder.0, &manifest, WHOLE, &mut send).unwrap();

    assert_eq!(
        labelled(&manifest, &diarized),
        [
            ("Speaker 1".into(), "Shall we start the review now.".into()),
            (
                "You".into(),
                "I think the second quarter looked better.".into()
            ),
            ("Speaker 2".into(), "Yes, I have the numbers ready.".into()),
            ("Speaker 1".into(), "Great, go ahead please.".into()),
            ("Speaker 3".into(), "Okay.".into()),
        ]
    );
    let you = diarized.speakers.iter().find(|voice| voice.is_you).unwrap();
    assert_eq!(
        (you.id, you.source),
        (1, MeetingSource::Microphone),
        "numbered by first words, the computer's and the microphone's together"
    );
    assert_eq!(diarized.speakers.len(), 4);
    let first = &diarized.words[0];
    assert_eq!((first.text.as_str(), first.speaker), ("Shall", Some(0)));
    assert!(
        diarized
            .words
            .iter()
            .any(|word| word.text == "Okay." && word.speaker == Some(3))
    );
}

/// With the call on speakers, the microphone hears the other side, and
/// diarization gives that a voice of its own. Echo suppression drops its
/// lines, and a voice left with none is not a speaker.
#[test]
fn a_voice_the_microphone_only_heard_from_the_call_is_dropped() {
    let folder = Folder::new("echo");
    let system = speech(12.0, 11);
    let manifest = folder.meeting(&system, &bleed(&system, 60, 0.08));
    let mut send = |source: MeetingSource, _: Window, _: &[u8]| {
        Ok(match source {
            MeetingSource::System => answer(&[
                (2_000, 5_000, 0, "We should ship the beta on Friday."),
                (6_000, 9_500, 1, "Friday works for the whole team."),
            ]),
            MeetingSource::Microphone => {
                answer(&[(2_060, 5_060, 0, "We should ship the beta on Friday.")])
            }
        })
    };

    let diarized = diarize(&folder.0, &manifest, WHOLE, &mut send).unwrap();

    assert!(diarized.echo_suppressed > 0);
    assert!(
        diarized
            .entries
            .iter()
            .all(|entry| entry.source == MeetingSource::System)
    );
    assert_eq!(diarized.speakers.len(), 2);
    assert!(diarized.speakers.iter().all(|voice| !voice.is_you));
    assert!(
        diarized
            .words
            .iter()
            .all(|word| word.source == MeetingSource::System),
        "the dropped lines' words go too"
    );
    let mut manifest = manifest;
    manifest.speakers = diarized.speakers;
    assert_eq!(manifest.labels().everyone(), ["Speaker 1", "Speaker 2"]);
}

#[test]
fn a_pass_cut_short_resumes_without_sending_answered_tracks_again() {
    let folder = Folder::new("resume");
    let manifest = folder.meeting(&speech(8.0, 11), &speech(8.0, 23));
    let mut first = |source: MeetingSource, _: Window, _: &[u8]| match source {
        MeetingSource::System => Ok(answer(&[(0, 3_000, 0, "Hello from the call.")])),
        MeetingSource::Microphone => {
            Err(TranscribeError::new(Failure::Unreachable("offline".into())))
        }
    };
    assert!(diarize(&folder.0, &manifest, WHOLE, &mut first).is_err());

    let mut sent = Vec::new();
    let mut second = |source: MeetingSource, _: Window, _: &[u8]| {
        sent.push(source);
        Ok(answer(&[(4_000, 6_000, 0, "Hello back.")]))
    };
    let diarized = diarize(&folder.0, &manifest, WHOLE, &mut second).unwrap();

    assert_eq!(sent, [MeetingSource::Microphone]);
    assert_eq!(
        labelled(&manifest, &diarized),
        [
            ("Speaker 1".into(), "Hello from the call.".into()),
            ("You".into(), "Hello back.".into()),
        ]
    );
    remove_saved(&folder.0);
    let left: Vec<_> = std::fs::read_dir(&folder.0)
        .unwrap()
        .flatten()
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(SAVED_PREFIX))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// No key in tests: the diarized request can't be made, so the chunked
/// transcript is published with the reason kept for the pane.
#[test]
fn without_azure_the_final_pass_falls_back_to_the_chunked_transcript() {
    let folder = Folder::new("fallback");
    let manifest = folder.meeting(&vec![0.0; 32_000], &vec![0.0; 32_000]);

    let pass = final_pass(
        &folder.0,
        &manifest,
        &crate::transcription::models::TranscriptionSelection::default(),
        None,
    )
    .unwrap();

    assert!(pass.speakers.is_empty() && pass.words.is_empty());
    let Diarization::Failed { error } = &pass.diarization else {
        panic!("{:?}", pass.diarization);
    };
    assert!(error.contains("key"), "{error}");
    let mut manifest = manifest;
    manifest.diarization = pass.diarization;
    assert_eq!(
        manifest.labels().track(MeetingSource::Microphone),
        Label::You
    );
}

#[test]
fn word_times_are_kept_owner_only_and_a_pass_without_them_removes_them() {
    let folder = Folder::new("words");
    let words = [TimedWord {
        start_ms: 10,
        end_ms: 300,
        text: "Hi".into(),
        source: MeetingSource::System,
        speaker: Some(0),
    }];
    publish_words(&folder.0, &words).unwrap();
    assert_eq!(read_words(&folder.0), words);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(folder.0.join(WORDS_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    publish_words(&folder.0, &[]).unwrap();
    assert!(read_words(&folder.0).is_empty());
    assert!(!folder.0.join(WORDS_FILE).exists());
}
