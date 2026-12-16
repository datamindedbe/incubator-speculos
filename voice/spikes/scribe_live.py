# /// script
# requires-python = ">=3.11"
# dependencies = ["websockets>=13", "numpy>=1.26", "sounddevice>=0.5"]
# ///
"""Spike: live multi-speaker transcription with ElevenLabs Scribe v3 Live.

    uv run voice/spikes/scribe_live.py            # synthetic 4-person meeting, scored
    uv run voice/spikes/scribe_live.py --mic      # the default microphone, Ctrl-C to stop

Diarized turns go to the speculos server (--speculos), which turns them into
suggestions on the map, the same path the local voice service uses.

The synthetic meeting is made with ElevenLabs TTS (cached), streamed at real-time
pace, and scored against the known speaker of every turn. The API key comes from
ELEVENLABS_API_KEY or the macOS keychain item "elevenlabs-api-key".
"""

from __future__ import annotations

import argparse
import asyncio
import base64
import collections
import hashlib
import json
import os
import subprocess
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

import numpy as np
from websockets.asyncio.client import connect

RATE = 16_000
CHUNK = RATE // 10  # 100 ms of audio per message
CACHE = Path.home() / ".cache" / "speculos" / "scribe-spike"

VOICES = {
    "Eric": "cjVigY5qzO86Huf0OWal",
    "Chris": "iP95p4xoKVk53GoZ742B",
    "Alice": "Xb7hH8MSUJpSbSDYk0k2",
    "Matilda": "XrExE9yKIg1WjnnlVkGX",
}

MEETING = [
    ("Alice", "Okay, let's start. I'm Alice, and I'll keep notes on the map while we talk."),
    ("Eric", "Thanks Alice. I'm Eric. I want to move the chat agent from the Claude API to OpenRouter."),
    ("Chris", "Chris here. Why OpenRouter? What do we gain?"),
    ("Eric", "One key for many models. We can try an open model for cheap tasks."),
    ("Matilda", "This is Matilda. Who else calls the Claude API today?"),
    ("Alice", "Only the chat agent. The voice service runs locally."),
    ("Chris", "Then the change stays inside one container. That's fine with me."),
    ("Eric", "Right."),
    ("Matilda", "But the agent uses the Claude Agent SDK. Does that work through OpenRouter?"),
    ("Eric", "It should, if we point the base URL at OpenRouter. I'd test that first."),
    ("Chris", "And if it doesn't, we keep a switch so we can go back."),
    ("Alice", "So the decision is: OpenRouter behind a setting, Eric tests the SDK today."),
    ("Matilda", "Agreed."),
    ("Chris", "Agreed. Next topic."),
]

# Lines the rules interpreter understands, to test the path into the map.
MAP_MEETING = [
    ("Alice", "Hi, I'm Alice. Let's add a system called ElevenLabs."),
    ("Eric", "I'm Eric. Add a container called Scribe bridge to speculos."),
    ("Chris", "Chris here. The voice service calls OpenRouter."),
    ("Matilda", "This is Matilda. Sounds good to me."),
]


def api_key() -> str:
    if k := os.environ.get("ELEVENLABS_API_KEY"):
        return k
    out = subprocess.run(
        ["security", "find-generic-password", "-s", "elevenlabs-api-key", "-w"],
        capture_output=True, text=True, check=True,
    )
    return out.stdout.strip()


def tts(key: str, voice: str, text: str) -> np.ndarray:
    """16 kHz mono int16 speech, cached on disk."""
    path = CACHE / (hashlib.sha1(f"{voice}:{text}".encode()).hexdigest() + ".pcm")
    if not path.exists():
        req = urllib.request.Request(
            f"https://api.elevenlabs.io/v1/text-to-speech/{voice}?output_format=pcm_16000",
            data=json.dumps({"text": text, "model_id": "eleven_multilingual_v2"}).encode(),
            headers={"xi-api-key": key, "Content-Type": "application/json"},
        )
        with urllib.request.urlopen(req) as r:
            data = r.read()
        CACHE.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    return np.frombuffer(path.read_bytes(), dtype=np.int16)


def build_meeting(key: str, lines=MEETING) -> tuple[np.ndarray, list[tuple[str, float, float]]]:
    """The whole meeting as one signal, and (speaker, start, end) per turn in seconds."""
    rng = np.random.default_rng(7)
    parts, turns, t = [], [], 0.0
    for who, text in lines:
        gap = np.zeros(int(RATE * rng.uniform(0.25, 0.7)), dtype=np.int16)
        speech = tts(key, VOICES[who], text)
        parts += [gap, speech]
        t += len(gap) / RATE
        turns.append((who, t, t + len(speech) / RATE))
        t += len(speech) / RATE
    parts.append(np.zeros(RATE * 2, dtype=np.int16))  # trailing silence so the last turn commits
    return np.concatenate(parts), turns


