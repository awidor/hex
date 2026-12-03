//! Subtitles into a copy of a video: ffmpeg muxes SubRip cues as a soft
//! subtitle track into `<stem>.subtitled.<ext>` beside the original, copying
//! every picture, sound, and existing subtitle stream unchanged. Nothing is
//! re-encoded, and the original is never touched.
//!
//! ffmpeg is the boring choice: Linux Annotate already runs it as a child,
//! and rewriting an MP4's moov box in Rust is not worth it. It is found on
//! PATH, and on macOS also where Homebrew and MacPorts install it, since an
//! app opened from Finder gets no shell PATH.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use color_eyre::eyre::{Result, WrapErr, eyre};

use super::import::MediaKind;
use super::subtitles::{SubtitleFormat, render_meeting};

/// Copying streams is bounded by the disk, so even a long recording muxes
/// in well under this.
const MUX_DEADLINE: Duration = Duration::from_secs(30 * 60);
/// The end of ffmpeg's error output kept for the message.
const MAX_ERROR_BYTES: usize = 4 * 1024;
#[cfg(target_os = "macos")]
const EXTRA_DIRECTORIES: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];
#[cfg(not(target_os = "macos"))]
const EXTRA_DIRECTORIES: &[&str] = &[];

/// Finished meeting `id`'s subtitles muxed into a copy of the video it was
/// imported from ("Add subtitles to video"); answers the copy's path.
pub fn embed_in_meeting_video(id: &str) -> Result<PathBuf> {
    let root = super::root()?;
    let meeting = super::query::Library::new(&root).meeting(id)?;
    let Some(media) = meeting
        .manifest
        .source_media
        .as_ref()
        .filter(|media| media.kind == MediaKind::Video)
    else {
        return Err(eyre!("this meeting wasn't imported from a video"));
    };
    if !media.path.is_file() {
        return Err(eyre!(
            "{} is no longer there; subtitles go into a copy of the original",
            media.path.display()
        ));
    }
    let srt = render_meeting(
        &root.join(&meeting.id),
        &meeting.entries,
        &meeting.manifest.labels(),
        SubtitleFormat::Srt,
    );
    let copy = embed(&media.path, &srt, meeting.manifest.locale.as_deref())?;
    tracing::info!(meeting = id, "added subtitles to a copy of the video");
    Ok(copy)
}

/// Muxes `srt` into a copy of `video` as a soft subtitle track named for
/// `locale`'s language (`en-US` → `en`, which ffmpeg writes as ISO 639-2),
/// beside the original; never overwrites. Answers the copy's path.
pub fn embed(video: &Path, srt: &str, locale: Option<&str>) -> Result<PathBuf> {
    let codec = codec_for(video)?;
    let ffmpeg = ffmpeg_program().ok_or_else(|| {
        eyre!(
            "ffmpeg isn't installed; install it (brew install ffmpeg, or your \
             distribution's ffmpeg package) to add subtitles to a video, or save the \
             subtitles as a file instead"
        )
    })?;
    let output = subtitled_path(video)?;
    let mut command = crate::desktop::background_process::command(ffmpeg);
    command
        .args(["-hide_banner", "-loglevel", "error", "-n", "-i"])
        .arg(video)
        .args(["-f", "srt", "-i", "pipe:0"])
        .args([
            "-map", "0:v?", "-map", "0:a?", "-map", "1:0", "-map", "0:s?",
        ]);
    if codec == "srt" {
        // Matroska keeps its attachments, such as fonts for its other tracks.
        command.args(["-map", "0:t?"]);
    }
    command.args(["-c", "copy", "-c:s:0", codec]);
    if let Some(language) = locale.and_then(language_of) {
        command
            .arg("-metadata:s:s:0")
            .arg(format!("language={language}"));
    }
    command
        .arg(&output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().wrap_err("could not start ffmpeg")?;
    let result = finish(&mut child, srt.as_bytes());
    if result.is_err() {
        let _ = std::fs::remove_file(&output);
    }
    result.map(|()| output)
}

/// Feeds the cues, then waits for ffmpeg: killed once Hex is quitting or the
/// deadline passes.
fn finish(child: &mut Child, srt: &[u8]) -> Result<()> {
    if let Some(mut stdin) = child.stdin.take() {
        // A closed pipe means ffmpeg already failed; its exit says why.
        let _ = stdin.write_all(srt);
    }
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(stderr) = stderr.as_mut() {
            let _ = stderr.read_to_end(&mut text);
        }
        let start = text.len().saturating_sub(MAX_ERROR_BYTES);
        String::from_utf8_lossy(&text[start..]).trim().to_string()
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if crate::desktop::process_exit::quitting() || started.elapsed() > MUX_DEADLINE {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if crate::desktop::process_exit::quitting() {
                eyre!("Hex is quitting; the subtitled copy was not finished")
            } else {
                eyre!("ffmpeg took too long to add the subtitles")
            });
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let errors = reader.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    let last = errors.lines().last().unwrap_or("no error output");
    Err(eyre!("ffmpeg could not add the subtitles: {last}"))
}

/// The subtitle codec each container takes, by extension.
fn codec_for(video: &Path) -> Result<&'static str> {
    let extension = video
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "mp4" | "m4v" | "mov" | "3gp" => Ok("mov_text"),
        "mkv" => Ok("srt"),
        "webm" => Ok("webvtt"),
        _ => Err(eyre!(
            "Hex adds subtitles to MP4, MOV, M4V, MKV, and WebM videos; save the \
             subtitles as a file for {}",
            video.display()
        )),
    }
}

