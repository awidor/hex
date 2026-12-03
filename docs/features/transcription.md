# Transcription (MAI-Transcribe-2.5 on Azure)

Every transcript comes from Microsoft's MAI-Transcribe-2.5 on the person's own
Azure resource (`mai_transcribe`, the only model). Audio leaves the computer
for that resource on every dictation, meeting chunk, Annotate narration,
History "Transcribe again", local-API request, `hex transcribe`, and
`hex model transcribe`. Nothing is transcribed on this computer, and nothing
is transcribed without a network connection, the resource's API key, and its
endpoint. There is nothing to download or install; what a person chooses is
the language.

ElevenLabs Scribe, which this fork used before, was removed in 2026-12
(`docs/plans/meetings-speakers-and-video.md`, phase 1). A saved
`elevenlabs.key` is left on disk and never read; a settings file that names
`scribe_v3` loads as MAI-Transcribe with its language (Auto when MAI can't be
told it), and its `scribe` choices move to `transcript` once
(`scribe-removed` migration).

The owner uses Hex with MAI-Transcribe-2.5 on a real Azure resource (reported
2026-12-03). The key check, batch requests, diarization, and the phrase-list
limits were probed against that resource on 2026-12-03
([Verified Against Azure](#verified-against-azure)); the live protocol, a
dictation in the app after the Scribe removal, and every OS but macOS's
command line were not.

## How To Get To It

```ts
Transcription                                    // one model; every OS
├── Azure endpoint and live deployment           // transcribe.endpoint
│   ├── Settings › General › Transcription › Azure endpoint, Live deployment
│   ├── First run -> the onboarding's key step (endpoint and key)
│   ├── hex settings set mai.endpoint | mai.streaming_deployment
│   └── AZURE_SPEECH_ENDPOINT (overrides the saved endpoint)
├── API key                                      // transcribe.key
│   ├── Settings › General › Transcription › Azure API key
│   ├── First run -> the onboarding's key step
│   ├── hex key set | status | clear | check
│   └── AZURE_SPEECH_API_KEY (overrides the saved key)
├── Language                                     // transcribe.language
│   ├── Settings › General › Transcription › Language
│   ├── hex model use mai_transcribe --language <code|auto>
│   └── Labs: keyboard language, the app in front, and the model-switch
│       shortcut change it
├── Final text: Batch | Live                     // transcribe.final-text
├── Leave out filler words                       // transcribe.settings
├── Vocabulary as a phrase list                  // transcribe.phrases
│   └── General › Vocabulary + Labs › Vocabulary biasing
├── hex model list | status | check              // the model, the key, where audio goes
├── hex transcribe <file>                        // transcribe.files: a saved recording, any length
└── hex model transcribe <wav>                   // transcribe.failed-clips: retry a kept clip
```

The behavior IDs `transcribe.mai`, `transcribe.mai-key`,
`transcribe.mai-endpoint`, `transcribe.mai-batch`, and `transcribe.mai-live`
of the two-service map are now `transcribe.key`, `transcribe.endpoint`,
`transcribe.batch`, and `transcribe.live`; `transcribe.keyterms` is
`transcribe.phrases`.

## Sub-features

### API Key And Endpoint

```ts
The key audio is sent with                       // transcribe.key
├── Read for every request and every live session
│   ├── AZURE_SPEECH_API_KEY set and usable -> it wins over the saved key
│   ├── Else the saved file
│   └── Trimmed; empty, over 512 characters, or not printable ASCII -> not a key
├── Saved file -> azure-speech.key in Hex's data folder (the folder that holds
│   settings.json; ~/.local/share/hex on Linux)
│   ├── Unix: created 0600, staged and renamed into place
│   └── Windows: inherits the per-user data folder's ACL
├── Never written to settings.json, never logged, never part of an error or reply
├── Shown only as ••••abcd, its last four characters (8 characters or fewer -> ••••)
├── Settings › General › Transcription › Azure API key
│   ├── Status -> "Not set. Dictation won't work until you add one" (danger),
│   │   "••••abcd saved in Hex", or "From the AZURE_SPEECH_API_KEY environment variable"
│   ├── Secure field + Save (or Return) -> saves, replacing any saved key,
│   │   empties the field, then checks it
│   ├── Test key -> checks the typed key, else the key in use, at the saved
│   │   endpoint -> "Checking…", then "Key works" or the reason
│   ├── Remove -> only while a saved key is the one in use
│   ├── Key from the environment -> Test key only; no field, Save, or Remove
│   ├── Under the row: "Audio you dictate is sent to Microsoft for
│   │   transcription" and Get API key ↗ -> the Azure portal's form for a
│   │   Microsoft Foundry resource
│   │   (https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry);
│   │   the resource's Keys and Endpoint page then holds the key and endpoint
│   └── A key set or removed outside the window shows within about a second
├── First run -> the onboarding opens on the key step, "Connect Azure"
│   ├── An endpoint field (its placeholder names a saved endpoint) and a key
│   │   field; Get API key ↗ under them -> the same portal form
│   ├── Continue (enabled once a key is typed and an endpoint is typed or
│   │   saved) -> saves a typed endpoint when Hex can send to it (else says
│   │   why and stops), checks the typed key there off the UI thread, and
│   │   saves the key only once Azure accepts it
│   ├── Skip for now -> setup finishes without a key; the practice is passed over
│   └── A key and endpoint already set pass the step
├── hex key set [KEY | -] -> saves for this user
│   ├── No KEY, or `-` -> standard input: a prompt with echo off at a Unix
│   │   terminal (Windows consoles echo; the prompt says so), after a line
│   │   naming where to get a key, or a pipe or file read up to 4096 bytes
│   ├── Empty -> invalid-value; text that cannot be a header -> failed
│   └── Reply names only the last four characters, and says when
│       AZURE_SPEECH_API_KEY overrides the saved key
├── hex key status [--json] -> set or not, source, last four characters, key file path
├── hex key clear -> removes the saved key; a key in the environment is left alone
└── hex key check, hex model check, Test key -> the request's definition alone,
    │   POSTed to the batch endpoint with the key
    ├── Sends no audio and spends no quota
    ├── 400 "Audio data must be provided" (observed), or 2xx, 415, 422 ->
    │   accepted: Azure checks the key before the request's fields
    ├── No key -> api-key-missing; no endpoint -> endpoint-missing; both
    │   before any request
    ├── 401 -> api-key-invalid (observed); 403 -> no access to the resource;
    │   404 -> endpoint-not-found
    ├── Quota, rate limit, 5xx, unreachable (15 s limit) -> failed, with the cause
    └── CLI exits 1 on every failure

The resource requests go to                      // transcribe.endpoint
├── settings.json `mai.endpoint`; AZURE_SPEECH_ENDPOINT wins over it
├── Takes a resource name (hex-sweden), or its endpoint on
│   cognitiveservices.azure.com, services.ai.azure.com, or openai.azure.com
│   -> batch https://<name>.cognitiveservices.azure.com and live
│   wss://<name>.services.ai.azure.com
├── A regional endpoint (<region>.api.cognitive.microsoft.com) -> batch only;
│   no live sessions
├── Any other https host is used as it is (custom domain, sovereign cloud)
├── Only https (http and ws only on loopback, for tests): the key travels in
│   a header; no user name or password in the address
├── Settings › Azure endpoint, the first run, and hex settings set
│   mai.endpoint refuse an address Hex can't send to, and say why
├── mai.streaming_deployment -> the resource's deployment of
│   MAI-Transcribe-2-Streaming; empty means that name
└── The resource should be in Sweden Central or Southeast Asia, the regions
    that serve both the batch and the live model

Without a key or endpoint                        // transcribe.key-gate
├── The listener does not start; its status is "API key required"
│   (window, tray, hex status); Settings says "Hex can't dictate until an
│   Azure API key and endpoint are set"
│   └── It starts by itself once both are set (asked for again on the
│       host's refresh; a key's presence is remembered for 1 s)
├── Meetings: recording, importing, and finishing a pending transcript are
│   refused with the missing-key message
├── hex model transcribe -> api-key-missing before anything is uploaded
├── Local API /transcriptions and /streams -> 409 api-key-missing at the
│   request's headers, before any audio is uploaded
├── No live session opens and the connection is not warmed
└── Any other request fails with "no Azure API key is set (Settings ›
    General, or `hex key set`)" or "no Azure endpoint is set"; a dictation's
    clip is kept (transcribe.failed-clips)
```

On Linux the saved key file (`hex key set`, or Settings) and the saved
endpoint are the dependable way to set them. Hex normally runs as a systemd
user service (`hex.service`) whose desktop environment is a fixed list of
variables (`SESSION_KEYS` and `INHERITED_KEYS` in
[linux/service.rs](../../src/linux/service.rs)), so an `AZURE_SPEECH_API_KEY`
or `AZURE_SPEECH_ENDPOINT` exported in a shell reaches commands run in that
shell (`hex model transcribe`, `hex key check`, a foreground `hex dictate`)
but not the background service, unless it is added to the unit's own
environment (`systemctl --user edit hex.service`).

Source: [transcription/api_key.rs](../../src/transcription/api_key.rs)
(`AZURE`, `KeyStore::current`, `is_set`, `save`, `clear`, `redacted`),
[transcription/mai.rs](../../src/transcription/mai.rs) (`MaiSettings`,
`endpoint_for`, `check_key_at`, `SERVICE`, `KEY_PAGE`),
[transcription/mai/endpoint.rs](../../src/transcription/mai/endpoint.rs)
(`parse`), [control/cli/key.rs](../../src/control/cli/key.rs),
[rune_ui/api_key.rs](../../src/rune_ui/api_key.rs) (`check_and_save`,
`save_endpoint`),
[rune_ui/general/transcription.rs](../../src/rune_ui/general/transcription.rs)
(`endpoint_rows`, `key_rows`, `deployment_row`),
[rune_ui/onboarding_kit/first_run.rs](../../src/rune_ui/onboarding_kit/first_run.rs)
(`key_page`),
[rune_ui/onboarding_kit/live.rs](../../src/rune_ui/onboarding_kit/live.rs)
(`continue_key`, `skip_key`), and
[desktop/onboarding.rs](../../src/desktop/onboarding.rs). The gate is
`transcription::models::is_ready` in
[transcription/models.rs](../../src/transcription/models.rs), asked by
`start` and `refresh` in [linux/app.rs](../../src/linux/app.rs) and
[windows/app.rs](../../src/windows/app.rs), by `setup_ready` in
[macos_rune/runtime.rs](../../src/macos_rune/runtime.rs), by
`require_api_key` in [meeting.rs](../../src/meeting.rs), and by `KeyGate` in
[local_api/key.rs](../../src/local_api/key.rs).

Checks: `the_environment_wins_over_the_saved_key`,
`a_saved_key_is_readable_by_its_owner_only_and_can_be_cleared`,
`text_that_cannot_be_a_header_is_not_a_key`, and
`a_key_is_only_ever_shown_by_its_tail` in api_key.rs (temporary folders);
`a_key_is_checked_without_audio` in mai/client/tests.rs (fake server on
loopback); `every_way_of_naming_a_resource_gives_the_same_addresses`,
`a_regional_endpoint_has_no_live_sessions`, `another_host_is_used_as_it_is`,
and `the_key_is_never_sent_unencrypted_to_another_computer` in
mai/endpoint.rs; `an_endpoint_is_missing_usable_or_refused_with_why` in
mai.rs; `the_key_commands_are_set_status_clear_and_check`,
`set_reads_standard_input_unless_given_a_key`,
`set_refuses_an_empty_or_unreadable_key_without_echoing_anything`,
`a_check_without_a_key_fails_before_asking_the_service`,
`a_check_reports_what_the_service_said_and_never_the_key`,
`status_names_no_key_in_tests_and_never_carries_one`, and
`a_saved_keys_commands_say_when_the_environment_overrides_it` in
control/cli/key.rs; `a_saved_key_shows_only_its_tail_and_empties_the_field`,
`testing_with_no_key_says_so_without_asking_the_service`,
`a_key_is_checked_only_at_a_saved_endpoint`,
`the_first_runs_endpoint_and_key_are_saved_only_once_they_pass`,
`only_an_endpoint_hex_can_send_to_is_saved`, and
`only_a_saved_key_can_be_removed` in rune_ui/api_key.rs (a fixture window; no
key is read, saved, or checked);
`an_azure_endpoint_is_saved_only_when_hex_can_send_to_it` in
control/settings.rs; `dictation_setup_requires_permissions_and_an_api_key`
and `skipping_the_key_finishes_setup_and_passes_over_the_practice` in
desktop/onboarding.rs;
`transcribing_here_without_a_key_is_refused_before_any_upload` in
[control/cli/transcribe.rs](../../src/control/cli/transcribe.rs);
`a_request_without_a_key_is_told_how_to_set_one` in local_api/key.rs. Unit
tests never read this computer's key or endpoint: `KeyStore::current` and
`mai::environment_endpoint` answer none under test. Not observed: the
listener starting by itself after a key is set in a running Hex, and the
first run's endpoint field in a running window.

### What Is Sent Where

```ts
Whole clip -> MAI-Transcribe-2.5                 // transcribe.batch
├── POST <endpoint>/speechtotext/transcriptions:transcribe?api-version=2025-10-15,
│   header Ocp-Apim-Subscription-Key
├── multipart/form-data
│   ├── definition -> enhancedMode MAI-Transcribe-2.5; transcribeStyle clean
│   │   (Leave out filler words on) or verbatim; timestamps word only for
│   │   callers that need word times (meetings, Annotate, the local API with
│   │   timestamps), else none; profanityFilterMode None; locales [<code>]
│   │   unless Auto (Norwegian is sent as nb); phraseList from the
│   │   vocabulary (transcribe.phrases)
│   └── audio -> the clip as a 16 kHz mono 16-bit WAV built in memory,
│       padded with silence to 100 ms; nothing is written to disk
├── Limits: 8 s to connect; 30 s plus the clip's own length per attempt;
│   a 16 MiB answer
├── Answer -> combinedPhrases' text; words take their punctuation and
│   capitals from the phrase text, and words that don't spell it give way
│   to the whole phrase; segments are Hex's grouping of the words: a new one
│   after sentence punctuation or a 1 s gap
├── Through the proxy the computer uses for HTTPS (net)
└── Who sends one
    ├── A dictation's finish (shortcut, hex dictation, local API /dictations)
    ├── Each meeting chunk that reaches speech level (meetings.md#transcribe)
    ├── A meeting's final pass (recordings, and files brought in with Import
    │   audio or video… or hex import): each track's whole WAV (110-min windows past
    │   that) with diarization ({"enabled": true, "maxSpeakers"} from a calendar
    │   meeting's attendees) and word times, on its own agent rather than the
    │   dictation engine; also Identify speakers (meetings.md#speakers)
    ├── Annotate narration (capture.md)
    ├── History › Transcribe again (Labs › Keep recordings)
    ├── Local API POST /transcriptions, and /streams windows
    ├── hex transcribe <file> (audio or video files, piece by piece; with
    │   --srt, --vtt, or --embed the whole file with diarization, from this
    │   process)
    └── hex model transcribe <wav>, from the CLI's own process

Live session -> MAI-Transcribe-2-Streaming       // transcribe.live
├── WebSocket wss://<name>.services.ai.azure.com/mai/v1/realtime?intent=transcription,
│   header api-key
├── Opened for a dictation capture only when its text is used
│   ├── Its text is shown: Labs › Live text, Labs › Live typing (Linux
│   │   Wayland), the first run's practice page, or a local API /dictations
│   │   client that asked for partials
│   ├── OR Final text is Live
│   ├── AND the key and an endpoint with a live address are set
│   └── Else no session (the default): a session is billed for all it hears
├── There is no 2.5 live model: MAI-Transcribe-2-Streaming takes 60 of the
│   batch model's 65 languages. Welsh, Croatian, Javanese, Burmese, and
│   Serbian open no session ("MAI-Transcribe-2-Streaming doesn't take
│   Welsh…", logged); the whole clip decides, and no live text shows
├── Connecting never holds the capture: one thread owns the socket (4 s to
│   connect); audio fed meanwhile is sent once the session is configured
├── Waits for session.created, sends session.update (16 kHz PCM, the
│   deployment, the language or null, no turn detection, no noise
│   reduction), waits for session.updated
├── Audio -> input_audio_buffer.append, base64 PCM, at most 0.5 s each
├── delta -> finalized text, kept as sent; intermediate -> tentative text;
│   completed -> the segment's text
├── Release -> input_audio_buffer.commit -> the committed text; under 0.1 s
│   since the last commit -> none sent; nothing said -> no text
├── A long segment is committed at a pause         // transcribe.live-commit
│   └── 15 s uncommitted and a 0.3 s pause, 22 s and a 0.12 s pause, or
│       28 s with no pause at all
├── Its text is provisional unless Final text is Live    // transcribe.final-text
├── No phrase list and no clean style: live text is verbatim
├── A failed session reports itself on the next feed or at the finish; the
│   whole clip is transcribed by the batch model instead
├── Refused key -> "Azure refused the API key"; HTTP 404 at the upgrade ->
│   names the deployment to check; a session never configured fails after 4 s
├── Connects directly: the HTTP proxy settings are NOT applied to the WebSocket
└── Local API /streams opens one too, as a session that gives way to dictation

Where requests go                                // transcribe.endpoint
├── hex model list | status -> the model, its live model, the language, the
│   key in use (last four characters), and the batch address
└── A capture's start opens the HTTPS connection in the background (a HEAD
    request with no key and no audio) so the upload at release does not wait
    for DNS and TLS; at most once per 20 s, and never without a key
```

One engine thread sends every request, in order, so requests never overlap.
Meeting chunks and local-API host audio are background work that gives way to
a dictation request sent before they start. A job fails as timed out 90 s plus
3 s per second of audio after the engine starts it; time queued behind other
work is not counted. The capture-side mechanics of a live session (when it
opens relative to the hold threshold, feed cadence, long pauses cut for the
session only) are in [dictation.md](dictation.md#streaming-finish).

Source: [transcription/mai/client.rs](../../src/transcription/mai/client.rs)
(`transcribe`, `definition`, `parse`, `phrases`),
[transcription/mai/live.rs](../../src/transcription/mai/live.rs) (`Mai`:
`url`, `start`, `receive`), the session itself in
[transcription/realtime.rs](../../src/transcription/realtime.rs)
(`Session`, `CommitPolicy`, `connect`),
[transcription/mai.rs](../../src/transcription/mai.rs) (`MaiTranscriber`,
`streams`), [transcription/http.rs](../../src/transcription/http.rs)
(`upload`, `warm`),
[transcription/transcriber.rs](../../src/transcription/transcriber.rs)
(`stream_wanted`, `warm`),
[transcription/engine.rs](../../src/transcription/engine.rs) (`begin`,
`finish`, `foreground`, `JOB_DEADLINE`), and
[control/cli/model.rs](../../src/control/cli/model.rs).

Checks: `a_clip_is_uploaded_as_a_wav_with_its_definition`,
`defaults_send_no_locale_or_phrases_and_ask_for_no_times`,
`a_clip_shorter_than_100ms_is_padded_with_silence`,
`words_take_their_punctuation_from_the_text_and_form_sentences`,
`words_that_do_not_spell_the_text_give_way_to_the_whole_phrase`, and
`a_long_pause_ends_a_segment_without_punctuation` in mai/client/tests.rs;
`the_session_is_configured_before_audio_and_a_commit_returns_the_text`,
`auto_detection_sends_no_language`, `a_long_segment_is_committed_at_its_next_pause`,
`a_commit_of_nothing_returns_no_text`, `a_missing_deployment_is_named`,
`a_session_that_is_never_configured_fails`,
`a_host_that_is_down_fails_the_session_not_the_caller`, and
`a_cancelled_finish_stops_waiting` in mai/live/tests.rs;
`continuous_speech_is_committed_without_a_pause_once_long` in realtime.rs;
`a_language_only_the_batch_model_takes_opens_no_live_session` in mai.rs;
`the_job_deadline_grows_with_the_clip` and
`background_work_yields_to_dictation_sent_before_it_runs` in engine.rs;
`the_model_commands_are_list_use_status_check_and_transcribe` and
`commands_for_models_on_this_computer_are_gone` in control/cli/model.rs. The
client and live tests run against fake servers on loopback, scripted from
Microsoft's documentation. The batch request was checked against the real
service (see [Verified Against Azure](#verified-against-azure)); the realtime
protocol's event names and order, the empty-commit answer, the proxy path,
and the connection warm-up's effect were not. No test covers the warm-up or
that the WebSocket bypasses the proxy; both are read from the code.

### Final Text

```ts
Settings › General › Transcription › Final text  // transcribe.final-text
├── Batch (default) -> "Most accurate: the whole clip is transcribed when you release"
│   ├── No live text shown -> no live session; one batch request at release
│   └── Live text shown -> a live session shows provisional words and is
│       never asked for the final text (it still commits a long segment at
│       a pause, which only settles the words shown); the batch request
│       decides the text (source=offline), so the audio is sent twice
│       ├── Warned of, in the warning colour, while it applies:
│       │   ├── Labs › Live text and Live typing cards, on or off: "While
│       │   │   Final text is Batch, each dictation is sent to Microsoft
│       │   │   twice, roughly doubling your usage"
│       │   ├── Final text's own note, while such a lab is on: "<lab> is on
│       │   │   in Labs, so each dictation is sent to Microsoft twice,
│       │   │   roughly doubling your usage. Live sends it once"
│       │   └── `hex labs` (in the list, and on stderr after `hex labs on`)
│       ├── Not warned of: the first run's practice field and a local API
│       │   client that asks for partials, which open the same session
│       └── Checks: labs/usage.rs; rune_ui/tests/panes.rs
│           a_lab_that_shows_live_words_warns_of_doubled_usage_while_final_text_is_batch,
│           final_text_warns_while_live_text_has_each_dictation_sent_twice
└── Live -> "Fastest: uses the live model's text"
    ├── The session's committed text is the transcript (source=stream); no
    │   second upload
    └── Whole clip sent to the batch model instead (source=fallback) when
        ├── the session could not connect or failed (key refused, quota,
        │   rate limit, connection lost, closed by Azure)
        ├── it returned no text
        ├── it was fed more than 250 ms past the clip's end
        ├── it heard only quiet audio while a pause was cut
        ├── no committed text arrived within 1.5 s of the finish
        └── it was closed before the finish (another command interrupted it)
```

The choice is read as each session opens and applies to the next dictation.
Each dictation logs `source=stream|offline|fallback` and `finish_ms`;
"offline" names the whole clip in one batch request, not work without a
network.

Source: `FinalText` and `final_from_live` in
[transcription/settings.rs](../../src/transcription/settings.rs);
`stream_wanted` in
[transcription/transcriber.rs](../../src/transcription/transcriber.rs);
`stream`, `provisional_only`, and `STREAM_FINISH_DEADLINE` in
[transcription/engine.rs](../../src/transcription/engine.rs); `finish_stream`
and `PauseCap` in
[transcription/engine/streaming.rs](../../src/transcription/engine/streaming.rs);
`PROVISIONAL` in
[transcription/realtime.rs](../../src/transcription/realtime.rs).

Checks: `a_provisional_session_never_gives_the_transcript` in
mai/live/tests.rs (fake server on loopback);
`a_provisional_stream_is_told_apart_from_a_failed_one`,
`a_stream_that_heard_only_quiet_audio_falls_back_to_the_whole_clip`,
`source_labels_distinguish_fallbacks`,
`an_unusable_stream_falls_back_to_the_complete_clip`, and
`a_finish_without_a_stream_transcribes_the_clip_offline` in engine.rs (fake
streams and offline closures; no network);
`transcript_settings_default_to_the_accurate_path_and_round_trip` in
[app_settings.rs](../../src/app_settings.rs). Not verified against Azure:
the live path end to end, how the two models' texts differ, and the 1.5 s
finish deadline against the real commit round trip. Latency of both paths is
unmeasured.

### Language

```ts
Settings › General › Transcription › Language    // transcribe.language
├── Auto (default) -> no locale is sent; MAI-Transcribe detects the language
├── A named language -> its code is sent with every request and session
├── The list -> Auto first, then MAI-Transcribe's 65 languages: af ar as az
│   bg bn bs ca cs da de el en es et fa fi fil fr gl gu he hi hu hy id is it
│   ja kk kn ko lt lv mk ml mr ms nb ne nl no or pa pl pt ro ru sk sl sv sw
│   ta te th tr uk ur vi yue zh
│   └── A saved code the list lacks (set before Scribe was removed) loads
│       as Auto
├── hex model use mai_transcribe --language <code|auto>
│   ├── Only those languages; cy, hr, jv, my, sr have no live text
│   ├── Anything else ("EN", "en-US", "english", "mt") -> refused
│   ├── Running Hex -> applies to its next dictation; none running -> saved
│   │   to settings.json here
│   └── Any other model (scribe_v3 included) -> unknown-model
├── hex settings apply -> transcription.model and transcription.language;
│   both read-only to hex settings set
├── No saved selection -> Auto
├── Labs › keyboard-language and app switching change this language
│   (README.md#switch-language-with-keyboard-layout,
│   README.md#switch-language-with-the-app-in-front); Labs › Model switch
│   shortcut swaps it with a saved other language
└── settings.json -> "transcription": {"model": "mai_transcribe", "language": "<code>|auto"}
    └── Any other saved model name (scribe_v3, upstream's local models) loads
        as mai_transcribe; the language is kept when MAI takes it
```

Source: [transcription/models.rs](../../src/transcription/models.rs)
(`TranscriptionSelection`, `validate`, `MAI_TRANSCRIBE`),
[transcription/languages.rs](../../src/transcription/languages.rs),
`language_row` in
[rune_ui/general/transcription.rs](../../src/rune_ui/general/transcription.rs),
[control/cli/model.rs](../../src/control/cli/model.rs),
`migrate_scribe_removal` in [app_settings.rs](../../src/app_settings.rs), and
[control/settings/registry.rs](../../src/control/settings/registry.rs).

Checks: `the_model_saves_and_loads_by_its_wire_name`,
`the_model_takes_its_own_languages`,
`a_selection_saved_for_another_model_keeps_its_language`,
`a_request_naming_another_model_is_refused`, and
`auto_and_the_model_s_codes_validate_and_anything_else_does_not` in
models.rs; `a_selection_is_a_locale_and_auto_sends_none` in mai.rs;
`settings_saved_by_upstream_hex_load_as_mai_with_their_language` and
`scribe_choices_move_to_transcript_once_and_the_scribe_object_goes` in
app_settings.rs; `only_the_known_model_can_be_named_and_it_takes_its_languages`
in control/cli/transcribe.rs. Not verified against Azure: Auto's detection
and each named language.

### Transcript Settings

```ts
settings.json `transcript`                       // transcribe.settings
├── clean (false) -> General › Transcription › Leave out filler words
│   ├── "Also drops false starts and sounds that aren't speech"
│   └── On -> transcribeStyle clean on batch requests; the live model has
│       no clean style
├── final_text (batch) -> General › Transcription › Final text  // transcribe.final-text
├── hex settings get|set transcript.clean | transcript.final_text
├── Applied whenever settings load or save -> the next request uses them
├── A settings file without `transcript` loads the defaults
└── An older `scribe` object -> no_verbatim and final_text move here once
    (`scribe-removed`); numbers_format is dropped (MAI chooses itself)
```

Labs › Remove filler words is a different thing: Hex's own text step on the
finished transcript ([labs.md](labs.md)), independent of `clean`.

Source: `TranscriptSettings` and `apply` in
[transcription/settings.rs](../../src/transcription/settings.rs),
`definition` in [transcription/mai/client.rs](../../src/transcription/mai/client.rs),
[rune_ui/general/transcription.rs](../../src/rune_ui/general/transcription.rs),
and [control/settings/registry.rs](../../src/control/settings/registry.rs).

Checks: `a_clip_is_uploaded_as_a_wav_with_its_definition` in
mai/client/tests.rs (fake server on loopback);
`transcript_settings_default_to_the_accurate_path_and_round_trip` and
`scribe_choices_move_to_transcript_once_and_the_scribe_object_goes` in
app_settings.rs. Not verified against Azure: what `clean` does to a real
transcript. Not observed: the rows in a running window.

### Vocabulary As A Phrase List

```ts
The saved vocabulary as MAI's phrase list        // transcribe.phrases
├── Sent only while Labs › Vocabulary biasing is on AND vocabulary_boost is
│   not off
│   └── Light, Normal, and Strong send the same terms: a phrase list has no
│       strength
├── Read at the start of each request, in list order
├── Batch -> up to 10,000 terms of at most 50 characters each, as
│   definition.phraseList (probed: 10,001 terms or a 51+ character term
│   fails the whole request with HTTP 400)
├── A term over the limit is skipped, not cut; the rest are still sent
├── Live sessions take none
├── "Sounds like" spellings are not sent; rewriting and search use them
├── macOS dictation -> the focused mode's own terms first, then the shared list
└── Labs › Words on screen (macOS) -> the focused window's uncommon terms
    join one dictation's phrases, never saved (vocabulary.md)
```

The list, its editor, and the other things that read it are in
[vocabulary.md](vocabulary.md).

Source: `phrases` and `phrases_of` in
[dictation/vocabulary.rs](../../src/dictation/vocabulary.rs); `phrases`,
`MAX_PHRASES`, and `MAX_PHRASE_CHARS` in
[transcription/mai/client.rs](../../src/transcription/mai/client.rs).

Checks: `a_clip_is_uploaded_as_a_wav_with_its_definition` in
mai/client/tests.rs (fake server on loopback: the terms arrive as the phrase
list); `the_switch_says_how_many_terms_transcription_uses` in
rune_ui/vocabulary.rs. No test covers the Labs gate or the boost switch in
`phrases()`; they are read from the code. Not verified against Azure: that a
phrase list changes a transcript.

### Retry And Failures

```ts
A batch request that fails                       // transcribe.retry
├── Retried once, 400 ms later, when the failure may pass
│   ├── Could not reach Azure (no network, DNS, TLS, connection lost)
│   ├── HTTP 5xx
│   └── HTTP 429
├── Not retried
│   ├── A timeout: it already spent the clip's whole allowance
│   ├── A refused key, spent quota, another 4xx, an unreadable answer
│   └── A job its waiter already abandoned: nothing is sent
└── The second failure is the answer

Failure messages by cause                        // transcribe.failures
├── No key -> "no Azure API key is set (Settings › General, or `hex key set`)"
├── No endpoint -> "no Azure endpoint is set …"; an unusable one names why
├── HTTP 401 -> "Azure refused the API key; check the key and the endpoint
│   in Settings"
├── HTTP 403 -> "the Azure resource refused this key access"
├── HTTP 404 -> "Azure found nothing to transcribe with at this endpoint
│   (HTTP 404); check the endpoint and its region"
├── Quota -> "the Azure account has no transcription quota left"
├── HTTP 429 -> "Azure is rate-limiting this account; try again shortly"
├── No network, DNS, TLS, timeout -> "couldn't reach Azure: <reason>"
├── HTTP 5xx -> "Azure failed (HTTP <status>)"
├── Another 4xx -> "Azure refused the request (HTTP <status>): <its
│   message, cut to 200 characters>"
├── A 2xx that is not the documented JSON
│   -> "Azure sent an answer Hex can't read: line <n>, column <n>"
├── Never carries the key, the audio, or the transcript
├── Live session failures are logged as the fallback's reason; the person
│   sees the batch request's result
├── Local API -> 500 transcription-failed with the message
└── hex model transcribe -> "couldn't transcribe it: <message>", exit 1;
    no speech -> exit 4, nothing printed
```

Source: [transcription/mai/error.rs](../../src/transcription/mai/error.rs),
[transcription/error.rs](../../src/transcription/error.rs)
(`TranscribeError`, `Failure`, `retryable`), `transcribe` in
[transcription/mai/client.rs](../../src/transcription/mai/client.rs),
`receive` in [transcription/mai/live.rs](../../src/transcription/mai/live.rs),
`connect` in [transcription/realtime.rs](../../src/transcription/realtime.rs),
`transcription_error` in
[local_api/transcriptions.rs](../../src/local_api/transcriptions.rs), and
`here` in [control/cli/transcribe.rs](../../src/control/cli/transcribe.rs).

Checks: `a_refused_key_a_spent_quota_and_a_forbidden_resource_are_told_apart`
and `the_most_specific_message_is_kept` in mai/error.rs;
`a_server_failure_is_retried_once`, `a_refused_key_fails_at_once`, and
`an_answer_that_is_not_a_transcript_is_malformed` in mai/client/tests.rs (fake
server on loopback); `a_refused_key_fails_the_next_feed` and
`a_failed_segment_ends_the_session` in mai/live/tests.rs;
`only_a_passing_failure_is_retried_at_once` and
`only_a_rejected_or_abandoned_request_drops_its_audio` in error.rs;
`a_failed_request_to_a_service_says_why` in local_api/transcriptions.rs. The
error bodies in these tests are written from Microsoft's documentation; only
the 401 for a wrong key and the 400s for a missing file and an oversized
phrase list were seen from the real service. No test covers a timed-out
request skipping its retry.

### Kept Failed Clips

```ts
A dictation whose transcription fails            // transcribe.failed-clips
├── Kept when the same audio could still be transcribed later
│   ├── No key, no or an unusable endpoint, a refused key, no quota, a rate
│   │   limit, HTTP 5xx, unreachable or timed out, an unreadable answer
│   └── Not kept: a request the service refused as such (another 4xx), an
│       abandoned job, a failure that is not the service's, an empty clip
├── Where -> failed-dictations/dictation-<unix ms>.wav in Hex's data folder
│   ├── 16 kHz mono 16-bit WAV; folder 0700 and file 0600 on Unix
│   └── With Labs › Skip long pauses on (Windows, Linux), the clip as it was sent (pauses cut)
├── The failure message gains "; the audio was kept: hex model transcribe <file>"
├── At most 20 clips and at most 7 days; older ones are removed whenever a
│   clip is added
├── Only dictation finishes keep a clip; meetings, Annotate, the local API,
│   and the CLI do not
├── A clip that could not be written -> the message alone, and a log warning
└── Retry -> hex model transcribe <file> [--language <code|auto>] [--json]
    ├── Sends the WAV from the CLI's own process to Azure with the saved
    │   language and settings; prints the text
    ├── Nothing is pasted, saved to History, or processed
    └── The clip stays until its age or the count removes it
```

Nothing retries a kept clip by itself. Outside this folder, dictation audio is
written to disk only by Labs › Keep recordings and the
`HEX_RETAIN_DICTATION_AUDIO` diagnostic.

Source: [transcription/failed_clips.rs](../../src/transcription/failed_clips.rs)
(`describe`, `keep_in`, `prune`), `worth_retrying_later` in
[transcription/error.rs](../../src/transcription/error.rs), `finish` in
[transcription/engine.rs](../../src/transcription/engine.rs) (Linux and
Windows), [macos_dictation.rs](../../src/macos_dictation.rs) (macOS), and
`run_here` in [control/cli/transcribe.rs](../../src/control/cli/transcribe.rs).

Checks: `a_kept_clip_is_an_owner_only_wav_the_transcriber_reads_back`,
`only_the_newest_clips_are_kept`,
`old_clips_are_removed_when_a_new_one_is_kept`, and
`a_request_the_clip_would_fail_again_is_not_kept` in failed_clips.rs
(temporary folders). Unit tests never write into this computer's data folder
(`keep` returns nothing under test), so no test covers a failed dictation
producing a file and its message end to end. Not observed: a kept clip
retried with `hex model transcribe` against Azure.

### File Transcription

Media files can be transcribed directly, on every OS.

```ts
hex transcribe <file> [--language <code|auto>] [--json]   // transcribe.files
├── Reads WAV, M4A/MP4/MOV (AAC, ALAC), CAF, AIFF, MP3, FLAC, Ogg and WebM
│   (Vorbis, Opus); the format is detected from the contents, not the name
├── A file of any length is read in pieces of at most 30 s, in memory;
│   every piece is sent to Azure and the texts join with one space
├── Through the running Hex's local API when it runs (a piece queues behind
│   dictation there), or from this process when it doesn't; either way the
│   saved language and transcript settings apply unless --language is given
├── --model takes only mai_transcribe; anything else is refused before an
│   upload
├── No API key or endpoint -> refused before anything is uploaded
├── No speech in any piece -> exit 4, nothing printed
├── A file that is not media, or a truncated one -> refused before any
│   transcription
└── Nothing is pasted, saved to History, or processed

Labs › Transcribe dropped audio (drop-transcribe, off by default)
├── A file dropped anywhere on the Hex window is queued and transcribed one
│   at a time on a worker thread, in this process
├── The lab card's "Transcribe a file…" button opens the native file dialog
│   for the same queue (the only way on Wayland, which reports no file drags)
├── The transcript is written as <stem>.txt beside the file (Downloads when
│   its own folder is unwritable or it is a promised drop's temp copy), with
│   " 2", " 3"… for a taken name, atomically
└── A toast says how each file went; nothing is pasted or saved to History
```

Source: [control/cli/transcribe.rs](../../src/control/cli/transcribe.rs)
(`run`, `prepare_job`, `here`), the shared media reader in
[transcription/pieces.rs](../../src/transcription/pieces.rs),
[transcription/file_transcript.rs](../../src/transcription/file_transcript.rs)
(`transcribe_audio_file`, `EXTENSIONS`), and the window side in
[rune_ui/drop_transcribe.rs](../../src/rune_ui/drop_transcribe.rs).

Checks: `a_file_that_is_not_media_is_refused_before_any_transcription`,
`a_truncated_file_is_refused_before_any_transcription`,
`every_piece_hearing_nothing_is_no_speech`,
`pieces_join_with_one_space_in_order`,
`only_the_known_model_can_be_named_and_it_takes_its_languages`, and
`transcribing_here_without_a_key_is_refused_before_any_upload` in
control/cli/transcribe.rs (piece transcription is stubbed; nothing reaches
Azure). Not verified: the compressed format decoders against real files, and
the window drop target, which is a fixture only.

### Cost And Privacy

From Microsoft's published prices and documentation, December 2026; Hex
measures and enforces none of it.

```ts
Cost
├── MAI-Transcribe-2.5 batch -> about $0.10 per hour of audio
├── MAI-Transcribe-2-Streaming -> about $0.54 per hour (introductory through
│   2026-12-31); a session is billed for all it hears, which is why one
│   opens only when its text is used
├── Silence is billed
│   ├── Dictation: a capture under the level-only silence gate is discarded
│   │   without a batch request; an open live session has already heard it
│   │   (dictation.md)
│   ├── Live session: long pauses are cut to 2.5 s and 0.3 s
│   └── Meetings: chunks that never reach speech level (-55 dBFS) are not sent
└── Sent twice (the session, then the whole clip): a dictation whose live
    text is shown under Final text: Batch, and a Final text: Live dictation
    whose session fails; and every meeting, chunk by chunk while it records
    and whole after Stop for diarization (about $0.20 per meeting hour)

Privacy
├── Microsoft says fast transcription keeps neither the audio nor the
│   transcript
├── Recording a meeting sends the other participants' audio to Microsoft too
├── Sent with each request: the audio, the language, the settings above,
│   and vocabulary terms when biasing is on
└── On this computer: the key file, kept failed clips, and whatever
    History, Meetings, and Annotate retain by their own rules
```

## Verified Against Azure

On 2026-12-03, from macOS, with the owner's MAI-Transcribe-2.5 resource
(`scripts/mai-probe.py`, billed; the key was read from the saved file and
never printed):

- A good key's check answers 400 `{"code":"InvalidRequest","message":"Audio
  data must be provided."}`; a wrong key answers 401.
- A batch request with `diarization: {"enabled": true}` and word timestamps
  answers phrases with `confidence, durationMilliseconds, locale,
  offsetMilliseconds, speaker, text, words`; words carry `durationMilliseconds,
  offsetMilliseconds, text` and no speaker. A 69 s three-voice clip (macOS
  `say` voices) came back as speakers 0, 1, 2, every line right, in 2.2 s.
- Diarization length, the same clip looped:

  | Length | Size | Answer | Time | Speakers |
  | --- | --- | --- | --- | --- |
  | 10 min | 19 MB | 200 | 9.1 s | 3 |
  | 30 min | 58 MB | 200 | 19.9 s | 3 |
  | 60 min | 115 MB | 200 | 34.2 s | 4 (one spurious) |
  | 90 min | 173 MB | 200 | 49.4 s | 3 |
  | 120 min | 230 MB | 200 | 68.7 s | 4 (one spurious) |

- The phrase list takes 10,000 terms: 10,001 answered 400 "Context inventory
  must contain at most 10000 nonempty terms…", and a 100-character term
  answered 400 "Context keywords cannot be longer than 50 characters". `< >
  { } \` in a term are accepted.

- A meeting's diarized final pass (`hex meeting transcribe`, debug build):
  the 69 s clip as the system track and a fourth `say` voice on the
  microphone track came back as three remote voices and You, every line
  right, in 4.2 s for both tracks (meetings.md#speakers).

Not verified against Azure: the realtime protocol (event names, order, the
empty-commit answer), error bodies for quota and rate limiting, diarized
windows past 110 minutes, and a dictation, meeting recording, capture, or
`/streams` session in the app after the Scribe removal.

## Not Verified

- **The 2026-12 upstream merge and the Scribe removal are unverified in the
  app:** they compile and pass their tests; no dictation, meeting, capture,
  or window has run after either on any OS.
- A dictation from key press to pasted text on Linux after the Scribe
  removal; the pre-removal install on KDE Plasma (Wayland) on 2026-11-11
  used ElevenLabs.
- Windows: type-checked by cross compilation only; never run.
- macOS: compiles, and the command line ran against Azure; the app was never
  run in this fork.
- A listed check is a locator, not a recorded passing run.
