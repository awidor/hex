use super::*;
use crate::meeting::MeetingSource;

fn word(start_ms: u64, end_ms: u64, text: &str, speaker: u16) -> TimedWord {
    TimedWord {
        start_ms,
        end_ms,
        text: text.into(),
        source: MeetingSource::System,
        speaker: Some(speaker),
    }
}

/// One line per voice covering every word, as the final pass writes them.
fn lines_of(words: &[TimedWord]) -> Vec<TranscriptEntry> {
    let mut entries: Vec<TranscriptEntry> = Vec::new();
    for word in words {
        match entries.last_mut() {
            Some(entry) if entry.speaker == word.speaker => entry.end_ms = word.end_ms,
            _ => entries.push(TranscriptEntry {
                speaker: word.speaker,
                ..TranscriptEntry::new(word.source, word.start_ms, word.end_ms, "…")
            }),
        }
    }
    entries
}

fn texts(cues: &[Cue]) -> Vec<String> {
    cues.iter().map(|cue| cue.lines.join(" / ")).collect()
}

#[test]
fn cues_break_at_sentence_ends_pauses_speaker_changes_and_seven_seconds() {
    let mut words = vec![
        word(0, 300, "Shall", 0),
        word(300, 600, "we", 0),
        word(600, 1_000, "start?", 0),
        word(1_100, 1_500, "Yes,", 1),
        word(1_500, 1_900, "please.", 1),
        word(2_000, 2_300, "Then", 0),
        word(2_300, 2_600, "go", 0),
        // A pause of 900 ms.
        word(3_500, 3_800, "ahead", 0),
    ];
    // Eight seconds of short words without a stop.
    words.extend((0..16).map(|n| word(5_000 + n * 500, 5_000 + n * 500 + 400, "la", 2)));

    let cues = cues(&lines_of(&words), &words, &Labels::by_track());

    assert_eq!(
        texts(&cues)[..4],
        ["Shall we start?", "Yes, please.", "Then go", "ahead"]
    );
    let long: Vec<&Cue> = cues
        .iter()
        .filter(|cue| cue.lines[0].starts_with("la"))
        .collect();
    assert_eq!(long.len(), 2, "split before 7 s");
    assert!(
        long.iter()
            .all(|cue| cue.end_ms - cue.start_ms <= MAX_CUE_MS)
    );
}

#[test]
fn two_voices_at_once_keep_whole_cues_that_overlap() {
    let mut words = vec![
        word(2_000, 2_400, "Thanks", 0),
        word(2_400, 2_800, "everyone", 0),
        word(3_300, 3_400, "for", 0),
        word(3_400, 4_000, "joining.", 0),
    ];
    let you = |start_ms, end_ms, text: &str| TimedWord {
        source: MeetingSource::Microphone,
        ..word(start_ms, end_ms, text, 1)
    };
    words.extend([you(3_080, 3_400, "Thanks"), you(3_400, 4_180, "everyone.")]);
    let mut entries = lines_of(&words[..4]);
    entries.extend(lines_of(&words[4..]));

    let cues = cues(&entries, &words, &Labels::by_track());

    assert_eq!(
        texts(&cues),
        ["Thanks everyone for joining.", "Thanks everyone."]
    );
    assert!(cues[0].end_ms > cues[1].start_ms, "they overlap: {cues:?}");
}

#[test]
fn a_cue_holds_two_lines_of_42_columns_and_stays_a_second_unless_the_next_starts() {
    let words: Vec<TimedWord> = (0..30)
        .map(|n| word(n * 100, n * 100 + 90, "wordy", 0))
        .collect();
    let cues = cues(&lines_of(&words), &words, &Labels::by_track());
    for cue in &cues {
        assert!(cue.lines.len() <= MAX_LINES, "{cue:?}");
        assert!(
            cue.lines
                .iter()
                .all(|line| line.chars().count() <= MAX_LINE_COLUMNS)
        );
    }
    assert_eq!(
        cues[0].lines,
        [
            "wordy wordy wordy wordy wordy wordy wordy",
            "wordy wordy wordy wordy wordy wordy wordy"
        ]
    );
    assert_eq!(cues[0].end_ms, 1_390, "a second long already");

    let quick = [word(0, 300, "Hi.", 0), word(600, 900, "Bye.", 0)];
    let both = super::cues(&lines_of(&quick), &quick, &Labels::by_track());
    assert_eq!(both[0].end_ms, 600, "short, so held until the next starts");

    let lone = [word(10_000, 10_200, "Yes.", 0)];
    let alone = super::cues(&lines_of(&lone), &lone, &Labels::by_track());
    let cue = &alone[0];
    assert_eq!((cue.start_ms, cue.end_ms), (10_000, 11_000));
}