/// `<stem>.subtitled.<ext>` beside `video`, or `<stem>.subtitled (2).<ext>`
/// and so on when that exists.
fn subtitled_path(video: &Path) -> Result<PathBuf> {
    let stem = video
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".into());
    let extension = video
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = video.parent().unwrap_or_else(|| Path::new("."));
    (1..100)
        .map(|number| {
            let suffix = if number == 1 {
                String::new()
            } else {
                format!(" ({number})")
            };
            folder.join(format!("{stem}.subtitled{suffix}.{extension}"))
        })
        .find(|path| !path.exists())
        .ok_or_else(|| eyre!("too many subtitled copies of {} already", video.display()))
}

/// MAI's languages as ISO 639-2/B, the code Matroska stores; ffmpeg turns
/// it into MP4's 639-2/T itself, but leaves a two-letter code out.
/// Cantonese has no code of its own there, so it is Chinese.
const ISO_639_2: &[(&str, &str)] = &[
    ("af", "afr"),
    ("ar", "ara"),
    ("as", "asm"),
    ("az", "aze"),
    ("bg", "bul"),
    ("bn", "ben"),
    ("bs", "bos"),
    ("ca", "cat"),
    ("cs", "cze"),
    ("cy", "wel"),
    ("da", "dan"),
    ("de", "ger"),
    ("el", "gre"),
    ("en", "eng"),
    ("es", "spa"),
    ("et", "est"),
    ("fa", "per"),
    ("fi", "fin"),
    ("fil", "fil"),
    ("fr", "fre"),
    ("gl", "glg"),
    ("gu", "guj"),
    ("he", "heb"),
    ("hi", "hin"),
    ("hr", "hrv"),
    ("hu", "hun"),
    ("hy", "arm"),
    ("id", "ind"),
    ("is", "ice"),
    ("it", "ita"),
    ("ja", "jpn"),
    ("jv", "jav"),
    ("kk", "kaz"),
    ("kn", "kan"),
    ("ko", "kor"),
    ("lt", "lit"),
    ("lv", "lav"),
    ("mk", "mac"),
    ("ml", "mal"),
    ("mr", "mar"),
    ("ms", "may"),
    ("my", "bur"),
    ("nb", "nob"),
    ("ne", "nep"),
    ("nl", "dut"),
    ("no", "nor"),
    ("or", "ori"),
    ("pa", "pan"),
    ("pl", "pol"),
    ("pt", "por"),
    ("ro", "rum"),
    ("ru", "rus"),
    ("sk", "slo"),
    ("sl", "slv"),
    ("sr", "srp"),
    ("sv", "swe"),
    ("sw", "swa"),
    ("ta", "tam"),
    ("te", "tel"),
    ("th", "tha"),
    ("tr", "tur"),
    ("uk", "ukr"),
    ("ur", "urd"),
    ("vi", "vie"),
    ("yue", "chi"),
    ("zh", "chi"),
];

/// `en-US` → `eng`, for the subtitle track's language.
fn language_of(locale: &str) -> Option<&'static str> {
    let language = locale.split(['-', '_']).next()?.to_ascii_lowercase();
    ISO_639_2
        .iter()
        .find(|(code, _)| *code == language)
        .map(|(_, iso)| *iso)
}

/// Where ffmpeg is: on PATH, else (macOS) where package managers install it.
fn ffmpeg_program() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(EXTRA_DIRECTORIES.iter().map(PathBuf::from))
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests;
