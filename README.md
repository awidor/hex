# Hex (cloud transcription fork)

Voice dictation for Linux: hold a key, speak, let go, and the text is pasted
into whatever app you're in. This is a personal fork of
[anomalyco/hex](https://github.com/anomalyco/hex) (MIT) that transcribes
through a cloud API instead of speech models on the computer: Microsoft's
[MAI-Transcribe-2.5](https://learn.microsoft.com/azure/ai-services/speech-service/mai-transcribe)
on your own Azure resource. (It used ElevenLabs Scribe until 2026-12.)

It is developed on Linux (KDE Plasma on Wayland): there it compiles, its unit
tests pass, and it installs and starts. A dictation spoken into the
microphone and pasted has not been tried yet (see [Not verified](#not-verified)).
The Windows and macOS code from upstream is still in the tree, but in this
fork the Windows code has only been type-checked by cross compilation and
never run, and the macOS code compiles but the app was never run.

## Privacy

Hex sends your audio to your Azure resource for every transcription: each
dictation, each chunk of a recorded meeting, an Annotate narration, History's
"Transcribe again", a request to the local HTTP API, `hex transcribe`, and
`hex model transcribe`. It is not private and it does not work offline.
Nothing is transcribed on the computer. Microsoft says MAI-Transcribe's fast
transcription keeps neither the audio nor the transcript. Recording a meeting
sends the other participants' audio to Microsoft too.

## Requirements

- An Azure resource with MAI-Transcribe-2.5: its endpoint and API key.
  Without them Hex shows "API key required" and does not listen.
- A network connection whenever you dictate.
- A Vulkan driver, for the window only (the UI draws through wgpu).
- On Wayland, `wl-clipboard`, and `wtype` on wlroots compositors and niri.

## Build and install (Linux)

Nothing is published from this fork: no downloads, packages, releases, or
automatic updates. Install it from a checkout of this repository (branch
`dev`), as your desktop user. You need a stable Rust toolchain and the
libraries listed in [docs/linux.md](docs/linux.md#dependencies).

```sh
./scripts/install-linux.sh
~/.local/bin/hex settings set mai.endpoint my-resource   # your resource's name or endpoint
~/.local/bin/hex key set                                 # paste the resource's key
~/.local/bin/hex
```

`scripts/install-linux.sh` runs `cargo build --locked --release` and installs
the result for the current user, without root: the executable under
`~/.local/share/hex/versions/<version>/`, a `~/.local/bin/hex` link, a launcher
entry, an autostart entry, and a `hex.service` systemd user unit. Run it again
to install a newer build. `./scripts/install-linux.sh uninstall` removes the
application and keeps settings, logs, and the saved key.

`scripts/build-linux.sh` only builds: it copies the release executable to
`dist/` and installs nothing.

The updater is permanently off. Upstream's update channels publish upstream
Hex, which would replace this fork, so Hex never checks for, downloads, or
installs an update. To update, pull and run the install script again.

## Azure resource and key

Create a Microsoft Foundry resource in Sweden Central or Southeast Asia, the
regions that serve both the batch and the live model. The window's Get API
key buttons (the first run's key step and Settings › General › Transcription)
open the Azure portal's
[resource form](https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry);
once it is deployed, its Keys and Endpoint page holds the key and endpoint.
Set them in one of these ways:

- The first run's "Connect Azure" step, or Settings › General › Transcription.
- `hex settings set mai.endpoint <name or endpoint>`, then `hex key set` and
  paste the key at the prompt (or `hex key set < key.txt`).
- The environment variables `AZURE_SPEECH_ENDPOINT` and
  `AZURE_SPEECH_API_KEY`, which win over the saved ones.

The saved key is the file `azure-speech.key` in Hex's data folder
(`~/.local/share/hex`), readable only by you. It is never written to
`settings.json` or logged, and Hex shows only its last four characters.
`hex key status` says which key is in use, `hex key check` asks Azure whether
it accepts the key without sending audio, and `hex key clear` removes the
saved one. An `elevenlabs.key` left by an older build is never read.

On Linux, save the key and endpoint rather than exporting the variables. Hex
normally runs as a systemd user service that does not inherit your shell's
environment, so a variable exported in a terminal reaches the commands you
run there (`hex model transcribe`, `hex key check`, a foreground
`hex dictate`) but not the background service that handles the shortcut. To
use the variables anyway, add them to the unit with
`systemctl --user edit hex.service`. Details are in
[docs/linux.md](docs/linux.md#api-key).

Live text and Final text `live` use the resource's deployment of
`MAI-Transcribe-2-Streaming` (`mai.streaming_deployment`, by default that
name). `scripts/mai-probe.py` probes a real resource; each run is billed.

## Transcription settings

There is one model, `mai_transcribe`. The language is `auto` by default; set
another in Settings or with `hex model use mai_transcribe --language de`.
Two more settings are in Settings › General › Transcription and in
`hex settings`:

| Setting | Values | Default | What it does |
| --- | --- | --- | --- |
| `transcript.clean` | `on`, `off` | `off` | Leaves out filler words and false starts (batch requests). |
| `transcript.final_text` | `batch`, `live` | `batch` | Which model's text is pasted. |

With `batch`, the whole clip is uploaded when you release the shortcut and
transcribed by the batch model. With `live`, the audio is streamed to the
realtime model (`MAI-Transcribe-2-Streaming`) while you speak and its text is
pasted; if that session fails, the whole clip is transcribed by the batch
model instead. A realtime session is also opened when Labs › Live text or
Live typing shows the words as you speak. With `batch`, such a dictation is
sent to Azure twice (streamed for the words shown, then uploaded whole),
which roughly doubles the usage; Hex warns of this on those two Labs cards,
on Final text, and in `hex labs`.

When a transcription fails for a reason the audio could survive (no network, a
timeout, a server error, a rate limit, a missing or refused key, no quota,
a missing endpoint), Hex keeps the clip in
`~/.local/share/hex/failed-dictations/` (at most 20 clips, for at most 7
days) and names the command that retries it: `hex model transcribe <file>`.

## Cost

Microsoft bills the resource for the audio it receives. From its published
prices (December 2026): about $0.10 per hour for MAI-Transcribe-2.5 and $0.54
per hour for the live model, MAI-Transcribe-2-Streaming (introductory through
2026-12-31). Silence is billed like speech. Labs › Live text or Live typing
with Final text on `batch` bills each dictation on both models. Check current
prices before relying on these numbers.

## Not verified

- MAI-Transcribe-2.5 against a real Azure resource: on 2026-12-03,
  `scripts/mai-probe.py` (from macOS) confirmed the key check, batch
  requests, diarization of recordings up to 120 minutes, and the phrase-list
  limits. The realtime protocol, latency, and error answers for quota and
  rate limits are unconfirmed. See
  [docs/features/transcription.md](docs/features/transcription.md#verified-against-azure).
- A spoken dictation: holding the shortcut, the microphone path, and pasting
  were not exercised, and nobody walked through the first-run onboarding. The
  app was installed with `scripts/install-linux.sh` and launched on KDE
  Plasma (Wayland) on 2026-11-11, before the switch to Azure.
- Windows: type-checked by cross compilation only, never run.
- macOS: compiles; the app was never run.

## What changed from upstream

- Every transcript comes from MAI-Transcribe-2.5 on your Azure resource. The
  speech models that ran on the computer, and everything for choosing,
  downloading, verifying, importing, and benchmarking them, are gone, along
  with the GPU/CPU speech engine setting, the AVX2 CPU requirement, and the
  Apple Speech backend.
- An API key and endpoint are required: `hex key set|status|clear|check` and
  `hex settings set mai.endpoint`.
- `hex model` keeps `list`, `use`, `status`, `check`, and `transcribe`, with
  `mai_transcribe` as the model. `install`, `cancel`, `devices`, `import`,
  `rename`, `repair`, and `remove` are gone.
- No voice-activity model. Dictation keeps its level-only silence gate, and a
  meeting chunk that never reaches speech level is not sent.
- Vocabulary terms are sent as MAI-Transcribe-2.5's phrase list; "sounds
  like" spellings are not.
- The updater never runs.
- The website, the iOS app, the TypeScript SDK, the benchmarks, the release
  and signing tooling, and the Homebrew, AUR, `.deb`/`.rpm`, DMG, and Windows
  installer packaging were removed from the repository.

A `settings.json` written by upstream Hex, or by this fork's Scribe builds,
still loads: its saved model name is read as `mai_transcribe`, its language is
kept when MAI takes it, and settings that no longer exist are ignored.

More documentation is in [docs/](docs/README.md).

## License

MIT, like upstream. See [LICENSE](LICENSE) and
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
