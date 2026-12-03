//! The diarized final pass: each track's WAV goes to MAI-Transcribe whole
//! (in overlapping windows past 110 minutes, `mai::long_audio`), with
//! diarization and word times, on an HTTPS agent of its own rather than the
//! dictation engine. Speakers are numbered across the meeting by when each
//! first speaks; on the microphone the voice with the most speech is You.
//! Echo suppression runs on the result as on the chunked transcript, and a
//! voice left with no lines (the call heard through the microphone) is
//! dropped before numbering.

use std::collections::HashMap;

use std::path::Path;
use std::time::Instant;

use color_eyre::eyre::{Result, WrapErr, eyre};
use hound::WavReader;
use serde::{Deserialize, Serialize};

use super::{
    EchoEnvelope, MeetingManifest, MeetingSource, RATE, RollingOutcome, TranscriptEntry,
    join_entries, samples_ms, sentence_groups,
};
use crate::dictation::StreamingResampler;
use crate::meeting::{Diarization, MeetingSpeaker};
use crate::transcription::error::{Failure, TranscribeError};
use crate::transcription::mai::Diarizer;
use crate::transcription::mai::long_audio::{self, Layout, Saved, Window};
use crate::transcription::models::TranscriptionSelection;
use crate::transcription::transcript::{Transcript, TranscriptSegment};

/// What each saved window answer is named after, beside the manifest.
const SAVED_PREFIX: &str = "diarize-";
/// Microphone voices are numbered apart from the computer's until the
/// meeting-wide numbers are given.
const MICROPHONE_VOICES: u16 = 1 << 12;

/// One word of the final transcript on the meeting's timeline, for
/// subtitles.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(in crate::meeting) struct TimedWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub source: MeetingSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<u16>,
}

/// The diarized transcript on the meeting's timeline.
pub(in crate::meeting) struct Diarized {
    pub entries: Vec<TranscriptEntry>,
    pub echo_suppressed: u64,
    pub speakers: Vec<MeetingSpeaker>,
    pub words: Vec<TimedWord>,
    /// The language MAI heard most (`en-US`), from the track with the most
    /// speech.
    pub locale: Option<String>,
}

/// One window request: the track it is from, its span, and its 16 kHz PCM.
pub(in crate::meeting) type Send<'a> =
    dyn FnMut(MeetingSource, Window, &[u8]) -> Result<Transcript, TranscribeError> + 'a;

/// The final transcript and how it was made.
pub(in crate::meeting) struct FinalTranscript {
    pub entries: Vec<TranscriptEntry>,
    pub echo_suppressed: u64,
    pub speakers: Vec<MeetingSpeaker>,
    pub diarization: Diarization,
    pub words: Vec<TimedWord>,
    pub locale: Option<String>,
}

/// The final pass: diarized when Azure answers, else the chunked transcript
/// (the rolling tracks, or each WAV through the dictation engine) with You
/// and Them by track and the diarization's error kept. Quitting stops it
/// with an error, so `final.pending` and the saved window answers finish it
/// at the next launch.
pub(in crate::meeting) fn final_pass(
    directory: &Path,
    manifest: &MeetingManifest,
    selection: &TranscriptionSelection,
    rolling: Option<RollingOutcome>,
) -> Result<FinalTranscript> {
    let started = Instant::now();
    match diarize_with_service(directory, manifest, selection) {
        Ok(diarized) => {
            tracing::info!(
                meeting = manifest.id,
                speakers = diarized.speakers.len(),
                elapsed_ms = started.elapsed().as_millis() as u64,
                "identified the meeting's speakers"
            );
            Ok(FinalTranscript {
                entries: diarized.entries,
                echo_suppressed: diarized.echo_suppressed,
                speakers: diarized.speakers,
                diarization: Diarization::Done,
                words: diarized.words,
                locale: diarized.locale,
            })
        }
        Err(error) if crate::desktop::process_exit::quitting() => Err(error),
        Err(error) => {
            tracing::warn!(
                meeting = manifest.id,
                %error,
                "could not identify the meeting's speakers; publishing the chunked transcript"
            );
            let (entries, echo_suppressed) =
                super::transcribe(directory, manifest, selection, rolling)?;
            Ok(FinalTranscript {
                entries,
                echo_suppressed,
                speakers: Vec::new(),
                diarization: Diarization::Failed {
                    error: format!("{error:#}"),
                },
                words: Vec::new(),
                locale: None,
            })
        }
    }
}

