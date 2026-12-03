# Transcription (ElevenLabs Scribe or MAI-Transcribe-2.5)

Every transcript comes from a cloud service: ElevenLabs Scribe (`scribe_v3`,
the default) or Microsoft's MAI-Transcribe-2.5 on the person's own Azure
resource (`mai_transcribe`). The selected model decides which service
receives the audio, and audio leaves the computer for it on every dictation,
meeting chunk, Annotate narration, History "Transcribe again", local-API
request, `hex transcribe`, and `hex model transcribe`. Nothing is transcribed
on this computer, and nothing is transcribed without a network connection and
the selected service's API key (and, for Azure, an endpoint). There is nothing
to download or install; what a person chooses is the model and the language.
Hex never falls back from one service to the other: audio goes only to the
selected one.

Most of this file describes Scribe, which every behavior below applies to
unless it says otherwise; [MAI-Transcribe-2.5 On Azure](#mai-transcribe-25-on-azure)
covers what differs for Azure. The owner uses Hex with MAI-Transcribe-2.5 on a real Azure resource (reported 2026-12-03); which paths that covers (batch, live text, meetings, captures) and on which OS isn't recorded.

The batch and realtime request paths were verified against the real ElevenLabs service once, on 2026-11-11, before the upstream merge (see [Verified Against ElevenLabs](#verified-against-elevenlabs)). Everything else is implemented behavior with unit tests against fake servers on loopback. **The 2026-12 upstream merge is not yet verified:** the full test suite is still being fixed, the goldens need regeneration on Linux, and nothing was runtime-tested after the merge; every check and observation below is pre-merge. See [Not Verified](#not-verified).

## How To Get To It

```ts
Transcription                                    // two models; every OS
├── Model                                        // transcribe.model
│   ├── Settings › General › Transcription › Model:
│   │   Scribe v3 · ElevenLabs (default) | MAI-Transcribe-2.5 · Microsoft
│   ├── hex model use scribe_v3 | mai_transcribe [--language <code|auto>]
│   └── Labs › Model switch shortcut swaps model and language together
├── API key                                      // transcribe.key, transcribe.mai-key
│   ├── Settings › General › Transcription › ElevenLabs API key | Azure API key
│   ├── First run -> the onboarding's key step (ElevenLabs only)
│   ├── hex key set | status | clear | check [--provider elevenlabs|azure]
│   └── ELEVENLABS_API_KEY, AZURE_SPEECH_API_KEY (override the saved keys)
├── Azure endpoint and live deployment           // transcribe.mai-endpoint
│   ├── Settings › General › Transcription › Azure endpoint, Live deployment
│   ├── hex settings set mai.endpoint | mai.streaming_deployment
│   └── AZURE_SPEECH_ENDPOINT (overrides the saved endpoint)
├── Language                                     // transcribe.language
│   ├── Settings › General › Transcription › Language (the selected model's)
│   ├── hex model use <model> --language <code|auto>
│   └── Labs: keyboard language and the app in front switch it (language only)
├── Final text: Batch | Live                     // transcribe.final-text
├── Leave out filler words, Numbers              // transcribe.settings
├── Vocabulary as keyterms                       // transcribe.keyterms
│   └── General › Vocabulary + Labs › Vocabulary biasing
├── hex model list | status | check              // both models, the key, where audio goes
├── hex transcribe <file>                        // transcribe.files: a saved recording, any length
└── hex model transcribe <wav>                   // transcribe.failed-clips: retry a kept clip
```

## Sub-features

### API Key

```ts
The key audio is sent with                       // transcribe.key
├── Read for every request and every live session
│   ├── ELEVENLABS_API_KEY set and usable -> it wins over the saved key
│   ├── Else the saved file
│   └── Trimmed; empty, over 512 characters, or not printable ASCII -> not a key
├── Saved file -> elevenlabs.key in Hex's data folder (the folder that holds
│   settings.json; ~/.local/share/hex on Linux)
│   ├── Unix: created 0600, staged and renamed into place
│   └── Windows: inherits the per-user data folder's ACL
├── Never written to settings.json, never logged, never part of an error or reply
├── Shown only as ••••abcd, its last four characters (8 characters or fewer -> ••••)
├── Settings › General › Transcription › ElevenLabs API key
│   ├── Status -> "Not set. Dictation won't work until you add one" (danger),
│   │   "••••abcd saved in Hex", or "From the ELEVENLABS_API_KEY environment variable"
│   ├── Secure field + Save (or Return) -> saves, replacing any saved key,
│   │   empties the field, then checks it
│   ├── Test key -> checks the typed key, else the key in use
│   │   -> "Checking…", then "Key works" or the reason
│   ├── Remove -> only while a saved key is the one in use
│   ├── Key from the environment -> Test key only; no field, Save, or Remove
│   ├── Always under the row: "Audio you dictate is sent to ElevenLabs for transcription"
│   │   and Get API key ↗ -> opens https://elevenlabs.io/app/settings/api-keys
│   │   in the browser (a fixture opens nothing; a failure shows under the row)
│   └── A key set or removed outside the window shows within about a second
├── First run -> the onboarding opens on the key step
│   ├── Get API key ↗ under the field -> the same ElevenLabs page
│   ├── Continue -> checks the typed key off the UI thread; saves it only once
│   │   ElevenLabs accepts it
│   ├── Skip for now -> setup finishes without a key; the practice is passed over
│   └── A key already set passes the step
├── hex key set [KEY | -] -> saves for this user
│   ├── No KEY, or `-` -> standard input: a prompt with echo off at a Unix
│   │   terminal (Windows consoles echo; the prompt says so), after a line
│   │   naming where to get a key, or a pipe or file read up to 4096 bytes
│   ├── Empty -> invalid-value; text that cannot be a header -> failed
│   └── Reply names only the last four characters, and says when
│       ELEVENLABS_API_KEY overrides the saved key
├── hex key status [--json] -> set or not, source, last four characters, key file path
├── hex key clear -> removes the saved key; a key in the environment is left alone
└── hex key check, hex model check, Test key -> POST /v1/speech-to-text with
    │   the key and model_id only (no file)
    ├── Sends no audio and spends no quota
    ├── 400 or 422 (only the audio is missing) -> accepted: ElevenLabs checks
    │   the key and its permissions before the request's fields
    ├── No key -> api-key-missing, before any request
    ├── 401 invalid_api_key -> api-key-invalid
    ├── 401 missing_permissions -> api-key-permission (a real key created
    │   without Speech to Text access); account endpoints such as /v1/user are
    │   not used, because a key restricted to Speech to Text cannot read them
    ├── Quota, rate limit, 5xx, unreachable (15 s limit) -> failed, with the cause
    └── CLI exits 1 on every failure

Without a key                                    // transcribe.key-gate
├── The listener does not start; its status is "API key required"
│   (window, tray, hex status)
│   └── It starts by itself once a key is set (asked for again on the host's
│       refresh; a key's presence is remembered for 1 s)
├── Meetings: recording, importing, and finishing a pending transcript are
│   refused with the missing-key message
├── hex model transcribe -> api-key-missing before anything is uploaded
├── Local API /transcriptions and /streams -> 409 api-key-missing at the
│   request's headers, before any audio is uploaded
├── No live session opens and the connection is not warmed
└── Any other request fails with "no ElevenLabs API key is set
    (Settings › General, or `hex key set`)"; a dictation's clip is kept
    (transcribe.failed-clips)
```

On Linux the saved key file (`hex key set`, or Settings) is the dependable way
to set the key. Hex normally runs as a systemd user service (`hex.service`)
whose desktop environment is a fixed list of variables (`SESSION_KEYS` and
`INHERITED_KEYS` in [linux/service.rs](../../src/linux/service.rs)), so an
`ELEVENLABS_API_KEY` exported in a shell reaches commands run in that shell
(`hex model transcribe`, `hex key check`, a foreground `hex dictate`) but not
the background service, unless it is added to the unit's own environment
(`systemctl --user edit hex.service`). The same holds for `HEX_ELEVENLABS_URL`.

Source: [transcription/api_key.rs](../../src/transcription/api_key.rs)
(`ELEVENLABS`, `KeyStore::current`, `is_set`, `save`, `clear`, `redacted`), `check_key` in
[transcription/scribe.rs](../../src/transcription/scribe.rs),
[control/cli/key.rs](../../src/control/cli/key.rs),
[rune_ui/api_key.rs](../../src/rune_ui/api_key.rs),
[rune_ui/general/transcription.rs](../../src/rune_ui/general/transcription.rs)
(`key_rows`),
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
`a_key_is_checked_without_audio` and
`an_unknown_key_and_a_restricted_key_are_each_named` in scribe.rs (fake
server on loopback); `every_key_command_takes_the_service`, `the_key_commands_are_set_status_clear_and_check`,
`set_reads_standard_input_unless_given_a_key`,
`set_refuses_an_empty_or_unreadable_key_without_echoing_anything`,
`a_check_without_a_key_fails_before_asking_the_service`,
`a_check_reports_what_the_service_said_and_never_the_key`,
`status_names_no_key_in_tests_and_never_carries_one`, and
`a_saved_keys_commands_say_when_the_environment_overrides_it` in
control/cli/key.rs; `a_saved_key_shows_only_its_tail_and_empties_the_field`,
`testing_with_no_key_says_so_without_asking_the_service`,
`the_first_runs_key_is_saved_only_once_it_passes`, and
`only_a_saved_key_can_be_removed` in rune_ui/api_key.rs (a fixture window; no
key is read, saved, or checked);
`dictation_setup_requires_permissions_and_an_api_key`,
`setup_waits_for_the_api_key_as_well_as_the_permissions`,
`skipping_the_key_finishes_setup_and_passes_over_the_practice`, and
`platforms_without_permissions_ask_only_for_the_key` in desktop/onboarding.rs;
`a_settings_parse_note_does_not_block_capture` in linux/app.rs (a start
without a key stops at "API key required");
`transcribing_here_without_a_key_is_refused_before_any_upload` in
[control/cli/transcribe.rs](../../src/control/cli/transcribe.rs);
`a_request_without_a_key_is_told_how_to_set_one` in local_api/key.rs. Unit tests
never read this computer's key: `KeyStore::current` answers none under test. Not
verified against ElevenLabs: that `GET /v1/user` answers a valid key with 2xx
and a Speech-to-Text-only key with 403, and that a real key file survives the
service's environment as described. Not observed: the listener starting by
itself after a key is set in a running Hex.

### What Is Sent Where

```ts
Whole clip -> batch model scribe_v3              // transcribe.batch
├── POST https://api.elevenlabs.io/v1/speech-to-text, header xi-api-key
├── multipart/form-data
│   ├── model_id=scribe_v3
│   ├── file -> the clip as raw 16 kHz mono 16-bit little-endian PCM
│   │   (file_format=pcm_s16le_16); nothing is encoded or written to disk
│   ├── tag_audio_events=false, diarize=false
│   ├── timestamps_granularity=word only for callers that need word times
│   │   (meetings, Annotate, the local API with timestamps); else none
│   ├── language_code only when a language is chosen       // transcribe.language
│   ├── no_verbatim=true, numbers_format only when set     // transcribe.settings
│   └── keyterms, one field per term                       // transcribe.keyterms
├── A clip under 100 ms is padded with silence to 100 ms
├── Limits: 8 s to connect; 30 s plus the clip's own length per attempt;
│   a 16 MiB answer
├── Answer -> text, plus words with start and end times
│   ├── audio_event entries dropped
│   └── Segments are Hex's grouping of the words: a new one after sentence
│       punctuation or a 1 s gap
├── Through the proxy the computer uses for HTTPS (net)
└── Who sends one
    ├── A dictation's finish (shortcut, hex dictation, local API /dictations)
    ├── Each meeting chunk that reaches speech level (meetings.md#transcribe)
    ├── Annotate narration (capture.md)
    ├── History › Transcribe again (Labs › Keep recordings)
    ├── Local API POST /transcriptions, and /streams windows
    ├── hex transcribe <file> (audio or video files, piece by piece)
    └── hex model transcribe <wav>, from the CLI's own process

Live session -> realtime model scribe_v3_live    // transcribe.live
├── WebSocket wss://api.elevenlabs.io/v1/speech-to-text/realtime, header xi-api-key
│   └── Query: model_id=scribe_v3_live, audio_format=pcm_16000,
│       commit_strategy=manual, language_code, no_verbatim, keyterms
├── Opened for a dictation capture only when its text is used
│   ├── Its text is shown: Labs › Live text, Labs › Live typing (Linux
│   │   Wayland), the first run's practice page, or a local API /dictations
│   │   client that asked for partials
│   ├── OR Final text is Live
│   ├── AND a key is set
│   └── Else no session (the default): a session is billed for all it hears
├── Connecting never holds the capture: one thread owns the socket (4 s to
│   connect); audio fed meanwhile is sent once the session is up
├── Audio -> input_audio_chunk messages, base64 PCM, at most 0.5 s each
├── partial_transcript -> tentative text; committed_transcript -> stable text
├── Release -> one empty chunk with commit=true -> the committed text
│   ├── Nothing said -> insufficient_audio_activity or commit_throttled -> no text
│   └── Under 0.3 s of audio since the last commit -> no commit is sent
│       (ElevenLabs refuses one); the earlier commits are the text
├── A long segment is committed by the session itself    // transcribe.live-commit
│   ├── 15 s uncommitted and a 0.3 s pause, 22 s and a 0.12 s pause, or
│   │   28 s with no pause at all
│   ├── Why: ElevenLabs commits on its own after about 35 s, mid-word, and
│   │   the commit after that came back empty against the real service
│   ├── A commit ElevenLabs made unasked, or a finish that returns no text
│   │   for words it had shown -> the session is unusable; the whole clip
│   │   is transcribed by the batch model
│   └── Checks: a_long_segment_is_committed_at_its_next_pause,
│       continuous_speech_is_committed_before_elevenlabs_would (realtime.rs),
│       a_session_elevenlabs_committed_on_its_own_is_not_trusted,
│       a_finish_that_returns_nothing_for_shown_words_is_not_trusted,
│       a_finish_with_almost_no_new_audio_sends_no_commit (fake server);
│       the 41.8 s clip against the real service (opt-in test)
├── Its text is provisional unless Final text is Live    // transcribe.final-text
├── A failed session reports itself on the next feed or at the finish; the
│   whole clip is transcribed by the batch model instead
├── numbers_format is not sent to a live session
├── Connects directly: the HTTP proxy settings are NOT applied to the WebSocket
└── Local API /streams opens one too, as a session that gives way to dictation

Where requests go                                // transcribe.endpoint
├── https://api.elevenlabs.io unless HEX_ELEVENLABS_URL names another http(s)
│   base (such as a data-residency host); https becomes wss for the session
├── hex model list | status -> the model, its live model, the language, the
│   key in use (last four characters), and this URL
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

Source: [transcription/scribe/client.rs](../../src/transcription/scribe/client.rs)
(`transcribe`, `multipart`, `parse`),
[transcription/scribe/live.rs](../../src/transcription/scribe/live.rs)
(`open`, `url`, `receive`), the session itself in
[transcription/realtime.rs](../../src/transcription/realtime.rs)
(`Session`, `CommitPolicy`, `connect`),
[transcription/scribe.rs](../../src/transcription/scribe.rs)
(`ScribeTranscriber`, `base_url`),
[transcription/transcriber.rs](../../src/transcription/transcriber.rs)
(`stream_wanted`, `warm`),
[transcription/engine.rs](../../src/transcription/engine.rs) (`begin`,
`finish`, `foreground`, `JOB_DEADLINE`), and
[control/cli/model.rs](../../src/control/cli/model.rs).

Checks: `a_clip_is_uploaded_as_raw_pcm_with_its_options`,
`defaults_send_no_optional_field_and_no_word_times`,
`a_clip_shorter_than_the_api_takes_is_padded_with_silence`,
`words_keep_their_times_and_group_into_sentences`, and
`a_long_pause_ends_a_segment_without_punctuation` in scribe/client.rs;
`words_come_back_as_spans_for_a_capture` in scribe.rs;
`audio_goes_up_partials_come_back_and_a_commit_returns_the_text`,
`a_host_that_is_down_fails_the_session_not_the_caller`,
`a_cancelled_finish_stops_waiting`, and
`a_commit_with_nothing_said_returns_no_text` in scribe/live.rs;
`the_job_deadline_grows_with_the_clip` and
`background_work_yields_to_dictation_sent_before_it_runs` in engine.rs;
`the_model_commands_are_list_use_status_check_and_transcribe` and
`commands_for_models_on_this_computer_are_gone` in control/cli/model.rs. The
client and live tests are unit tests with a fake server on loopback: they
prove what Hex sends and how it reads the answers the tests script, not that
ElevenLabs accepts those requests or answers in those shapes. Not verified
against ElevenLabs: any field, the PCM upload, the message names of the
realtime protocol, `HEX_ELEVENLABS_URL` against a real residency host, the
proxy path, and the connection warm-up's effect. No test covers the warm-up
or that the WebSocket bypasses the proxy; both are read from the code.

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
│       │   │   Final text is Batch, each dictation is sent to ElevenLabs
│       │   │   twice, roughly doubling your usage"
│       │   ├── Final text's own note, while such a lab is on: "<lab> is on
│       │   │   in Labs, so each dictation is sent to ElevenLabs twice,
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
        │   rate limit, connection lost, closed by ElevenLabs)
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
[transcription/scribe.rs](../../src/transcription/scribe.rs); `stream_wanted`
in [transcription/transcriber.rs](../../src/transcription/transcriber.rs); `stream`,
`provisional_only`, and `STREAM_FINISH_DEADLINE` in
[transcription/engine.rs](../../src/transcription/engine.rs); `finish_stream`
and `PauseCap` in
[transcription/engine/streaming.rs](../../src/transcription/engine/streaming.rs);
`PROVISIONAL` in
[transcription/realtime.rs](../../src/transcription/realtime.rs).

Checks: `settings_reach_the_next_request` in scribe.rs;
`a_provisional_session_never_gives_the_transcript` in scribe/live.rs (fake
server on loopback); `a_provisional_stream_is_told_apart_from_a_failed_one`,
`a_stream_that_heard_only_quiet_audio_falls_back_to_the_whole_clip`,
`source_labels_distinguish_fallbacks`,
`an_unusable_stream_falls_back_to_the_complete_clip`, and
`a_finish_without_a_stream_transcribes_the_clip_offline` in engine.rs (fake
streams and offline closures; no network);
`scribe_settings_default_to_the_accurate_path_and_round_trip` in
[app_settings.rs](../../src/app_settings.rs). Not verified against
ElevenLabs: either path end to end, how the two models' texts differ, and the
1.5 s finish deadline against the real commit round trip. Latency of both
paths is unmeasured.

### Language

```ts
Settings › General › Transcription › Language    // transcribe.language
├── Auto (default) -> no language_code is sent; Scribe detects the language
├── A named language -> its ISO code is sent with every request and session
├── The list -> Auto first, then the languages Hex names (languages.rs)
│   └── A saved code the list lacks (set from the CLI) shows as its own choice
├── hex model use <scribe_v3|mai_transcribe> --language <code|auto>
│   ├── Scribe: any ISO 639-1 or 639-3 code, two or three lowercase ASCII
│   │   letters; whether Scribe knows it is ElevenLabs' to say
│   ├── MAI-Transcribe-2.5: only its 65 languages (transcribe.mai-batch);
│   │   cy, hr, jv, my, sr have no live text (transcribe.mai-live)
│   ├── Anything else ("EN", "en-US", "english") -> refused
│   ├── Running Hex -> applies to its next dictation; none running -> saved
│   │   to settings.json here
│   └── Any other model -> refused, naming the two
├── Choosing the other model in Settings keeps the language when that model
│   takes it, else Auto
├── hex settings apply -> transcription.model and transcription.language;
│   both read-only to hex settings set
├── No saved selection -> Auto
├── Labs › keyboard-language and app switching change this language only
│   (README.md#switch-language-with-keyboard-layout,
│   README.md#switch-language-with-the-app-in-front)
└── settings.json -> "transcription": {"model": "scribe_v3"|"mai_transcribe", "language": "<code>|auto"}
    └── Written by upstream Hex -> any other saved model name loads as
        scribe_v3, the language is kept, removed keys are ignored
```

Source: [transcription/models.rs](../../src/transcription/models.rs)
(`TranscriptionSelection`, `validate`),
[transcription/languages.rs](../../src/transcription/languages.rs),
`language_row` in
[rune_ui/general/transcription.rs](../../src/rune_ui/general/transcription.rs),
`ScribeTranscriber::language` in
[transcription/scribe.rs](../../src/transcription/scribe.rs),
[control/cli/model.rs](../../src/control/cli/model.rs), and
[control/settings/registry.rs](../../src/control/settings/registry.rs).

Checks: `the_model_saves_as_its_wire_name`,
`a_selection_saved_by_upstream_hex_keeps_its_language`,
`a_request_naming_a_local_model_is_refused`,
`auto_and_iso_codes_validate_and_anything_else_does_not`,
`settings_offer_auto_first_and_every_named_language`, and
`a_language_scribe_cannot_be_told_falls_back_to_auto`,
`mai_transcribe_saves_and_loads_by_its_wire_name`, and
`each_model_takes_its_own_languages` in models.rs;
`a_selection_is_a_language_and_auto_sends_none` in scribe.rs;
`settings_saved_by_upstream_hex_load_as_scribe_with_their_language` and
`automatic_language_selection_round_trips_explicitly` in app_settings.rs;
`only_known_models_can_be_named_and_each_takes_its_languages` in
control/cli/transcribe.rs. Not verified against ElevenLabs: that Scribe
accepts each code the list names, what it answers for a code it does not
know, and Auto's detection.

### Scribe Settings

```ts
settings.json `scribe`                           // transcribe.settings
├── no_verbatim (false) -> General › Transcription › Leave out filler words
│   ├── "Also drops false starts and sounds that aren't speech"
│   ├── On -> no_verbatim=true on batch requests and live sessions
│   └── Applies to MAI-Transcribe-2.5 too: transcribeStyle clean on its batch
│       requests; its live model has no clean style
├── numbers_format (auto) -> General › Transcription › Numbers: Auto | Digits | Words
│   ├── Auto -> the field is not sent; Scribe chooses
│   ├── Batch requests only
│   └── Scribe only: the row is hidden while MAI-Transcribe-2.5 is selected
├── final_text (batch) -> General › Transcription › Final text, both models  // transcribe.final-text
├── hex settings get|set scribe.no_verbatim | scribe.numbers_format | scribe.final_text
├── Applied whenever settings load or save -> the next request uses them
└── A settings file without `scribe` loads the defaults
```

Labs › Remove filler words is a different thing: Hex's own text step on the
finished transcript ([labs.md](labs.md)), independent of `no_verbatim`.

Source: `ScribeSettings` and `apply` in
[transcription/scribe.rs](../../src/transcription/scribe.rs), `NumbersFormat`
and `multipart` in
[transcription/scribe/client.rs](../../src/transcription/scribe/client.rs),
[rune_ui/general/transcription.rs](../../src/rune_ui/general/transcription.rs),
and [control/settings/registry.rs](../../src/control/settings/registry.rs).

Checks: `settings_reach_the_next_request` in scribe.rs;
`a_clip_is_uploaded_as_raw_pcm_with_its_options` and
`defaults_send_no_optional_field_and_no_word_times` in scribe/client.rs (fake
server on loopback);
`scribe_settings_default_to_the_accurate_path_and_round_trip` in
app_settings.rs. Not verified against ElevenLabs: what `no_verbatim` and
`numbers_format` do to a real transcript. Not observed: the three rows in a
running window.

### Vocabulary As Keyterms

```ts
The saved vocabulary as Scribe keyterms          // transcribe.keyterms
├── Sent only while Labs › Vocabulary biasing is on AND vocabulary_boost is
│   not off; ElevenLabs bills keyterms extra
│   └── Light, Normal, and Strong send the same terms: Scribe takes no strength
├── Read at the start of each request and session, in list order
├── Batch -> up to 1000 terms, each at most 50 characters and 5 words, with
│   none of < > { } [ ] \; one `keyterms` form field per term
├── Live session -> up to 50 terms of at most 20 characters, same rules
├── A term over a limit is skipped, not cut; the rest are still sent
├── "Sounds like" spellings are not sent; rewriting and search use them
├── macOS dictation -> the focused mode's own terms first, then the shared list
└── Labs › Words on screen (macOS) -> the focused window's uncommon terms join one dictation's keyterms, never saved (vocabulary.md)
```

The list, its editor, and the other things that read it are in
[vocabulary.md](vocabulary.md).

Source: `keyterms` and `keyterms_of` in
[dictation/vocabulary.rs](../../src/dictation/vocabulary.rs); `keyterms`,
`keyterm_ok`, and `MAX_KEYTERMS` in
[transcription/scribe/client.rs](../../src/transcription/scribe/client.rs);
`url` in [transcription/scribe/live.rs](../../src/transcription/scribe/live.rs).
MAI-Transcribe-2.5's batch requests get the same filtered terms as a phrase
list (transcribe.mai-batch); its live model takes none.

Checks: `a_clip_is_uploaded_as_raw_pcm_with_its_options` in scribe/client.rs (fake
server on loopback: terms arrive as separate fields and refused ones are
left out); `audio_goes_up_partials_come_back_and_a_commit_returns_the_text`
in scribe/live.rs. No test covers the Labs gate or the boost switch in
`keyterms()`; they are read from the code. Not verified against ElevenLabs:
the limits themselves (taken from its API reference and keyterm guide), that
keyterms change a transcript, and what they cost.

### Retry And Failures

```ts
A batch request that fails                       // transcribe.retry
├── Retried once, 400 ms later, when the failure may pass
│   ├── Could not reach ElevenLabs (no network, DNS, TLS, connection lost)
│   ├── HTTP 5xx
│   └── HTTP 429 or a rate-limit status
├── Not retried
│   ├── A timeout: it already spent the clip's whole allowance
│   ├── A refused key, spent quota, another 4xx, an unreadable answer
│   └── A job its waiter already abandoned: nothing is sent
└── The second failure is the answer

Failure messages by cause                        // transcribe.failures
├── No key -> "no ElevenLabs API key is set (Settings › General, or `hex key set`)"
├── HTTP 401, or status invalid_api_key | missing_api_key
│   -> "ElevenLabs refused the API key; check it in Settings"
├── Status naming quota (ElevenLabs answers it with 401 too), or HTTP 402
│   -> "the ElevenLabs account has no transcription quota left"
├── HTTP 429, or a rate-limit status
│   -> "ElevenLabs is rate-limiting this account; try again shortly"
├── No network, DNS, TLS, timeout -> "couldn't reach ElevenLabs: <reason>"
├── HTTP 5xx -> "ElevenLabs failed (HTTP <status>)"
├── Another 4xx -> "ElevenLabs refused the request (HTTP <status>): <its
│   message, cut to 200 characters>"
├── A 2xx that is not the documented JSON
│   -> "ElevenLabs sent an answer Hex can't read: line <n>, column <n>"
├── Never carries the key, the audio, or the transcript
├── Live session failures are logged as the fallback's reason; the person
│   sees the batch request's result
├── Local API -> 500 transcription-failed with the message
└── hex model transcribe -> "couldn't transcribe it: <message>", exit 1;
    no speech -> exit 4, nothing printed
```

Source: [transcription/scribe/error.rs](../../src/transcription/scribe/error.rs)
(`from_response`), [transcription/error.rs](../../src/transcription/error.rs)
(`TranscribeError`, `Failure`, `retryable`), `transcribe` in
[transcription/scribe/client.rs](../../src/transcription/scribe/client.rs),
`receive` in
[transcription/scribe/live.rs](../../src/transcription/scribe/live.rs), `connect` in
[transcription/realtime.rs](../../src/transcription/realtime.rs),
`transcription_error` in
[local_api/transcriptions.rs](../../src/local_api/transcriptions.rs), and
`here` in [control/cli/transcribe.rs](../../src/control/cli/transcribe.rs).

Checks: `a_refused_key_is_named_whatever_the_body_says`,
`spent_quota_and_rate_limits_are_told_apart`,
`a_rejected_request_keeps_the_servers_reason`,
`a_server_failure_is_retried_and_its_audio_kept`, and
`a_long_server_message_is_clipped` in scribe/error.rs;
`a_refused_key_fails_at_once_without_a_retry`,
`a_server_failure_is_retried_once`, `a_second_server_failure_is_the_answer`,
`nothing_is_sent_for_a_cancelled_job`, `an_unreachable_host_is_named_as_such`,
and `an_answer_that_is_not_a_transcript_is_malformed` in scribe/client.rs
(fake server on loopback); `a_refused_key_fails_the_next_feed` in
scribe/live.rs; `an_azure_failure_never_names_elevenlabs` and
`only_a_passing_failure_is_retried_at_once` in error.rs;
`a_failed_request_to_a_service_says_why` in
local_api/transcriptions.rs; `a_file_with_no_audio_answers_no_speech` in
control/cli/transcribe.rs. The error bodies in these tests are written from
ElevenLabs' documentation. Not verified against ElevenLabs: the real status
codes and body shapes for a refused key, spent quota, and rate limiting, and
so whether each cause gets the message above. No test covers a timed-out
request skipping its retry.

### Kept Failed Clips

```ts
A dictation whose transcription fails            // transcribe.failed-clips
├── Kept when the same audio could still be transcribed later
│   ├── No key, a refused key, no quota, a rate limit, HTTP 5xx,
│   │   unreachable or timed out, an unreadable answer
│   ├── The same causes from Azure keep a clip too, as does a missing or
│   │   unusable Azure endpoint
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
    ├── Sends the WAV from the CLI's own process to the selected model's
    │   service with the saved language and settings; prints the text
    ├── Nothing is pasted, saved to History, or processed
    └── The clip stays until its age or the count removes it
```

Nothing retries a kept clip by itself. Outside this folder, dictation audio is
written to disk only by Labs › Keep recordings and the
`HEX_RETAIN_DICTATION_AUDIO` diagnostic.

Source: [transcription/failed_clips.rs](../../src/transcription/failed_clips.rs)
(`describe`, `keep_in`, `prune`), `worth_retrying_later` in
[transcription/error.rs](../../src/transcription/error.rs) (the same rule for
both services),
`finish` in [transcription/engine.rs](../../src/transcription/engine.rs)
(Linux and Windows), [macos_dictation.rs](../../src/macos_dictation.rs)
(macOS), and `run_here` in
[control/cli/transcribe.rs](../../src/control/cli/transcribe.rs).

Checks: `a_kept_clip_is_an_owner_only_wav_the_transcriber_reads_back`,
`only_the_newest_clips_are_kept`,
`old_clips_are_removed_when_a_new_one_is_kept`, and
`a_request_the_clip_would_fail_again_is_not_kept` in failed_clips.rs
(temporary folders); `a_server_failure_is_retried_and_its_audio_kept` and
`a_rejected_request_keeps_the_servers_reason` in scribe/error.rs. Unit tests
never write into this computer's data folder (`keep` returns nothing under
test), so no test covers a failed dictation producing a file and its message
end to end. Not observed: a kept clip retried with `hex model transcribe`
against ElevenLabs.

### File Transcription

New with the 2026-12 upstream merge: media files can be transcribed directly,
on every OS.

```ts
hex transcribe <file> [--language <code|auto>] [--json]   // transcribe.files
├── Reads WAV, M4A/MP4/MOV (AAC, ALAC), CAF, AIFF, MP3, FLAC, Ogg and WebM
│   (Vorbis, Opus); the format is detected from the contents, not the name
├── A file of any length is read in pieces of at most 30 s, in memory;
│   every piece is sent to ElevenLabs and the texts join with one space
├── Through the running Hex's local API when it runs (a piece queues behind
│   dictation there), or from this process when it doesn't; either way the
│   saved language and Scribe settings apply unless --language is given
├── --model takes scribe_v3 or mai_transcribe (default: the selected
│   model); anything else is refused before an upload
├── No API key (or no Azure endpoint) for that model -> refused before
│   anything is uploaded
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
`only_known_models_can_be_named_and_each_takes_its_languages`, and
`transcribing_here_without_a_key_is_refused_before_any_upload` in
control/cli/transcribe.rs (piece transcription is stubbed; nothing reaches
ElevenLabs). Not verified: a real media file end to end (the pre-merge verification transcribed WAV speech clips only), the compressed
format decoders, and the window drop target, which is a fixture only.

### Cost And Privacy

From ElevenLabs' published pricing and documentation, November 2026; Hex
measures and enforces none of it.

```ts
Cost
├── Scribe v3 batch -> about $0.20 per hour of audio
├── Scribe v3 Live -> about $0.22 per hour; a session is billed for all it
│   hears, which is why one opens only when its text is used
├── Keyterm prompting -> billed extra; sent only on request  // transcribe.keyterms
├── Silence is billed
│   ├── Dictation: a capture under the level-only silence gate is discarded
│   │   without a batch request; an open live session has already heard it
│   │   (dictation.md)
│   ├── Live session: long pauses are cut to 2.5 s and 0.3 s
│   └── Meetings: chunks that never reach speech level (-55 dBFS) are not sent
└── Sent twice (the session, then the whole clip): a dictation whose live
    text is shown under Final text: Batch, and a Final text: Live dictation
    whose session fails

Privacy
├── Audio and transcripts are handled under ElevenLabs' normal retention
│   policy; zero-retention mode is for its enterprise customers only
├── Recording a meeting sends the other participants' audio to ElevenLabs too
├── Sent with each request: the audio, the language, the settings above,
│   and vocabulary terms when biasing is on
└── On this computer: the key file, kept failed clips, and whatever
    History, Meetings, and Annotate retain by their own rules
```

`HEX_ELEVENLABS_URL` can point requests at an ElevenLabs data-residency host;
it changes where audio goes, not how long it is kept.

### MAI-Transcribe-2.5 On Azure

```ts
Choosing MAI-Transcribe-2.5                        // transcribe.mai
├── Settings › General › Transcription › Model -> MAI-Transcribe-2.5 · Microsoft
│   ├── Shows Azure endpoint, Azure API key, and Live deployment rows, and
│   │   "Audio you dictate is sent to Microsoft for transcription"
│   ├── Hides Numbers (Scribe only)
│   └── Hex can't dictate until an Azure API key and endpoint are set; the
│       listener waits, as it does without an ElevenLabs key
├── hex model use mai_transcribe [--language <code|auto>]
├── A normal choice, not a lab; Scribe stays the default
├── The first run still asks only for an ElevenLabs key; it passes when the
│   selected model is ready
├── No fallback: a failed Azure request is never sent to ElevenLabs, nor
│   the reverse
└── Language switching by keyboard layout or app changes only the language,
    on the selected model; the model-switch shortcut swaps both and so can
    move dictation between the services

Azure API key                                    // transcribe.mai-key
├── AZURE_SPEECH_API_KEY, else azure-speech.key beside settings.json
│   (0600 on Unix), with the same rules as the ElevenLabs key: trimmed,
│   never in settings.json, logs, errors, or replies, shown as ••••abcd
├── Settings › Azure API key: field, Save, Test key, Remove
│   ├── Test key needs a saved endpoint first
│   └── Get API key ↗ beside "sent to Microsoft" -> the Azure portal's form
│       for a Microsoft Foundry resource
│       (https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry);
│       the resource's Keys and Endpoint page then holds the key and endpoint
├── hex key set | status | clear | check --provider azure
│   └── check: no endpoint -> endpoint-missing; 404 -> endpoint-not-found
└── Checked without audio: the request's definition alone, POSTed to the
    batch endpoint; 2xx, 400, 415, or 422 (only the audio is missing) ->
    accepted; 401 -> refused key; 403 -> no access to the resource

Azure endpoint and live deployment               // transcribe.mai-endpoint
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
├── Settings › Azure endpoint and hex settings set mai.endpoint refuse an
│   address Hex can't send to, and say why
├── mai.streaming_deployment -> the resource's deployment of
│   MAI-Transcribe-2-Streaming; empty means that name
└── The resource should be in Sweden Central or Southeast Asia, the regions
    that serve both the batch and the live model

Whole clip -> MAI-Transcribe-2.5                   // transcribe.mai-batch
├── POST <endpoint>/speechtotext/transcriptions:transcribe?api-version=2025-10-15,
│   header Ocp-Apim-Subscription-Key
├── multipart/form-data
│   ├── definition -> enhancedMode MAI-Transcribe-2.5; transcribeStyle clean
│   │   (Leave out filler words on) or verbatim; timestamps word only for
│   │   callers that need word times, else none; profanityFilterMode None;
│   │   locales [<code>] unless Auto (Norwegian is sent as nb); phraseList
│   │   from the vocabulary under the same Labs gate and limits as Scribe's
│   │   keyterms
│   └── audio -> the clip as a 16 kHz mono 16-bit WAV built in memory,
│       padded with silence to 100 ms
├── Languages: af ar as az bg bn bs ca cs da de el en es et fa fi fil fr gl
│   gu he hi hu hy id is it ja kk kn ko lt lv mk ml mr ms nb ne nl no or pa
│   pl pt ro ru sk sl sv sw ta te th tr uk ur vi yue zh; Settings offers
│   only these
├── Answer -> combinedPhrases' text; words take their punctuation and
│   capitals from the phrase text, and words that don't spell it give way
│   to the whole phrase; segments as for Scribe
├── Retried once after 400 ms when the failure may pass; failures name
│   Azure ("Azure refused the API key; check it in Settings", …)
└── Through the computer's HTTPS proxy (net), like Scribe's requests

Live session -> MAI-Transcribe-2-Streaming       // transcribe.mai-live
├── Opened on the same conditions as Scribe's (transcribe.live): its text
│   shown, or Final text Live, and the model ready, and an endpoint with a
│   live address
├── There is no 2.5 live model: MAI-Transcribe-2-Streaming takes 60 of the
│   batch model's 65 languages. Welsh, Croatian, Javanese, Burmese, and
│   Serbian open no session ("MAI-Transcribe-2-Streaming doesn't take
│   Welsh…", logged); the whole clip decides, and no live text shows
├── WebSocket wss://<name>.services.ai.azure.com/mai/v1/realtime?intent=transcription,
│   header api-key
├── Waits for session.created, sends session.update (16 kHz PCM, the
│   deployment, the language or null, no turn detection, no noise
│   reduction), waits for session.updated; audio fed meanwhile waits
├── Audio -> input_audio_buffer.append, base64 PCM, at most 0.5 s each
├── delta -> finalized text, kept as sent; intermediate -> tentative text;
│   completed -> the segment's text
├── Commits: input_audio_buffer.commit at release and at the same long-segment
│   pauses as Scribe's; under 0.1 s since the last commit -> none sent
├── No phrase list and no clean style: live text is verbatim
├── Refused key -> "Azure refused the API key"; HTTP 404 at the upgrade ->
│   names the deployment to check; a session that is never configured fails
│   after 4 s
└── Connects directly: the HTTP proxy settings are NOT applied
```

Source: [transcription/mai.rs](../../src/transcription/mai.rs)
(`MaiSettings`, `endpoint_for`, `streaming_deployment`, `MaiTranscriber`,
`streams`), [transcription/mai/endpoint.rs](../../src/transcription/mai/endpoint.rs)
(`parse`), [transcription/mai/client.rs](../../src/transcription/mai/client.rs)
(`transcribe`, `definition`, `parse`, `check_key`),
[transcription/mai/error.rs](../../src/transcription/mai/error.rs),
[transcription/mai/live.rs](../../src/transcription/mai/live.rs),
[transcription/realtime.rs](../../src/transcription/realtime.rs),
[transcription/provider.rs](../../src/transcription/provider.rs),
[transcription/transcriber.rs](../../src/transcription/transcriber.rs),
[rune_ui/general/transcription.rs](../../src/rune_ui/general/transcription.rs)
(`model_row`, `endpoint_rows`, `deployment_row`), and
[rune_ui/api_key.rs](../../src/rune_ui/api_key.rs) (`save_endpoint`).

Checks: `a_clip_is_uploaded_as_a_wav_with_its_definition`,
`words_take_their_punctuation_from_the_text_and_form_sentences`,
`a_server_failure_is_retried_once`, `a_refused_key_fails_at_once`, and
`a_key_is_checked_without_audio` in mai/client/tests.rs;
`every_way_of_naming_a_resource_gives_the_same_addresses`,
`a_regional_endpoint_has_no_live_sessions`, and
`the_key_is_never_sent_unencrypted_to_another_computer` in mai/endpoint.rs;
`a_refused_key_a_spent_quota_and_a_forbidden_resource_are_told_apart` in
mai/error.rs; `the_session_is_configured_before_audio_and_a_commit_returns_the_text`,
`a_long_segment_is_committed_at_its_next_pause`, `a_refused_key_fails_the_next_feed`,
`a_missing_deployment_is_named`, and `a_session_that_is_never_configured_fails`
in mai/live/tests.rs; `an_azure_key_is_checked_only_at_a_saved_endpoint` and
`only_an_endpoint_hex_can_send_to_is_saved` in rune_ui/api_key.rs;
`an_azure_endpoint_is_saved_only_when_hex_can_send_to_it` in
control/settings.rs; `each_model_is_gated_by_its_own_service` in
local_api/key.rs; `a_swap_can_move_dictation_to_the_other_service` in
other_model.rs. All run against fake servers on loopback, scripted from
Microsoft's documentation. The owner uses Hex with MAI-Transcribe-2.5 on a real Azure resource (reported 2026-12-03); which paths that covers (batch, live text, meetings, captures) and on which OS isn't recorded. No check
below was recorded against it, so the key check's 400-without-audio answer,
the phrase-list limit, the realtime protocol's event names and order (if
live text wasn't used), the empty-commit error code, error bodies, latency,
and cost remain unconfirmed.
[`scripts/mai-probe.py`](../../scripts/mai-probe.py) probes them with a real
key (billed); [the plan](../plans/mai-transcribe.md) lists what to check.

Microsoft's published prices (December 2026): MAI-Transcribe-2.5 batch about
$0.10 per hour of audio, the live model about $0.54 per hour (introductory
through 2026-12-31). Microsoft says fast transcription keeps neither
the audio nor the transcript. Recording a meeting with this model sends the
other participants' audio to Microsoft.

## Verified Against ElevenLabs

On 2026-11-11, on Linux, with a key restricted to Speech to Text:

- The batch request Hex sends is accepted with every field it can carry
  (`the_real_api_accepts_the_request_hex_sends`, opt-in).
- `hex model transcribe` returned two speech clips (2.9 s and 9.8 s) word for
  word, and `hex key check` accepted the key.
- A good key's check answers 400 `invalid_parameters` (only the audio is
  missing), an unknown key 401 `invalid_api_key`, and account endpoints
  (`/v1/user`, `/v1/models`) answer a restricted key 401 `missing_permissions`,
  which is why the check does not use them.
- The realtime session shows partial text while audio streams, and its text
  was correct on a 2.9 s clip and, with the session's own commits at pauses,
  on a 41.8 s clip (`the_real_live_api_streams_partials_and_commits_the_text`,
  opt-in; `HEX_LIVE_TEST_WAV` names another clip).
- ElevenLabs commits on its own after about 35 s of uncommitted audio, cutting
  mid-word ("sparkle-"), and the manual commit after it came back with empty
  text although partials for the remaining speech had arrived (seen on every
  attempt). Hex therefore commits a long segment itself and treats a session
  that was committed for it, or that returns nothing for words it showed, as
  unusable (see the realtime map above).
- Latency from this computer, median of 5 runs (3 for the long clip's live
  path), measured by [`scripts/scribe-latency.py`](../../scripts/scribe-latency.py):

  | Clip | Batch: request to text | Live: commit to text |
  | --- | --- | --- |
  | 2.9 s | 463 ms | 177 ms |
  | 9.8 s | 821 ms | 174 ms |
  | 41.8 s | 1.5 s | 160 ms |

  The batch figures include a new TLS connection for each request. Hex opens
  its connection when a capture starts, so its own batch time should be
  lower; that was not measured.

## Not Verified

- **The 2026-12 upstream merge is unverified:** the full test suite is still being fixed, the goldens need regeneration on Linux, and nothing was runtime-tested after the merge. The 2026-11-11 ElevenLabs verification above and every observation in this file predate the merge.
- A dictation from key press to pasted text: the shortcut, the microphone
  path, pasting, and the first-run onboarding were not exercised by a person.
  The app itself was installed with `scripts/install-linux.sh` and launched on KDE Plasma (Wayland)
  on 2026-11-11: the window opened, KDE's portal granted the shortcuts, the
  listener reported Enabled, and the running service transcribed speech clips
  sent to its local API with the saved key
  (2.9 s of speech in about 0.45 to 0.5 s, 9.8 s in about 0.85 s, as its own
  log timed the requests).
- Anything with MAI-Transcribe-2.5 against Azure: see
  [MAI-Transcribe-2.5 On Azure](#mai-transcribe-25-on-azure).
- What `no_verbatim`, `numbers_format`, and keyterms do to a transcript (they
  are accepted; their effect was not inspected), the real answers for spent
  quota and rate limits, and meetings, captures, and `/streams` against the
  real service.
- Windows: type-checked by cross compilation only; never run.
- macOS: edited without being compiled or run.
- A listed check is a locator, not a recorded passing run.
