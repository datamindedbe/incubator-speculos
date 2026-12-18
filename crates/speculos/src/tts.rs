//! The moderator's voice: ElevenLabs streaming text to speech.
//!
//! When the moderator says something and `moderator.voice` is on, the text is
//! sent to ElevenLabs' HTTP streaming endpoint and the audio is relayed to
//! every browser over the room's WebSocket as it arrives:
//!
//! ```text
//! {"type":"tts","id":42,"seq":0,"rate":22050,"text":"…","audio":"<base64 PCM16>"}
//! {"type":"tts","id":42,"seq":1,"rate":22050,"audio":"…"}
//! {"type":"tts.end","id":42,"ok":true}
//! ```
//!
//! The audio is raw 16-bit little-endian mono PCM, so the browser plays each
//! chunk with Web Audio without a decoder and starts on the first one. The id
//! is the transcript segment of the moderator's turn, which is the caption.
//! A browser that hears someone speak stops playing and sends
//! `{"type":"tts.interrupted","id":42}`; the server then stops streaming.

use crate::server::Shared;
use base64::Engine as _;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// ElevenLabs' low-latency multilingual model (Dutch and English).
pub const MODEL: &str = "eleven_flash_v2_5";
/// A stock ElevenLabs voice ("George"); every stock voice speaks every
/// language the model knows.
pub const DEFAULT_VOICE: &str = "JBFqnCBsd6RMkjVDRZzb";
/// Stock ElevenLabs voices for the agents other than the moderator, so the
/// room can tell them apart by ear.
const AGENT_VOICES: &[(&str, &str)] = &[
    ("product", "21m00Tcm4TlvDq8ikWAM"),       // Rachel
    ("architect", "onwK4e9ZLuTAKqWW03F9"),     // Daniel
    ("bellboy", "IKne3meq5aSn9XLyUdCD"),       // Charlie
    ("domain-expert", "XB0fDUnXU5powFXDhCwa"), // Charlotte
    ("security", "N2lVS1w4EtoT3dr4eOWO"),      // Callum
    ("cat", "pFZP5JQG7iQjIQuC4Bku"),           // Lily
    ("rules-guard", "pNInz6obpgDQGcFmaJgB"),   // Adam
    ("reviewer", "EXAVITQu4vr4xnJW60gm"),      // Sarah
];

/// The voice an agent speaks with: its own, or one picked from its id.
pub fn agent_voice(id: &str) -> &'static str {
    if let Some((_, v)) = AGENT_VOICES.iter().find(|(a, _)| *a == id) {
        return v;
    }
    let n = id.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
    AGENT_VOICES[n % AGENT_VOICES.len()].1
}

/// Sample rate of the PCM the browser receives.
pub const RATE: u32 = 22_050;
/// Give up on an utterance that has not finished by then.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One thing to say.
#[derive(Debug, Clone)]
pub struct Say {
    /// The transcript segment the words belong to.
    pub id: u64,
    pub text: String,
    pub voice_id: String,
    /// When the words were ready, to measure the time to first audio.
    pub at: Instant,
}

/// The voice worker, as the session holds it.
#[derive(Clone)]
pub struct Handle {
    tx: mpsc::UnboundedSender<Say>,
    /// The last utterance a browser interrupted.
    interrupted: Arc<AtomicU64>,
}

impl Handle {
    pub fn say(&self, id: u64, text: &str, voice_id: &str) {
        let voice_id = if voice_id.trim().is_empty() {
            DEFAULT_VOICE
        } else {
            voice_id.trim()
        };
        let _ = self.tx.send(Say {
            id,
            text: text.to_string(),
            voice_id: voice_id.to_string(),
            at: Instant::now(),
        });
    }

    /// A handle without a worker, and what it was asked to say.
    #[cfg(test)]
    pub fn silent() -> (Self, mpsc::UnboundedReceiver<Say>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Handle {
                tx,
                interrupted: Arc::default(),
            },
            rx,
        )
    }

    /// Someone started talking over utterance `id`: stop streaming it.
    pub fn interrupt(&self, id: u64) {
        self.interrupted.fetch_max(id, Ordering::Relaxed);
    }
}

/// Starts the voice worker. Utterances are spoken one after the other.
pub fn spawn(shared: Shared, key: Arc<str>) -> Handle {
    let (tx, mut rx) = mpsc::unbounded_channel::<Say>();
    let interrupted = Arc::new(AtomicU64::new(0));
    let handle = Handle {
        tx,
        interrupted: interrupted.clone(),
    };
    tokio::spawn(async move {
        let http = reqwest::Client::new();
        while let Some(say) = rx.recv().await {
            let id = say.id;
            let ok = match tokio::time::timeout(TIMEOUT, speak(&http, &key, &shared, &say, &interrupted)).await {
                Ok(Ok(())) => true,
                Ok(Err(e)) => {
                    eprintln!("tts: {id}: {e:#}");
                    false
                }
                Err(_) => {
                    eprintln!("tts: {id}: timed out");
                    false
                }
            };
            shared.lock().await.send(end_message(id, ok));
        }
    });
    handle
}