#[test]
fn wide_text_wraps_at_half_the_columns_without_spaces() {
    let entry = TranscriptEntry::new(
        MeetingSource::System,
        0,
        6_000,
        "今日はリリースの日程について話し合いましょう。来週の火曜日に出荷できます。",
    );
    let cues = cues(std::slice::from_ref(&entry), &[], &Labels::by_track());
    assert!(cues.iter().all(|cue| {
        cue.lines
            .iter()
            .all(|line| columns(line) <= MAX_LINE_COLUMNS)
    }));
    assert!(
        cues.iter()
            .all(|cue| cue.lines.iter().all(|line| !line.contains(' ')))
    );
    assert_eq!(cues[0].lines[0].chars().count(), 21);
}

#[test]
fn without_word_times_a_long_line_shares_its_span_between_cues() {
    let text = "We agreed to move the release to Monday so the payment fix can land first and the login redesign ships with it as planned.";
    let entry = TranscriptEntry::new(MeetingSource::Microphone, 10_000, 20_000, text);
    let cues = cues(std::slice::from_ref(&entry), &[], &Labels::by_track());
    assert_eq!(cues.len(), 2);
    assert_eq!(cues[0].start_ms, 10_000);
    assert_eq!(cues[0].end_ms, cues[1].start_ms);
    assert_eq!(cues[1].end_ms, 20_000);
    assert_eq!(texts(&cues).join(" ").replace(" / ", " "), text);
    assert!(cues.iter().all(|cue| cue.label == Label::You));
}

#[test]
fn a_deleted_line_takes_its_words_with_it() {
    let words = [
        word(0, 400, "Keep", 0),
        word(500, 900, "this.", 0),
        word(2_000, 2_400, "Drop", 1),
    ];
    let entries = lines_of(&words);
    let cues = cues(&entries[..1], &words, &Labels::by_track());
    assert_eq!(texts(&cues), ["Keep this."]);
}

#[test]
fn srt_names_a_speaker_when_it_changes_and_vtt_names_every_cue() {
    let cues = [
        Cue {
            start_ms: 5_500,
            end_ms: 8_000,
            label: Label::Numbered(1),
            lines: vec!["Hello <there> & welcome.".into()],
        },
        Cue {
            start_ms: 8_000,
            end_ms: 9_000,
            label: Label::Numbered(1),
            lines: vec!["Second --> part".into(), "and more".into()],
        },
        Cue {
            start_ms: 3_725_042,
            end_ms: 3_726_042,
            label: Label::You,
            lines: vec!["Yes.".into()],
        },
    ];
    assert_eq!(
        render(&cues, SubtitleFormat::Srt),
        "1\n00:00:05,500 --> 00:00:08,000\nSpeaker 1: Hello <there> & welcome.\n\n\
         2\n00:00:08,000 --> 00:00:09,000\nSecond -> part\nand more\n\n\
         3\n01:02:05,042 --> 01:02:06,042\nYou: Yes.\n\n"
    );
    assert_eq!(
        render(&cues, SubtitleFormat::Vtt),
        "WEBVTT\n\n\
         00:00:05.500 --> 00:00:08.000\n<v Speaker 1>Hello &lt;there&gt; &amp; welcome.\n\n\
         00:00:08.000 --> 00:00:09.000\n<v Speaker 1>Second -&gt; part\nand more\n\n\
         01:02:05.042 --> 01:02:06.042\n<v You>Yes.\n\n"
    );
    assert_eq!(subtitle_time(360_000_000, ','), "100:00:00,000");
    assert_eq!(
        SubtitleFormat::for_path(Path::new("a.VTT")),
        SubtitleFormat::Vtt
    );
    assert_eq!(
        SubtitleFormat::for_path(Path::new("a.srt")),
        SubtitleFormat::Srt
    );
}
