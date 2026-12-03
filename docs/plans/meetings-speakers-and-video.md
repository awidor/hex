# Meetings: Speakers, Subtitles, And Video On MAI-Transcribe-2.5

Plan, December 2026. Phases 1 (Scribe removed), 2 (diarization in the
client), 3 (speakers in the meeting model), 4 (the diarized final pass), 5
(word-timed subtitles), 6 (import on every OS), 7 (video subtitles), and 8
(naming: rename, This is me, calendar hints, suggestions from the notes
pass) are built. See `docs/features/meetings.md` for what ran against Azure.
The owner's decisions
(2026-12-03): MAI-Transcribe-2.5 becomes the only transcription model and
Scribe v3 is removed now. Meetings diarize both tracks. Video gets subtitles as a soft track
muxed into a copy of the file. The new meeting features ship as normal
features, not Labs.

MAI-Transcribe-2.5 is already in real use: the owner uses Hex with it on a
real Azure resource (reported 2026-12-03), so removing Scribe takes away no
path in use. The 2026-12-03 probe (`scripts/mai-probe.py --diarize`,
[features/transcription.md](../features/transcription.md#verified-against-azure))
measured diarization: phrase-level `speaker` (words carry none), and whole
recordings diarized up to 120 minutes / 230 MB at about 0.57 s per minute of
audio, sometimes with one spurious extra speaker at 60 and 120 minutes.

## What MAI-Transcribe-2.5 Gives Us

Sources: Microsoft's model card (2026-12-01) and the MAI-Transcribe and
fast-transcription pages on Microsoft Learn (2026-12-03).

```ts
POST {batch}/speechtotext/transcriptions:transcribe?api-version=2025-10-15
├── diarization: { enabled: true, maxSpeakers?: 2..35 }
│   ├── each phrase gets speaker: int, numbered within that request only
│   ├── mono only; multichannel diarization isn't supported (we send each track on its own)
│   └── "supports shorter recordings than transcription without diarization": no number given
├── modelOptions.timestamps: "word" -> phrases[].words[] with offsets
├── phrases[].locale -> language per phrase (code switching, automatic language ID)
├── phraseList.phrases -> at most 10,000 nonempty terms of at most 50 characters (probed)
├── audio: WAV, MP3, FLAC, Ogg-Opus; < 2 h and < 250 MB
└── $0.10 per audio hour; 600 requests/min, 100 audio hours/day by default
```

Two facts shape everything below:

- **Speaker numbers don't carry across requests.** Meetings send 6–10 s chunks
  while recording (`meeting/transcript.rs`, `CHUNK_TARGET`/`CHUNK_MAX`), so the
  live transcript can't be diarized. Speakers come from one request per track
  (or a few overlapping windows) after Stop.
- **The diarization length limit isn't documented.** At 16 kHz mono 16-bit,
  one hour of WAV is 115 MB. The probe diarized 120 minutes (230 MB) in one
  request, so a track goes whole up to 110 minutes; a longer one is cut into
  windows with 2 minutes of overlap whose speakers are matched by shared
  speaking time.

## Phases

```mermaid
flowchart LR
  P1[1 Remove Scribe] --> P2[2 MAI diarization client]
  P2 --> P4[4 Diarized final pass]
  P3[3 Speakers in the meeting model] --> P4
  P4 --> P5[5 Word-timed subtitles]
  P2 --> P6[6 Import any audio or video]
  P5 --> P7[7 Subtitles into the video]
  P6 --> P7
  P3 --> P8[8 Naming speakers]
```

Phase 3 can start next to Phase 2. Each phase is one change that passes
`scripts/check` on its own and updates its feature map
(`docs/features/*.md`) and `AGENTS.md` in the same change.

### 1. Remove Scribe v3 (MAI only)

This is a clean cutover with no ElevenLabs code left behind. Roughly 105
files name Scribe or ElevenLabs.

```ts
Delete
├── transcription/scribe.rs, scribe/{client,live,error}.rs, scripts/scribe-latency.py
├── transcription/provider.rs (Provider): one service, so the abstraction goes
├── Transcriber::{Scribe,Mai} -> MaiTranscriber directly (transcriber.rs)
├── realtime::Protocol trait -> folded into MAI's protocol (one adapter, so no seam)
├── api_key::ELEVENLABS, ELEVENLABS_API_KEY, HEX_ELEVENLABS_URL
└── i18n/scribe.rs -> strings rewritten for Azure (every interface language, as the i18n test requires)

Keep, changed
├── TranscriptionModelId: one id, mai_transcribe, the default
│   └── a saved scribe_v3 or any other name loads as mai_transcribe; the language is kept
│       when MAI has it, else auto (e.g. mt, km); requests naming scribe_v3 are refused
├── settings.json `scribe` -> `transcript.clean` (was no_verbatim), `transcript.final_text`;
│   numbers_format dropped; one-time migration `scribe-removed` in `migrations`;
│   hex settings keys renamed (every_persisted_setting_has_a_cli_key)
├── elevenlabs.key: left on disk, never read; the docs say it can be deleted
├── Onboarding key step -> "Connect Azure": endpoint + key, checked with mai::check_key_at
│   off the UI thread; Get API key opens the Foundry resource form
├── Settings › General › Transcription: no Model row, no Numbers row; endpoint, key,
│   live deployment, language, final text, filler words
├── Labs › Model switch shortcut -> swaps the language only (keys keep their names)
├── Labs › Vocabulary biasing: MAI 2.5 limits (10,000 terms of ≤ 50 characters; the live
│   model takes none); the "billed extra" copy is dropped
├── hex key: no --provider; control replies drop `provider` -> CONTROL_VERSION 8, docs/cli.md
├── Local API: the model parameter takes mai_transcribe only; /capabilities unchanged
└── Annotate (crates/capture) narration copy: Azure, not ElevenLabs
```

Docs: `AGENTS.md` (the fork preamble, architecture, invariants), `README.md`,
`ROADMAP.md`, `docs/features/{README,transcription,labs,meetings,dictation,capture,control-cli,vocabulary,recovery}.md`,
`docs/{linux,windows,cli,streams,nix,perf}.md`, and
`docs/plans/mai-transcribe.md` (status: the only model).

Check: `scripts/check`. The Transcription section and onboarding goldens
change, so trigger `regen-goldens` on `dev` (this Mac can't render them),
review every image, and run `scripts/check-onboarding.sh` on Linux. Then one
real dictation after the cutover, since the settings migration and onboarding
changed.

### 2. Diarization in the MAI client

```ts
mai::client::Clip
├── + diarize: Option<Diarize { max_speakers: Option<u8> }>   // definition.diarization
└── Phrase parses speaker and locale
transcription::transcript
└── TranscriptSegment + speaker: Option<u16> (serde default, skipped when None);
    words take their phrase's speaker
mai::long_audio (new): one track -> windows -> one Transcript
├── whole track in one request when it fits WINDOW (from the probe; 30 min to start)
├── otherwise windows overlapping by 2 min
│   ├── speakers matched across each overlap by shared speaking time
│   │   (greedy on the time-intersection matrix; ≥ 2 s and ≥ 50% of the
│   │   later window's speech in the overlap, else a new speaker)
│   └── words in the overlap spliced at its midpoint (reusing meeting/transcript/seam.rs)
└── each window's answer saved as it arrives (owner-only), so a quit resumes
    instead of sending the audio again
```

Upload format: WAV first, since the code already builds it. FLAC (pure-Rust
`flacenc`, lossless, about half the bytes, to be measured) only if the probe
shows uploads are what makes the pass slow.

Probe: `scripts/mai-probe.py --diarize <file>` sends the exact definition and
records the answer shape, the longest recording diarization accepts (try 30,
60, 90, 120 minutes), and the latency. Billed; the owner runs it.

Check: client tests against the loopback fake server
(`transcription/test_server.rs`): definition shape, speaker parsing, window
splitting, and speaker matching on synthetic answers (including a speaker who
is silent during an overlap).

### 3. Speakers in the meeting model

```ts
TranscriptEntry + speaker: Option<u16>          // transcript.ndjson; older builds ignore it
MeetingManifest
├── + speakers: [{ id, source, name?: String, is_you: bool }]
└── + diarization: Done | Failed { error } | NotRun
Labels (meeting/entry.rs) -> name-aware, the one place every printer asks
├── call, not diarized: You / Them (unchanged)
├── call, diarized: You, then Speaker 1..N numbered by first words across the meeting
├── imported: Speaker 1..N (was one `Speaker`)
└── a name replaces "Speaker N" everywhere it is printed
Turns: same speaker (not just the same track) within 3 s -> one turn
Talk time per speaker, from word times -> detail card, hex meetings show --json
```

Every printer goes through `Labels`: the Markdown export, `transcript.md`,
subtitles, `hex meetings show|search`, MCP (`speaker` filter: you, them, a
name, or `speaker-N`; drop "remote speakers are not separated" from its
description), notes and chapter prompts (speaker names replace "Them" so notes
can say who owns an action item), and the pane.

JSON: `speaker` and `speakers` are additive, so the transcript CLI stays on
version 1 (`docs/transcript-cli.md`).

Check: `scripts/check meeting::`. The meetings scenes gain diarized fixtures,
so regenerate the goldens again.

### 4. The diarized final pass

```ts
Stop
├── rolling transcript -> shown at once, as today (You / Them)
├── per track with speech: mai::long_audio on its WAV, with diarization and word times
│   ├── runs on its own HTTPS agent, NOT the dictation engine: one 30-minute request
│   │   would hold dictation for its whole upload and answer
│   ├── starts only while dictation is idle and runs at background priority;
│   │   a dictation sent meanwhile goes out on its own connection
│   └── status: "Identifying speakers…"
├── microphone track
│   ├── one speaker -> You
│   └── several -> the one with the most speech is You, the rest numbered;
│       "This is me" on any speaker moves You
├── echo suppression runs on the diarized entries as today (join_entries);
│   a speaker left with no lines (speaker bleed) is dropped before numbering
├── published atomically as the final transcript; Markdown exported
└── failure (network, limit, quota) -> the rolling/chunked transcript is published
    as today with You / Them, diarization: Failed { error };
    the pane offers "Identify speakers" while the WAVs are still kept
```

Invariant changes (AGENTS.md): meeting transcription still defers to
dictation chunk by chunk while recording, but the final pass no longer goes
through the engine. A meeting's audio is sent twice (rolling chunks, then the
whole tracks), which comes to about $0.20 per meeting hour. Quitting during
the pass keeps `final.pending` plus the saved window answers, and the next
launch finishes from there. That is the "resumable final transcription" in
ROADMAP.

Check: `scripts/check meeting::` with a fake `long_audio` (no network):
fallback on failure, resume after a simulated quit, You chosen on the
microphone track, and echo-only speakers dropped. Then a real two-person call,
recorded and diarized (billed). Count misattributed turns by hand.

### 5. Word-timed subtitles

`control/transcript_cli/subtitles.rs` writes one cue per entry today. A
cue builder (in `meeting/`, shared by the CLI and the pane) uses the word
times kept from the final pass instead:

- at most 2 lines of 42 characters and 7 s per cue, at least 1 s on screen;
  break at sentence ends, pauses ≥ 600 ms, and speaker changes
- VTT `<v Name>`; SRT prefixes the name only when the speaker changes
- word times kept in `words.ndjson` beside the transcript (owner-only), so
  `transcript.ndjson` stays as it is; meetings without word times fall back
  to one cue per entry

Entry points: `hex meetings show <id> --srt|--vtt` (unchanged flags, better
cues), and Save subtitles… on the pane's detail card.

Check: cue-builder unit tests (line length, duration, speaker change, CJK
text without spaces via `cjk_spacing.rs`).

### 6. Import any audio or video, on every OS

The import lab is macOS only and decodes through a native bridge
(`meeting/import.rs`). Symphonia (`transcription/pieces/media.rs`, already
built with `isomp4`, `mkv`, `aac`, `ogg`, and Opus through `opuscule`) reads
MP4, MOV, M4V, MKV, and WebM audio on every OS. Importing becomes a normal
Meetings action:

```ts
Meetings header -> Import… (audio or video), or drop a file on the pane
├── decoded through pieces/media into the 16 kHz track; the original is
│   referenced (source_media: path, kind, duration), never copied
├── diarized like a recording (Phase 4): Speaker 1..N
└── notes, search, MCP, and export as for any meeting
Unsupported codec (AC-3/E-AC-3, DTS) -> refused naming the codec
```

The macOS FFI decoder and Labs › Import audio (`labs::Feature::MeetingImport`)
go away. `hex meetings` stays read-only, so the CLI entry point is a control
command carried out by the running app: `hex import <file>` (`control`,
`docs/cli.md`).

Check: `scripts/check meeting::import` with small fixture files (MP4/AAC,
WebM/Opus, MKV) under `tests/fixtures`.

### 7. Subtitles into the video

```ts
Imported video, final transcript published
├── detail card: "Add subtitles to video" -> <stem>.subtitled.<ext> beside the
│   original; never overwrites (numbered like export_name.rs)
├── ffmpeg -i video -i cues -map 0 -map 1 -c copy
│   ├── .mp4/.mov/.m4v -> -c:s mov_text   .mkv -> -c:s srt   .webm -> -c:s webvtt
│   ├── language metadata from the phrases' majority locale (ISO 639-2)
│   └── existing streams and subtitle tracks kept; no re-encode
├── run through desktop/background_process, bounded, cancelled on quit
└── no ffmpeg -> refused naming the package; Save subtitles… still works
hex transcribe <video> --srt|--vtt [--embed]: the same, with no meeting record
```

Using ffmpeg is the boring choice: Linux Annotate already runs it as a child
(`crates/capture/src/linux/media.rs`), and a pure-Rust MP4 rewriter would mean
rebuilding the moov box and its chunk offsets. A native AVFoundation path on
macOS comes later, and only if asked for.

Check: a mux test on a 2 s fixture per container, gated on `ffmpeg` being on
PATH, then `ffprobe` shows the subtitle stream. Not run on macOS or Windows
in this fork; say so in `docs/features/meetings.md`.

### 8. Naming speakers

- Rename a speaker on the detail card. Names are stored in the manifest. The
  exported Markdown is rewritten only while it still matches `export_sha256`,
  so an edited copy stays as the user left it.
- macOS calendar: the attendee count sets `maxSpeakers` (clamped 2–35), and
  attendee names are offered as suggestions and sent as phrase-list terms
  (MAI 2.5's 10,000-word list) for that meeting's final pass.
- Notes pass (Apple Intelligence or OpenCode, as configured): suggests names
  from how people address each other ("Speaker 2 → Maria?"). It is shown as a
  suggestion and applied only on click.

Check: rename and re-export tests, a suggestion parser test on fixture notes,
and goldens for the speaker chips.

## Not In This Plan

- Speaker identity across meetings (voice embeddings): MAI returns none.
- Diarization during the recording: speaker numbers only hold within one request.
- Burned-in captions, translation, and semantic search embeddings.
