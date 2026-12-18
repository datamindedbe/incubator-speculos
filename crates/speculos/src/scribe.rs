//! Live transcription through ElevenLabs Scribe v3 Live.
//!
//! Browsers stream 16 kHz mono PCM16 frames to `/api/voice/listen`, the same
//! protocol the local voice service (`voice/`) speaks, so the Voice tab works
//! with either. The server relays the audio to Scribe and adds every finished
//! speaker turn to the transcript, where the interpreter turns it into
//! suggestions. In room mode Scribe tells the voices apart and infers names
//! from introductions; in personal mode every turn belongs to the person who
//! joined.

use crate::server::Shared;
use crate::state::Segment;
use anyhow::{Context, Result};
use axum::extract::ws::{Message as BrowserMsg, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use base64::Engine as _;
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as ScribeMsg;

/// Scribe's realtime endpoint.
const ENDPOINT: &str = "wss://api.elevenlabs.io/v1/speech-to-text/realtime";

/// Sample rate of the PCM16 frames the browser worklet sends.
const SAMPLE_RATE: u32 = 16_000;

/// Silence, in seconds, that ends a segment.
///
/// With Scribe's default, quick turn-taking never ends a segment and results
/// arrived about 35 s late in `voice/spikes`. With 0.2 s they arrived about
/// 0.5 s after each utterance. Much lower values split sentences mid-thought.
const SILENCE_SECS: &str = "0.2";

/// How long to wait for the last results after the browser leaves.
const DRAIN: Duration = Duration::from_secs(5);

/// State of the voice route: the shared session and the ElevenLabs API key.
///
/// The key stays here, never in `Settings`, which every browser receives.
#[derive(Clone)]
pub struct Relay {
    pub shared: Shared,
    pub key: Arc<str>,
}

/// Query parameters of `/listen`, as `web/src/voice.ts` sends them.
#[derive(Deserialize)]
pub struct Join {
    #[serde(default)]
    name: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    source: String,
}

/// Accepts a browser's audio stream and relays it to Scribe.
pub async fn listen(State(relay): State<Relay>, Query(join): Query<Join>, upgrade: WebSocketUpgrade) -> Response {
    // The upgraded socket runs in its own task: carry the feature's room into it.
    let feature = crate::state::scoped_feature();
    upgrade.on_upgrade(move |socket| async move {
        let run = relay_session(relay, join, socket);
        let done = match feature {
            Some(n) => crate::state::FEATURE.scope(n, run).await,
            None => run.await,
        };
        if let Err(e) = done {
            eprintln!("scribe: {e:#}");
        }
    })
}

async fn relay_session(relay: Relay, join: Join, browser: WebSocket) -> Result<()> {
    let room = join.mode == "room";
    let source = if join.source.is_empty() {
        join.name.clone()
    } else {
        join.source.clone()
    };
    let terms: Vec<String> = relay.shared.lock().await.model.elements.iter().map(|e| e.name.clone()).collect();
    let (mut to_browser, mut from_browser) = browser.split();

    let scribe = match connect(&relay.key, room, &terms).await {
        Ok(s) => s,
        Err(e) => {
            let msg = json!({"type": "error", "error": format!("{e:#}")}).to_string();
            let _ = to_browser.send(BrowserMsg::Text(msg.into())).await;
            let _ = to_browser.close().await;
            return Err(e);
        }
    };
    eprintln!("scribe: {source} joined ({})", if room { "room" } else { "personal" });
    let (mut up, mut down) = scribe.split();
    let ready = json!({"type": "ready", "source": source, "mode": join.mode, "engine": "scribe"}).to_string();
    to_browser.send(BrowserMsg::Text(ready.into())).await?;

    let shared = relay.shared.clone();
    let source_rx = source.clone();
    let speaker = (!room).then(|| {
        if join.name.is_empty() {
            "Guest".to_string()
        } else {
            join.name.clone()
        }
    });
    let mut turns = Turns {
        source: source.clone(),
        speaker,
        merged: HashMap::new(),
        events: vec![],
    };
    let feature = crate::state::scoped_feature();
    let results = tokio::spawn(async move {
        while let Some(Ok(msg)) = down.next().await {
            let ScribeMsg::Text(text) = msg else { continue };
            let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
            // Some errors are passing (a long silence, a throttled commit), others
            // end the session. Scribe closes the socket for the latter, so report
            // every error and keep reading until it does.
            if let Some(error) = msg.get("error").and_then(Value::as_str) {
                let kind = msg["message_type"].as_str().unwrap_or("error");
                eprintln!("scribe: {source_rx}: {kind}: {error}");
                let out = json!({"type": "error", "error": format!("{kind}: {error}")}).to_string();
                let _ = to_browser.send(BrowserMsg::Text(out.into())).await;
                continue;
            }
            let segments = turns.handle(&msg);
            let mut s = shared.lock().await;
            for event in turns.events.drain(..) {
                match event {
                    Speakers::Named { id, name } => s.name_speaker(&source_rx, &id, &name, false),
                    Speakers::Merged { from, to, label } => s.merge_speakers(&source_rx, &from, &to, &label),
                }
            }
            for seg in segments {
                s.add_segment(Segment {
                    feature: feature.or(seg.feature),
                    ..seg
                });
            }
        }
        // Scribe is gone: end the browser's session too, so the tab doesn't stay "live".
        let _ = to_browser.close().await;
    });

    while let Some(msg) = from_browser.next().await {
        match msg {
            Ok(BrowserMsg::Binary(pcm)) => {
                if up.send(chunk(&pcm, false)).await.is_err() {
                    break;
                }
            }
            Ok(BrowserMsg::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
    // Commit what is still pending, then give Scribe a moment to finish.
    let _ = up.send(chunk(&[], true)).await;
    let _ = tokio::time::timeout(DRAIN, results).await;
    let _ = up.close().await;
    eprintln!("scribe: {source} left");
    Ok(())
}

async fn connect(
    key: &str,
    room: bool,
    terms: &[String],
) -> Result<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>> {
    let mut url = reqwest::Url::parse(ENDPOINT)?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("model_id", "scribe_v3_live")
            .append_pair("audio_format", "pcm_16000")
            .append_pair("commit_strategy", "vad")
            .append_pair("vad_silence_threshold_secs", SILENCE_SECS);
        if room {
            q.append_pair("diarize", "true").append_pair("infer_speaker_names", "true");
        }
        // Element names, so Scribe hears "OpenRouter" rather than "open router".
        for t in terms {
            q.append_pair("keyterms", t);
        }
    }
    let mut req = url.as_str().into_client_request()?;
    req.headers_mut()
        .insert("xi-api-key", key.parse().context("API key is not a valid header")?);
    let (ws, _) = tokio_tungstenite::connect_async(req)
        .await
        .context("cannot connect to ElevenLabs Scribe")?;
    Ok(ws)
}

fn chunk(pcm: &[u8], commit: bool) -> ScribeMsg {
    let msg = json!({
        "message_type": "input_audio_chunk",
        "audio_base_64": base64::engine::general_purpose::STANDARD.encode(pcm),
        "commit": commit,
        "sample_rate": SAMPLE_RATE,
    });
    ScribeMsg::Text(msg.to_string().into())
}

/// Turns Scribe's results into transcript segments, one per speaker turn.
struct Turns {
    source: String,
    /// The person who joined, in personal mode; `None` in room mode.
    speaker: Option<String>,
    /// Speaker ids Scribe merged into another one.
    merged: HashMap<String, String>,
    /// What Scribe learned about the speakers, for the session to apply.
    events: Vec<Speakers>,
}

/// News about who is speaking. The session keeps the names, by speaker id.
#[derive(Debug, PartialEq)]
enum Speakers {
    Named { id: String, name: String },
    Merged { from: String, to: String, label: String },
}

#[derive(Deserialize)]
struct Word {
    text: String,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    start: Option<f64>,
    end: Option<f64>,
    speaker_id: Option<String>,
}

impl Turns {
    fn handle(&mut self, msg: &Value) -> Vec<Segment> {
        match (msg["message_type"].as_str().unwrap_or(""), &self.speaker) {
            ("committed_transcript", Some(who)) => {
                let text = msg["text"].as_str().unwrap_or("").trim();
                if text.is_empty() {
                    return vec![];
                }
                vec![self.segment(who.clone(), text.to_string(), None, None)]
            }
            ("diarized_transcript", None) => {
                let words: Vec<Word> = serde_json::from_value(msg["words"].clone()).unwrap_or_default();
                self.diarized(words)
            }
            ("speaker_names", _) => {
                if let Ok(names) = serde_json::from_value::<HashMap<String, String>>(msg["speaker_names"].clone()) {
                    for (id, name) in names {
                        self.events.push(Speakers::Named {
                            id: self.resolve(&id),
                            name,
                        });
                    }
                }
                vec![]
            }
            ("speakers_merged", _) => {
                if let (Some(from), Some(to)) = (msg["from_speaker_id"].as_str(), msg["to_speaker_id"].as_str()) {
                    self.merged.insert(from.into(), to.into());
                    let to = self.resolve(to);
                    let label = self.label(Some(&to));
                    self.events.push(Speakers::Merged {
                        from: from.into(),
                        to,
                        label,
                    });
                }
                vec![]
            }
            _ => vec![],
        }
    }

    /// Splits a diarized segment where the speaker changes.
    fn diarized(&self, words: Vec<Word>) -> Vec<Segment> {
        let mut groups: Vec<(Option<String>, Vec<Word>)> = vec![];
        for w in words {
            if w.kind.as_deref() == Some("audio_event") {
                continue;
            }
            // Spacing has no speaker of its own: it joins the current turn.
            let id = w.speaker_id.as_deref().map(|s| self.resolve(s));
            match groups.last_mut() {
                Some((current, ws)) if id.is_none() || *current == id => ws.push(w),
                _ => groups.push((id, vec![w])),
            }
        }
        groups
            .into_iter()
            .filter_map(|(id, ws)| {
                let text: String = ws.iter().map(|w| w.text.as_str()).collect();
                let text = text.trim();
                (!text.is_empty()).then(|| {
                    let start = ws.iter().find_map(|w| w.start);
                    let end = ws.iter().rev().find_map(|w| w.end);
                    let mut seg = self.segment(self.label(id.as_deref()), text.to_string(), start, end);
                    seg.speaker_id = id;
                    seg
                })
            })
            .collect()
    }

    /// Follows merges to the speaker id Scribe uses now.
    fn resolve(&self, id: &str) -> String {
        let mut id = id;
        while let Some(next) = self.merged.get(id) {
            id = next;
        }
        id.to_string()
    }

    fn label(&self, id: Option<&str>) -> String {
        let Some(id) = id else { return "Unknown".into() };
        match id.strip_prefix("speaker_").and_then(|n| n.parse::<u32>().ok()) {
            Some(n) => format!("Speaker {}", n + 1),
            None => id.to_string(),
        }
    }

    fn segment(&self, speaker: String, text: String, start: Option<f64>, end: Option<f64>) -> Segment {
        Segment {
            id: 0,
            source: self.source.clone(),
            speaker,
            text,
            start,
            end,
            at: 0,
            speaker_id: None,
            tool: None,
            feature: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Turns {
        Turns {
            source: "room".into(),
            speaker: None,
            merged: HashMap::new(),
            events: vec![],
        }
    }

    #[test]
    fn a_learned_name_renames_the_earlier_label() {
        let mut t = room();
        t.handle(&json!({"message_type": "diarized_transcript", "words": [{"text": "Hi, I'm Alice.", "speaker_id": "speaker_0"}]}));
        t.handle(&json!({"message_type": "speaker_names", "speaker_names": {"speaker_0": "Alice"}}));
        assert_eq!(
            t.events,
            vec![Speakers::Named {
                id: "speaker_0".into(),
                name: "Alice".into()
            }]
        );
    }

    #[test]
    fn diarized_segment_splits_at_speaker_changes_and_follows_merges() {
        let mut t = room();
        t.handle(&json!({"message_type": "speakers_merged", "from_speaker_id": "speaker_2", "to_speaker_id": "speaker_1"}));
        let segs = t.handle(
            &json!({"message_type": "diarized_transcript", "segment_index": 0, "text": "", "words": [
                {"text": "Hi.", "type": "word", "start": 0.1, "end": 0.4, "speaker_id": "speaker_0"},
                {"text": " ", "type": "spacing", "speaker_id": null},
                {"text": "Hello", "type": "word", "start": 0.6, "end": 0.9, "speaker_id": "speaker_2"},
                {"text": " ", "type": "spacing"},
                {"text": "there.", "type": "word", "start": 0.9, "end": 1.2, "speaker_id": "speaker_1"},
            ]}),
        );
        let got: Vec<_> = segs.iter().map(|s| (s.speaker.as_str(), s.text.as_str(), s.start, s.end)).collect();
        assert_eq!(segs[1].speaker_id.as_deref(), Some("speaker_1"));
        assert_eq!(
            got,
            vec![
                ("Speaker 1", "Hi.", Some(0.1), Some(0.4)),
                ("Speaker 2", "Hello there.", Some(0.6), Some(1.2))
            ]
        );
    }

    #[test]
    fn personal_mode_uses_committed_text_and_the_joined_name() {
        let mut t = room();
        t.speaker = Some("Ana".into());
        let segs = t.handle(&json!({"message_type": "committed_transcript", "text": " Add a system. "}));
        assert_eq!((segs[0].speaker.as_str(), segs[0].text.as_str()), ("Ana", "Add a system."));
        assert!(t.handle(&json!({"message_type": "diarized_transcript", "words": []})).is_empty());
    }
}
