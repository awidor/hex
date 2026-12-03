#!/usr/bin/env python3
"""Probe MAI-Transcribe-2.5 on an Azure resource with the requests Hex sends.

Hex's MAI-Transcribe-2.5 support is written from Microsoft's documentation and
has only been tested against fake servers. This script checks it against a
real resource, step by step, printing what Azure answers:

  key       the key check Hex makes: the request's definition with no audio
            (Hex accepts 2xx, 400, 415, 422), then the same with a wrong key
  batch     POST /speechtotext/transcriptions:transcribe with the exact
            definition Hex sends (verbatim and clean, with and without word
            times), timed from sending to reading the answer
  edges     a clip shorter than 100 ms as Hex pads it and unpadded, and 2 s of
            silence
  phrases   phrase lists of growing size and term length, to find the limit
            Hex should send (it sends at most 1,000 terms of 50 characters)
  diarize   (--diarize) the definition Hex's meeting pass sends: diarization
            and word times; prints each phrase's speaker, span, and locale,
            and with --diarize-minutes the clip looped to each length, to find
            the longest recording diarization accepts and how long it takes
  live      (--live) the realtime session on the resource's
            MAI-Transcribe-2-Streaming deployment: handshake order, the events
            that come back, and the time from the commit to the text

Usage:
  export AZURE_SPEECH_ENDPOINT=my-resource      # or https://my-resource.cognitiveservices.azure.com
  export AZURE_SPEECH_API_KEY=...               # else Hex's saved azure-speech.key is used
  scripts/mai-probe.py clip.wav
  scripts/mai-probe.py --live --language en --runs 5 short.wav long.wav
  scripts/mai-probe.py --only key
  scripts/mai-probe.py --only diarize --diarize conversation.wav
  scripts/mai-probe.py --only diarize --diarize-minutes 30,60,120 conversation.wav

Clips must be 16 kHz mono 16-bit WAV. Convert anything else with:
  ffmpeg -i in.m4a -ar 16000 -ac 1 -c:a pcm_s16le out.wav

Every request with audio is billed by Microsoft (about $0.10 per audio hour
batch and $0.54 live in December 2026; the live price is introductory). A default run
of a 10 s clip costs well under one cent. Only the standard library is used.
The key is never printed; answers are cut to 300 characters.
"""

import argparse
import base64
import io
import json
import os
import select
import socket
import ssl
import statistics
import struct
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
import wave

API_VERSION = "2025-10-15"
BATCH_MODEL = "MAI-Transcribe-2.5"
LIVE_MODEL = "MAI-Transcribe-2-Streaming"
RESOURCE_DOMAINS = (".cognitiveservices.azure.com", ".services.ai.azure.com", ".openai.azure.com")
MIN_SAMPLES = 1_600  # Hex pads a clip to 100 ms
CHUNK_SAMPLES = 1_600  # 100 ms per live message, as a held shortcut feeds it


def api_key():
    key = os.environ.get("AZURE_SPEECH_API_KEY", "").strip()
    if key:
        return key
    data = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    for folder in (os.path.join(data, "hex"), os.path.expanduser("~/Library/Application Support/hex")):
        try:
            with open(os.path.join(folder, "azure-speech.key"), encoding="utf-8") as file:
                return file.read().strip()
        except OSError:
            continue
    return ""


def endpoints(text):
    """The batch and live addresses, as Hex derives them (mai/endpoint.rs)."""
    text = text.strip().rstrip("/")
    if "://" not in text:
        text = f"https://{text}" if any(c in text for c in ".:/") else (
            f"https://{text.lower()}{RESOURCE_DOMAINS[0]}"
        )
    parts = urllib.parse.urlsplit(text)
    if parts.scheme not in ("https", "wss"):
        sys.exit("AZURE_SPEECH_ENDPOINT must be https://")
    host = parts.hostname or ""
    for domain in RESOURCE_DOMAINS:
        if host.endswith(domain):
            name = host[: -len(domain)]
            return (
                f"https://{name}{RESOURCE_DOMAINS[0]}",
                f"wss://{name}.services.ai.azure.com",
            )
    if host.endswith(".api.cognitive.microsoft.com"):
        return f"https://{parts.netloc}", None
    return f"https://{parts.netloc}", f"wss://{parts.netloc}"


