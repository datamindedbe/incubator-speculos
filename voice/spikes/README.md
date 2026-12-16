# Spikes

## scribe_live.py: ElevenLabs Scribe v3 Live for multi-speaker meetings (17 Dec 2026)

```
uv run voice/spikes/scribe_live.py --silence 0.2     # synthetic 4-person meeting, scored
uv run voice/spikes/scribe_live.py --mic --silence 0.2 --partials
```

The synthetic meeting is 14 turns, 54 s, four TTS voices (two similar male
American voices, two female), with 0.25 to 0.7 s between turns. Streamed at
real-time pace with `diarize=true` and `infer_speaker_names=true`.

| Setting | Speakers found | Words with right speaker | Commit after last word |
|---|---|---|---|
| `commit_strategy=vad` (default silence) | 3 of 4 | 83.7% | first commit after 35 s |
| `commit_strategy=turn_prediction` | 3 of 4 | 83.7% | first commit after 35 s |
| `vad`, `vad_silence_threshold_secs=0.2` | 3 of 4 | 83.3% | median 0.53 s, max 0.90 s |
| same, fourth voice swapped (Matilda to Jessica) | 4 of 4 | 93.1% | median 0.52 s, max 0.87 s |

Findings:

- Live only with a short silence threshold. With the defaults, quick turn-taking
  never ends a segment, so final text and speakers arrive after about 35 s.
- The speaker label arrives 0.04 s after the commit, so diarization adds no delay.
  Drafts carry speaker ids too, but they flip between an id and none.
- The two similar male voices were always kept apart.
- A new speaker's first turn is given to an existing speaker and never corrected
  (no `speakers_merged` event in any run). With the original fourth voice, that
  speaker was never found at all.
- Name inference works when people introduce themselves, except for the speaker
  whose introduction was misattributed: "This is Matilda" was labelled Alice.

Not tested: real microphones in a room, overlapping speech, more than four people,
other languages, cost.

### Driving the map

The spike posts each diarized speaker turn to `POST /api/transcript` on the
speculos server (`--speculos`, default http://127.0.0.1:4321), the same path the
local voice service uses. It also sends the model's element names to Scribe as
`keyterms`, which fixed "Speculoos" and "open router".

```
uv run voice/spikes/scribe_live.py --map --silence 0.2   # 4 scripted lines that edit the map
uv run voice/spikes/scribe_live.py --mic --silence 0.2   # a real conversation
```

`rules` only understands direct phrases ("add a system called X", "the chat
agent calls X"). Free discussion needs the LLM interpreter, on OpenRouter
(`OPENROUTER_API_KEY`) or a local Ollama. With `hybrid` and OpenRouter, the
spoken line "I think we'll put a cache in front of the view engine, so large
models still render quickly" became a proposed View cache in the server with
its two relationships. Speaker names arrive a few seconds after a speaker's
first turn, so early turns are posted as `speaker_0` and so on.

### In the server

The relay now lives in the Rust server (`crates/speculos/src/scribe.rs`), at
`/api/voice/listen`, enabled by `ELEVENLABS_API_KEY`. It speaks the same
protocol as the local voice service, so the browser Voice tab needs no change.
Tested by streaming the `--map` meeting as 100 ms PCM frames in room mode: the
same three suggestions came out. Personal mode too, after 40 s of silence
(no error, session stayed open). Not yet tested from a browser microphone.
