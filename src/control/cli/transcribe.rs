//! `hex transcribe <file>` and `hex model transcribe <wav>`: a saved
//! recording sent to MAI-Transcribe on your Azure resource,
//! piece by piece — through the running Hex's local API when it runs, or
//! directly from this process when it doesn't (and always for
//! `hex model transcribe`). Nothing is pasted, saved to History, or
//! processed.
//!
//! A file of any length is read in pieces of at most 30 s
//! ([`crate::transcription::pieces`]) and their text is joined with one
//! space: a piece that short queues behind a dictation on the running Hex's
//! transcription service instead of holding it, and Hex keeps one piece
//! rather than the whole file in memory. Every piece is sent to the model's
//! service; with no API key the command is refused before anything is
//! uploaded.

use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use super::{Output, key, print, progress};
use crate::control::{ControlReply, model_selection};
use crate::local_api::{Discovered, Endpoint};
use crate::meeting::subtitles::SubtitleFormat;
use crate::transcription::models::TranscriptionSelection;
use crate::transcription::pieces::{PieceError, Pieces};

/// One piece waits out a dictation ahead of it and for its own transcription.
const TIMEOUT: Duration = Duration::from_secs(600);
const MAX_RESPONSE: usize = 1024 * 1024;
/// The longest transcript printed; past it the file is refused rather than
/// held in memory.
const MAX_TRANSCRIPT: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
struct Transcript {
    transcript: String,
}

pub(super) fn run(
    file: std::path::PathBuf,
    model: Option<String>,
    language: Option<String>,
    output: Output,
) -> u8 {
    let reply = transcribe(&file, model, language);
    progress::clear();
    print(reply, output)
}

/// `hex model transcribe <wav>`: sends the file to the selected model's
/// service from this process, in the saved language unless one is given.
pub(super) fn run_here(file: &Path, language: Option<String>, output: Output) -> u8 {
    let reply = settings().and_then(|settings| {
        let (pieces, selection) = prepare_job(&settings, file, None, language)?;
        Ok(here(&settings, pieces, &selection, file))
    });
    progress::clear();
    print(reply.unwrap_or_else(|refusal| refusal), output)
}

fn transcribe(file: &Path, model: Option<String>, language: Option<String>) -> ControlReply {
    let settings = match settings() {
        Ok(settings) => settings,
        Err(reply) => return reply,
    };
    let (pieces, selection) = match prepare_job(&settings, file, model, language) {
        Ok(job) => job,
        Err(reply) => return reply,
    };
    // The running Hex sends the pieces with its own API key, its vocabulary,
    // and its transcript settings, queued behind any dictation. Without one this
    // process sends them itself; a Hex that can't be read or answered is no
    // reason not to.
    match crate::local_api::discover() {
        Ok(Discovered::Live(endpoint)) => in_running_hex(&endpoint, pieces, &selection, file),
        _ => here(&settings, pieces, &selection, file),
    }
}

/// The saved settings, read without changing the file.
fn settings() -> std::result::Result<crate::app_settings::AppSettings, ControlReply> {
    crate::app_settings::AppSettings::read().map_err(|error| {
        ControlReply::error("failed", format!("couldn't read Hex's settings: {error:#}"))
    })
}

/// The file and the selection, both checked before anything is transcribed:
/// the file opens, its audio is found and its first block decodes, and a
/// WAV's every sample reads. The samples are read piece by piece later.
fn prepare_job(
    settings: &crate::app_settings::AppSettings,
    file: &Path,
    model: Option<String>,
    language: Option<String>,
) -> std::result::Result<(Pieces, TranscriptionSelection), ControlReply> {
    let mut pieces = Pieces::open(file).map_err(|error| refused(file, error))?;
    pieces.validate().map_err(|error| refused(file, error))?;
    let model = model.unwrap_or_else(|| settings.transcription.model.as_str().to_owned());
    let selection = model_selection(settings, &model, language.as_deref())?;
    Ok((pieces, selection))
}

/// The refusal for a file Hex cannot read, before any transcription runs, or
/// for one that stopped reading partway.
fn refused(file: &Path, error: PieceError) -> ControlReply {
    let code = match error {
        PieceError::Io(_) | PieceError::Changed { .. } => "failed",
        PieceError::Empty => "no-speech",
        _ => "unsupported",
    };
    ControlReply::error(code, error.describe(&file.display().to_string()))
}

/// A duration as `m:ss`.
fn minute_second(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1_000 % 60)
}