def read_pcm(path):
    with wave.open(path, "rb") as clip:
        shape = (clip.getframerate(), clip.getnchannels(), clip.getsampwidth())
        if shape != (16_000, 1, 2):
            sys.exit(
                f"{path}: need 16 kHz mono 16-bit WAV, got {shape[0]} Hz, "
                f"{shape[1]} channel(s), {shape[2] * 8}-bit. Convert with:\n"
                f"  ffmpeg -i {path} -ar 16000 -ac 1 -c:a pcm_s16le out.wav"
            )
        return clip.readframes(clip.getnframes())


def wav(pcm, pad=True):
    """The WAV Hex uploads: 16 kHz mono 16-bit, padded with silence to 100 ms."""
    if pad and len(pcm) < MIN_SAMPLES * 2:
        pcm = pcm + b"\0" * (MIN_SAMPLES * 2 - len(pcm))
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(16_000)
        out.writeframes(pcm)
    return buffer.getvalue()


def definition(language="", clean=False, word_times=False, phrases=(), diarize=False, max_speakers=0):
    """The `definition` Hex sends (mai/client.rs `definition`)."""
    value = {
        "enhancedMode": {
            "enabled": True,
            "model": BATCH_MODEL,
            "modelOptions": {
                "transcribeStyle": "clean" if clean else "verbatim",
                "timestamps": "word" if word_times else "none",
            },
        },
        "profanityFilterMode": "None",
    }
    if language:
        value["locales"] = ["nb" if language == "no" else language]
    if phrases:
        value["phraseList"] = {"phrases": list(phrases)}
    if diarize:
        value["diarization"] = {"enabled": True}
        if max_speakers:
            value["diarization"]["maxSpeakers"] = max_speakers
    return value


def post(base, key, spec, audio, timeout=120):
    """One transcription request; returns (status, seconds, body text)."""
    boundary = f"hex-probe-{uuid.uuid4().hex}"
    body = (
        f'--{boundary}\r\nContent-Disposition: form-data; name="definition"\r\n'
        "Content-Type: application/json\r\n\r\n"
    ).encode() + json.dumps(spec).encode() + b"\r\n"
    if audio is not None:
        body += (
            f'--{boundary}\r\nContent-Disposition: form-data; name="audio"; filename="audio.wav"\r\n'
            "Content-Type: audio/wav\r\n\r\n"
        ).encode() + audio + b"\r\n"
    body += f"--{boundary}--\r\n".encode()
    request = urllib.request.Request(
        f"{base}/speechtotext/transcriptions:transcribe?api-version={API_VERSION}",
        data=body,
        method="POST",
        headers={
            "Ocp-Apim-Subscription-Key": key,
            "Content-Type": f"multipart/form-data; boundary={boundary}",
            "Accept": "application/json",
        },
    )
    started = time.monotonic()
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            return response.status, time.monotonic() - started, response.read().decode(errors="replace")
    except urllib.error.HTTPError as error:
        return error.code, time.monotonic() - started, error.read(4096).decode(errors="replace")
    except urllib.error.URLError as error:
        sys.exit(f"couldn't reach Azure: {error.reason}")


def cut(text, limit=300):
    text = " ".join(text.split())
    return text if len(text) <= limit else text[:limit] + "…"


def text_of(body):
    try:
        answer = json.loads(body)
    except ValueError:
        return None, "not JSON"
    phrases = answer.get("combinedPhrases") or []
    text = " ".join(phrase.get("text", "") for phrase in phrases).strip()
    words = sum(len(phrase.get("words") or []) for phrase in answer.get("phrases") or [])
    return text, f"keys {sorted(answer)}; {words} timed words"


def probe_key(base, key):
    print("\n== key check (no audio; Hex accepts 2xx, 400, 415, 422)")
    for label, secret in (("saved key", key), ("wrong key", "0" * 32)):
        status, seconds, body = post(base, secret, definition(), None)
        verdict = "accepted" if 200 <= status < 300 or status in (400, 415, 422) else "refused"
        print(f"  {label:9} HTTP {status} in {seconds * 1000:.0f} ms -> Hex reads it as {verdict}")
        print(f"            {cut(body)}")


def summary(seconds):
    ordered = sorted(seconds)
    return (
        f"min {ordered[0] * 1000:6.0f} ms   median {statistics.median(ordered) * 1000:6.0f} ms   "
        f"max {ordered[-1] * 1000:6.0f} ms"
    )


