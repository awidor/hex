use super::*;
use crate::transcription::error::Failure;

/// Windows of 12 s that overlap by 5 s, so a test's recording needs seconds.
const SMALL: Layout = Layout {
    window_ms: 12_000,
    overlap_ms: 5_000,
};

/// One second blocks of a tone loud enough to count as speech, or silence.
fn audio(seconds: usize, loud: bool) -> impl Iterator<Item = Result<Vec<f32>>> {
    (0..seconds).map(move |_| {
        Ok((0..16_000)
            .map(|n| {
                if loud {
                    (n as f32 * 0.07).sin() * 0.3
                } else {
                    0.0
                }
            })
            .collect())
    })
}

/// Who said what when, in recording milliseconds.
type Turn = (i64, i64, &'static str, char);

/// The answer a window would get for `turns`: each turn it hears, cut to the
/// window and in window milliseconds, with speakers numbered the other way
/// round from how they first speak, as nothing makes a request's numbers
/// agree with another's.
fn answer(window: Window, turns: &[Turn]) -> Transcript {
    let (start, end) = (window.start_ms as i64, window.end_ms as i64);
    let heard: Vec<&Turn> = turns
        .iter()
        .filter(|(from, to, _, _)| *to > start && *from < end)
        .collect();
    let mut order: Vec<char> = Vec::new();
    for (_, _, _, who) in &heard {
        if !order.contains(who) {
            order.push(*who);
        }
    }
    let local =
        |who: char| (order.len() - 1 - order.iter().position(|seen| *seen == who).unwrap()) as u16;
    let segments: Vec<TranscriptSegment> = heard
        .iter()
        .map(|(from, to, text, who)| TranscriptSegment {
            start_ms: from.max(&start) - start,
            end_ms: to.min(&end) - start,
            text: (*text).into(),
            speaker: Some(local(*who)),
        })
        .collect();
    Transcript {
        text: segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        words: segments.clone(),
        segments,
        locale: Some("en-US".into()),
    }
}

/// Each segment's text and speaker.
fn said(transcript: &Transcript) -> Vec<(&str, u16)> {
    transcript
        .segments
        .iter()
        .map(|segment| (segment.text.as_str(), segment.speaker.unwrap()))
        .collect()
}

#[test]
fn a_recording_that_fits_is_one_request_with_its_numbers() {
    let turns = [(0, 2_000, "hi", 'A'), (2_000, 4_000, "hello", 'B')];
    let mut sent = Vec::new();

    let transcript = transcribe(audio(5, true), SMALL, None, |window, pcm| {
        sent.push((window, pcm.len()));
        Ok(answer(window, &turns))
    })
    .unwrap();

    assert_eq!(
        sent,
        [(
            Window {
                start_ms: 0,
                end_ms: 5_000
            },
            5 * 32_000
        )]
    );
    assert_eq!(
        said(&transcript),
        [("hi", 0), ("hello", 1)],
        "numbered by first words"
    );
    assert_eq!(transcript.text, "hi hello");
    assert_eq!(transcript.locale.as_deref(), Some("en-US"));
}

#[test]
fn windows_overlap_and_each_voice_keeps_its_number_across_them() {
    // Three voices taking 4 s turns through 54 s, heard in 30 s windows
    // that overlap by 12 s, so every voice speaks in every overlap.
    const NAMES: [&str; 14] = [
        "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9", "t10", "t11", "t12", "t13",
    ];
    let turns: Vec<Turn> = (0..14)
        .map(|n| {
            let start = n as i64 * 4_000;
            (
                start,
                (start + 4_000).min(54_000),
                NAMES[n],
                ['A', 'B', 'C'][n % 3],
            )
        })
        .collect();
    let layout = Layout {
        window_ms: 30_000,
        overlap_ms: 12_000,
    };
    let mut windows = Vec::new();

    let transcript = transcribe(audio(54, true), layout, None, |window, pcm| {
        assert_eq!(pcm.len() as u64, (window.end_ms - window.start_ms) * 32);
        windows.push((window.start_ms, window.end_ms));
        Ok(answer(window, &turns))
    })
    .unwrap();

    assert_eq!(windows, [(0, 30_000), (18_000, 48_000), (36_000, 54_000)]);
    let said = said(&transcript);
    let texts: Vec<&str> = said.iter().map(|(text, _)| *text).collect();
    assert_eq!(texts, NAMES, "each line once, in order");
    for (n, (_, speaker)) in said.iter().enumerate() {
        assert_eq!(
            *speaker,
            said[n % 3].1,
            "{} keeps its voice's number",
            NAMES[n]
        );
    }
    let distinct: std::collections::BTreeSet<u16> = said.iter().map(|(_, who)| *who).collect();
    assert_eq!(
        distinct,
        [0, 1, 2].into(),
        "three voices, numbered without gaps"
    );
    let last = transcript.segments.last().unwrap();
    assert_eq!(
        (last.start_ms, last.end_ms),
        (52_000, 54_000),
        "in recording time"
    );
}

/// MAI numbers voices per request, so a voice silent through an overlap
/// can't be recognised in the next window: it is a new speaker there,
/// never folded into someone who did speak.
#[test]
fn a_voice_silent_through_an_overlap_is_new_rather_than_someone_else() {
    let turns = [
        (0, 6_000, "a1", 'A'),
        (6_000, 12_000, "b1", 'B'),
        (12_000, 14_000, "b2", 'B'),
        (14_000, 19_000, "a2", 'A'),
    ];

    let transcript = transcribe(audio(19, true), SMALL, None, |window, _| {
        Ok(answer(window, &turns))
    })
    .unwrap();

    let said = said(&transcript);
    let speaker = |text: &str| said.iter().find(|(said, _)| *said == text).unwrap().1;
    assert_eq!(speaker("b1"), speaker("b2"));
    assert_ne!(speaker("a2"), speaker("b1"));
    assert_ne!(speaker("a2"), speaker("a1"), "unrecognisable, so new");
}

#[test]
fn audio_without_speech_is_never_sent() {
    let transcript = transcribe(audio(30, false), SMALL, None, |_, _| {
        panic!("silence was sent")
    })
    .unwrap();
    assert!(transcript.segments.is_empty() && transcript.text.is_empty());
}

#[test]
fn a_pass_cut_short_resumes_from_the_windows_it_saved() {
    let folder = std::env::temp_dir().join(format!("hex-long-audio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let saved = Saved {
        folder: &folder,
        name: "system",
    };
    let turns = [(0, 12_000, "one", 'A'), (12_000, 25_000, "two", 'B')];

    let mut sent = 0;
    let failed = transcribe(audio(25, true), SMALL, Some(saved), |window, _| {
        sent += 1;
        if window.start_ms == 14_000 {
            return Err(TranscribeError::new(Failure::Unreachable("offline".into())));
        }
        Ok(answer(window, &turns))
    });
    assert!(failed.is_err());
    assert_eq!(sent, 3);

    let mut resent = Vec::new();
    let transcript = transcribe(audio(25, true), SMALL, Some(saved), |window, _| {
        resent.push(window.start_ms);
        Ok(answer(window, &turns))
    })
    .unwrap();

    assert_eq!(resent, [14_000], "only the window that never answered");
    assert_eq!(
        said(&transcript)
            .iter()
            .map(|(text, _)| *text)
            .collect::<Vec<_>>(),
        ["one", "two"]
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(folder.join("system-0.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "what was said is the owner's alone");
    }
    let _ = std::fs::remove_dir_all(&folder);
}