/// The voices of a finished meeting from its kept audio, for Identify
/// speakers; no fallback.
pub(in crate::meeting) fn rediarize(
    directory: &Path,
    manifest: &MeetingManifest,
    selection: &TranscriptionSelection,
) -> Result<Diarized> {
    diarize_with_service(directory, manifest, selection)
}

/// [`diarize`] against Azure: a window waits while dictation is busy and
/// is never sent once Hex is quitting. A calendar meeting's attendees bound
/// the computer's voices and join the phrase list.
fn diarize_with_service(
    directory: &Path,
    manifest: &MeetingManifest,
    selection: &TranscriptionSelection,
) -> Result<Diarized> {
    let attendees: Vec<String> = manifest
        .calendar
        .iter()
        .flat_map(|calendar| &calendar.attendees)
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    let remote_voices = (!attendees.is_empty()).then(|| attendees.len().clamp(2, 35) as u8);
    let system = Diarizer::new(&selection.language, remote_voices, &attendees)
        .map_err(|error| eyre!(error))?;
    let microphone =
        Diarizer::new(&selection.language, None, &attendees).map_err(|error| eyre!(error))?;
    let mut send = |source: MeetingSource, window: Window, pcm: &[u8]| {
        super::wait_for_dictation();
        if crate::desktop::process_exit::quitting() {
            return Err(TranscribeError::new(Failure::Cancelled));
        }
        let started = Instant::now();
        let answer = match source {
            MeetingSource::System => system.send(pcm),
            MeetingSource::Microphone => microphone.send(pcm),
        };
        tracing::info!(
            meeting = manifest.id,
            ?source,
            start_ms = window.start_ms,
            end_ms = window.end_ms,
            elapsed_ms = started.elapsed().as_millis() as u64,
            ok = answer.is_ok(),
            "diarized meeting audio"
        );
        answer
    };
    diarize(directory, manifest, Layout::AZURE, &mut send)
}

/// Diarizes both of `manifest`'s tracks through `send`, reusing window
/// answers saved in `directory` by a pass that was cut short.
pub(in crate::meeting) fn diarize(
    directory: &Path,
    manifest: &MeetingManifest,
    layout: Layout,
    send: &mut Send<'_>,
) -> Result<Diarized> {
    let mut envelope = EchoEnvelope::default();
    let mut entries = Vec::new();
    let mut words = Vec::new();
    let mut locale: Option<(String, u64)> = None;
    for (source, track) in [
        (MeetingSource::System, &manifest.system),
        (MeetingSource::Microphone, &manifest.microphone),
    ] {
        let origin_ms = track.first_arrival_us.unwrap_or_default() / 1_000;
        let name = saved_name(source);
        let saved = Saved {
            folder: directory,
            name: &name,
        };
        let blocks = track_blocks(
            &directory.join(&track.file),
            source,
            origin_ms,
            &mut envelope,
        )?;
        let transcript = long_audio::transcribe(blocks, layout, Some(saved), |window, pcm| {
            send(source, window, pcm)
        })?;
        let heard = transcript
            .segments
            .iter()
            .map(|segment| (segment.end_ms - segment.start_ms).max(0) as u64)
            .sum::<u64>();
        if let Some(track_locale) = transcript.locale.clone()
            && locale.as_ref().is_none_or(|(_, most)| heard > *most)
        {
            locale = Some((track_locale, heard));
        }
        let (track_entries, track_words) = lines(source, origin_ms, transcript);
        entries.extend(track_entries);
        words.extend(track_words);
    }
    let origin_ms = [
        manifest.system.first_arrival_us,
        manifest.microphone.first_arrival_us,
    ]
    .into_iter()
    .flatten()
    .min()
    .unwrap_or_default()
        / 1_000;
    let (mut entries, echo_suppressed) = join_entries(entries, origin_ms, &envelope);
    for word in &mut words {
        word.start_ms = word.start_ms.saturating_sub(origin_ms);
        word.end_ms = word.end_ms.saturating_sub(origin_ms);
    }
    // Words of lines echo suppression dropped go with them.
    words.retain(|word| {
        entries.iter().any(|entry| {
            entry.source == word.source
                && entry.speaker == word.speaker
                && entry.start_ms <= word.start_ms
                && word.start_ms <= entry.end_ms
        })
    });
    let speakers = number_voices(&mut entries, &mut words);
    Ok(Diarized {
        entries,
        echo_suppressed,
        speakers,
        words,
        locale: locale.map(|(locale, _)| locale),
    })
}