def probe_batch(base, key, path, pcm, language, runs):
    seconds = len(pcm) / 32_000
    print(f"\n== batch: {path} ({seconds:.1f} s)")
    billed = 0.0
    for clean in (False, True):
        for word_times in (False, True):
            times, text, shape = [], "", ""
            for _ in range(runs if not clean and not word_times else 1):
                status, elapsed, body = post(base, key, definition(language, clean, word_times), wav(pcm))
                billed += seconds
                if status != 200:
                    print(f"  {'clean' if clean else 'verbatim'}/{'word' if word_times else 'none'}: HTTP {status}: {cut(body)}")
                    break
                times.append(elapsed)
                text, shape = text_of(body)
            if times:
                label = f"{'clean' if clean else 'verbatim'}/{'word' if word_times else 'none'}"
                print(f"  {label:13} {summary(times)}   {shape}")
                print(f"                {cut(text or '', 120)!r}")
    return billed


def probe_edges(base, key, language):
    print("\n== edges")
    for label, pcm, pad in (
        ("50 ms, padded to 100 ms as Hex does", b"\x10\x00" * 800, True),
        ("50 ms, unpadded", b"\x10\x00" * 800, False),
        ("2 s of silence", b"\0" * 64_000, True),
    ):
        status, elapsed, body = post(base, key, definition(language), wav(pcm, pad))
        print(f"  {label}: HTTP {status} in {elapsed * 1000:.0f} ms: {cut(body, 200)}")
    return 2.2


def probe_phrases(base, key, language):
    print("\n== phrase list (each request sends 1 s of silence)")
    silence = wav(b"\0" * 32_000)
    for count, length in ((100, 20), (500, 20), (1_000, 20), (1_000, 50), (2_000, 20), (5_000, 20), (10, 100)):
        phrases = [f"term{index:05d}".ljust(length, "x")[:length] for index in range(count)]
        status, _, body = post(base, key, definition(language, phrases=phrases), silence)
        print(f"  {count:5} terms of {length:3} characters: HTTP {status}" + ("" if status == 200 else f": {cut(body, 200)}"))
    return 7.0


