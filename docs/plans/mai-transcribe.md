# MAI-Transcribe-2.5 On Azure

A second transcription service beside ElevenLabs Scribe: Microsoft's
MAI-Transcribe-2.5 (batch) and MAI-Transcribe-2-Streaming (live), on the
person's own Azure resource. Built in December 2026. This file records the
design as built, what each Hex feature maps to, and what is still unverified.
The user-facing behavior is mapped in
[features/transcription.md](../features/transcription.md).

**Superseded in part (2026-12-03):** ElevenLabs Scribe was removed, so
MAI-Transcribe-2.5 is now the only model
([meetings-speakers-and-video.md](meetings-speakers-and-video.md) Phase 1).
`Provider`, `--provider`, the `provider` reply field, the Model row, and the
`scribe.*` settings described below are gone; the Final text and filler-word
choices live in `transcript.*`, and the first run asks for the endpoint and
key ("Connect Azure"). The rest of this file is kept as the record of the
two-service design.

**Status: implemented and in use.** Every request shape below is written
from Microsoft's public-preview documentation and unit-tested against fake
servers on loopback. The owner uses Hex with MAI-Transcribe-2.5 on a real Azure resource (reported 2026-12-03); which paths that covers (batch, live text, meetings, captures) and on which OS isn't recorded. The checklist under
[Verify With A Real Resource](#verify-with-a-real-resource) was partly
worked through on 2026-12-03 (see
[features/transcription.md](../features/transcription.md#verified-against-azure)).

## Decisions

- **A normal choice, not a lab.** Settings › General › Transcription › Model
  offers Scribe v3 · ElevenLabs (the default) and MAI-Transcribe-2.5 ·
  Microsoft. In this fork new features need not land in Labs (`AGENTS.md`).
- **The newest batch model, no version switch.** Built on MAI-Transcribe-2
  and moved to MAI-Transcribe-2.5 the day it shipped (2026-12-03): fewer
  errors in every language Microsoft measured, five more languages, the
  same price and request. Azure has no "latest" alias, so Hex names the
  version in one constant (`mai::MODEL`); the wire id `mai_transcribe`
  carries no version, so the next model changes only that constant and the
  language list. The live model is still MAI-Transcribe-2-Streaming.
- **No fallback.** Audio goes only to the selected model's service; a failed
  Azure request is never retried at ElevenLabs, nor the reverse.
- **Straight to Azure.** An endpoint and a key, not a relay such as
  OpenRouter, so no third company receives the audio.
- **First run stays ElevenLabs-only.** Onboarding still asks for the
  ElevenLabs key; it passes when the selected model is ready, so a person
  who set up Azure first is not stopped.
- **Automatic switches change only the language.** Keyboard-layout and
  app/mode switching apply their language to the selected model, so they
  never move audio to another service. Labs › Model switch shortcut swaps
  the full {model, language} pair and so can move between services, which
  makes comparing them a key press.

## Design

```ts
TranscriptionSelection { model, language }       // unchanged shape
├── TranscriptionModelId::ScribeV3 | MaiTranscribe -> .provider()
├── Provider::ElevenLabs | Azure                  // provider.rs
│   ├── name ("Azure"), company ("Microsoft"), keys(), key_flag()
│   └── wire: elevenlabs | azure (additive `provider` in control replies)
├── Transcriber::Scribe | Mai                     // transcriber.rs, the engine's model
│   ├── request (batch), with_stream (live), streams()
│   ├── stream_wanted(model, live_text): ready, and Azure needs a live address
│   └── warm: HEAD to the selected service's batch host (http.rs)
├── TranscribeError { provider, failure }         // error.rs, one type for both
│   └── retryable / worth_retrying_later: the same rules for both services
├── api_key::ELEVENLABS | AZURE                   // api_key.rs (moved from scribe/key.rs)
├── realtime::Session + Protocol                  // realtime.rs, shared live session
│   ├── scribe/live.rs: ElevenLabs' protocol
│   └── mai/live.rs: Microsoft's protocol
└── mai.rs: MaiSettings (settings.json `mai`), endpoint, MaiTranscriber
    ├── mai/endpoint.rs: resource name or address -> batch + live addresses
    ├── mai/client.rs: the batch request and the key check
    └── mai/error.rs: Azure's answers -> Failure
```

### Endpoint

`mai.endpoint` in `settings.json`, overridden by `AZURE_SPEECH_ENDPOINT`.
A bare resource name (`hex-sweden`) or any of its addresses on
`cognitiveservices.azure.com`, `services.ai.azure.com`, or `openai.azure.com`
gives batch `https://<name>.cognitiveservices.azure.com` and live
`wss://<name>.services.ai.azure.com`. A regional endpoint
(`<region>.api.cognitive.microsoft.com`) is batch-only. Another https host
is used as it is (custom domain, sovereign cloud). Only https is accepted off
loopback, because the key travels in a header.

`mai.streaming_deployment` names the resource's deployment of the live
model; empty means `MAI-Transcribe-2-Streaming`.

### Batch

`POST {batch}/speechtotext/transcriptions:transcribe?api-version=2025-10-15`,
header `Ocp-Apim-Subscription-Key`, multipart:

- `definition`:
  `{"enhancedMode":{"enabled":true,"model":"MAI-Transcribe-2.5","modelOptions":{"transcribeStyle":"verbatim"|"clean","timestamps":"word"|"none"}},"profanityFilterMode":"None","locales":["<code>"],"phraseList":{"phrases":[…]}}`;
  `locales` only when a language is chosen (`no` is sent as `nb`),
  `phraseList` only with vocabulary biasing on.
- `audio`: a 16 kHz mono 16-bit WAV built in memory (MAI takes no raw PCM),
  padded with silence to 100 ms.

The answer's `combinedPhrases` is the text; `phrases[].words` carry times,
and take their punctuation and capitals from the phrase text (words that
don't spell the text give way to the whole phrase). Failures are retried once
after 400 ms when they may pass, as Scribe's are.

The key check sends the definition with no audio: Azure authenticates first,
so 2xx, 400, 415, or 422 means the key is accepted; 401 is a refused key,
403 a key without access to the resource, 404 a wrong endpoint.

### Live

`wss://{name}.services.ai.azure.com/mai/v1/realtime?intent=transcription`,
header `api-key`. The server sends `session.created`; Hex sends
`session.update` (16 kHz PCM, `transcription.model` = the deployment,
`language` or null, `turn_detection` null, `noise_reduction` null) and waits
for `session.updated` before any audio (audio fed meanwhile is queued).
Audio is `input_audio_buffer.append` with base64 PCM16LE; Hex commits with
`input_audio_buffer.commit` at release and at long-segment pauses
(`CommitPolicy`, shared with Scribe). `…transcription.delta` is finalized
text, kept exactly as sent; `…intermediate` replaces the tentative suffix;
`…completed` is a segment's final text. `error` and `…failed` end the
session; an empty-commit error is read as nothing to commit. A session the
service completes unasked keeps its text (unlike Scribe, whose own commits
lose words).

## What Each Feature Gets Under MAI

```ts
Dictation, meetings, captures, dropped files,     -> batch requests, as with Scribe
History "Transcribe again", hex transcribe
Live text, Live typing, Final text: Live, the      -> live sessions on the deployment
practice field, /dictations partials, /streams
Leave out filler words (scribe.no_verbatim)        -> transcribeStyle clean (batch only)
Numbers (scribe.numbers_format)                    -> no equivalent; row hidden
Vocabulary biasing                                 -> phraseList (batch only; the live model takes none)
Languages                                          -> MAI-Transcribe-2.5's 65; Hex's mt, km and others not offered
Live text in cy, hr, jv, my, sr                    -> no session (the live model has MAI-Transcribe-2's 60); batch decides
Failed clips                                       -> kept for the same causes, plus a missing endpoint
Local API                                          -> default model = the selected one; per-model key gate
```

Cost (Microsoft, December 2026): about $0.10 per audio hour batch
(MAI-Transcribe-2.5) and $0.54 per hour live (introductory through
2026-12-31). Microsoft says fast
transcription stores neither audio nor transcript.

## Set Up A Resource

1. Create a Microsoft Foundry resource in **Sweden Central** or
   **Southeast Asia**, the regions that list both the batch and the live
   model (batch alone is also in Central India, East US, North Europe, West
   Europe, and West US; live alone also in Central US and East US 2).
   Settings' Get API key opens the portal's form for one
   (`https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry`);
   once it is deployed, Go to resource › Keys and Endpoint shows KEY 1 and
   the endpoint.
2. For live text, deploy `MAI-Transcribe-2-Streaming` in the Foundry portal;
   if the deployment gets another name, save it as
   `hex settings set mai.streaming_deployment <name>`.
3. In Hex: Settings › General › Transcription › Model → MAI-Transcribe-2.5,
   then the endpoint and key; or
   `hex model use mai_transcribe`, `hex settings set mai.endpoint <name>`,
   `hex key set --provider azure`, `hex key check --provider azure`.

## Verify With A Real Resource

[`scripts/mai-probe.py`](../../scripts/mai-probe.py) reads
`AZURE_SPEECH_API_KEY` and `AZURE_SPEECH_ENDPOINT` from the environment and
sends the requests Hex sends. Every run is billed. Check, in order:

- [x] The key check: a good key without audio answers 400 ("Audio data must
  be provided."), a wrong key 401 (2026-12-03).
- [x] A batch request with the exact definition, word timestamps, and
  diarization: accepted; the answer has `combinedPhrases` and
  `phrases[].words` in the shape `mai/client.rs` parses (2026-12-03).
- [ ] A clip under 100 ms (padded) and a silent clip: what comes back.
- [x] The phrase-list limit: at most 10,000 nonempty terms of at most 50
  characters; one more fails the whole request (2026-12-03). Hex now sends
  exactly that.
- [ ] Error bodies for a refused key, a wrong endpoint, and a rate limit, so
  `mai/error.rs` names each.
- [ ] Batch latency on dictation-length clips (Scribe's comparison is moot
  since its removal; a 69 s clip with diarization answered in 2.2 s).
- [ ] Live (`--live`): the handshake order and event names above, that deltas
  and intermediate text behave as described, the commit's answer, what an
  empty commit answers (its error code), and commit-to-text latency.
- [ ] Then a real dictation in the app, with and without live text, and a
  failed-then-retried clip.