class Session:
    """Keeps the transcript as the server corrects it: segments, merges and names."""

    def __init__(self, speculos: str | None = None) -> None:
        self.speculos = speculos.rstrip("/") + "/api/transcript" if speculos else None
        self.t0 = 0.0
        self.committed_at: dict[int, float] = {}
        self.segments: dict[int, list[dict]] = {}
        self.diarized_at: dict[int, float] = {}
        self.names: dict[str, str] = {}
        self.merges = 0

    def now(self) -> float:
        return time.monotonic() - self.t0

    def label(self, sid: str | None) -> str:
        if sid is None:
            return "?"
        return f"{self.names[sid]} ({sid})" if sid in self.names else sid

    def handle(self, msg: dict, show_partials: bool) -> None:
        kind = msg.get("message_type")
        t = self.now()
        if kind == "session_started":
            print(f"[{t:6.2f}] session {msg.get('session_id')}")
        elif kind == "partial_transcript" and show_partials and msg.get("text"):
            draft = " | ".join(f"{sid or '?'}: {txt}" for sid, txt in runs([w for w in msg.get("words") or [] if w.get("type", "word") == "word"])) or msg["text"]
            print(f"[{t:6.2f}]   ~ {draft}")
        elif kind == "committed_transcript":
            self.committed_at[msg.get("segment_index", len(self.committed_at))] = t
        elif kind == "diarized_transcript":
            i = msg["segment_index"]
            self.segments[i] = [w for w in msg["words"] if w.get("type", "word") == "word"]
            self.diarized_at[i] = t
            for sid, text in runs(self.segments[i]):
                print(f"[{t:6.2f}] #{i:<3} {self.label(sid):>22}: {text}")
            self.forward(self.segments[i])
        elif kind == "speakers_merged":
            a, b = msg["from_speaker_id"], msg["to_speaker_id"]
            self.merges += 1
            for words in self.segments.values():
                for w in words:
                    if w.get("speaker_id") == a:
                        w["speaker_id"] = b
            print(f"[{t:6.2f}] merged {a} into {b}")
        elif kind == "speaker_names":
            self.names = msg["speaker_names"]
            print(f"[{t:6.2f}] names {self.names}")
        elif kind in ("warning",) or "error" in msg:
            print(f"[{t:6.2f}] {kind}: {msg.get('error') or msg.get('warning')}", file=sys.stderr)


    def forward(self, words: list[dict]) -> None:
        """Post each speaker's run to the speculos server, as the local voice service does."""
        if not self.speculos:
            return
        groups: list[list[dict]] = []
        for w in words:
            if groups and groups[-1][0].get("speaker_id") == w.get("speaker_id"):
                groups[-1].append(w)
            else:
                groups.append([w])
        for g in groups:
            sid = g[0].get("speaker_id")
            seg = {
                "source": "scribe",
                "speaker": self.names.get(sid, sid or "unknown"),
                "text": " ".join(w["text"] for w in g),
                "start": g[0].get("start") or 0.0,
                "end": g[-1].get("end") or 0.0,
            }
            asyncio.get_running_loop().run_in_executor(None, post, self.speculos, seg)


def post(url: str, seg: dict) -> None:
    req = urllib.request.Request(url, data=json.dumps(seg).encode(), headers={"content-type": "application/json"})
    try:
        urllib.request.urlopen(req, timeout=5).read()
    except Exception as e:  # noqa: BLE001 - keep transcribing if speculos is down
        print(f"cannot forward to {url}: {e}", file=sys.stderr)


def runs(words: list[dict]) -> list[tuple[str | None, str]]:
    """Consecutive words by the same speaker, joined."""
    out: list[tuple[str | None, list[str]]] = []
    for w in words:
        if out and out[-1][0] == w.get("speaker_id"):
            out[-1][1].append(w["text"])
        else:
            out.append((w.get("speaker_id"), [w["text"]]))
    return [(s, " ".join(ws)) for s, ws in out]


def score(s: Session, turns: list[tuple[str, float, float]]) -> None:
    """Word-level speaker accuracy under the best one-to-one speaker mapping."""
    pairs = []  # (true speaker, predicted id)
    for words in s.segments.values():
        for w in words:
            if w.get("start") is None:
                continue
            mid = (w["start"] + (w.get("end") or w["start"])) / 2
            true = next((who for who, a, b in turns if a - 0.3 <= mid <= b + 0.3), None)
            if true:
                pairs.append((true, w.get("speaker_id")))
    if not pairs:
        print("no timed words to score")
        return
    counts = collections.Counter(pairs)
    mapping: dict[str | None, str] = {}
    for (true, pred), _ in counts.most_common():  # greedy assignment
        if pred is not None and pred not in mapping and true not in mapping.values():
            mapping[pred] = true
    right = sum(n for (true, pred), n in counts.items() if mapping.get(pred) == true)
    preds = {p for _, p in pairs if p is not None}
    lat = [s.committed_at[i] - max(w["end"] for w in ws if w.get("end") is not None)
           for i, ws in s.segments.items()
           if i in s.committed_at and any(w.get("end") is not None for w in ws)]
    lag = [s.diarized_at[i] - s.committed_at[i] for i in s.diarized_at if i in s.committed_at]
    print("\n--- score")
    print(f"speakers: {len(VOICES)} real, {len(preds)} found, {s.merges} merges")
    print(f"mapping:  { {s.label(p): t for p, t in mapping.items()} }")
    print(f"words with the right speaker: {right}/{len(pairs)} = {right / len(pairs):.1%}")
    print(f"unlabelled words: {sum(n for (_, p), n in counts.items() if p is None)}")
    if lat:
        print(f"commit latency after last word: median {np.median(lat):.2f}s, max {max(lat):.2f}s")
    if lag:
        print(f"diarization after commit: median {np.median(lag):.2f}s, max {max(lag):.2f}s")