def probe_diarize(base, key, path, pcm, language, max_speakers, minutes):
    seconds = len(pcm) / 32_000
    billed = 0.0
    print(f"\n== diarize: {path} ({seconds:.1f} s)")
    spec = definition(language, word_times=True, diarize=True, max_speakers=max_speakers)
    status, elapsed, body = post(base, key, spec, wav(pcm), timeout=900)
    billed += seconds
    if status != 200:
        print(f"  HTTP {status} in {elapsed:.1f} s: {cut(body)}")
    else:
        answer = json.loads(body)
        phrases = answer.get("phrases") or []
        print(f"  HTTP 200 in {elapsed:.1f} s; keys {sorted(answer)}; {len(phrases)} phrases")
        if phrases:
            print(f"  phrase keys {sorted(phrases[0])}")
            words = phrases[0].get("words") or []
            if words:
                print(f"  word keys {sorted(words[0])}")
        for phrase in phrases[:40]:
            start = phrase.get("offsetMilliseconds", 0) / 1000
            end = start + phrase.get("durationMilliseconds", 0) / 1000
            print(
                f"  [{start:7.2f}-{end:7.2f}] speaker {phrase.get('speaker')!s:4} "
                f"{phrase.get('locale', ''):6} {cut(phrase.get('text', ''), 80)!r}"
            )
        speakers = sorted({phrase.get("speaker") for phrase in phrases}, key=str)
        print(f"  speakers: {speakers}")
    for length in minutes:
        frames = length * 60 * 32_000
        looped = (pcm * (frames // max(1, len(pcm)) + 1))[:frames]
        audio = wav(looped)
        status, elapsed, body = post(base, key, spec, audio, timeout=1800)
        billed += length * 60
        detail = ""
        if status == 200:
            answer = json.loads(body)
            phrases = answer.get("phrases") or []
            detail = f"{len(phrases)} phrases, speakers {sorted({p.get('speaker') for p in phrases}, key=str)}"
        else:
            detail = cut(body, 300)
        print(f"  {length:4} min ({len(audio) / 1e6:.0f} MB): HTTP {status} in {elapsed:.1f} s: {detail}")
    return billed


class WebSocket:
    """The little of RFC 6455 a text-only client needs."""

    def __init__(self, url, headers):
        parts = urllib.parse.urlsplit(url)
        secure = parts.scheme == "wss"
        raw = socket.create_connection((parts.hostname, parts.port or (443 if secure else 80)), timeout=15)
        raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.sock = ssl.create_default_context().wrap_socket(raw, server_hostname=parts.hostname) if secure else raw
        target = parts.path + (f"?{parts.query}" if parts.query else "")
        lines = [
            f"GET {target} HTTP/1.1",
            f"Host: {parts.netloc}",
            "Upgrade: websocket",
            "Connection: Upgrade",
            f"Sec-WebSocket-Key: {base64.b64encode(os.urandom(16)).decode()}",
            "Sec-WebSocket-Version: 13",
        ] + [f"{name}: {value}" for name, value in headers.items()]
        self.sock.sendall(("\r\n".join(lines) + "\r\n\r\n").encode())
        self.buffer = b""
        head = self._until(b"\r\n\r\n").decode(errors="replace")
        if " 101 " not in head.split("\r\n", 1)[0]:
            sys.exit(f"live session refused: {head.splitlines()[0]}")

    def _fill(self):
        data = self.sock.recv(65_536)
        if not data:
            raise ConnectionError("the live session closed")
        self.buffer += data

    def _until(self, marker):
        while marker not in self.buffer:
            self._fill()
        head, self.buffer = self.buffer.split(marker, 1)
        return head

    def _take(self, count):
        while len(self.buffer) < count:
            self._fill()
        data, self.buffer = self.buffer[:count], self.buffer[count:]
        return data

    def ready(self, timeout):
        if self.buffer or getattr(self.sock, "pending", lambda: 0)():
            return True
        readable, _, _ = select.select([self.sock], [], [], timeout)
        return bool(readable)

    def send(self, text):
        payload = text.encode()
        mask = os.urandom(4)
        if len(payload) < 126:
            head = struct.pack("!BB", 0x81, 0x80 | len(payload))
        elif len(payload) < 65_536:
            head = struct.pack("!BBH", 0x81, 0x80 | 126, len(payload))
        else:
            head = struct.pack("!BBQ", 0x81, 0x80 | 127, len(payload))
        self.sock.sendall(head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

    def receive(self):
        message = b""
        while True:
            first, second = self._take(2)
            opcode, length = first & 0x0F, second & 0x7F
            if length == 126:
                (length,) = struct.unpack("!H", self._take(2))
            elif length == 127:
                (length,) = struct.unpack("!Q", self._take(8))
            payload = self._take(length)
            if opcode == 0x8:
                return None
            if opcode == 0x9:
                mask = os.urandom(4)
                pong = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
                self.sock.sendall(struct.pack("!BB", 0x8A, 0x80 | len(payload)) + mask + pong)
                continue
            if opcode in (0x0, 0x1):
                message += payload
                if first & 0x80:
                    return message.decode(errors="replace")

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


def live(live_base, key, deployment, pcm, language, verbose):
    """One session as Hex runs it; returns (connect s, commit-to-text s, text, event counts)."""
    started = time.monotonic()
    session = WebSocket(f"{live_base}/mai/v1/realtime?intent=transcription", {"api-key": key})
    events = {}

    def next_event():
        raw = session.receive()
        if raw is None:
            sys.exit("the live session closed")
        message = json.loads(raw)
        kind = message.get("type", "")
        events[kind] = events.get(kind, 0) + 1
        if verbose:
            print(f"    <- {cut(raw, 160)}")
        if kind == "error" or kind.endswith(".failed"):
            print(f"  live error: {cut(raw)}")
        return kind, message

    def until(wanted):
        while True:
            kind, message = next_event()
            if kind == wanted:
                return message
            if kind == "error":
                sys.exit("the live session failed during the handshake")

    until("session.created")
    session.send(json.dumps({
        "type": "session.update",
        "event_id": "configure-1",
        "session": {
            "type": "transcription",
            "audio": {"input": {
                "format": {"type": "audio/pcm", "rate": 16_000},
                "transcription": {"model": deployment, "language": ("nb" if language == "no" else language) or None},
                "turn_detection": None,
                "noise_reduction": None,
            }},
        },
    }))
    until("session.updated")
    connected = time.monotonic() - started
    finalized, completed = [], []
    step = CHUNK_SAMPLES * 2
    begun = time.monotonic()
    for index, offset in enumerate(range(0, len(pcm), step)):
        wait = begun + index * 0.1 - time.monotonic()
        if wait > 0:
            time.sleep(wait)
        chunk = pcm[offset : offset + step]
        session.send(json.dumps({"type": "input_audio_buffer.append", "audio": base64.b64encode(chunk).decode()}))
        while session.ready(0):
            kind, message = next_event()
            if kind.endswith("transcription.delta"):
                finalized.append(message.get("delta", ""))
    committed_at = time.monotonic()
    session.send(json.dumps({"type": "input_audio_buffer.commit"}))
    deadline = committed_at + 15
    while time.monotonic() < deadline and session.ready(deadline - time.monotonic()):
        kind, message = next_event()
        if kind.endswith("transcription.delta"):
            finalized.append(message.get("delta", ""))
        if kind.endswith("transcription.completed"):
            completed.append(message.get("transcript", ""))
            break
        if kind == "error":
            break
    latency = time.monotonic() - committed_at
    session.close()
    text = " ".join(completed) if completed else "".join(finalized)
    return connected, latency, text, events


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("clips", nargs="*", help="16 kHz mono 16-bit WAV files")
    parser.add_argument("--runs", type=int, default=3, help="timed batch requests per clip (3)")
    parser.add_argument("--language", default="", help="ISO code; detected when omitted")
    parser.add_argument("--live", action="store_true", help="also probe the realtime model")
    parser.add_argument("--deployment", default=LIVE_MODEL, help=f"live deployment name ({LIVE_MODEL})")
    parser.add_argument("--only", choices=("key", "batch", "edges", "phrases", "diarize", "live"), help="run one step")
    parser.add_argument("--diarize", action="store_true", help="also probe diarization")
    parser.add_argument("--max-speakers", type=int, default=0, help="diarization's maxSpeakers hint (2-35)")
    parser.add_argument(
        "--diarize-minutes", default="", help="comma-separated lengths to loop each clip to and diarize"
    )
    parser.add_argument("--verbose", action="store_true", help="print every live event")
    arguments = parser.parse_args()
    endpoint = os.environ.get("AZURE_SPEECH_ENDPOINT", "").strip()
    if not endpoint:
        sys.exit("Set AZURE_SPEECH_ENDPOINT to the resource's name or endpoint.")
    key = api_key()
    if not key:
        sys.exit("No key: set AZURE_SPEECH_API_KEY or run `hex key set --provider azure`.")
    batch_base, live_base = endpoints(endpoint)
    print(f"batch: {batch_base}\nlive:  {live_base or 'none (a regional endpoint has no live sessions)'}")
    print(f"key:   ••••{key[-4:] if len(key) > 8 else ''}")

    def wanted(step):
        if arguments.only:
            return step == arguments.only
        if step == "live":
            return arguments.live
        if step == "diarize":
            return arguments.diarize or bool(arguments.diarize_minutes)
        return True

    billed = 0.0
    if wanted("key"):
        probe_key(batch_base, key)
    clips = [(path, read_pcm(path)) for path in arguments.clips]
    if wanted("batch"):
        if not clips:
            print("\n== batch: skipped (no clip given)")
        for path, pcm in clips:
            billed += probe_batch(batch_base, key, path, pcm, arguments.language, max(1, arguments.runs))
    if wanted("edges"):
        billed += probe_edges(batch_base, key, arguments.language)
    if wanted("phrases"):
        billed += probe_phrases(batch_base, key, arguments.language)
    if wanted("diarize"):
        minutes = [int(value) for value in arguments.diarize_minutes.split(",") if value.strip()]
        for path, pcm in clips:
            billed += probe_diarize(
                batch_base, key, path, pcm, arguments.language, arguments.max_speakers, minutes
            )
    if wanted("live"):
        if live_base is None:
            print("\n== live: skipped (a regional endpoint has no live sessions)")
        elif not clips:
            print("\n== live: skipped (no clip given)")
        for path, pcm in clips if live_base else []:
            print(f"\n== live: {path} on deployment {arguments.deployment}")
            connects, latencies, text, events = [], [], "", {}
            for _ in range(max(1, arguments.runs)):
                connected, latency, text, events = live(
                    live_base, key, arguments.deployment, pcm, arguments.language, arguments.verbose
                )
                connects.append(connected)
                latencies.append(latency)
                billed += len(pcm) / 32_000
            print(f"  connect + handshake {summary(connects)}")
            print(f"  commit to text      {summary(latencies)}")
            print(f"  events: {events}")
            print(f"  {cut(text, 120)!r}")
    print(f"\nAudio sent: about {billed / 60:.1f} minutes in total.")


if __name__ == "__main__":
    main()
