//! The fast transcription request that runs MAI-Transcribe: one 16 kHz mono
//! clip in, its text and word times out, and with diarization who said each
//! phrase (`POST /speechtotext/transcriptions:transcribe`).
//!
//! The clip is sent as a 16-bit WAV built in memory; nothing is written to
//! disk.

use serde::Deserialize;
use serde_json::json;

use super::MODEL;
use super::error::from_response;
use crate::transcription::cancel::CancelToken;
use crate::transcription::error::{Failure, TranscribeError};
use crate::transcription::http::{self, boundary};
use crate::transcription::transcript::{
    SEGMENT_GAP_MS, Transcript, TranscriptSegment, ends_sentence,
};

const PATH: &str = "/speechtotext/transcriptions:transcribe?api-version=2025-10-15";
const KEY_HEADER: &str = "Ocp-Apim-Subscription-Key";
/// A shorter clip is padded with silence to this many 16 kHz samples
/// (100 ms).
const MIN_SAMPLES: usize = 1_600;

/// The most phrases a request takes ("context inventory": at most 10,000
/// nonempty terms of at most 50 characters, as Azure answered on 2026-12-03).
pub const MAX_PHRASES: usize = 10_000;
const MAX_PHRASE_CHARS: usize = 50;

/// The phrases Azure accepts, first in list order, up to its limit. A longer
/// term would fail the whole request, so it is skipped.
pub fn phrases(terms: &[String]) -> impl Iterator<Item = &str> {
    terms
        .iter()
        .map(|term| term.trim())
        .filter(|term| !term.is_empty() && term.chars().count() <= MAX_PHRASE_CHARS)
        .take(MAX_PHRASES)
}

/// Diarization: who said each phrase, numbered from 0 within the request.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Diarize {
    /// How many voices to expect at most, when known (a calendar event's
    /// attendees); MAI takes 2 to 35.
    pub max_speakers: Option<u8>,
}

/// One clip and how to hear it.
pub struct Clip<'a> {
    /// 16 kHz mono audio as 16-bit little-endian PCM
    /// ([`http::pcm_s16le`]).
    pub pcm: &'a [u8],
    /// The language to expect, or `None` to let the model detect it.
    pub locale: Option<&'a str>,
    /// Names and terms to bias toward.
    pub phrases: &'a [String],
    /// Whether word times are wanted. Without them the model answers sooner.
    pub word_times: bool,
    /// Leave out filler words and false starts.
    pub clean: bool,
    /// Who said each phrase. Diarization takes mono audio only.
    pub diarize: Option<Diarize>,
}

/// The milliseconds of audio in 16 kHz 16-bit `pcm`.
pub fn pcm_ms(pcm: &[u8]) -> usize {
    pcm.len() / 32
}

/// Transcribes `clip` at `base`, retrying once when the failure may be
/// passing.
pub fn transcribe(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    clip: &Clip<'_>,
    cancel: Option<&CancelToken>,
) -> Result<Transcript, TranscribeError> {
    let (content_type, body) = multipart(&definition(clip), Some(clip.pcm));
    let url = url(base);
    let answer = http::upload(
        agent,
        &http::Upload {
            url: &url,
            key: (KEY_HEADER, key),
            content_type: &content_type,
            body: &body,
            audio_ms: pcm_ms(clip.pcm),
            terms: clip.phrases.len(),
        },
        cancel,
        from_response,
    )?;
    parse(&answer)
}

