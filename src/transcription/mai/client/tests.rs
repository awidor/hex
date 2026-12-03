use super::*;
use crate::transcription::http::pcm_s16le;
use crate::transcription::test_server::{agent, serve};

/// An answer in the shape Microsoft documents: words without the
/// punctuation and capitals of the phrase's text.
const HELLO: &str = r#"{
    "durationMilliseconds": 2000,
    "combinedPhrases": [{"text": "Hello there. How are you?"}],
    "phrases": [{
        "offsetMilliseconds": 100,
        "durationMilliseconds": 1900,
        "text": "Hello there. How are you?",
        "locale": "en",
        "words": [
            {"text": "hello", "offsetMilliseconds": 100, "durationMilliseconds": 320},
            {"text": "there", "offsetMilliseconds": 500, "durationMilliseconds": 400},
            {"text": "how", "offsetMilliseconds": 1300, "durationMilliseconds": 150},
            {"text": "are", "offsetMilliseconds": 1500, "durationMilliseconds": 120},
            {"text": "you", "offsetMilliseconds": 1700, "durationMilliseconds": 300}
        ]
    }]
}"#;

fn clip<'a>(pcm: &'a [u8], phrases: &'a [String]) -> Clip<'a> {
    Clip {
        pcm,
        locale: Some("en"),
        phrases,
        word_times: true,
        clean: true,
        diarize: None,
    }
}

fn wav(samples: &[f32]) -> Vec<u8> {
    let mut file = Vec::new();
    write_wav(&mut file, &pcm_s16le(samples));
    file
}

fn spans(segments: &[TranscriptSegment]) -> Vec<(i64, i64, &str)> {
    segments
        .iter()
        .map(|segment| (segment.start_ms, segment.end_ms, segment.text.as_str()))
        .collect()
}

#[test]
fn a_clip_is_uploaded_as_a_wav_with_its_definition() {
    let (base, server) = serve(vec![(200, HELLO.into())]);
    let pcm = pcm_s16le(&[0.5f32; 3_200]);
    let phrases = vec!["Hex".to_string()];

    let transcript = transcribe(&agent(), &base, "az_key", &clip(&pcm, &phrases), None).unwrap();

    assert_eq!(transcript.text, "Hello there. How are you?");
    let received = server.join().unwrap();
    let request = &received[0];
    assert!(request.head.starts_with(
        "POST /speechtotext/transcriptions:transcribe?api-version=2025-10-15 HTTP/1.1"
    ));
    assert_eq!(
        request.header("Ocp-Apim-Subscription-Key").as_deref(),
        Some("az_key")
    );
    assert!(request.header("xi-api-key").is_none());
    let definition: serde_json::Value =
        serde_json::from_str(&request.field("definition").unwrap()).unwrap();
    assert_eq!(
        definition,
        serde_json::json!({
            "enhancedMode": {
                "enabled": true,
                "model": "MAI-Transcribe-2.5",
                "modelOptions": {"transcribeStyle": "clean", "timestamps": "word"},
            },
            "profanityFilterMode": "None",
            "locales": ["en"],
            "phraseList": {"phrases": ["Hex"]},
        })
    );
    let file = request.file();
    let mut wav = hound::WavReader::new(std::io::Cursor::new(file)).unwrap();
    assert_eq!(wav.spec().sample_rate, 16_000);
    assert_eq!(wav.spec().channels, 1);
    assert_eq!(wav.spec().bits_per_sample, 16);
    let sent: Vec<i16> = wav.samples::<i16>().map(Result::unwrap).collect();
    assert_eq!(sent, vec![16_384; 3_200]);
}

#[test]
fn defaults_send_no_locale_or_phrases_and_ask_for_no_times() {
    let definition = definition(&Clip {
        pcm: &[],
        locale: None,
        phrases: &[],
        word_times: false,
        clean: false,
        diarize: None,
    });
    assert!(definition.get("locales").is_none());
    assert!(definition.get("phraseList").is_none());
    assert!(definition.get("diarization").is_none());
    assert_eq!(
        definition["enhancedMode"]["modelOptions"],
        serde_json::json!({"transcribeStyle": "verbatim", "timestamps": "none"})
    );
}

