use super::*;

fn temp_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "hex-video-subtitles-{name}-{}-{}",
        std::process::id(),
        crate::desktop::events::now_ms()
    ));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn the_copy_sits_beside_the_original_and_never_overwrites() {
    let folder = temp_folder("names");
    let video = folder.join("Design sync.mp4");
    std::fs::write(&video, b"").unwrap();
    let first = subtitled_path(&video).unwrap();
    assert_eq!(first, folder.join("Design sync.subtitled.mp4"));
    std::fs::write(&first, b"").unwrap();
    assert_eq!(
        subtitled_path(&video).unwrap(),
        folder.join("Design sync.subtitled (2).mp4")
    );
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn each_container_takes_its_own_subtitle_codec() {
    assert_eq!(codec_for(Path::new("a.MP4")).unwrap(), "mov_text");
    assert_eq!(codec_for(Path::new("a.mov")).unwrap(), "mov_text");
    assert_eq!(codec_for(Path::new("a.mkv")).unwrap(), "srt");
    assert_eq!(codec_for(Path::new("a.webm")).unwrap(), "webvtt");
    let error = codec_for(Path::new("a.avi")).unwrap_err().to_string();
    assert!(error.starts_with("Hex adds subtitles to MP4"), "{error}");
    assert_eq!(language_of("en-US"), Some("eng"));
    assert_eq!(language_of("de"), Some("ger"));
    assert_eq!(language_of("yue"), Some("chi"));
    assert_eq!(language_of(""), None);
}

#[test]
fn every_language_mai_hears_names_its_subtitle_track() {
    let mai = crate::transcription::models::definition(
        crate::transcription::models::TranscriptionModelId::MaiTranscribe,
    );
    let heard = crate::transcription::languages::LANGUAGES
        .iter()
        .map(|(code, _)| *code)
        .filter(|code| *code != "auto" && mai.supports_language(code));
    for language in heard {
        assert!(language_of(language).is_some(), "{language}");
    }
}

/// The subtitle streams `ffprobe` finds in `file`: codec and language.
fn subtitle_streams(ffprobe: &Path, file: &Path) -> Vec<(String, String)> {
    let output = std::process::Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "s"])
        .args(["-show_entries", "stream=codec_name:stream_tags=language"])
        .args(["-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| {
            let (codec, language) = line.split_once(',').unwrap_or((line, ""));
            (codec.to_string(), language.to_string())
        })
        .collect()
}

/// Each container gets its subtitle track, named English, with its picture
/// and sound copied. Runs only where ffmpeg and ffprobe are installed.
#[test]
fn a_soft_subtitle_track_joins_a_copy_of_each_video() {
    let Some(ffmpeg) = ffmpeg_program() else {
        eprintln!("ffmpeg isn't installed; skipped");
        return;
    };
    let ffprobe = ffmpeg.with_file_name(if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    });
    if !ffprobe.is_file() {
        eprintln!("ffprobe isn't installed; skipped");
        return;
    }
    let folder = temp_folder("mux");
    let srt = "1\n00:00:00,000 --> 00:00:00,400\nSpeaker 1: Hello there.\n\n";
    for (fixture, codec) in [
        ("sine-video.mp4", "mov_text"),
        ("sine-video.mkv", "subrip"),
        ("sine-video.webm", "webvtt"),
    ] {
        let video = folder.join(fixture);
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/media")
                .join(fixture),
            &video,
        )
        .unwrap();
        let copy = embed(&video, srt, Some("en-US"))
            .unwrap_or_else(|error| panic!("{fixture}: {error:#}"));
        assert_eq!(
            subtitle_streams(&ffprobe, &copy),
            [(codec.to_string(), "eng".to_string())],
            "{fixture}"
        );
        let streams = |file: &Path| {
            let output = std::process::Command::new(&ffprobe)
                .args(["-v", "error", "-show_entries", "stream=codec_type"])
                .args(["-of", "csv=p=0"])
                .arg(file)
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        assert_eq!(
            streams(&copy).replace("subtitle\n", ""),
            streams(&video),
            "{fixture}: picture and sound copied"
        );
    }
    let _ = std::fs::remove_dir_all(folder);
}