/// Checks a key and endpoint without sending audio: a request with a
/// definition and no file. Azure authenticates the key first, so a wrong key
/// or endpoint is refused as such, and a usable one only for the missing
/// audio.
pub fn check_key(agent: &ureq::Agent, base: &str, secret: &str) -> Result<(), TranscribeError> {
    let (content_type, body) = multipart(
        &definition(&Clip {
            pcm: &[],
            locale: None,
            phrases: &[],
            word_times: false,
            clean: false,
            diarize: None,
        }),
        None,
    );
    let request = ureq::http::Request::builder()
        .method("POST")
        .uri(url(base))
        .header(KEY_HEADER, secret)
        .header("content-type", content_type)
        .header("accept", "application/json")
        .body(body)
        .map_err(|_| TranscribeError::new(Failure::InvalidKey))?;
    let mut response = agent
        .run(request)
        .map_err(|error| TranscribeError::new(Failure::Unreachable(crate::net::reason(&error))))?;
    let status = response.status().as_u16();
    // Authenticated; only the audio is missing.
    if (200..300).contains(&status) || matches!(status, 400 | 415 | 422) {
        return Ok(());
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .unwrap_or_default();
    Err(from_response(status, &body))
}

fn url(base: &str) -> String {
    format!("{}{PATH}", base.trim_end_matches('/'))
}

/// The request's `definition` field.
fn definition(clip: &Clip<'_>) -> serde_json::Value {
    let mut definition = json!({
        "enhancedMode": {
            "enabled": true,
            "model": MODEL,
            "modelOptions": {
                "transcribeStyle": if clip.clean { "clean" } else { "verbatim" },
                "timestamps": if clip.word_times { "word" } else { "none" },
            },
        },
        // Fast transcription masks profanity unless told not to, and a
        // dictation pastes what was said.
        "profanityFilterMode": "None",
    });
    if let Some(locale) = clip.locale {
        definition["locales"] = json!([locale]);
    }
    if !clip.phrases.is_empty() {
        definition["phraseList"] = json!({ "phrases": clip.phrases });
    }
    if let Some(diarize) = clip.diarize {
        definition["diarization"] = json!({ "enabled": true });
        if let Some(most) = diarize.max_speakers {
            definition["diarization"]["maxSpeakers"] = json!(most.clamp(2, 35));
        }
    }
    definition
}

/// The request's `multipart/form-data` content type and body.
fn multipart(definition: &serde_json::Value, pcm: Option<&[u8]>) -> (String, Vec<u8>) {
    let boundary = boundary();
    let mut body = Vec::with_capacity(pcm.map_or(0, |pcm| pcm.len().max(MIN_SAMPLES * 2)) + 2_048);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"definition\"\r\n\r\n\
             {definition}\r\n"
        )
        .as_bytes(),
    );
    if let Some(pcm) = pcm {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"audio\"; \
                 filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
            )
            .as_bytes(),
        );
        write_wav(&mut body, pcm);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// Appends `pcm` to `file` as a 16 kHz mono 16-bit WAV file, padded with
/// silence to 100 ms.
fn write_wav(file: &mut Vec<u8>, pcm: &[u8]) {
    let padding = (MIN_SAMPLES * 2).saturating_sub(pcm.len());
    // A track is two hours at most; the service stops at 250 MB.
    let length = u32::try_from(pcm.len() + padding).unwrap_or(u32::MAX - 36);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(length + 36).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    // PCM, one channel, 16,000 frames and 32,000 bytes a second, 2-byte
    // frames of 16 bits.
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&16_000u32.to_le_bytes());
    file.extend_from_slice(&32_000u32.to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&length.to_le_bytes());
    file.extend_from_slice(pcm);
    file.resize(file.len() + padding, 0);
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    duration_milliseconds: Option<f64>,
    combined_phrases: Option<Vec<Combined>>,
    #[serde(default)]
    phrases: Vec<Phrase>,
}

