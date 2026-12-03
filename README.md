# Hex (cloud transcription fork)

Voice dictation for Linux: hold a key, speak, let go, and the text is pasted
into whatever app you're in. This is a personal fork of
[anomalyco/hex](https://github.com/anomalyco/hex) (MIT) that transcribes
through a cloud API instead of speech models on the computer:
[ElevenLabs Scribe](https://elevenlabs.io/speech-to-text) by default, or
Microsoft's [MAI-Transcribe-2.5](https://learn.microsoft.com/azure/ai-services/speech-service/mai-transcribe)
on your own Azure resource.

It is developed on Linux (KDE Plasma on Wayland): there it compiles, its unit
tests pass, it installs and starts, and the installed app transcribes through
the real ElevenLabs service. A dictation spoken into the microphone and pasted
has not been tried yet (see [Not verified](#not-verified)). The Windows and macOS code from upstream is
still in the tree, but in this fork the Windows code has only been type-checked
by cross compilation and never run, and the macOS code was edited without being
compiled or run.

## Privacy

Hex sends your audio to the selected model's service for every transcription:
each dictation, each chunk of a recorded meeting, an Annotate narration,
History's "Transcribe again", a request to the local HTTP API, and
`hex model transcribe`. It is not private and it does not work offline.
Nothing is transcribed on the computer, and Hex never falls back from one
service to the other. ElevenLabs handles the audio and the transcripts under
its normal retention policy; its zero-retention mode is for enterprise
customers only. Microsoft says MAI-Transcribe's fast transcription keeps
neither the audio nor the transcript. Recording a meeting sends the other
participants' audio to the service too.

## Requirements

- An ElevenLabs API key, or for MAI-Transcribe-2.5 an Azure resource's endpoint
  and key. Without them Hex shows "API key required" and does not listen.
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
~/.local/bin/hex key set    # paste your ElevenLabs API key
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

## API key

Get a key from your ElevenLabs account's
[API keys page](https://elevenlabs.io/app/settings/api-keys); the window's
Get API key buttons (the first run's key step and Settings › General ›
Transcription) open it. Set the key in one of these ways:

- `hex key set`, then paste the key at the prompt (or `hex key set < key.txt`).
- Settings › General › Transcription in the window.
- The environment variable `ELEVENLABS_API_KEY`, which wins over a saved key.

The saved key is the file `elevenlabs.key` in Hex's data folder
(`~/.local/share/hex`), readable only by you. It is never written to
`settings.json` or logged, and Hex shows only its last four characters.
`hex key status` says which key is in use, `hex key check` asks ElevenLabs
whether it accepts the key without sending audio, and `hex key clear` removes
the saved one.

On Linux, save the key rather than exporting the variable. Hex normally runs
as a systemd user service that does not inherit your shell's environment, so
an `ELEVENLABS_API_KEY` exported in a terminal reaches the commands you run
there (`hex model transcribe`, `hex key check`, a foreground `hex dictate`)
but not the background service that handles the shortcut. To use the variable
anyway, add it to the unit with `systemctl --user edit hex.service`. The same
applies to `HEX_ELEVENLABS_URL`, which replaces the ElevenLabs base URL (for
example with a data-residency host). Details are in
[docs/linux.md](docs/linux.md#api-key).

## MAI-Transcribe-2.5 on Azure

Settings › General › Transcription › Model chooses MAI-Transcribe-2.5 instead of
Scribe; it is a normal option, not a lab. It runs on your own Azure resource
(create it in Sweden Central or Southeast Asia, the regions that serve both
the batch and the live model). Settings' Get API key opens the Azure portal's
[Microsoft Foundry resource form](https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry);
once it is deployed, its Keys and Endpoint page holds the key and endpoint:

```sh
hex model use mai_transcribe --language en
hex settings set mai.endpoint my-resource      # or https://my-resource.cognitiveservices.azure.com
hex key set --provider azure                   # paste the resource's key
hex key check --provider azure                 # checks the key without sending audio
```

`AZURE_SPEECH_API_KEY` and `AZURE_SPEECH_ENDPOINT` override the saved key
(`azure-speech.key`, owner-only) and endpoint, with the same caveat about the
systemd service as above. Live text and Final text `live` use the resource's
deployment of `MAI-Transcribe-2-Streaming` (`mai.streaming_deployment`, by
default that name). The first run still asks only for an ElevenLabs key.
MAI-Transcribe-2.5 has only been tested against fake servers: no request has
been sent to a real Azure resource yet ([Not verified](#not-verified)).
`scripts/mai-probe.py` probes a real resource; each run is billed.

## Transcription settings

There are two models, `scribe_v3` (the default) and `mai_transcribe`. The
language is `auto` by default; set another in Settings or with
`hex model use scribe_v3 --language de`. Three more settings are in
Settings › General › Transcription and in `hex settings`:

| Setting | Values | Default | What it does |
| --- | --- | --- | --- |
| `scribe.no_verbatim` | `on`, `off` | `off` | Leaves out filler words and false starts (both models' batch requests). |
| `scribe.numbers_format` | `auto`, `digits`, `words` | `auto` | How numbers are written (Scribe only). |
| `scribe.final_text` | `batch`, `live` | `batch` | Which model's text is pasted (both models). |

With `batch`, the whole clip is uploaded when you release the shortcut and
transcribed by the batch model. With `live`, the audio is streamed to the
realtime model (`scribe_v3_live`, or `MAI-Transcribe-2-Streaming`) while you
speak and its text is pasted; if that session
fails, the whole clip is transcribed by the batch model instead. A realtime
session is also opened when Labs › Live text or Live typing shows the words as
you speak. With `batch`, such a dictation is sent to the service twice (streamed
for the words shown, then uploaded whole), which roughly doubles the usage;
Hex warns of this on those two Labs cards, on Final text, and in `hex labs`.

When a transcription fails for a reason the audio could survive (no network, a
timeout, a server error, a rate limit, a missing or refused key, no quota,
a missing Azure endpoint), Hex keeps the clip in `~/.local/share/hex/failed-dictations/` (at most
20 clips, for at most 7 days) and names the command that retries it:
`hex model transcribe <file>`.

## Cost

ElevenLabs bills the key's account for the audio it receives. From its
published pricing in November 2026: Scribe v3 (batch) about $0.20 per hour of
audio and Scribe v3 Live about $0.22 per hour. Silence is billed like speech.
Keyterm prompting costs extra, so the vocabulary is sent as keyterms only
while Labs › Vocabulary biasing is on. Labs › Live text or Live typing with
Final text on `batch` bills each dictation on both models, about $0.42 per
hour of audio. Microsoft's published prices (December 2026) are about $0.10
per hour for MAI-Transcribe-2.5 and $0.54 per hour for the live model,
MAI-Transcribe-2-Streaming (introductory through 2026-12-31). Check current prices before relying on
these numbers.

## Not verified

- Against the real ElevenLabs service only the command line and the two
  request paths were run (2026-11-11): `hex key check`, `hex model transcribe`
  on real speech (word for word on two clips), and the realtime session on a
  3 s and a 42 s clip. From this computer the batch model answered in about
  0.5 s for a 3 s clip, 0.8 s for 10 s, and 1.5 s for 42 s; the realtime model
  answered its final commit in about 0.17 s at any length.
  `scripts/scribe-latency.py` repeats the measurement; each run is billed.
  Details are in
  [docs/features/transcription.md](docs/features/transcription.md#verified-against-elevenlabs).
- A spoken dictation: holding the shortcut, the microphone path, and pasting
  were not exercised, and nobody walked through the first-run onboarding. The
  app was installed with `scripts/install-linux.sh` and launched on KDE Plasma (Wayland)
  on 2026-11-11: the window opened, KDE's portal granted the shortcuts, the
  listener reported Enabled, and the running service transcribed speech clips
  sent to its local API with the saved key.
- MAI-Transcribe-2.5: only unit tests against fake servers on loopback. No
  request of any kind has reached a real Azure resource, so the request
  shapes, the key check, the realtime protocol, latency, and cost are
  unconfirmed. See [docs/plans/mai-transcribe.md](docs/plans/mai-transcribe.md).
- Windows: type-checked by cross compilation only, never run.
- macOS: edited without being compiled or run.

## What changed from upstream

- Every transcript comes from a cloud service, ElevenLabs Scribe or
  MAI-Transcribe-2.5 on Azure. The speech models that ran on the
  computer, and everything for choosing, downloading, verifying, importing,
  and benchmarking them, are gone, along with the GPU/CPU speech engine
  setting, the AVX2 CPU requirement, and the Apple Speech backend.
- An API key is required: `hex key set|status|clear|check [--provider azure]`.
- `hex model` keeps `list`, `use`, `status`, `check`, and `transcribe`, with
  `scribe_v3` and `mai_transcribe` as the models. `install`, `cancel`, `devices`, `import`,
  `rename`, `repair`, and `remove` are gone.
- No voice-activity model. Dictation keeps its level-only silence gate, and a
  meeting chunk that never reaches speech level is not sent.
- Vocabulary terms are sent as Scribe keyterms or MAI-Transcribe-2.5's phrase
  list; "sounds like" spellings are not.
- The updater never runs.
- The website, the iOS app, the TypeScript SDK, the benchmarks, the release
  and signing tooling, and the Homebrew, AUR, `.deb`/`.rpm`, DMG, and Windows
  installer packaging were removed from the repository.

A `settings.json` written by upstream Hex still loads: its saved model name is
read as `scribe_v3` (unless it is `mai_transcribe`), its language is kept, and settings that no longer exist
are ignored.

More documentation is in [docs/](docs/README.md).

## License

MIT, like upstream. See [LICENSE](LICENSE) and
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