/// An audio or video file diarized as one track, with no meeting record:
/// its lines, words, and numbered voices for `hex transcribe --srt|--vtt`.
/// The file's audio is decoded here and sent to Azure whole (110-minute
/// windows past that).
pub(crate) fn diarize_file(file: &Path, language: &str) -> Result<Diarized> {
    let name = file.display().to_string();
    let mut pieces = crate::transcription::pieces::Pieces::open(file)
        .map_err(|error| eyre!(error.describe(&name)))?;
    pieces
        .validate()
        .map_err(|error| eyre!(error.describe(&name)))?;
    let diarizer = Diarizer::new(language, None, &[]).map_err(|error| eyre!(error))?;
    let blocks = std::iter::from_fn(move || {
        pieces
            .next()
            .map_err(|error| eyre!(error.describe(&name)))
            .transpose()
    });
    let transcript =
        long_audio::transcribe(blocks, Layout::AZURE, None, |_, pcm| diarizer.send(pcm))?;
    let locale = transcript.locale.clone();
    let (mut entries, mut words) = lines(MeetingSource::System, 0, transcript);
    let speakers = number_voices(&mut entries, &mut words);
    Ok(Diarized {
        entries,
        echo_suppressed: 0,
        speakers,
        words,
        locale,
    })
}

/// Where the final pass keeps its word times, beside `transcript.ndjson`.
pub(in crate::meeting) const WORDS_FILE: &str = "words.ndjson";

/// Keeps the final transcript's word times for subtitles (owner-only); a
/// pass without them removes any older file.
pub(in crate::meeting) fn publish_words(directory: &Path, words: &[TimedWord]) -> Result<()> {
    let path = directory.join(WORDS_FILE);
    if words.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        };
    }
    let mut data = Vec::new();
    for word in words {
        serde_json::to_writer(&mut data, word)?;
        data.push(b'\n');
    }
    crate::durable::write_private(&path, &data)
        .wrap_err_with(|| format!("could not save {}", path.display()))
}

/// The word times the final pass kept, if any.
pub(in crate::meeting) fn read_words(directory: &Path) -> Vec<TimedWord> {
    crate::meeting::read_ndjson(&directory.join(WORDS_FILE)).unwrap_or_default()
}

/// Forgets the window answers a finished pass no longer needs.
pub(in crate::meeting) fn remove_saved(directory: &Path) {
    let Ok(listing) = std::fs::read_dir(directory) else {
        return;
    };
    for file in listing.flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(SAVED_PREFIX) && name.ends_with(".json") {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

fn saved_name(source: MeetingSource) -> String {
    match source {
        MeetingSource::System => format!("{SAVED_PREFIX}system"),
        MeetingSource::Microphone => format!("{SAVED_PREFIX}microphone"),
    }
}

/// A track's WAV as 16 kHz blocks of about a second, each also added to
/// `envelope` for echo suppression.
fn track_blocks<'a>(
    path: &Path,
    source: MeetingSource,
    origin_ms: u64,
    envelope: &'a mut EchoEnvelope,
) -> Result<impl Iterator<Item = Result<Vec<f32>>> + 'a> {
    let reader =
        WavReader::open(path).wrap_err_with(|| format!("could not read {}", path.display()))?;
    let rate = reader.spec().sample_rate;
    let mut resampler = Some(StreamingResampler::new(rate).map_err(|error| eyre!(error))?);
    let mut samples = reader.into_samples::<f32>();
    let mut fed = 0;
    envelope.clear(source);
    Ok(std::iter::from_fn(move || {
        let mut block = Vec::with_capacity(rate as usize);
        for sample in samples.by_ref().take(rate as usize) {
            match sample {
                Ok(sample) => block.push(sample),
                Err(error) => return Some(Err(error.into())),
            }
        }
        let resampled = if block.is_empty() {
            resampler.take()?.finish()
        } else {
            resampler.as_mut()?.push(&block)
        };
        envelope.push(source, origin_ms + samples_ms(fed), &resampled, RATE as u32);
        fed += resampled.len();
        Some(Ok(resampled))
    }))
}