#[derive(Deserialize)]
struct Combined {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Phrase {
    offset_milliseconds: Option<f64>,
    duration_milliseconds: Option<f64>,
    #[serde(default)]
    text: String,
    /// With diarization: who said it.
    speaker: Option<u16>,
    /// The language it was heard in (`en-US`).
    locale: Option<String>,
    #[serde(default)]
    words: Vec<Word>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Word {
    #[serde(default)]
    text: String,
    offset_milliseconds: Option<f64>,
    duration_milliseconds: Option<f64>,
}

/// The transcript in a `200` answer.
///
/// A phrase is all that MAI heard in one language, so segments are built
/// from its word times (a 1 s gap starts one). MAI's words can come without the
/// punctuation and capitals of the phrase's text, so each word is cut out of
/// that text instead.
fn parse(text: &str) -> Result<Transcript, TranscribeError> {
    let malformed = |reason: String| TranscribeError::new(Failure::Malformed(reason));
    let body: Body = serde_json::from_str(text)
        .map_err(|error| malformed(format!("line {}, column {}", error.line(), error.column())))?;
    if body.combined_phrases.is_none() && body.duration_milliseconds.is_none() {
        return Err(malformed("it holds no transcript".into()));
    }
    let mut transcript = Transcript {
        text: body
            .combined_phrases
            .unwrap_or_default()
            .iter()
            .map(|combined| combined.text.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        ..Transcript::default()
    };
    for phrase in &body.phrases {
        add_phrase(&mut transcript, phrase);
    }
    transcript.locale = main_locale(&body.phrases);
    Ok(transcript)
}

/// The locale the most speech was heard in, by phrase length.
fn main_locale(phrases: &[Phrase]) -> Option<String> {
    let mut heard: Vec<(&str, f64)> = Vec::new();
    for phrase in phrases {
        let Some(locale) = phrase.locale.as_deref().filter(|locale| !locale.is_empty()) else {
            continue;
        };
        let length = phrase.duration_milliseconds.unwrap_or(1.0).max(1.0);
        match heard.iter_mut().find(|(seen, _)| *seen == locale) {
            Some((_, total)) => *total += length,
            None => heard.push((locale, length)),
        }
    }
    heard
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(locale, _)| locale.to_string())
}

/// Adds a phrase's words and sentences. Without word times that match its
/// text, the whole phrase is one of each.
fn add_phrase(transcript: &mut Transcript, phrase: &Phrase) {
    let text = phrase.text.trim();
    if text.is_empty() {
        return;
    }
    let times: Option<Vec<(i64, i64)>> = phrase
        .words
        .iter()
        .map(|word| span(word.offset_milliseconds, word.duration_milliseconds))
        .collect();
    let words = times
        .as_ref()
        .filter(|times| !times.is_empty())
        .zip(cut(text, &phrase.words));
    let Some((times, cuts)) = words else {
        let whole = span(phrase.offset_milliseconds, phrase.duration_milliseconds).or_else(|| {
            let times = times.as_ref()?;
            Some((times.first()?.0, times.last()?.1))
        });
        if let Some((start_ms, end_ms)) = whole {
            let segment = TranscriptSegment {
                start_ms,
                end_ms,
                text: text.to_string(),
                speaker: phrase.speaker,
            };
            transcript.words.push(segment.clone());
            transcript.segments.push(segment);
        }
        return;
    };
    let mut first = 0;
    for (index, (&(start_ms, end_ms), cut)) in times.iter().zip(&cuts).enumerate() {
        let word = text[cut.clone()].trim();
        transcript.words.push(TranscriptSegment {
            start_ms,
            end_ms,
            text: word.to_string(),
            speaker: phrase.speaker,
        });
        let ends = ends_sentence(word)
            || times
                .get(index + 1)
                .is_none_or(|next| next.0 - end_ms >= SEGMENT_GAP_MS);
        if ends {
            transcript.segments.push(TranscriptSegment {
                start_ms: times[first].0,
                end_ms,
                text: text[cuts[first].start..cut.end].trim().to_string(),
                speaker: phrase.speaker,
            });
            first = index + 1;
        }
    }
}

fn span(offset: Option<f64>, duration: Option<f64>) -> Option<(i64, i64)> {
    let start = offset?;
    Some((start.round() as i64, (start + duration?).round() as i64))
}

/// Where each of `words` sits in `text`, with the punctuation around it, so
/// the ranges cover all of it. `None` when the words don't spell out the
/// text (digits written for number words, say).
fn cut(text: &str, words: &[Word]) -> Option<Vec<std::ops::Range<usize>>> {
    let mut found: Vec<std::ops::Range<usize>> = Vec::with_capacity(words.len());
    let mut cursor = 0;
    for word in words {
        let range = find_ignoring_case(text, cursor, word.text.trim())?;
        // Letters or digits between two words belong to neither of them.
        if text[cursor..range.start].chars().any(char::is_alphanumeric) {
            return None;
        }
        cursor = range.end;
        found.push(range);
    }
    if found.is_empty() || text[cursor..].chars().any(char::is_alphanumeric) {
        return None;
    }
    // Between two words, what follows the last space opens the later one
    // (a quote, an inverted question mark); the rest closes the earlier one.
    let mut starts = Vec::with_capacity(found.len() + 1);
    starts.push(0);
    for pair in found.windows(2) {
        let gap = &text[pair[0].end..pair[1].start];
        let start = gap
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(pair[1].start, |(at, c)| pair[0].end + at + c.len_utf8());
        starts.push(start);
    }
    starts.push(text.len());
    Some(starts.windows(2).map(|pair| pair[0]..pair[1]).collect())
}

fn find_ignoring_case(text: &str, from: usize, needle: &str) -> Option<std::ops::Range<usize>> {
    if needle.is_empty() {
        return None;
    }
    text[from..].char_indices().find_map(|(offset, _)| {
        let start = from + offset;
        let mut rest = text[start..].char_indices();
        let mut end = start;
        for wanted in needle.chars() {
            let (at, found) = rest.next()?;
            if !found.to_lowercase().eq(wanted.to_lowercase()) {
                return None;
            }
            end = start + at + found.len_utf8();
        }
        Some(start..end)
    })
}

#[cfg(test)]
mod tests;
