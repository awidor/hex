//! Import a local audio or video file as a meeting, on every OS.
//!
//! The shared pieces reader (Symphonia; WAV through Hound) decodes the
//! file's audio to 16 kHz mono in pieces of at most 30 s, written as the
//! system track; the microphone track is empty. The meeting is then written
//! exactly as a recording's would be, and the final pass diarizes it
//! (Speaker 1, Speaker 2, …), exports, and publishes it. The original file
//! is referenced in the manifest (`source_media`), never copied.

use std::fs;
use std::path::{Path, PathBuf};

use color_eyre::eyre::{Result, WrapErr, eyre};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::{Deserialize, Serialize};

use super::{
    ActiveMeeting, FINAL_PENDING_FILE, IMPORT_PENDING_FILE, MeetingManifest, MeetingStatus,
    SAMPLE_RATE, TrackManifest, create_empty_track, finish::finish_transcription, now_ms, root,
    set_owner_only, sync_directory, sync_file, write_manifest,
};
pub(crate) use crate::transcription::file_transcript::EXTENSIONS;
use crate::transcription::pieces::Pieces;

/// The extensions read as video: the containers that usually hold a
/// picture, so "Add subtitles to video" is offered for them.
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "3gp", "mov", "webm", "mkv"];

/// The file a meeting was imported from: referenced, never copied.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SourceMedia {
    pub path: PathBuf,
    pub kind: MediaKind,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Audio,
    Video,
}

impl MediaKind {
    fn of(path: &Path) -> Self {
        let video = path
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|extension| {
                VIDEO_EXTENSIONS
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            });
        if video { Self::Video } else { Self::Audio }
    }
}

/// Whether `source` can be imported: it opens, its audio is found, and its
/// first block decodes. Nothing is sent.
pub(crate) fn check(source: &Path) -> Result<()> {
    open(source).map(drop)
}

fn open(source: &Path) -> Result<Pieces> {
    let name = source.display().to_string();
    let mut pieces = Pieces::open(source).map_err(|error| eyre!(error.describe(&name)))?;
    pieces
        .validate()
        .map_err(|error| eyre!(error.describe(&name)))?;
    Ok(pieces)
}

pub(crate) fn import(source: &Path) -> Result<MeetingManifest> {
    let pieces = open(source)?;
    let (_, selection) = crate::app_settings::transcription_selection();
    crate::transcription::models::validate(&selection)?;
    super::require_api_key()?;
    let source = std::path::absolute(source).unwrap_or_else(|_| source.to_path_buf());

    let created_at_ms = now_ms();
    let id = format!("{created_at_ms}-{}", std::process::id());
    let directory = root()?.join(&id);

    let prepared = (|| -> Result<(ActiveMeeting, MeetingManifest, u64)> {
        fs::create_dir_all(&directory).wrap_err("could not create meeting directory")?;
        set_owner_only(&directory, true)?;
        let active = ActiveMeeting::acquire(&directory)?;
        let marker = directory.join(IMPORT_PENDING_FILE);
        fs::write(&marker, b"")?;
        set_owner_only(&marker, false)?;
        sync_file(&marker)?;
        sync_directory(&directory)?;
        let decoded = directory.join("system.importing.wav");
        let samples = decode(pieces, &source, &decoded)?;
        create_empty_track(directory.join("microphone.wav"))?;
        sync_directory(&directory)?;

        let duration_ms = samples.saturating_mul(1_000) / u64::from(SAMPLE_RATE);
        let manifest = MeetingManifest {
            schema_version: 1,
            id: id.clone(),
            title: title_for(&source),
            status: MeetingStatus::Transcribing,
            created_at_ms,
            ended_at_ms: Some(now_ms()),
            duration_ms: Some(duration_ms),
            system: TrackManifest {
                file: "system.wav".into(),
                sample_rate: Some(SAMPLE_RATE),
                first_pts_us: Some(0),
                last_pts_us: Some(duration_ms as i64 * 1_000),
                first_arrival_us: Some(0),
                samples,
                dropped_packets: 0,
                gaps: Vec::new(),
                warning: None,
            },
            microphone: TrackManifest {
                file: "microphone.wav".into(),
                sample_rate: Some(SAMPLE_RATE),
                ..TrackManifest::default()
            },
            live_transcription_error: None,
            error: None,
            app: None,
            export_path: None,
            export_error: None,
            echo_suppressed_utterances: 0,
            provisional_title: None,
            notes: None,
            notes_error: None,
            calendar: None,
            title_source: None,
            chapters: Vec::new(),
            chapters_refined: false,
            retention_applies: true,
            export_sha256: None,
            notes_export_path: None,
            notes_export_sha256: None,
            notes_export_removed: false,
            audio_removed_at_ms: None,
            imported: true,
            speakers: Vec::new(),
            diarization: Default::default(),
            source_media: Some(SourceMedia {
                kind: MediaKind::of(&source),
                path: source.clone(),
                duration_ms,
            }),
            locale: None,
        };
        let system_path = directory.join("system.wav");
        fs::rename(&decoded, &system_path).wrap_err("could not keep the imported audio")?;
        write_manifest(&directory, &manifest)?;
        fs::write(directory.join(FINAL_PENDING_FILE), b"")?;
        sync_directory(&directory)?;
        fs::remove_file(&marker)?;
        sync_directory(&directory)?;
        Ok((active, manifest, duration_ms))
    })();
    let (_active, mut manifest, duration_ms) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            let _ = fs::remove_dir_all(&directory);
            return Err(error);
        }
    };
    tracing::info!(
        meeting = id,
        duration_ms,
        kind = ?MediaKind::of(&source),
        "importing a file as a meeting"
    );

    if crate::desktop::process_exit::quitting() {
        manifest.status = MeetingStatus::Interrupted;
        write_manifest(&directory, &manifest)?;
        tracing::info!(
            meeting = id,
            "Hex quit before an imported transcript ran; it finishes at the next launch"
        );
        return Ok(manifest);
    }
    finish_transcription(&directory, manifest, &selection)
}