async fn speak(http: &reqwest::Client, key: &str, shared: &Shared, say: &Say, interrupted: &AtomicU64) -> anyhow::Result<()> {
    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{}/stream?output_format=pcm_{RATE}",
        say.voice_id
    );
    let mut res = http
        .post(url)
        .header("xi-api-key", key)
        .json(&request_body(&say.text))
        .send()
        .await?;
    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        anyhow::bail!("ElevenLabs answered {status}: {}", body.chars().take(300).collect::<String>());
    }
    let mut pcm = Pcm::default();
    let mut seq = 0u32;
    while let Some(bytes) = res.chunk().await? {
        if interrupted.load(Ordering::Relaxed) >= say.id {
            eprintln!("tts: {}: interrupted after {seq} chunks", say.id);
            return Ok(());
        }
        let Some(samples) = pcm.push(&bytes) else { continue };
        if seq == 0 {
            eprintln!(
                "tts: {}: say ready → first audio byte in {} ms ({} chars)",
                say.id,
                say.at.elapsed().as_millis(),
                say.text.chars().count()
            );
        }
        let text = (seq == 0).then_some(say.text.as_str());
        shared.lock().await.send(chunk_message(say.id, seq, &samples, text));
        seq += 1;
    }
    eprintln!("tts: {}: done in {} ms, {seq} chunks", say.id, say.at.elapsed().as_millis());
    Ok(())
}

/// The body of the text-to-speech request.
pub fn request_body(text: &str) -> Value {
    json!({"text": speakable(text), "model_id": MODEL})
}

/// Markdown read aloud sounds wrong ("asterisk", "dash"): keep the words, drop
/// the marks, and end each list item with a pause.
pub fn speakable(text: &str) -> String {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut l = line.trim();
        if l.is_empty() {
            continue;
        }
        l = l.trim_start_matches('#').trim_start();
        let rest = l.trim_start_matches(|c: char| c.is_ascii_digit());
        let numbered = rest.len() < l.len() && (rest.starts_with(". ") || rest.starts_with(") "));
        let bullet = l.starts_with("- ") || l.starts_with("* ") || l.starts_with("• ");
        let item = if numbered {
            &rest[2..]
        } else if bullet {
            &l[2..]
        } else {
            l
        };
        let mut t: String = item.chars().filter(|c| !matches!(c, '*' | '_' | '`')).collect();
        if (numbered || bullet) && !t.ends_with(['.', '?', '!', ':']) {
            t.push('.');
        }
        out.push(t);
    }
    out.join(" ")
}

/// One chunk of audio for the browsers; the first carries the caption.
pub fn chunk_message(id: u64, seq: u32, pcm: &[u8], text: Option<&str>) -> Value {
    let mut v = json!({
        "type": "tts",
        "id": id,
        "seq": seq,
        "rate": RATE,
        "audio": base64::engine::general_purpose::STANDARD.encode(pcm),
    });
    if let Some(t) = text {
        v["text"] = json!(t);
    }
    v
}

pub fn end_message(id: u64, ok: bool) -> Value {
    json!({"type": "tts.end", "id": id, "ok": ok})
}

/// PCM16 arrives in network chunks that may split a sample; this keeps the
/// odd byte for the next chunk so every message holds whole samples.
#[derive(Default)]
pub struct Pcm {
    carry: Option<u8>,
}

impl Pcm {
    /// Whole samples ready to send, if any.
    pub fn push(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        out.extend(self.carry.take());
        out.extend_from_slice(bytes);
        if out.len() % 2 == 1 {
            self.carry = out.pop();
        }
        (!out.is_empty()).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_keep_whole_samples() {
        let mut p = Pcm::default();
        assert_eq!(p.push(&[1, 2, 3]), Some(vec![1, 2]));
        assert_eq!(p.push(&[4]), Some(vec![3, 4]));
        assert_eq!(p.push(&[5]), None);
        assert_eq!(p.push(&[6, 7, 8]), Some(vec![5, 6, 7, 8]));
    }

    #[test]
    fn first_chunk_carries_the_caption() {
        let first = chunk_message(7, 0, &[0, 1], Some("Hallo allemaal"));
        assert_eq!(first["type"], "tts");
        assert_eq!(first["id"], 7);
        assert_eq!(first["rate"], RATE);
        assert_eq!(first["text"], "Hallo allemaal");
        assert_eq!(first["audio"], "AAE=");
        let next = chunk_message(7, 1, &[0, 1], None);
        assert!(next.get("text").is_none());
        assert_eq!(end_message(7, true), json!({"type": "tts.end", "id": 7, "ok": true}));
    }

    #[test]
    fn agents_get_distinct_voices() {
        assert_ne!(agent_voice("product"), agent_voice("architect"));
        assert_ne!(agent_voice("product"), DEFAULT_VOICE);
        assert_eq!(agent_voice("someone-new"), agent_voice("someone-new"));
    }

    #[test]
    fn request_uses_the_flash_model() {
        assert_eq!(request_body("hi"), json!({"text": "hi", "model_id": "eleven_flash_v2_5"}));
        assert_eq!(
            speakable("Three things:\n1. **Owner**?\n2) `client` pages\n- security"),
            "Three things: Owner? client pages. security."
        );
    }

    #[test]
    fn interrupting_marks_older_utterances_too() {
        let (h, _rx) = Handle::silent();
        h.interrupt(5);
        h.interrupt(3);
        assert_eq!(h.interrupted.load(Ordering::Relaxed), 5);
    }
}