/// A track's diarized transcript as sentence lines and words on the capture
/// clock. A sentence never spans two voices; the microphone's voices are
/// numbered apart from the computer's.
fn lines(
    source: MeetingSource,
    origin_ms: u64,
    transcript: Transcript,
) -> (Vec<TranscriptEntry>, Vec<TimedWord>) {
    let voice = |speaker: Option<u16>| match source {
        MeetingSource::System => speaker,
        MeetingSource::Microphone => speaker.map(|speaker| speaker + MICROPHONE_VOICES),
    };
    let at = |ms: i64| origin_ms + ms.max(0) as u64;
    if transcript.words.is_empty() {
        // An answer without word times keeps its phrases as lines.
        let entries = transcript
            .segments
            .into_iter()
            .filter(|segment| !segment.text.trim().is_empty())
            .map(|segment| TranscriptEntry {
                speaker: voice(segment.speaker),
                ..TranscriptEntry::new(
                    source,
                    at(segment.start_ms),
                    at(segment.end_ms.max(segment.start_ms)),
                    segment.text.trim(),
                )
            })
            .collect();
        return (entries, Vec::new());
    }
    let words: Vec<TranscriptSegment> = transcript
        .words
        .into_iter()
        .filter(|word| !word.text.trim().is_empty())
        .collect();
    let mut entries = Vec::new();
    let mut run_start = 0;
    while run_start < words.len() {
        let speaker = words[run_start].speaker;
        let run_end = words[run_start..]
            .iter()
            .position(|word| word.speaker != speaker)
            .map_or(words.len(), |length| run_start + length);
        let run = &words[run_start..run_end];
        for group in sentence_groups(run) {
            let group = &run[group];
            entries.push(TranscriptEntry {
                speaker: voice(speaker),
                ..TranscriptEntry::new(
                    source,
                    at(group[0].start_ms),
                    at(group
                        .iter()
                        .map(|word| word.end_ms)
                        .max()
                        .unwrap_or_default()),
                    crate::transcription::cjk_spacing::join_pieces(
                        group.iter().map(|word| word.text.trim()),
                    ),
                )
            });
        }
        run_start = run_end;
    }
    let timed = words
        .into_iter()
        .map(|word| TimedWord {
            start_ms: at(word.start_ms),
            end_ms: at(word.end_ms.max(word.start_ms)),
            text: word.text.trim().to_string(),
            source,
            speaker: voice(word.speaker),
        })
        .collect();
    (entries, timed)
}

/// Numbers the voices left after echo suppression by when each first
/// speaks, the microphone's most talkative voice being You, and returns
/// them as the manifest lists them.
fn number_voices(entries: &mut [TranscriptEntry], words: &mut [TimedWord]) -> Vec<MeetingSpeaker> {
    let mut spoke: HashMap<u16, u64> = HashMap::new();
    for entry in entries.iter() {
        if let Some(voice) = entry.speaker
            && voice >= MICROPHONE_VOICES
        {
            *spoke.entry(voice).or_default() += entry.end_ms.saturating_sub(entry.start_ms);
        }
    }
    let you = spoke
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(voice, _)| voice);
    let mut order: Vec<u16> = Vec::new();
    let mut speakers = Vec::new();
    for entry in entries.iter_mut() {
        let Some(voice) = entry.speaker else { continue };
        let id = match order.iter().position(|seen| *seen == voice) {
            Some(index) => index as u16,
            None => {
                order.push(voice);
                speakers.push(MeetingSpeaker {
                    id: (order.len() - 1) as u16,
                    source: entry.source,
                    name: None,
                    is_you: Some(voice) == you,
                    suggested: None,
                });
                (order.len() - 1) as u16
            }
        };
        entry.speaker = Some(id);
    }
    for word in words {
        word.speaker = word
            .speaker
            .and_then(|voice| order.iter().position(|seen| *seen == voice))
            .map(|index| index as u16);
    }
    speakers
}

#[cfg(test)]
mod tests;