/// Each piece goes to the running Hex in turn with the selection the request
/// names. A piece of at most 30 s queues behind a dictation on its
/// transcription service, so dictation can run between pieces.
fn in_running_hex(
    endpoint: &Endpoint,
    mut pieces: Pieces,
    selection: &TranscriptionSelection,
    file: &Path,
) -> ControlReply {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("model", selection.model.as_str())
        .append_pair("language", &selection.language)
        .finish();
    let path = format!("/transcriptions?{query}");
    let name = name_of(file);
    let mut texts = Vec::new();
    loop {
        show_progress(&name, &pieces);
        let samples = match pieces.next() {
            Ok(Some(samples)) => samples,
            Ok(None) => break,
            Err(error) => return refused(file, error),
        };
        let wav = match crate::transcription::pieces::wav_bytes(&samples) {
            Ok(wav) => wav,
            Err(error) => return refused(file, error),
        };
        drop(samples);
        let text = match endpoint.post(&path, "audio/wav", &wav, TIMEOUT, MAX_RESPONSE) {
            Ok((200, body)) => match transcript(&body) {
                Ok(text) => text,
                Err(reply) => return reply,
            },
            Ok((status, body)) => {
                let code = crate::local_api::error_code(status, &body);
                let message = crate::local_api::error_message(&body);
                return refusal(status, &code, message.as_deref());
            }
            Err(error) => return ControlReply::error("transport", format!("{error:#}")),
        };
        if let Err(reply) = push_text(&mut texts, text, &name) {
            return reply;
        }
    }
    joined(texts)
}

/// `hex transcribe <file> --srt|--vtt [--embed]`: the file diarized whole in
/// this process (Speaker 1, Speaker 2, …), with no meeting record; its
/// subtitles are printed, or with `embed` muxed into a copy of the video.
pub(super) fn run_subtitles(
    file: &Path,
    model: Option<String>,
    language: Option<String>,
    format: SubtitleFormat,
    embed: bool,
    output: Output,
) -> u8 {
    let reply = subtitles(file, model, language, format, embed);
    progress::clear();
    print(reply, output)
}

fn subtitles(
    file: &Path,
    model: Option<String>,
    language: Option<String>,
    format: SubtitleFormat,
    embed: bool,
) -> ControlReply {
    let settings = match settings() {
        Ok(settings) => settings,
        Err(reply) => return reply,
    };
    let selection = match prepare_job(&settings, file, model, language) {
        Ok((_, selection)) => selection,
        Err(reply) => return reply,
    };
    crate::transcription::settings::apply(settings.transcript);
    crate::transcription::mai::apply(&settings.mai);
    if let Some(error) = crate::transcription::models::unready(selection.model) {
        return match error.failure {
            crate::transcription::error::Failure::MissingKey => {
                ControlReply::error("api-key-missing", key::missing_key_message())
            }
            _ => ControlReply::error(key::error_code(&error), error.to_string()),
        };
    }
    progress::show(&format!("Transcribing {}…", name_of(file)));
    let format = if embed { SubtitleFormat::Srt } else { format };
    let (text, locale) =
        match crate::meeting::subtitles::render_file(file, &selection.language, format) {
            Ok(rendered) => rendered,
            Err(error) => {
                return ControlReply::error("failed", format!("couldn't transcribe it: {error:#}"));
            }
        };
    if text.trim().is_empty() || text.trim() == "WEBVTT" {
        return ControlReply::error("no-speech", "no speech was heard; nothing to subtitle");
    }
    if !embed {
        return ControlReply::Transcript { text };
    }
    match crate::meeting::video_subtitles::embed(file, &text, locale.as_deref()) {
        Ok(copy) => ControlReply::done(format!("Saved {}", copy.display())),
        Err(error) => ControlReply::error("failed", format!("{error:#}")),
    }
}

/// Sends each piece to the selection's service from this process, with the
/// saved transcription settings. A missing key or Azure endpoint is refused
/// before anything is uploaded.
fn here(
    settings: &crate::app_settings::AppSettings,
    mut pieces: Pieces,
    selection: &TranscriptionSelection,
    file: &Path,
) -> ControlReply {
    crate::transcription::settings::apply(settings.transcript);
    crate::transcription::mai::apply(&settings.mai);
    if let Some(error) = crate::transcription::models::unready(selection.model) {
        return match error.failure {
            crate::transcription::error::Failure::MissingKey => {
                ControlReply::error("api-key-missing", key::missing_key_message())
            }
            _ => ControlReply::error(key::error_code(&error), error.to_string()),
        };
    }
    let mut transcriber = match crate::transcription::transcriber::Transcriber::load(selection) {
        Ok(transcriber) => transcriber,
        Err(error) => {
            return ControlReply::error("failed", format!("couldn't transcribe it: {error:#}"));
        }
    };
    let name = name_of(file);
    let mut texts = Vec::new();
    loop {
        show_progress(&name, &pieces);
        let samples = match pieces.next() {
            Ok(Some(samples)) => samples,
            Ok(None) => break,
            Err(error) => return refused(file, error),
        };
        match transcriber.transcribe(&samples) {
            Ok(text) => {
                if let Err(reply) = push_text(&mut texts, text, &name) {
                    return reply;
                }
            }
            Err(error) => {
                return ControlReply::error("failed", format!("couldn't transcribe it: {error:#}"));
            }
        }
    }
    joined(texts)
}