/// Writes `pieces` as the owner-only 16 kHz mono float track at `output`,
/// answering its sample count. Stops between pieces once Hex is quitting.
fn decode(mut pieces: Pieces, source: &Path, output: &Path) -> Result<u64> {
    let name = source.display().to_string();
    let mut writer = WavWriter::create(
        output,
        WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    )
    .wrap_err("could not write the imported audio")?;
    set_owner_only(output, false)?;
    let mut samples = 0_u64;
    while let Some(piece) = pieces
        .next()
        .map_err(|error| eyre!(error.describe(&name)))?
    {
        if crate::desktop::process_exit::quitting() {
            return Err(eyre!("Hex is quitting; the file was not imported"));
        }
        for sample in &piece {
            writer.write_sample(*sample)?;
        }
        samples += piece.len() as u64;
    }
    writer.finalize()?;
    sync_file(output)?;
    Ok(samples)
}

fn title_for(source: &Path) -> String {
    source
        .file_stem()
        .map(|stem| stem.to_string_lossy().trim().to_string())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| "Imported audio".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/media")
            .join(name)
    }

    #[test]
    fn the_title_is_the_file_name_without_its_extension() {
        assert_eq!(title_for(Path::new("/tmp/Q4 sync.m4a")), "Q4 sync");
        assert_eq!(title_for(Path::new("/")), "Imported audio");
    }

    #[test]
    fn video_containers_read_as_video() {
        assert_eq!(MediaKind::of(Path::new("call.MKV")), MediaKind::Video);
        assert_eq!(MediaKind::of(Path::new("call.webm")), MediaKind::Video);
        assert_eq!(MediaKind::of(Path::new("call.m4a")), MediaKind::Audio);
        assert_eq!(MediaKind::of(Path::new("call")), MediaKind::Audio);
    }

    /// Every container Hex imports decodes to a 16 kHz mono float track of
    /// its own length, with the tone in it.
    #[test]
    fn audio_and_video_files_decode_to_the_16_khz_track() {
        let directory = std::env::temp_dir().join(format!(
            "hex-meeting-import-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir_all(&directory).unwrap();
        for (name, seconds) in [
            ("sine-video.mp4", 0.5),
            ("sine-video.mkv", 2.0),
            ("sine-video.webm", 2.0),
            ("sine-opus.webm", 0.5),
            ("sine-aac.m4a", 0.5),
            ("sine.mp3", 0.5),
        ] {
            let source = fixture(name);
            let output = directory.join(format!("{name}.wav"));
            let samples = decode(open(&source).unwrap(), &source, &output)
                .unwrap_or_else(|error| panic!("{name}: {error:#}"));
            // Matroska carries no AAC priming trim, so its decoder's 1,024
            // priming and trailing padding samples stay: about 0.11 s here.
            let expected = seconds * f64::from(SAMPLE_RATE);
            assert!(
                (samples as f64 - expected).abs() < 0.15 * f64::from(SAMPLE_RATE),
                "{name}: {samples} samples for {seconds} s"
            );
            let mut reader = hound::WavReader::open(&output).unwrap();
            let spec = reader.spec();
            assert_eq!(
                (spec.channels, spec.sample_rate, spec.sample_format),
                (1, SAMPLE_RATE, SampleFormat::Float),
                "{name}"
            );
            let peak = reader
                .samples::<f32>()
                .map(|sample| sample.unwrap().abs())
                .fold(0.0, f32::max);
            assert!(peak > 0.05, "{name}: silent, peak {peak}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(&output).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o600, "{name}: owner-only");
            }
        }
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn a_codec_hex_can_t_decode_is_refused_by_name() {
        let error = check(&fixture("sine-ac3.mka")).unwrap_err().to_string();
        assert!(error.contains("which Hex can't decode"), "{error}");
        let error = check(&fixture("rgbw.mp4")).unwrap_err().to_string();
        assert!(error.ends_with("has no audio track"), "{error}");
    }
}