/// A diarized answer in the shape Azure gave on 2026-12-03: a speaker on
/// each phrase, none on its words.
const DIARIZED: &str = r#"{
    "durationMilliseconds": 6000,
    "combinedPhrases": [{"text": "Shall we start? Yes. Bonjour."}],
    "phrases": [
        {"offsetMilliseconds": 100, "durationMilliseconds": 900, "text": "Shall we start?",
         "speaker": 0, "locale": "en-US", "words": [
            {"text": "Shall", "offsetMilliseconds": 100, "durationMilliseconds": 200},
            {"text": "we", "offsetMilliseconds": 350, "durationMilliseconds": 150},
            {"text": "start", "offsetMilliseconds": 550, "durationMilliseconds": 450}]},
        {"offsetMilliseconds": 1500, "durationMilliseconds": 400, "text": "Yes.",
         "speaker": 1, "locale": "en-US", "words": [
            {"text": "Yes", "offsetMilliseconds": 1500, "durationMilliseconds": 400}]},
        {"offsetMilliseconds": 2500, "durationMilliseconds": 500, "text": "Bonjour.",
         "speaker": 1, "locale": "fr-FR", "words": [
            {"text": "Bonjour", "offsetMilliseconds": 2500, "durationMilliseconds": 500}]}
    ]
}"#;

#[test]
fn a_diarized_request_asks_for_speakers_and_each_phrase_keeps_its_own() {
    let (base, server) = serve(vec![(200, DIARIZED.into())]);
    let pcm = pcm_s16le(&[0.0f32; 16_000]);
    let clip = Clip {
        diarize: Some(Diarize {
            max_speakers: Some(80),
        }),
        ..clip(&pcm, &[])
    };

    let transcript = transcribe(&agent(), &base, "az", &clip, None).unwrap();

    let received = server.join().unwrap();
    let definition: serde_json::Value =
        serde_json::from_str(&received[0].field("definition").unwrap()).unwrap();
    assert_eq!(
        definition["diarization"],
        serde_json::json!({"enabled": true, "maxSpeakers": 35}),
        "MAI takes at most 35 speakers"
    );
    let said = |spans: &[TranscriptSegment]| {
        spans
            .iter()
            .map(|span| (span.text.clone(), span.speaker))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        said(&transcript.segments),
        [
            ("Shall we start?".to_string(), Some(0)),
            ("Yes.".to_string(), Some(1)),
            ("Bonjour.".to_string(), Some(1)),
        ]
    );
    assert_eq!(
        said(&transcript.words)[..3],
        [
            ("Shall".to_string(), Some(0)),
            ("we".to_string(), Some(0)),
            ("start?".to_string(), Some(0)),
        ]
    );
    assert_eq!(
        transcript.locale.as_deref(),
        Some("en-US"),
        "by speaking time"
    );
}

#[test]
fn an_undiarized_answer_names_no_speaker() {
    let transcript = parse(HELLO).unwrap();
    assert!(
        transcript
            .segments
            .iter()
            .chain(&transcript.words)
            .all(|span| span.speaker.is_none())
    );
}

#[test]
fn phrases_skip_terms_azure_would_refuse_and_stop_at_its_limit() {
    let mut terms = vec![
        " Hex ".to_string(),
        String::new(),
        "x".repeat(51),
        "é".repeat(50),
    ];
    terms.extend((0..MAX_PHRASES).map(|n| format!("term {n}")));
    let sent: Vec<&str> = phrases(&terms).collect();
    assert_eq!(sent.len(), MAX_PHRASES);
    assert_eq!(sent[..3], ["Hex", &"é".repeat(50), "term 0"]);
}

#[test]
fn a_clip_shorter_than_100ms_is_padded_with_silence() {
    let file = wav(&[0.25; 400]);
    let mut reader = hound::WavReader::new(std::io::Cursor::new(file)).unwrap();
    let sent: Vec<i16> = reader.samples::<i16>().map(Result::unwrap).collect();
    assert_eq!(sent.len(), MIN_SAMPLES);
    assert!(sent[400..].iter().all(|sample| *sample == 0));
}

#[test]
fn words_take_their_punctuation_from_the_text_and_form_sentences() {
    let transcript = parse(HELLO).unwrap();

    assert_eq!(
        spans(&transcript.words),
        [
            (100, 420, "Hello"),
            (500, 900, "there."),
            (1_300, 1_450, "How"),
            (1_500, 1_620, "are"),
            (1_700, 2_000, "you?"),
        ]
    );
    assert_eq!(
        spans(&transcript.segments),
        [(100, 900, "Hello there."), (1_300, 2_000, "How are you?")]
    );
}

#[test]
fn text_without_spaces_keeps_its_punctuation_and_gains_none() {
    let transcript = parse(
        r#"{"combinedPhrases":[{"text":"你好。再见"}],"phrases":[{
            "offsetMilliseconds":0,"durationMilliseconds":900,"text":"你好。再见","words":[
            {"text":"你","offsetMilliseconds":0,"durationMilliseconds":100},
            {"text":"好","offsetMilliseconds":100,"durationMilliseconds":100},
            {"text":"再","offsetMilliseconds":300,"durationMilliseconds":100},
            {"text":"见","offsetMilliseconds":400,"durationMilliseconds":100}]}]}"#,
    )
    .unwrap();

    let words: Vec<&str> = transcript
        .words
        .iter()
        .map(|word| word.text.as_str())
        .collect();
    assert_eq!(words, ["你", "好。", "再", "见"]);
    assert_eq!(
        spans(&transcript.segments),
        [(0, 200, "你好。"), (300, 500, "再见")]
    );
}