/// A piece's text, trimmed, remembered in order; a piece that heard no
/// speech adds nothing. The transcript past the longest one printed is
/// refused rather than held in memory.
fn push_text(
    texts: &mut Vec<String>,
    text: String,
    name: &str,
) -> std::result::Result<(), ControlReply> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    let length: usize = texts
        .iter()
        .map(|text: &String| text.len() + 1)
        .sum::<usize>()
        + text.len()
        + 1;
    if length > MAX_TRANSCRIPT {
        return Err(ControlReply::error(
            "resource-exhausted",
            format!("{name}'s transcript is longer than Hex prints"),
        ));
    }
    texts.push(text.to_owned());
    Ok(())
}

fn name_of(file: &Path) -> String {
    file.file_name().map_or_else(
        || file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn show_progress(name: &str, pieces: &Pieces) {
    let at = minute_second(pieces.position_ms());
    progress::show(&match pieces.duration_ms() {
        Some(total) => format!("Transcribing {name}… {at} of {}", minute_second(total)),
        None => format!("Transcribing {name}… {at}"),
    });
}

/// One piece's transcript, trimmed, or the refusal for an answer Hex cannot
/// read.
fn transcript(body: &[u8]) -> std::result::Result<String, ControlReply> {
    match serde_json::from_slice::<Transcript>(body) {
        Ok(Transcript { transcript }) => Ok(transcript.trim().to_owned()),
        Err(_) => Err(ControlReply::error(
            "failed",
            "Hex sent an unreadable transcript",
        )),
    }
}

/// Every piece's text in order, trimmed and joined with one space; a file
/// whose pieces all heard nothing is `no-speech`, as an empty transcript was.
fn joined(texts: Vec<String>) -> ControlReply {
    let text = texts
        .iter()
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return no_speech();
    }
    ControlReply::Transcript { text }
}

/// What the running Hex's refusal means for `hex transcribe`. `message` is
/// Hex's own account of it, when it gave one.
fn refusal(status: u16, code: &str, message: Option<&str>) -> ControlReply {
    let said = |fallback: &str| message.unwrap_or(fallback).to_owned();
    match code {
        "api-key-missing" => ControlReply::error(
            "api-key-missing",
            said("the running Hex has no API key for that model; run `hex key set`"),
        ),
        "unknown-model" => ControlReply::error(
            "unknown-model",
            said("the running Hex doesn't know that model; restart Hex (`hex restart`)"),
        ),
        "unsupported-language" | "unsupported-model" => ControlReply::error(
            "invalid-value",
            said("the running Hex can't transcribe in that language"),
        ),
        "invalid-request" => ControlReply::error("failed", "Hex refused the request; update Hex"),
        "unsupported-audio" | "invalid-audio" => ControlReply::error(
            "failed",
            "Hex couldn't read the audio it was sent; update Hex",
        ),
        "length-required" => ControlReply::error("failed", "Hex refused the upload; update Hex"),
        "resource-exhausted" => ControlReply::error(
            "resource-exhausted",
            "Hex says the audio is too large or too long to transcribe",
        ),
        "model-not-ready" => ControlReply::error("model-unavailable", not_ready()),
        "queue-full" => {
            ControlReply::error("busy", "Hex is busy with another transcription; try again")
        }
        "upload-timeout" => {
            ControlReply::error("failed", "Hex timed out reading the audio; try again")
        }
        "cancelled" => ControlReply::error("failed", "Hex cancelled the transcription; try again"),
        "service-gone" => ControlReply::error(
            "unavailable",
            "Hex's transcription service stopped; restart Hex",
        ),
        "model-load-failed" | "transcription-failed" => ControlReply::error(
            "failed",
            match message {
                Some(why) => format!("Hex couldn't transcribe it: {why}"),
                None => "Hex couldn't transcribe it; try again".into(),
            },
        ),
        _ => match status {
            401 => ControlReply::error("failed", "Hex rejected the request; restart Hex"),
            408 => ControlReply::error("failed", "Hex timed out reading the audio; try again"),
            409 => ControlReply::error("model-unavailable", not_ready()),
            413 => ControlReply::error(
                "resource-exhausted",
                "Hex says the audio is too large to transcribe",
            ),
            429 => ControlReply::error("busy", "Hex is busy with another transcription; try again"),
            _ if code.is_empty() || code.starts_with("http-") => {
                ControlReply::error("failed", format!("Hex answered HTTP {status}"))
            }
            _ => ControlReply::error("failed", format!("Hex answered HTTP {status} ({code})")),
        },
    }
}

/// A Hex that answers "not ready" is an older one, waiting on something
/// this `hex` no longer has.
fn not_ready() -> &'static str {
    "the running Hex isn't ready to transcribe; restart it with `hex restart`"
}