def keyterms(speculos: str | None) -> list[str]:
    """Element names from the speculos model, so Scribe hears them right."""
    if not speculos:
        return []
    try:
        with urllib.request.urlopen(speculos.rstrip("/") + "/api/model", timeout=5) as r:
            model = json.load(r)["model"]
    except Exception as e:  # noqa: BLE001
        print(f"no key terms from {speculos}: {e}", file=sys.stderr)
        return []
    names = {"speculos"}
    stack = list(model.get("elements", []))
    while stack:
        e = stack.pop()
        names.add(e["name"])
        stack += e.get("children", [])
    return sorted(names)


async def file_chunks(audio: np.ndarray):
    t0 = time.monotonic()
    for n, i in enumerate(range(0, len(audio), CHUNK)):
        await asyncio.sleep(max(0.0, t0 + n * CHUNK / RATE - time.monotonic()))
        yield audio[i:i + CHUNK]


async def mic_chunks():
    import sounddevice as sd

    loop, q = asyncio.get_running_loop(), asyncio.Queue()

    def cb(indata, frames, t, status):  # noqa: ARG001
        loop.call_soon_threadsafe(q.put_nowait, indata[:, 0].copy())

    with sd.InputStream(samplerate=RATE, channels=1, dtype="int16", blocksize=CHUNK, callback=cb):
        print("listening, Ctrl-C to stop")
        while True:
            yield await q.get()


async def run(args) -> None:
    key = api_key()
    turns: list = []
    if args.mic:
        chunks = mic_chunks()
    else:
        audio, turns = build_meeting(key, MAP_MEETING if args.map else MEETING)
        print(f"meeting: {len(turns)} turns, {len(audio) / RATE:.1f}s, {len(VOICES)} speakers")
        chunks = file_chunks(audio)
    params = {
        "model_id": "scribe_v3_live",
        "audio_format": "pcm_16000",
        "commit_strategy": args.commit,
        "diarize": "true",
        "infer_speaker_names": "true",
        "language_code": "en",
    }
    if args.silence:
        params["vad_silence_threshold_secs"] = args.silence
    query = list(params.items()) + [("keyterms", t) for t in keyterms(args.speculos)]
    url = "wss://api.elevenlabs.io/v1/speech-to-text/realtime?" + urllib.parse.urlencode(query)
    s = Session(args.speculos or None)
    async with connect(url, additional_headers={"xi-api-key": key}, max_size=None) as ws:
        s.t0 = time.monotonic()

        async def send():
            try:
                async for c in chunks:
                    await ws.send(json.dumps({
                        "message_type": "input_audio_chunk",
                        "audio_base_64": base64.b64encode(c.tobytes()).decode(),
                        "commit": False,
                        "sample_rate": RATE,
                    }))
            finally:
                await ws.send(json.dumps({
                    "message_type": "input_audio_chunk", "audio_base_64": "",
                    "commit": True, "sample_rate": RATE,
                }))

        async def receive():
            async for raw in ws:
                s.handle(json.loads(raw), args.partials)

        rx = asyncio.create_task(receive())
        try:
            await send()
            await asyncio.wait_for(asyncio.shield(rx), timeout=args.drain)
        except (TimeoutError, asyncio.CancelledError, KeyboardInterrupt):
            pass
        rx.cancel()
    if turns:
        score(s, turns)


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--mic", action="store_true", help="transcribe the default microphone instead")
    p.add_argument("--map", action="store_true", help="play a short meeting that edits the map")
    p.add_argument("--commit", default="vad", choices=["vad", "turn_prediction", "manual"])
    p.add_argument("--speculos", default="http://127.0.0.1:4321", help="speculos server to send segments to ('' to disable)")
    p.add_argument("--silence", type=float, help="VAD silence (s) that ends a segment")
    p.add_argument("--partials", action="store_true", help="also print draft transcripts")
    p.add_argument("--drain", type=float, default=6.0, help="seconds to wait for late results")
    try:
        asyncio.run(run(p.parse_args()))
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