#[test]
fn opening_marks_stay_with_the_word_they_open() {
    let transcript = parse(
        r#"{"combinedPhrases":[{"text":"Dijo «hola». ¿Qué?"}],"phrases":[{
            "text":"Dijo «hola». ¿Qué?","words":[
            {"text":"dijo","offsetMilliseconds":0,"durationMilliseconds":100},
            {"text":"hola","offsetMilliseconds":100,"durationMilliseconds":100},
            {"text":"qué","offsetMilliseconds":200,"durationMilliseconds":100}]}]}"#,
    )
    .unwrap();

    let words: Vec<&str> = transcript
        .words
        .iter()
        .map(|word| word.text.as_str())
        .collect();
    assert_eq!(words, ["Dijo", "«hola».", "¿Qué?"]);
}

#[test]
fn words_that_do_not_spell_the_text_give_way_to_the_whole_phrase() {
    // Digits written for number words, and a word MAI left out of the list.
    for words in [
        r#"[{"text":"twenty","offsetMilliseconds":0,"durationMilliseconds":100},
            {"text":"five","offsetMilliseconds":100,"durationMilliseconds":100}]"#,
        r#"[{"text":"25","offsetMilliseconds":0,"durationMilliseconds":100}]"#,
    ] {
        let body = format!(
            r#"{{"combinedPhrases":[{{"text":"25 apples."}}],"phrases":[{{
                "offsetMilliseconds":0,"durationMilliseconds":800,
                "text":"25 apples.","words":{words}}}]}}"#
        );
        let transcript = parse(&body).unwrap();
        assert_eq!(spans(&transcript.words), [(0, 800, "25 apples.")]);
        assert_eq!(spans(&transcript.segments), [(0, 800, "25 apples.")]);
    }
}

#[test]
fn a_long_pause_ends_a_segment_without_punctuation() {
    let transcript = parse(
        r#"{"combinedPhrases":[{"text":"one two"}],"phrases":[{"text":"one two","words":[
            {"text":"one","offsetMilliseconds":0,"durationMilliseconds":300},
            {"text":"two","offsetMilliseconds":1500,"durationMilliseconds":300}]}]}"#,
    )
    .unwrap();

    assert_eq!(
        spans(&transcript.segments),
        [(0, 300, "one"), (1_500, 1_800, "two")]
    );
}

#[test]
fn silence_is_an_empty_transcript() {
    let transcript =
        parse(r#"{"durationMilliseconds":500,"combinedPhrases":[],"phrases":[]}"#).unwrap();
    assert!(transcript.text.is_empty() && transcript.words.is_empty());
}

#[test]
fn an_answer_that_is_not_a_transcript_is_malformed() {
    for body in ["<html>gateway</html>", "{}", r#"{"message":"ok"}"#] {
        let error = parse(body).unwrap_err();
        assert!(matches!(error.failure, Failure::Malformed(_)), "{body}");
        assert!(!error.to_string().contains("gateway"));
    }
}

#[test]
fn a_server_failure_is_retried_once() {
    let (base, server) = serve(vec![(503, "busy".into()), (200, HELLO.into())]);
    let pcm = pcm_s16le(&[0.0f32; 16_000]);

    let transcript = transcribe(&agent(), &base, "az", &clip(&pcm, &[]), None).unwrap();

    assert_eq!(transcript.text, "Hello there. How are you?");
    assert_eq!(server.join().unwrap().len(), 2);
}

#[test]
fn a_refused_key_fails_at_once() {
    let (base, server) = serve(vec![(
        401,
        r#"{"error":{"code":"401","message":"Access denied"}}"#.into(),
    )]);
    let pcm = pcm_s16le(&[0.0f32; 16_000]);

    let error = transcribe(&agent(), &base, "az_bad", &clip(&pcm, &[]), None).unwrap_err();

    assert_eq!(error, TranscribeError::new(Failure::InvalidKey));
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn a_key_is_checked_without_audio() {
    let (base, server) = serve(vec![(
        400,
        r#"{"code":"InvalidRequest","message":"No audio file."}"#.into(),
    )]);

    check_key(&agent(), &base, "az_ok").unwrap();

    let received = server.join().unwrap();
    assert!(received[0].field("definition").is_some());
    assert!(
        !String::from_utf8_lossy(&received[0].body).contains("name=\"audio\""),
        "no audio is sent"
    );

    let (base, server) = serve(vec![(404, r#"{"statusCode":404,"message":"nope"}"#.into())]);
    assert_eq!(
        check_key(&agent(), &base, "az_ok").unwrap_err().failure,
        Failure::NotFound("nope".into())
    );
    server.join().unwrap();
}