fn no_speech() -> ControlReply {
    ControlReply::error(
        "no-speech",
        "no speech was heard in the file; nothing to print",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_settings::AppSettings;
    use crate::transcription::models::TranscriptionModelId;

    /// A temp WAV path unique to this module: tests in other modules run in
    /// parallel in one process and share `TMPDIR`.
    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "hex-transcribe-cli-{name}-{}.wav",
            std::process::id()
        ))
    }

    fn not_a_wav() -> std::path::PathBuf {
        let path = temp("not-a-wav");
        std::fs::write(&path, b"this is not a wav").unwrap();
        path
    }

    fn wav() -> Vec<u8> {
        let samples = [0_i16; 160];
        let data = (samples.len() * 2) as u32;
        let mut bytes = Vec::from(*b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&16_000_u32.to_le_bytes());
        bytes.extend_from_slice(&(16_000_u32 * 2).to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn a_file_that_is_not_media_is_refused_before_any_transcription() {
        let settings = AppSettings::default();
        let path = not_a_wav();
        let reply = prepare_job(&settings, &path, None, None).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert!(
            matches!(reply, ControlReply::Error { ref code, .. } if code == "unsupported"),
            "{reply:?}"
        );
    }

    #[test]
    fn a_wav_uses_the_selected_model_and_language() {
        let settings = AppSettings::default();
        let path = temp("wav");
        std::fs::write(&path, wav()).unwrap();
        let (_, selection) = prepare_job(&settings, &path, None, None).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(selection.model, settings.transcription.model);
        assert_eq!(selection.language, settings.transcription.language);
    }

    /// A 16 kHz mono WAV of `seconds` of silence.
    fn wav_at(name: &str, seconds: f32) -> std::path::PathBuf {
        let path = temp(name);
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..(16_000.0 * seconds) as usize {
            writer.write_sample(0_i16).unwrap();
        }
        writer.finalize().unwrap();
        path
    }

    #[test]
    fn a_file_with_no_audio_answers_no_speech() {
        let settings = AppSettings::default();
        let path = temp("empty");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        hound::WavWriter::create(&path, spec)
            .unwrap()
            .finalize()
            .unwrap();
        let reply = prepare_job(&settings, &path, None, None).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert!(
            matches!(reply, ControlReply::Error { ref code, .. } if code == "no-speech"),
            "{reply:?}"
        );
    }

    #[test]
    fn a_truncated_file_is_refused_before_any_transcription() {
        let settings = AppSettings::default();
        let path = wav_at("truncated", 3.0);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();

        let reply = prepare_job(&settings, &path, None, None).unwrap_err();
        let _ = std::fs::remove_file(&path);
        let (code, message) = error(reply);
        assert_eq!(code, "unsupported");
        assert!(message.contains("truncated or corrupt"), "{message}");
    }

    #[test]
    fn every_piece_hearing_nothing_is_no_speech() {
        assert!(matches!(
            joined(Vec::new()),
            ControlReply::Error { ref code, .. } if code == "no-speech"
        ));
        assert!(matches!(
            joined(vec![String::new(), "  ".into()]),
            ControlReply::Error { ref code, .. } if code == "no-speech"
        ));
    }

    #[test]
    fn pieces_join_with_one_space_in_order() {
        let reply = joined(vec![" one ".into(), "two".into()]);
        assert!(
            matches!(reply, ControlReply::Transcript { ref text } if text == "one two"),
            "{reply:?}"
        );
    }

    #[test]
    fn only_the_known_model_can_be_named_and_it_takes_its_languages() {
        let settings = AppSettings::default();
        let path = temp("language");
        std::fs::write(&path, wav()).unwrap();
        let scribe = prepare_job(
            &settings,
            &path,
            Some("scribe_v3".into()),
            Some("de".into()),
        );
        let mai = prepare_job(
            &settings,
            &path,
            Some("mai_transcribe".into()),
            Some("de".into()),
        );
        // Maltese is a language MAI-Transcribe doesn't take.
        let mai_refused = prepare_job(
            &settings,
            &path,
            Some("mai_transcribe".into()),
            Some("mt".into()),
        );
        let unknown = prepare_job(&settings, &path, Some("parakeet_v3".into()), None);
        let language = prepare_job(&settings, &path, None, Some("cantonese".into()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(error(scribe.unwrap_err()).0, "unknown-model");
        let mai = mai.unwrap().1;
        assert_eq!(mai.model, TranscriptionModelId::MaiTranscribe);
        assert_eq!(mai.language, "de");
        assert_eq!(error(mai_refused.unwrap_err()).0, "invalid-value");
        let (code, message) = error(unknown.unwrap_err());
        assert_eq!(code, "unknown-model");
        assert!(message.contains("mai_transcribe"), "{message}");
        assert_eq!(error(language.unwrap_err()).0, "invalid-value");
    }

    /// Unit tests have no API key, so nothing here reaches Azure.
    #[test]
    fn transcribing_here_without_a_key_is_refused_before_any_upload() {
        let settings = AppSettings::default();
        let path = temp("no-key");
        std::fs::write(&path, wav()).unwrap();
        let (pieces, selection) = prepare_job(&settings, &path, None, None).unwrap();
        let reply = here(&settings, pieces, &selection, &path);
        let _ = std::fs::remove_file(&path);
        let (code, message) = error(reply);
        assert_eq!(code, "api-key-missing");
        assert!(message.contains("hex key set"), "{message}");
    }

    fn error(reply: ControlReply) -> (String, String) {
        match reply {
            ControlReply::Error { code, message } => (code, message),
            other => panic!("expected an error, got {other:?}"),
        }
    }

    #[test]
    fn a_refusal_follows_hexs_code_rather_than_its_status() {
        let (code, message) = error(refusal(415, "unsupported-audio", None));
        assert_eq!(code, "failed");
        assert!(message.contains("update Hex"), "{message}");

        let only = "unknown model `parakeet_v2`; the only model is `mai_transcribe`";
        let (code, message) = error(refusal(400, "unknown-model", Some(only)));
        assert_eq!(code, "unknown-model");
        assert_eq!(message, only);
        // An older Hex names no reason.
        let (code, message) = error(refusal(400, "unknown-model", None));
        assert_eq!(code, "unknown-model");
        assert!(message.contains("hex restart"), "{message}");

        let (code, _) = error(refusal(400, "unsupported-language", None));
        assert_eq!(code, "invalid-value");

        // The running Hex names the model's service and its command.
        let azure = "no Azure API key is set (Settings › General, or `hex key set`)";
        let (code, message) = error(refusal(409, "api-key-missing", Some(azure)));
        assert_eq!(code, "api-key-missing");
        assert_eq!(message, azure);
        let (code, message) = error(refusal(409, "api-key-missing", None));
        assert_eq!(code, "api-key-missing");
        assert!(message.contains("hex key set"), "{message}");

        let (code, message) = error(refusal(409, "model-not-ready", None));
        assert_eq!(code, "model-unavailable");
        assert!(message.contains("hex restart"), "{message}");
        assert!(!message.contains("install"), "{message}");

        let why = "Azure refused the API key; check the key and the endpoint in Settings";
        let (code, message) = error(refusal(500, "transcription-failed", Some(why)));
        assert_eq!(code, "failed");
        assert!(message.ends_with(why), "{message}");

        let (code, message) = error(refusal(429, "queue-full", None));
        assert_eq!(code, "busy");
        assert!(
            message.contains("busy with another transcription"),
            "{message}"
        );

        let (code, _) = error(refusal(413, "resource-exhausted", None));
        assert_eq!(code, "resource-exhausted");

        let (code, _) = error(refusal(409, "cancelled", None));
        assert_eq!(code, "failed");

        let (code, _) = error(refusal(503, "service-gone", None));
        assert_eq!(code, "unavailable");

        let (code, _) = error(refusal(401, "http-401", None));
        assert_eq!(code, "failed");

        let (code, _) = error(refusal(413, "http-413", None));
        assert_eq!(code, "resource-exhausted");
    }
}
