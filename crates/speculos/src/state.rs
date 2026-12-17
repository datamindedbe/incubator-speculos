//! Live session state shared by every client of a running server: the model
//! with undo/redo, the transcript, and voice suggestions.

use crate::workspace;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use speculos_core::decision::{Decision, Draft, Level, Status};
use speculos_core::feature::{self, Feature};
use speculos_core::interpret::{self, Command, Context};
use speculos_core::session::Session as Meeting;
use speculos_core::spec::Spec;
use std::path::PathBuf;
use speculos_core::{lint, ops, Model, Op, ViewKind};
use std::collections::HashMap;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

const UNDO_DEPTH: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    #[serde(default)]
    pub id: u64,
    /// The audio source (a browser tab, a microphone).
    #[serde(default)]
    pub source: String,
    /// Who spoke: an enrolled name or an automatic label like "Speaker 2".
    #[serde(default = "unknown")]
    pub speaker: String,
    pub text: String,
    #[serde(default)]
    pub start: Option<f64>,
    #[serde(default)]
    pub end: Option<f64>,
    #[serde(default)]
    pub at: u64,
    /// The diarizer's id for the voice, so a name learned later relabels it.
    #[serde(default, rename = "speakerId", skip_serializing_if = "Option::is_none")]
    pub speaker_id: Option<String>,
    /// A step of the room's agent: a tool call `{id, name, input, result}`, or `{reasoning: true}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<Value>,
}

/// A records folder (`features`, `agents`): inside a model folder, or next to a YAML file.
pub fn records_dir(model: &std::path::Path, name: &str) -> PathBuf {
    if model.is_dir() {
        model.join(name)
    } else {
        model.with_file_name(name)
    }
}

/// Every numbered Markdown record in a folder, in order.
fn load_md<T, F: Fn(&str, &str) -> Result<T, String>>(dir: &std::path::Path, parse: F) -> Vec<T> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".md"))
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|n| {
            let text = std::fs::read_to_string(dir.join(n)).ok()?;
            parse(n, &text).map_err(|e| eprintln!("{e}")).ok()
        })
        .collect()
}

/// The decisions folder: inside a model folder, or next to a YAML file.
pub fn decisions_dir(model: &std::path::Path) -> PathBuf {
    if model.is_dir() {
        model.join("decisions")
    } else {
        model.with_file_name("decisions")
    }
}

fn load_decisions(dir: &std::path::Path) -> Vec<Decision> {
    let mut out: Vec<Decision> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let text = std::fs::read_to_string(e.path()).ok()?;
            name.ends_with(".md")
                .then(|| Decision::parse(&name, &text).map_err(|err| eprintln!("decisions: {err}")).ok())
                .flatten()
        })
        .collect();
    out.sort_by_key(|d| d.number);
    out
}

/// Today as `YYYY-MM-DD` (UTC), from days since 1970 (Howard Hinnant's civil_from_days).
/// A short spoken or typed steering phrase, in English or Dutch.
fn steer(text: &str) -> Option<Action> {
    let t: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    if t.split_whitespace().count() > 7 {
        return None;
    }
    let has = |ws: &[&str]| ws.iter().any(|w| t.contains(w));
    if has(&[
        "go down",
        "level down",
        "level deeper",
        "one level lower",
        "dieper",
        "niveau lager",
        "naar beneden",
        "zoom in",
    ]) {
        return Some(Action::Down { into: None, force: false });
    }
    if has(&[
        "skip this level",
        "skip the level",
        "sla dit niveau over",
        "sla het niveau over",
        "niveau overslaan",
    ]) {
        return Some(Action::Skip { level: None });
    }
    if has(&["go up", "level up", "level higher", "niveau hoger", "naar boven", "zoom out"]) {
        return Some(Action::Up);
    }
    None
}

/// Silence that ends a session.
const SESSION_GAP: u64 = 30 * 60 * 1000;

/// Milliseconds since the epoch of a `YYYY-MM-DD HH:MM` UTC stamp; 0 when unreadable.
fn stamp_ms(stamp: &str) -> u64 {
    let n: Vec<i64> = stamp.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
    let [y, m, d, h, min] = n[..] else { return 0 };
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from((days * 1440 + h * 60 + min) * 60_000).unwrap_or(0)
}

/// `YYYY-MM-DD HH:MM`, UTC.
fn now_stamp() -> String {
    let mins = now_ms() / 60_000 % (24 * 60);
    format!("{} {:02}:{:02}", today(), mins / 60, mins % 60)
}

fn today() -> String {
    let days = (now_ms() / 86_400_000) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Something the room asks SpeculOS to do, by voice, chat or the CLI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Action {
    /// Start working on a feature request.
    Feature {
        title: String,
        why: String,
        #[serde(default)]
        what: Option<String>,
        /// The GitHub issue it comes from: a URL or `#46`.
        #[serde(default)]
        issue: Option<String>,
    },
    /// Work on another open feature: the building's "open the doors".
    Switch { feature: u32 },
    /// Add an item to, or remove one from, a section of a floor's spec.
    Spec {
        #[serde(default)]
        level: Option<Level>,
        section: String,
        #[serde(default)]
        add: Option<String>,
        #[serde(default)]
        remove: Option<String>,
    },
    /// Fill a role on a floor: a person's name, `proxy:Name`, or an agent id.
    Crew {
        #[serde(default)]
        feature: Option<u32>,
        level: Level,
        role: String,
        who: String,
    },
    /// Update the open feature from what people said about it.
    Describe {
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        why: Option<String>,
        #[serde(default)]
        what: Option<String>,
    },
    /// One level down, into an element (or the one the last decisions are about).
    Down {
        #[serde(default)]
        into: Option<String>,
        /// Leave even when the floor's gate is not green.
        #[serde(default)]
        force: bool,
    },
    Up,
    /// Reopen an earlier decision.
    Review {
        decision: u32,
    },
    /// End the session and start a new one.
    Session {
        #[serde(default)]
        title: Option<String>,
    },
    /// Hand levels to agents.
    Delegate {
        levels: Vec<Level>,
    },
    #[serde(rename = "takeback")]
    TakeBack {
        levels: Vec<Level>,
    },
    /// Build the feature now, from what is decided so far.
    Implement {},
    /// Have the bellboy check the level the room is at.
    Check {},
    /// Rebuild on the latest main and restart the server. Only when people ask.
    Restart {},
    /// Push the built feature: "main", or "pr" for a pull request. Only when people ask.
    Ship {
        #[serde(default)]
        to: String,
    },
    /// Go to a level, one floor at a time: the elevator.
    Level {
        level: Level,
    },
    /// The room skips a level (the current one when not given): agents write
    /// its decisions, so the levels below still have what they need.
    Skip {
        #[serde(default)]
        level: Option<Level>,
    },
    /// Add or remove people and agents at a level (the current one when not given).
    Participants {
        #[serde(default)]
        level: Option<Level>,
        #[serde(default)]
        add: Vec<String>,
        #[serde(default)]
        remove: Vec<String>,
    },
}

/// The Decision section of an ADR body, shortened.
fn decision_text(body: &str) -> String {
    let after = body.split("## Decision\n").nth(1).unwrap_or("");
    let text = after.split("\n## ").next().unwrap_or("").trim().replace('\n', " ");
    text.chars().take(300).collect()
}

/// The source of what SpeculOS itself says.
pub const SPECULOS: &str = "speculos";

fn unknown() -> String {
    "Unknown".into()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SuggestionStatus {
    Pending,
    Applied,
    Rejected,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: u64,
    /// `rules` or `llm`.
    pub source: String,
    pub speaker: String,
    pub text: String,
    pub summary: Vec<String>,
    pub ops: Vec<Op>,
    pub status: SuggestionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub at: u64,
    /// Set when the room decided something: accepting or rejecting the
    /// suggestion records it as an ADR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<Draft>,
    /// The turns it came from, quoted in the ADR.
    #[serde(skip)]
    pub said: Vec<(String, String)>,
    /// The level it was proposed at; the room's level when not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InterpreterMode {
    /// Transcribe only; an agent reads the transcript.
    Off,
    /// Deterministic rule-based interpreter.
    Rules,
    /// Local LLM (Ollama) reads the conversation.
    Llm,
    /// Rules first, LLM for whatever rules did not understand.
    Hybrid,
    /// One Claude Code session with your own settings hears everything and acts.
    Claude,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub interpreter: InterpreterMode,
    /// Apply voice suggestions immediately instead of queueing them.
    pub auto_apply: bool,
    pub ollama_url: String,
    pub ollama_model: String,
    /// WebSocket URL of the voice service, used by browsers to stream audio.
    pub voice_url: String,
    /// What this server offers, for the UI. Set by the server; ignored when a
    /// client sends settings.
    #[serde(default, skip_deserializing)]
    pub offers: Offers,
}

/// Transcription engines and the language model this server can use.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offers {
    /// The local voice service (`voice/`).
    pub local_voice_url: String,
    /// The server's own Scribe relay, when it has an ElevenLabs key.
    pub scribe_voice_url: Option<String>,
    /// The LLM interpreter's backend and model, for display.
    pub llm: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            interpreter: InterpreterMode::Rules,
            auto_apply: false,
            ollama_url: std::env::var("SPECULOS_OLLAMA_URL").unwrap_or_else(|_| "http://127.0.0.1:11434".into()),
            ollama_model: std::env::var("SPECULOS_OLLAMA_MODEL").unwrap_or_else(|_| "qwen2.5:7b".into()),
            voice_url: std::env::var("SPECULOS_VOICE_URL").unwrap_or_else(|_| "ws://127.0.0.1:4322".into()),
            offers: Offers::default(),
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct Session {
    pub file: PathBuf,
    pub model: Model,
    pub version: u64,
    undo: Vec<Model>,
    redo: Vec<Model>,
    /// Last text we wrote, so the file watcher can ignore our own writes.
    pub last_written: String,
    pub transcript: Vec<Segment>,
    pub suggestions: Vec<Suggestion>,
    pub settings: Settings,
    /// The view most recently opened by any client: context for voice.
    pub shared_view: Option<String>,
    /// Segments not yet seen by the LLM interpreter.
    pub llm_pending: Vec<Segment>,
    /// Speaker names by (source, speaker id); `true` when a person typed it.
    speaker_names: HashMap<(String, String), (String, bool)>,
    /// The decision records, by number.
    pub decisions: Vec<Decision>,
    /// Feature requests, by number; the last open one is the one the room works on.
    pub features: Vec<Feature>,
    /// Meetings, by number; the last one is open while people keep talking.
    pub sessions: Vec<Meeting>,
    /// When the open session started and last heard someone, in ms.
    session_clock: Option<(u64, u64)>,
    /// A decision the room reopened to look at again.
    pub reviewing: Option<u32>,
    /// True while the LLM interpreter is reading the conversation.
    pub interpreting: bool,
    /// What each agent is doing, by agent id.
    /// When the Implementer was last asked to build, to ignore a second ask.
    pub implement_asked: u64,
    pub agent_runs: HashMap<String, crate::agents::Run>,
    /// Triggers for the agent layer, once it runs.
    pub agent_tx: Option<tokio::sync::mpsc::UnboundedSender<crate::agents::Event>>,
    next_id: u64,
    pub tx: broadcast::Sender<String>,
    /// In remote mode: receives the change summaries of every save, to commit.
    pub saved: Option<tokio::sync::mpsc::UnboundedSender<Vec<String>>>,
    /// Remote repository URL in remote mode.
    pub remote: Option<String>,
    /// AG-UI endpoint of the chat agent, if one runs.
    pub agent: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OpsResult {
    pub version: u64,
    pub changes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct OpsError {
    pub error: String,
    pub index: Option<usize>,
}

impl Session {
    pub fn new(file: PathBuf, model: Model, last_written: String) -> Self {
        let (tx, _) = broadcast::channel(256);
        let transcript = load_transcript(&file);
        let next_id = transcript.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let decisions = load_decisions(&decisions_dir(&file));
        let features = load_md(&records_dir(&file, "features"), Feature::parse);
        let sessions = load_md(&records_dir(&file, "sessions"), Meeting::parse);
        Session {
            file,
            model,
            version: 1,
            undo: vec![],
            redo: vec![],
            last_written,
            transcript,
            suggestions: vec![],
            settings: Settings::default(),
            shared_view: None,
            llm_pending: vec![],
            speaker_names: HashMap::new(),
            decisions,
            features,
            sessions,
            session_clock: None,
            reviewing: None,
            interpreting: false,
            agent_runs: HashMap::new(),
            implement_asked: 0,
            agent_tx: None,
            next_id,
            tx,
            saved: None,
            remote: None,
            agent: None,
        }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn send(&self, v: Value) {
        let _ = self.tx.send(v.to_string());
    }

    pub fn model_message(&self, source: &str, changes: &[String]) -> Value {
        json!({
            "type": "model",
            "version": self.version,
            "model": self.model,
            "lint": lint::lint(&self.model),
            "source": source,
            "changes": changes,
            "canUndo": !self.undo.is_empty(),
            "canRedo": !self.redo.is_empty(),
        })
    }

    pub fn hello(&self) -> Value {
        json!({
            "type": "hello",
            "file": self.file.display().to_string(),
            "state": self.model_message("hello", &[]),
            "settings": self.settings,
            "suggestions": self.suggestions,
            "transcript": self.session_transcript(),
            "sharedView": self.shared_view,
            "decisions": self.decisions,
            "features": self.features_json(),
            "sessions": self.sessions,
            "reviewing": self.reviewing,
        })
    }

    fn commit(&mut self, next: Model, source: &str, changes: Vec<String>) -> anyhow::Result<()> {
        let prev = std::mem::replace(&mut self.model, next);
        self.undo.push(prev);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
        if let Err(e) = self.persist_and_broadcast(source, &changes) {
            // Not written: keep memory and disk the same.
            if let Some(prev) = self.undo.pop() {
                self.model = prev;
            }
            return Err(e);
        }
        Ok(())
    }

    fn persist_and_broadcast(&mut self, source: &str, changes: &[String]) -> anyhow::Result<()> {
        self.last_written = workspace::save(&self.file, &self.model)?;
        self.version += 1;
        if let Some(tx) = &self.saved {
            let _ = tx.send(changes.to_vec());
        }
        self.send(self.model_message(source, changes));
        Ok(())
    }

    pub fn apply(&mut self, ops_: &[Op], source: &str) -> Result<OpsResult, OpsError> {
        let (next, changes) = ops::apply_all(&self.model, ops_).map_err(|(i, e)| OpsError {
            error: e.to_string(),
            index: Some(i),
        })?;
        let described: Vec<String> = changes.iter().map(|c| c.describe(&next)).collect();
        self.commit(next, source, described.clone()).map_err(|e| OpsError {
            error: e.to_string(),
            index: None,
        })?;
        Ok(OpsResult {
            version: self.version,
            changes: described,
        })
    }

    pub fn undo(&mut self) -> anyhow::Result<bool> {
        let Some(prev) = self.undo.pop() else { return Ok(false) };
        let cur = std::mem::replace(&mut self.model, prev);
        self.redo.push(cur);
        self.persist_and_broadcast("undo", &["undo".into()])?;
        Ok(true)
    }

    pub fn redo(&mut self) -> anyhow::Result<bool> {
        let Some(next) = self.redo.pop() else { return Ok(false) };
        let cur = std::mem::replace(&mut self.model, next);
        self.undo.push(cur);
        self.persist_and_broadcast("redo", &["redo".into()])?;
        Ok(true)
    }

    /// The file changed on disk (an agent or a human edited it).
    pub fn external_change(&mut self, snap: Option<crate::workspace::Snapshot>) {
        let Some((text, parsed)) = snap else { return };
        if text == self.last_written {
            return;
        }
        match parsed {
            Ok(m) if m == self.model => self.last_written = text,
            Ok(m) => {
                let prev = std::mem::replace(&mut self.model, m);
                self.undo.push(prev);
                self.redo.clear();
                self.version += 1;
                self.last_written = text;
                self.send(self.model_message("file", &["model file changed on disk".into()]));
            }
            Err(e) => self.send(json!({"type": "error", "message": format!("{}: {e}", self.file.display())})),
        }
    }

    pub fn set_settings(&mut self, mut s: Settings) {
        s.offers = std::mem::take(&mut self.settings.offers);
        self.settings = s;
        self.send(json!({"type": "settings", "settings": self.settings}));
    }

    fn broadcast_suggestions(&self) {
        let start = self.suggestions.len().saturating_sub(100);
        self.send(json!({"type": "suggestions", "suggestions": &self.suggestions[start..]}));
    }

    pub fn suggest(&mut self, source: &str, seg: &Segment, ops_: Vec<Op>) {
        self.suggest_decision(source, seg, ops_, None, vec![]);
    }

    /// A suggestion that, once decided, is recorded as a decision.
    pub fn suggest_decision(&mut self, source: &str, seg: &Segment, ops_: Vec<Op>, decision: Option<Draft>, said: Vec<(String, String)>) {
        let id = self.id();
        let summary = ops_.iter().map(ops::summarize).collect();
        let mut s = Suggestion {
            id,
            source: source.into(),
            speaker: seg.speaker.clone(),
            text: seg.text.clone(),
            summary,
            ops: ops_,
            status: SuggestionStatus::Pending,
            error: None,
            at: now_ms(),
            decision,
            said,
            level: None,
        };
        if self.settings.auto_apply {
            match self.apply(&s.ops, &format!("voice:{}", seg.speaker)) {
                Ok(_) => s.status = SuggestionStatus::Applied,
                Err(e) => {
                    s.status = SuggestionStatus::Failed;
                    s.error = Some(e.error);
                }
            }
        }
        self.suggestions.push(s);
        if self.suggestions.len() > 500 {
            self.suggestions.drain(..100);
        }
        self.broadcast_suggestions();
    }

    pub fn decide(&mut self, id: u64, accept: bool) -> Result<(), String> {
        let idx = self.suggestions.iter().position(|s| s.id == id).ok_or("unknown suggestion")?;
        if self.suggestions[idx].status != SuggestionStatus::Pending && self.suggestions[idx].status != SuggestionStatus::Failed {
            return Err("suggestion already decided".into());
        }
        let before = self.model.clone();
        if accept {
            let ops_ = self.suggestions[idx].ops.clone();
            let who = format!("voice:{}", self.suggestions[idx].speaker);
            match self.apply(&ops_, &who) {
                Ok(_) => {
                    self.suggestions[idx].status = SuggestionStatus::Applied;
                    self.suggestions[idx].error = None;
                }
                Err(e) => {
                    self.suggestions[idx].status = SuggestionStatus::Failed;
                    self.suggestions[idx].error = Some(e.error.clone());
                    self.broadcast_suggestions();
                    return Err(e.error);
                }
            }
        } else {
            self.suggestions[idx].status = SuggestionStatus::Rejected;
        }
        if let Some(mut draft) = self.suggestions[idx].decision.clone() {
            // A decision made while reviewing another one replaces it.
            if let Some(r) = self.reviewing.filter(|_| accept && draft.supersedes.is_empty()) {
                draft.supersedes.push(r);
            }
            let s = &self.suggestions[idx];
            let by_people = !s.source.starts_with("agent:");
            let status = if accept { Status::Accepted } else { Status::Rejected };
            let number = self.decisions.iter().map(|d| d.number).max().unwrap_or(0) + 1;
            // The room's level; a replacement made without one takes the replaced decision's.
            let replaced = draft
                .supersedes
                .first()
                .and_then(|n| self.decisions.iter().find(|d| d.number == *n))
                .and_then(|d| d.level);
            let level = s.level.or_else(|| self.level()).or(replaced);
            let mut d = Decision::new(number, status, &today(), &draft, &s.summary, &s.said);
            let diff = speculos_core::diff::diff(&before, &self.model);
            for e in diff.elements.added.iter().chain(&diff.elements.changed) {
                if !d.elements.contains(&e.id) {
                    d.elements.push(e.id.clone());
                }
            }
            d.feature = self.feature().map(|f| f.number);
            d.level = level;
            d.session = Some(self.session_touch());
            d.participants = self.sessions.last().map(|m| m.participants.clone()).unwrap_or_default();
            if accept {
                for n in draft.supersedes.clone() {
                    let _ = self.set_decision_status(n, Status::Superseded);
                }
                if self.reviewing.is_some_and(|r| draft.supersedes.contains(&r)) {
                    self.reviewing = None;
                    self.send(json!({"type": "reviewing", "reviewing": null}));
                }
            }
            self.write_decision(&d);
            let (number, title, level) = (d.number, d.title.clone(), d.level);
            self.decisions.push(d);
            self.broadcast_decisions();
            if accept {
                self.emit(crate::agents::Trigger::DecisionAccepted, Some(number));
                self.after_decision(number, &title, level, by_people);
            }
        }
        self.broadcast_suggestions();
        Ok(())
    }

    /// Moves a decision along: accepted, implementing, implemented, superseded.
    pub fn set_decision_status(&mut self, number: u32, status: Status) -> Result<(), String> {
        let d = self.decisions.iter_mut().find(|d| d.number == number).ok_or("unknown decision")?;
        d.status = status;
        let d = d.clone();
        self.write_decision(&d);
        self.broadcast_decisions();
        let trigger = match status {
            Status::Accepted => Some(crate::agents::Trigger::DecisionAccepted),
            Status::Implementing => Some(crate::agents::Trigger::DecisionImplementing),
            Status::Implemented => Some(crate::agents::Trigger::DecisionImplemented),
            _ => None,
        };
        if let Some(t) = trigger {
            self.emit(t, Some(number));
        }
        Ok(())
    }

    /// The Implementer builds the feature from its accepted decisions, in one
    /// run, in a workspace of its own. Levels nobody specified it designs itself.
    pub fn implement_feature(&mut self) {
        // Asked twice (by the interpreter and the moderator), or already at work.
        let busy = self
            .agent_runs
            .get("implementer")
            .is_some_and(|r| r.status == crate::agents::RunStatus::Running);
        if busy || now_ms().saturating_sub(self.implement_asked) < 30_000 {
            return;
        }
        self.implement_asked = now_ms();
        let f = self.feature().map(|f| f.number);
        let specs: Vec<u32> = self
            .decisions
            .iter()
            .filter(|d| f.is_some() && d.feature == f && d.status == Status::Accepted)
            .map(|d| d.number)
            .collect();
        for n in &specs {
            if let Some(d) = self.decisions.iter_mut().find(|d| d.number == *n) {
                d.status = Status::Implementing;
                let d = d.clone();
                self.write_decision(&d);
            }
        }
        self.broadcast_decisions();
        let names: Vec<String> = specs.iter().map(|n| format!("{n:04}")).collect();
        self.say(&if names.is_empty() {
            "The Implementer starts building from the feature's why and what, in a workspace of its own.".to_string()
        } else {
            format!(
                "The Implementer starts building from decisions {} in a workspace of its own.",
                names.join(", ")
            )
        });
        self.emit(crate::agents::Trigger::DecisionImplementing, None);
    }

    /// The Implementer is done: its decisions are implemented.
    pub fn implemented(&mut self) {
        let f = self.feature().map(|f| f.number);
        let mut changed = false;
        for d in self
            .decisions
            .iter_mut()
            .filter(|d| f.is_some() && d.feature == f && d.status == Status::Implementing)
        {
            d.status = Status::Implemented;
            changed = true;
        }
        if changed {
            for d in self.decisions.iter().filter(|d| d.feature == f && d.status == Status::Implemented) {
                self.write_decision(d);
            }
            self.broadcast_decisions();
        }
    }

    /// The feature the room is working on: the newest open one.
    pub fn feature(&self) -> Option<&Feature> {
        self.features.iter().rev().find(|f| f.status == feature::Status::Open)
    }

    /// The level the room is at: the shared view's, else the feature's.
    pub fn level(&self) -> Option<Level> {
        self.shared_view
            .as_deref()
            .and_then(Level::of_view)
            .or_else(|| self.feature().map(|f| f.level))
    }

    fn save_feature(&mut self, f: Feature) {
        let dir = records_dir(&self.file, "features");
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&f.file), f.render()));
        if let Err(e) = written {
            eprintln!("features: cannot write {}: {e}", f.file);
        }
        match self.features.iter_mut().find(|x| x.number == f.number) {
            Some(x) => *x = f,
            None => self.features.push(f),
        }
        self.send(json!({"type": "features", "features": self.features_json()}));
    }

    /// The folder next to a feature's file: its specs, proof, meetings and log.
    fn feature_dir(&self, f: &Feature) -> PathBuf {
        records_dir(&self.file, "features").join(f.folder())
    }

    /// A floor's spec as it is on disk, or an empty one.
    pub fn spec_of(&self, f: &Feature, level: Level) -> Spec {
        let path = self.feature_dir(f).join(Spec::file_name(level));
        std::fs::read_to_string(path).map_or_else(|_| Spec::new(level), |t| Spec::parse(level, &t))
    }

    fn save_spec(&mut self, f: &Feature, spec: &Spec) {
        let dir = self.feature_dir(f);
        let written = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join(Spec::file_name(spec.level)), spec.render(&f.title)));
        if let Err(e) = written {
            eprintln!("features: cannot write the {} spec of {}: {e}", spec.level.name(), f.file);
        }
        self.send(json!({"type": "features", "features": self.features_json()}));
    }

    /// Whether a feature may leave a floor, line by line.
    pub fn gate_of(&self, f: &Feature, level: Level) -> Vec<speculos_core::spec::Check> {
        let open = self
            .decisions
            .iter()
            .filter(|d| d.feature == Some(f.number) && d.level == Some(level) && d.status == Status::Proposed)
            .count();
        speculos_core::spec::gate(&self.spec_of(f, level), &f.crew_at(level, None), open)
    }

    /// Features with, per floor, the spec, the crew and the gate.
    pub fn features_json(&self) -> Value {
        let list: Vec<Value> = self
            .features
            .iter()
            .map(|f| {
                let floors: Vec<Value> = Level::ALL
                    .iter()
                    .map(|&l| {
                        let t = speculos_core::spec::template(l);
                        json!({
                            "level": l,
                            "spec": t.spec,
                            "sections": self.spec_of(f, l).sections,
                            "roles": t.roles.iter().map(|r| r.name).collect::<Vec<_>>(),
                            "crew": f.crew_at(l, None),
                            "gate": self.gate_of(f, l),
                        })
                    })
                    .collect();
                let mut v = serde_json::to_value(f).unwrap_or_default();
                v["floors"] = json!(floors);
                v
            })
            .collect();
        json!(list)
    }

    /// Appends one event to the feature's log, `features/<feature>/log.jsonl`.
    pub fn log_event(&self, f: &Feature, kind: &str, data: Value) {
        use std::io::Write;
        let dir = self.feature_dir(f);
        let line = json!({"at": now_stamp(), "kind": kind, "level": self.level(), "data": data});
        let written = std::fs::create_dir_all(&dir).and_then(|_| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("log.jsonl"))
                .and_then(|mut file| writeln!(file, "{line}"))
        });
        if let Err(e) = written {
            eprintln!("features: cannot log to {}: {e}", f.folder());
        }
    }

    /// Makes an open feature the one the room works on, and rides to its floor.
    pub fn switch_feature(&mut self, number: u32) -> Result<(), String> {
        let i = self.features.iter().position(|f| f.number == number).ok_or("unknown feature")?;
        let mut f = self.features.remove(i);
        f.status = feature::Status::Open;
        let (level, title) = (f.level, f.title.clone());
        self.save_feature(f);
        self.say(&format!("Feature {number:04}: {title}, on the {} floor.", level.name()));
        self.navigate(&self.view_of_level(level));
        Ok(())
    }

    /// A view that shows a floor: the brief, the context map, or the C4 views.
    fn view_of_level(&self, level: Level) -> String {
        use speculos_core::model::Kind;
        let first = |kind: Kind| {
            self.model
                .elements
                .iter()
                .find(|e| e.kind == kind && !e.external && self.model.elements.iter().any(|c| c.parent.as_deref() == Some(e.id.as_str())))
                .map(|e| e.id.clone())
        };
        match level {
            Level::Idea => "idea".into(),
            Level::Domain => "contextmap".into(),
            Level::Context => "landscape".into(),
            Level::Container => first(Kind::System).map_or("landscape".into(), |e| format!("containers:{e}")),
            Level::Component => first(Kind::Container).map_or("landscape".into(), |e| format!("components:{e}")),
            Level::Code => first(Kind::Component).map_or("landscape".into(), |e| format!("code:{e}")),
        }
    }

    /// Starts a feature from a request and its why. Every level starts with the
    /// people heard recently and the agents meant for that level.
    pub fn start_feature(&mut self, title: &str, why: &str, issue: Option<String>) -> u32 {
        let number = self.features.iter().map(|f| f.number).max().unwrap_or(0) + 1;
        let mut f = Feature::new(number, title, why, &today());
        f.issue = issue.filter(|i| !i.trim().is_empty());
        f.started = Some(now_stamp());
        let start = self.transcript.len().saturating_sub(60);
        let mut people: Vec<String> = vec![];
        for seg in &self.transcript[start..] {
            let human = !seg.source.starts_with("agent:")
                && seg.source != SPECULOS
                && seg.speaker != "Unknown"
                && !seg.speaker.starts_with("Speaker ");
            if human && !people.contains(&seg.speaker) {
                people.push(seg.speaker.clone());
            }
        }
        let agents = crate::agents::load(&crate::agents::dir(&self.file));
        for level in Level::ALL {
            let mut who = people.clone();
            who.extend(
                agents
                    .iter()
                    .filter(|a| a.enabled && a.for_level(level) && a.on.contains(&crate::agents::Trigger::Conversation))
                    .map(|a| a.id.clone()),
            );
            f.participants.insert(level, who);
        }
        // Earlier features stay open: they wait in the building.
        let first = f.clone();
        self.save_feature(f);
        let mut brief = Spec::new(Level::Idea);
        brief.add("Problem", why);
        if let Some(i) = &first.issue {
            brief.add("Issues", i);
        }
        self.save_spec(&first, &brief);
        self.bell_run(Level::Idea);
        self.session_touch();
        if let Some(mut m) = self.sessions.last().cloned() {
            if !m.features.contains(&number) {
                m.features.push(number);
                self.save_session(m);
            }
        }
        // The new feature starts with an empty conversation.
        self.send(json!({"type": "transcript", "transcript": []}));
        self.say(&format!("New feature {number:04}: {title}. Why: {}", why.trim()));
        self.navigate("idea");
        number
    }

    /// Adds or removes people and agents at a level of the current feature.
    pub fn set_participants(&mut self, level: Option<Level>, add: &[String], remove: &[String]) -> Result<(), String> {
        let level = level.or_else(|| self.level()).ok_or("no level")?;
        let mut f = self.feature().cloned().ok_or("no feature yet: start one with its why")?;
        let who = f.participants.entry(level).or_default();
        who.retain(|w| !remove.iter().any(|r| r.eq_ignore_ascii_case(w)));
        for a in add {
            if !who.iter().any(|w| w.eq_ignore_ascii_case(a)) {
                who.push(a.clone());
            }
        }
        let now = who.join(", ");
        self.save_feature(f);
        self.say(&format!("At the {} level: {now}", level.name()));
        Ok(())
    }

    /// Hands levels to agents, or takes them back.
    pub fn set_delegated(&mut self, delegate: &[Level], take_back: &[Level]) -> Result<(), String> {
        let mut f = self.feature().cloned().ok_or("no feature yet: start one with its why")?;
        f.delegated.retain(|l| !take_back.contains(l));
        for l in delegate {
            if !f.delegated.contains(l) {
                f.delegated.push(*l);
            }
        }
        f.delegated.sort();
        let names: Vec<&str> = f.delegated.iter().map(|l| l.name()).collect();
        self.save_feature(f);
        self.say(&if names.is_empty() {
            "No level is delegated to agents.".to_string()
        } else {
            format!("Agents work out the {} level on their own.", names.join(" and "))
        });
        Ok(())
    }

    /// Moves every screen to a view; the feature follows the level.
    pub fn navigate(&mut self, view: &str) {
        self.send(json!({"type": "navigate", "view": view}));
        self.set_view(view);
    }

    /// A client opened a view, or the room moved there.
    pub fn set_view(&mut self, view: &str) {
        let before = self.level();
        self.shared_view = Some(view.to_string());
        let Some(level) = Level::of_view(view) else { return };
        if let Some(f) = self.feature().cloned() {
            if f.level != level {
                let delegated = f.delegated.contains(&level);
                let open = f.open.get(&level).is_some_and(|o| !o.is_empty());
                self.save_feature(Feature { level, ..f });
                if before != Some(level) {
                    // Work out a delegated level once; otherwise the bellboy checks the floor.
                    if delegated && !self.level_done(level) {
                        self.delegate_run(level);
                    } else if !delegated && (open || !self.level_done(level)) {
                        self.bell_run(level);
                    }
                }
            }
        }
    }

    /// Reopens a decision: the room looks at it again and may replace it.
    pub fn review(&mut self, number: u32) -> Result<(), String> {
        let d = self
            .decisions
            .iter()
            .find(|d| d.number == number)
            .cloned()
            .ok_or("unknown decision")?;
        self.reviewing = Some(number);
        self.say(&format!("Reviewing decision {number:04}: {}", d.title));
        if let Some(view) = self.view_for(&d) {
            self.navigate(&view);
        }
        self.send(json!({"type": "reviewing", "reviewing": number}));
        Ok(())
    }

    /// The view a decision was made on.
    fn view_for(&self, d: &Decision) -> Option<String> {
        let e = self.model.element(d.elements.first()?)?;
        Some(match (d.level, e.kind) {
            (Some(Level::Code), _) => format!("code:{}", e.id),
            (_, speculos_core::model::Kind::Component) => format!("components:{}", e.parent.clone()?),
            (_, speculos_core::model::Kind::Container) => format!("containers:{}", e.parent.clone()?),
            _ => "landscape".to_string(),
        })
    }

    /// After a decision: hand the next level to agents if it is delegated,
    /// else tell the room where it can go.
    fn after_decision(&mut self, number: u32, title: &str, level: Option<Level>, by_people: bool) {
        // The room decided an open point: the bellboy checks what is left.
        let open = self
            .feature()
            .is_some_and(|f| level.is_some_and(|l| f.open.get(&l).is_some_and(|o| !o.is_empty())));
        if by_people && open && level == self.level() {
            self.say(&format!("Decision {number:04} recorded: {title}."));
            self.bell_run(level.unwrap_or(Level::Context));
            return;
        }
        let next = level.and_then(|l| Level::ALL.into_iter().find(|n| *n > l));
        let delegated = self.feature().is_some_and(|f| next.is_some_and(|n| f.delegated.contains(&n)));
        // Written by an agent: the bellboy or the Specifier moves the room on, no advice needed.
        if !by_people && !delegated {
            self.say(&format!("Decision {number:04} recorded: {title}."));
            return;
        }
        match next {
            Some(n) if delegated => {
                self.say(&format!(
                    "Decision {number:04} recorded: {title}. Agents take the {} level.",
                    n.name()
                ));
                self.delegate_run(n);
            }
            Some(n) => self.say(&format!(
                "Decision {number:04} recorded: {title}. Say \"go down\" for the {} level, or keep going here.",
                n.name()
            )),
            None => self.say(&format!("Decision {number:04} recorded: {title}.")),
        }
    }

    /// Whether the open feature has an accepted decision at a level.
    pub fn level_done(&self, level: Level) -> bool {
        let f = self.feature().map(|f| f.number);
        f.is_some()
            && self
                .decisions
                .iter()
                .any(|d| d.feature == f && d.level == Some(level) && d.status == Status::Accepted)
    }

    /// The bellboy checks a floor: what is decided, what is open, what to review.
    pub fn bell_run(&self, level: Level) {
        self.start_agents(crate::agents::Event {
            trigger: crate::agents::Trigger::LevelEntered,
            decision: None,
            agent: None,
            level: Some(level),
            said: vec![],
        });
    }

    /// What still needs the room's decision at a level.
    pub fn set_open(&mut self, level: Level, open: Vec<String>) {
        if let Some(mut f) = self.feature().cloned() {
            if open.is_empty() {
                f.open.remove(&level);
            } else {
                f.open.insert(level, open);
            }
            self.save_feature(f);
        }
    }

    /// Starts the agents that work out a delegated level.
    pub fn delegate_run(&self, level: Level) {
        self.start_agents(crate::agents::Event {
            trigger: crate::agents::Trigger::LevelDelegated,
            decision: None,
            agent: None,
            level: Some(level),
            said: vec![],
        });
    }

    /// Carries out something the room asked for: by voice, chat or the CLI.
    pub fn act(&mut self, a: Action) -> Result<(), String> {
        // Everything the room does is logged with the feature it was done on.
        if let Some(f) = self.feature().cloned() {
            self.log_event(&f, "action", serde_json::to_value(&a).unwrap_or_default());
        }
        match a {
            Action::Feature { title, why, what, issue } => {
                self.start_feature(&title, &why, issue);
                if let Some(what) = what.filter(|w| !w.trim().is_empty()) {
                    self.act(Action::Describe {
                        title: None,
                        why: None,
                        what: Some(what),
                    })?;
                }
            }
            Action::Describe { title, why, what } => {
                let mut f = self.feature().cloned().ok_or("no feature yet: start one with its why")?;
                let set = |field: &mut String, v: Option<String>| {
                    if let Some(v) = v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
                        *field = v;
                    }
                };
                set(&mut f.title, title);
                set(&mut f.why, why);
                set(&mut f.what, what);
                let what = f.what.clone();
                self.save_feature(f);
                self.say(&if what.is_empty() {
                    "Feature updated.".to_string()
                } else {
                    format!("Feature updated. What: {what}")
                });
            }
            Action::Down { into, force } => {
                if let (Some(f), Some(level)) = (self.feature().cloned(), self.level()) {
                    let missing: Vec<String> =
                        self.gate_of(&f, level).into_iter().filter(|c| !c.ok).map(|c| c.what).collect();
                    if !missing.is_empty() && !force {
                        return Err(format!("not ready to leave the {} floor: {}", level.name(), missing.join("; ")));
                    }
                }
                self.go_down(into.as_deref())?;
            }
            Action::Switch { feature } => self.switch_feature(feature)?,
            Action::Spec { level, section, add, remove } => {
                let f = self.feature().cloned().ok_or("no feature yet: start one with its why")?;
                let level = level.or_else(|| self.level()).unwrap_or(f.level);
                let mut spec = self.spec_of(&f, level);
                if let Some(a) = add {
                    spec.add(&section, &a);
                }
                if let Some(r) = remove {
                    spec.remove(&section, &r);
                }
                self.save_spec(&f, &spec);
            }
            Action::Crew { feature, level, role, who } => {
                let n = feature.or_else(|| self.feature().map(|f| f.number)).ok_or("no feature")?;
                let mut f = self.features.iter().find(|f| f.number == n).cloned().ok_or("unknown feature")?;
                f.crew.entry(level).or_default().insert(role.clone(), who.trim().to_string());
                self.save_feature(f);
                self.say(&format!("{role} on the {} floor: {}", level.name(), if who.trim().is_empty() { "nobody" } else { who.trim() }));
            }
            Action::Up => self.go_up()?,
            Action::Review { decision } => self.review(decision)?,
            Action::Delegate { levels } => {
                self.set_delegated(&levels, &[])?;
                // The topmost delegated level that is not worked out yet starts now.
                let f = self.feature().cloned().ok_or("no feature")?;
                let done = |l: Level| {
                    self.decisions
                        .iter()
                        .any(|d| d.feature == Some(f.number) && d.level == Some(l) && d.status == Status::Accepted)
                };
                if let Some(l) = f.delegated.iter().copied().find(|l| !done(*l)) {
                    let above = Level::ALL.into_iter().rev().find(|x| *x < l);
                    if above.is_none_or(done) || self.level() == Some(l) {
                        self.delegate_run(l);
                    }
                }
            }
            Action::TakeBack { levels } => self.set_delegated(&[], &levels)?,
            Action::Ship { to } => {
                let to = if to == "main" { "main" } else { "pr" };
                self.say(&if to == "main" {
                    "Pushing the feature to main.".to_string()
                } else {
                    "Opening a pull request for the feature.".to_string()
                });
                self.start_agents(crate::agents::Event {
                    trigger: crate::agents::Trigger::Ship,
                    decision: None,
                    agent: Some(to.to_string()),
                    level: None,
                    said: vec![],
                });
            }
            Action::Restart {} => self.start_agents(crate::agents::Event {
                trigger: crate::agents::Trigger::Restart,
                decision: None,
                agent: None,
                level: None,
                said: vec![],
            }),
            Action::Check {} => self.bell_run(self.level().unwrap_or(Level::Context)),
            Action::Implement {} => {
                if self.feature().is_none() {
                    return Err("no feature yet: start one with its why".into());
                }
                self.implement_feature();
            }
            Action::Level { level } => {
                for _ in 0..4 {
                    match self.level().unwrap_or(Level::Context) {
                        l if l < level => self.go_down(None)?,
                        l if l > level => self.go_up()?,
                        _ => break,
                    }
                }
            }
            Action::Skip { level } => {
                let l = level.or(self.level()).ok_or("no level open")?;
                if l == Level::Code {
                    return Err("the code level cannot be skipped: it is what gets implemented".into());
                }
                self.set_delegated(&[l], &[])?;
                self.say(&format!(
                    "Skipping the {} level: the Specifier writes its decisions from the ones above.",
                    l.name()
                ));
                self.delegate_run(l);
            }
            Action::Session { title } => {
                self.end_session();
                let n = self.start_session(title.as_deref().unwrap_or(""));
                // The new session starts with an empty conversation.
                self.send(json!({"type": "transcript", "transcript": []}));
                self.say(&format!("Session {n:04} started."));
            }
            Action::Participants { level, add, remove } => self.set_participants(level, &add, &remove)?,
        }
        Ok(())
    }

    /// The element one level down to open, from what the feature decided.
    fn go_down(&mut self, into: Option<&str>) -> Result<(), String> {
        use speculos_core::model::Kind;
        let level = self.level().unwrap_or(Level::Context);
        // Leaving a level with nothing decided: the Specifier writes it from the
        // levels above, in the background, so the code level has a full chain.
        let unfinished = self.feature().is_some_and(|f| !f.delegated.contains(&level)) && !self.level_done(level);
        // The two floors above the C4 levels have one view each.
        let simple = match level {
            Level::Idea => Some("contextmap"),
            Level::Domain => Some("landscape"),
            _ => None,
        };
        if let Some(view) = simple {
            if unfinished {
                self.delegate_run(level);
            }
            let next = level.below().unwrap_or(Level::Code);
            self.say(&format!("Down to the {} floor.", next.name()));
            self.navigate(view);
            return Ok(());
        }
        let (kind, prefix) = match level {
            Level::Idea | Level::Domain => unreachable!("handled above"),
            Level::Context => (Kind::System, "containers"),
            Level::Container => (Kind::Container, "components"),
            Level::Component => (Kind::Component, "code"),
            Level::Code => return Err("this is the lowest level".into()),
        };
        // An element of that kind, or the one of that kind it sits in.
        let up_to = |id: &str| -> Option<String> {
            let mut e = self.model.element(id)?;
            loop {
                if e.kind == kind && !e.external {
                    return Some(e.id.clone());
                }
                e = self.model.element(e.parent.as_deref()?)?;
            }
        };
        let feature = self.feature().map(|f| f.number);
        // What the feature's decisions name, then what those connect to; an
        // element with parts of its own first, since that is where work goes on.
        let named: Vec<String> = self
            .decisions
            .iter()
            .rev()
            .filter(|d| d.status == Status::Accepted && (feature.is_none() || d.feature == feature))
            .flat_map(|d| d.elements.clone())
            .collect();
        let linked = self.model.relationships.iter().filter_map(|r| {
            if named.contains(&r.from) {
                Some(r.to.clone())
            } else if named.contains(&r.to) {
                Some(r.from.clone())
            } else {
                None
            }
        });
        let candidates: Vec<String> = named.iter().cloned().chain(linked).filter_map(|id| up_to(&id)).collect();
        let has_parts = |id: &String| self.model.elements.iter().any(|e| e.parent.as_deref() == Some(id.as_str()));
        let target = into
            .and_then(up_to)
            .or_else(|| candidates.iter().find(|c| has_parts(c)).or(candidates.first()).cloned());
        // Nothing decided points anywhere: the one of that kind with parts, then any.
        let own = |id: &&speculos_core::model::Element| id.kind == kind && !id.external;
        let target = target
            .or_else(|| {
                self.model
                    .elements
                    .iter()
                    .filter(own)
                    .find(|e| has_parts(&e.id))
                    .map(|e| e.id.clone())
            })
            .or_else(|| self.model.elements.iter().find(own).map(|e| e.id.clone()));
        let target = target.ok_or_else(|| format!("there is no {} to open in the model", kind.as_str()))?;
        if unfinished {
            self.delegate_run(level);
        }
        let name = self.model.element(&target).map(|e| e.name.clone()).unwrap_or_default();
        let next = Level::ALL.into_iter().find(|n| *n > level).unwrap_or(Level::Code);
        self.say(&format!("Down to the {} level of {name}.", next.name()));
        self.navigate(&format!("{prefix}:{target}"));
        Ok(())
    }

    fn go_up(&mut self) -> Result<(), String> {
        let view = self.shared_view.clone().unwrap_or_else(|| "landscape".into());
        let parent = |id: &str| self.model.element(id).and_then(|e| e.parent.clone());
        let up = match view.split_once(':') {
            Some(("code", c)) => parent(c).map(|p| format!("components:{p}")),
            Some(("components", c)) => parent(c).map(|p| format!("containers:{p}")),
            Some(("containers", _)) => Some("landscape".to_string()),
            _ if Level::of_view(&view) == Some(Level::Context) => Some("contextmap".to_string()),
            _ => Some("idea".to_string()),
        };
        let up = up.unwrap_or_else(|| "landscape".into());
        self.say(&format!("Up to the {} level.", Level::of_view(&up).map_or("context", Level::name)));
        self.navigate(&up);
        Ok(())
    }

    /// The open session, started or continued now. People and agents who
    /// spoke since it started are its participants. Returns its number.
    pub fn session_touch(&mut self) -> u32 {
        let now = now_ms();
        let open = self.sessions.last().filter(|m| m.ended.is_none()).map(|m| m.number);
        let n = match (open, self.session_clock) {
            // Half an hour of silence ends a session.
            (Some(n), Some((_, last))) if now.saturating_sub(last) < SESSION_GAP => n,
            (Some(n), None) => {
                // Left open by an earlier run: carry on with it.
                self.session_clock = Some((now, now));
                n
            }
            (Some(_), Some(_)) => {
                self.end_session();
                self.start_session("")
            }
            (None, _) => self.start_session(""),
        };
        let start = self.session_clock.map_or(now, |c| c.0);
        self.session_clock = Some((start, now));
        let mut who: Vec<String> = self.sessions.last().map(|m| m.participants.clone()).unwrap_or_default();
        for seg in self.transcript.iter().filter(|x| x.at >= start) {
            let name = match seg.source.strip_prefix("agent:") {
                Some(id) => id.to_string(),
                None if seg.source == SPECULOS || seg.speaker == "Unknown" => continue,
                None => seg.speaker.clone(),
            };
            if !who.contains(&name) {
                who.push(name);
            }
        }
        // A voice that got a name drops its "Speaker N" label.
        let named: Vec<String> = self
            .transcript
            .iter()
            .filter(|x| x.at >= start)
            .map(|x| x.speaker.clone())
            .collect();
        who.retain(|w| !w.starts_with("Speaker ") || named.contains(w));
        if let Some(m) = self.sessions.last().cloned() {
            if m.participants != who {
                self.save_session(Meeting { participants: who, ..m });
            }
        }
        n
    }

    /// When the open session started, in ms; `u64::MAX` when none is open.
    pub fn session_start(&self) -> u64 {
        if let Some((start, _)) = self.session_clock {
            return start;
        }
        match self.sessions.last() {
            Some(m) if m.ended.is_none() => stamp_ms(&m.started),
            _ => u64::MAX,
        }
    }

    /// Where the conversation starts: the open session or the open feature,
    /// whichever started later.
    pub fn conversation_start(&self) -> u64 {
        let feature = self.feature().and_then(|f| f.started.as_deref()).map_or(0, stamp_ms);
        self.session_start().max(feature)
    }

    /// The turns of the open session and feature, the latest 300.
    pub fn session_transcript(&self) -> &[Segment] {
        let from = self.conversation_start();
        let first = self.transcript.iter().position(|x| x.at >= from).unwrap_or(self.transcript.len());
        &self.transcript[first.max(self.transcript.len().saturating_sub(300))..]
    }

    fn start_session(&mut self, title: &str) -> u32 {
        let number = self.sessions.iter().map(|m| m.number).max().unwrap_or(0) + 1;
        let stamp = now_stamp();
        let title = if title.trim().is_empty() {
            format!("Session {number}")
        } else {
            title.trim().to_string()
        };
        let mut m = Meeting::new(number, &title, &stamp);
        m.features = self.feature().map(|f| vec![f.number]).unwrap_or_default();
        let now = now_ms();
        self.session_clock = Some((now, now));
        self.save_session(m);
        number
    }

    fn end_session(&mut self) {
        if let Some(m) = self.sessions.last().cloned().filter(|m| m.ended.is_none()) {
            self.save_session(Meeting {
                ended: Some(now_stamp()),
                ..m
            });
        }
        self.session_clock = None;
    }

    fn save_session(&mut self, m: Meeting) {
        let dir = records_dir(&self.file, "sessions");
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&m.file), m.render()));
        if let Err(e) = written {
            eprintln!("sessions: cannot write {}: {e}", m.file);
        }
        match self.sessions.iter_mut().find(|x| x.number == m.number) {
            Some(x) => *x = m,
            None => self.sessions.push(m),
        }
        self.send(json!({"type": "sessions", "sessions": self.sessions}));
    }

    /// Where the room stands, for the interpreter and the agents.
    pub fn room(&self) -> String {
        let Some(f) = self.feature() else {
            return "\nNo feature yet. When someone asks for one, start it with its why.\n".into();
        };
        let level = self.level().unwrap_or(f.level);
        let mut out = format!(
            "\nFeature {:04}: {}\nWhy: {}\nWhat: {}\nThe room works at the {} level ({}).\n",
            f.number,
            f.title,
            f.why,
            if f.what.is_empty() { "(not described yet)" } else { &f.what },
            level.name(),
            self.shared_view.as_deref().unwrap_or("landscape")
        );
        let who = f.at(level);
        if !who.is_empty() {
            out += &format!("Taking part at this level: {}\n", who.join(", "));
        }
        if !f.delegated.is_empty() {
            out += &format!(
                "Delegated to agents: {}\n",
                f.delegated.iter().map(|l| l.name()).collect::<Vec<_>>().join(", ")
            );
        }
        let ds: Vec<String> = self
            .decisions
            .iter()
            .filter(|d| d.feature == Some(f.number))
            .map(|d| {
                format!(
                    "- {:04} [{:?}, {} level] {}: {} (elements: {})",
                    d.number,
                    d.status,
                    d.level.map_or("?", Level::name),
                    d.title,
                    decision_text(&d.body),
                    d.elements.join(", ")
                ) + &match d.contract() {
                    "" => String::new(),
                    c => format!("\n  Agreed contract:\n  {}", c.replace('\n', "\n  ")),
                }
            })
            .collect();
        if !ds.is_empty() {
            out += &format!("Decisions so far:\n{}\n", ds.join("\n"));
        }
        let open: Vec<String> = f
            .open
            .iter()
            .flat_map(|(l, os)| os.iter().map(move |o| format!("- [{} level] {o}", l.name())))
            .collect();
        if !open.is_empty() {
            out += &format!("Still to decide (the bellboy's list):\n{}\n", open.join("\n"));
        }
        if let Some(r) = self.reviewing {
            out += &format!("The room is reviewing decision {r:04}: a new decision on it supersedes it.\n");
        }
        out
    }

    /// SpeculOS says what it did, in the transcript, so the room hears it.
    pub fn say(&mut self, text: &str) {
        let seg = Segment {
            id: 0,
            source: SPECULOS.into(),
            speaker: "SpeculOS".into(),
            text: text.to_string(),
            start: None,
            end: None,
            at: 0,
            speaker_id: None,
            tool: None,
        };
        self.add_segment(seg);
    }

    /// A step of the room's agent (a tool call, or its reasoning), shown in the conversation.
    pub fn agent_step(&mut self, text: &str, tool: Value) {
        self.add_segment(Segment {
            id: 0,
            source: SPECULOS.into(),
            speaker: "SpeculOS".into(),
            text: text.to_string(),
            start: None,
            end: None,
            at: 0,
            speaker_id: None,
            tool: Some(tool),
        });
    }

    /// Tells the agent layer something happened.
    pub fn emit(&self, trigger: crate::agents::Trigger, decision: Option<u32>) {
        self.start_agents(crate::agents::Event {
            trigger,
            decision,
            agent: None,
            level: None,
            said: vec![],
        });
    }

    pub fn start_agents(&self, event: crate::agents::Event) {
        use crate::agents::Trigger;
        // One agent does everything: only the fixed ship and restart steps run.
        if self.settings.interpreter == InterpreterMode::Claude && !matches!(event.trigger, Trigger::Ship | Trigger::Restart) {
            return;
        }
        if let Some(tx) = &self.agent_tx {
            let _ = tx.send(event);
        }
    }

    /// A turn an agent speaks into the conversation.
    pub fn agent_segment(&self, def: &crate::agents::Def, text: &str) -> Segment {
        Segment {
            id: 0,
            source: format!("agent:{}", def.id),
            speaker: def.name.clone(),
            text: text.to_string(),
            start: None,
            end: None,
            at: 0,
            speaker_id: None,
            tool: None,
        }
    }

    /// Adds an agent's turn to the transcript and returns it as stored.
    pub fn agent_turn(&mut self, def: &crate::agents::Def, text: &str) -> Segment {
        let seg = self.agent_segment(def, text);
        self.add_segment(seg);
        self.transcript.last().cloned().unwrap_or_else(|| self.agent_segment(def, text))
    }

    pub fn agent_status(&mut self, id: &str, status: crate::agents::RunStatus, note: &str) {
        let run = self.agent_runs.entry(id.to_string()).or_default();
        if status == crate::agents::RunStatus::Running {
            run.progress = None;
        }
        run.status = status;
        run.at = now_ms();
        self.agent_log(id, note);
    }

    pub fn agent_log(&mut self, id: &str, line: &str) {
        let run = self.agent_runs.entry(id.to_string()).or_default();
        run.log.push(line.chars().take(400).collect());
        let keep = run.log.len().saturating_sub(40);
        run.log.drain(..keep);
        self.send(json!({"type": "agentRuns", "runs": self.agent_runs}));
    }

    fn write_decision(&self, d: &Decision) {
        let dir = decisions_dir(&self.file);
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&d.file), d.render()));
        if let Err(e) = written {
            eprintln!("decisions: cannot write {}: {e}", d.file);
        }
    }

    fn broadcast_decisions(&self) {
        self.send(json!({"type": "decisions", "decisions": self.decisions}));
    }

    /// The model with every pending suggestion applied (best effort).
    pub fn preview(&self) -> Model {
        let mut m = self.model.clone();
        for s in self.suggestions.iter().filter(|s| s.status == SuggestionStatus::Pending) {
            if let Ok((next, _)) = ops::apply_all(&m, &s.ops) {
                m = next;
            }
        }
        m
    }

    /// Names one voice of a source and relabels its turns. A name a person
    /// typed (`pin`) wins over the diarizer's guesses.
    // ponytail: memory only; the transcript file keeps the old label until a rewrite is worth it.
    pub fn name_speaker(&mut self, source: &str, id: &str, name: &str, pin: bool) {
        let key = (source.to_string(), id.to_string());
        if !pin && self.speaker_names.get(&key).is_some_and(|(_, pinned)| *pinned) {
            return;
        }
        self.speaker_names.insert(key, (name.to_string(), pin));
        self.relabel(source, id, id, name);
    }

    /// Two voice ids turned out to be one person.
    pub fn merge_speakers(&mut self, source: &str, from: &str, to: &str, label: &str) {
        let key = (source.to_string(), to.to_string());
        let name = self.speaker_names.get(&key).map_or(label.to_string(), |(n, _)| n.clone());
        self.relabel(source, from, to, &name);
    }

    fn relabel(&mut self, source: &str, from: &str, to: &str, name: &str) {
        for seg in self.transcript.iter_mut().chain(self.llm_pending.iter_mut()) {
            if seg.source == source && seg.speaker_id.as_deref() == Some(from) {
                seg.speaker_id = Some(to.to_string());
                seg.speaker = name.to_string();
            }
        }
        self.send(json!({"type": "transcript", "transcript": self.session_transcript()}));
        self.session_touch();
    }

    /// A new transcript segment arrived. Returns true when the LLM
    /// interpreter should look at the conversation.
    pub fn add_segment(&mut self, mut seg: Segment) -> bool {
        seg.id = self.id();
        if seg.at == 0 {
            seg.at = now_ms();
        }
        seg.text = seg.text.trim().to_string();
        if seg.text.is_empty() {
            return false;
        }
        if seg.source.starts_with("agent:") || seg.source == SPECULOS {
            // Agents speak for themselves: their turns are not interpreted.
            append_transcript(&self.file, &seg);
            self.transcript.push(seg.clone());
            self.send(json!({"type": "segment", "segment": seg}));
            if seg.source != SPECULOS {
                self.session_touch();
            }
            return false;
        }
        if let Some(id) = &seg.speaker_id {
            if let Some((name, _)) = self.speaker_names.get(&(seg.source.clone(), id.clone())) {
                seg.speaker = name.clone();
            }
        }
        append_transcript(&self.file, &seg);
        self.transcript.push(seg.clone());
        self.session_touch();
        if self.transcript.len() > 5000 {
            self.transcript.drain(..1000);
        }
        self.send(json!({"type": "segment", "segment": seg}));

        let mode = self.settings.interpreter;
        // One agent does everything: nothing else acts on what was said.
        if mode == InterpreterMode::Claude {
            if seg.source != SPECULOS && !seg.speaker.is_empty() {
                self.llm_pending.push(seg);
            }
            return true;
        }
        // Short steering phrases act at once, without waiting for the LLM.
        if let Some(a) = steer(&seg.text) {
            if let Err(e) = self.act(a) {
                self.say(&e);
            }
            return false;
        }
        let mut understood = false;
        if matches!(mode, InterpreterMode::Rules | InterpreterMode::Hybrid) {
            let ctx = Context {
                view: self.shared_view.as_deref().and_then(|v| ViewKind::parse(v).ok()),
            };
            let mut batch = vec![];
            // Interpret against the model as it would be with pending
            // suggestions accepted, so people can build on what was just said.
            let preview = self.preview();
            for i in interpret::interpret(&preview, &seg.text, &ctx) {
                understood = true;
                match i.command {
                    Command::Navigate { view } => self.send(json!({"type": "navigate", "view": view, "speaker": seg.speaker})),
                    Command::Undo => {
                        let _ = self.undo();
                    }
                    Command::Ops { ops } => batch.extend(ops),
                }
            }
            if !batch.is_empty() {
                self.suggest("rules", &seg, batch);
            }
        }
        let wants_llm = mode == InterpreterMode::Llm || (mode == InterpreterMode::Hybrid && !understood);
        if wants_llm {
            self.llm_pending.push(seg);
        }
        wants_llm
    }
}

fn transcript_path(file: &std::path::Path) -> PathBuf {
    workspace::data_dir(file).join("transcript.jsonl")
}

fn append_transcript(file: &std::path::Path, seg: &Segment) {
    let p = transcript_path(file);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{}", serde_json::to_string(seg).unwrap_or_default());
    }
}

pub fn load_transcript(file: &std::path::Path) -> Vec<Segment> {
    std::fs::read_to_string(transcript_path(file))
        .map(|s| s.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_read_back() {
        let now = now_ms();
        let back = stamp_ms(&now_stamp());
        assert!(now - back < 60_000, "{now} {back}");
        assert_eq!(stamp_ms("1970-01-02 00:01"), 86_460_000);
        assert_eq!(stamp_ms("nonsense"), 0);
    }

    #[test]
    fn short_phrases_steer() {
        assert!(matches!(steer("Oké, een niveau dieper."), Some(Action::Down { .. })));
        assert!(matches!(steer("Let's go up"), Some(Action::Up)));
        assert!(matches!(steer("Sla dit niveau over."), Some(Action::Skip { level: None })));
        assert!(steer("we should go down to the components of the server once we agree on the queue").is_none());
        assert!(steer("the queue").is_none());
    }

    #[test]
    fn going_down_does_not_wait_for_a_decision() {
        let (_d, mut s) = session();
        s.act(Action::Feature {
            title: "Digest".into(),
            why: "leads want one overview".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        // A new feature starts on the Idea floor, whose gate needs an owner and an outcome.
        assert_eq!(s.level(), Some(Level::Idea));
        let err = s.act(Action::Down { into: None, force: false }).unwrap_err();
        assert!(err.contains("Owner is filled") && err.contains("Outcome"), "{err}");
        s.act(Action::Down { into: None, force: true }).unwrap();
        assert_eq!(s.level(), Some(Level::Domain));
        s.act(Action::Down { into: None, force: true }).unwrap();
        // Going down never waits for a decision; this empty model just has nowhere to go.
        let err = s.act(Action::Down { into: None, force: true }).unwrap_err();
        assert!(err.contains("no system to open"), "{err}");
        s.act(Action::Skip { level: None }).unwrap();
        assert!(s.feature().unwrap().delegated.contains(&Level::Context));
        assert!(s.act(Action::Skip { level: Some(Level::Code) }).is_err());
    }

    fn session() -> (tempdir::Dir, Session) {
        let d = tempdir::Dir::new();
        let file = d.0.join("speculos.yaml");
        let m = Model::new("t");
        let text = workspace::save(&file, &m).unwrap();
        (d, Session::new(file, m, text))
    }

    mod tempdir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let p = std::env::temp_dir().join(format!("speculos-test-{}-{}-{}", std::process::id(), super::now_ms(), rand()));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
        }
        fn rand() -> u64 {
            use std::sync::atomic::{AtomicU64, Ordering};
            static N: AtomicU64 = AtomicU64::new(0);
            N.fetch_add(1, Ordering::SeqCst)
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn seg(speaker: &str, text: &str) -> Segment {
        Segment {
            id: 0,
            source: "test".into(),
            speaker: speaker.into(),
            text: text.into(),
            start: None,
            end: None,
            at: 0,
            speaker_id: None,
            tool: None,
        }
    }

    #[test]
    fn names_follow_the_voice_and_a_typed_name_wins() {
        let (_dir, mut s) = session();
        let voice = |id: &str, text: &str| Segment {
            speaker: "Speaker 1".into(),
            speaker_id: Some(id.into()),
            ..seg("", text)
        };
        s.add_segment(voice("speaker_0", "Hallo, ik ben Matthias."));
        s.add_segment(voice("speaker_1", "En ik ben Jan."));
        s.name_speaker("test", "speaker_0", "Matthias", false);
        s.name_speaker("test", "speaker_1", "Matthias", false);
        s.name_speaker("test", "speaker_1", "Jan", true);
        s.name_speaker("test", "speaker_1", "Johnny", false);
        s.add_segment(voice("speaker_1", "Nog iets."));
        let who: Vec<&str> = s.transcript.iter().map(|x| x.speaker.as_str()).collect();
        assert_eq!(who, ["Matthias", "Jan", "Jan"]);
    }

    #[test]
    fn voice_to_suggestion_to_model() {
        let (_d, mut s) = session();
        s.add_segment(seg("Ana", "add a system called shop"));
        assert_eq!(s.suggestions.len(), 1);
        assert!(s.model.elements.is_empty());
        let id = s.suggestions[0].id;
        s.decide(id, true).unwrap();
        assert_eq!(s.model.elements.len(), 1);
        // Auto-apply, and the second speaker refers to what the first created.
        s.settings.auto_apply = true;
        s.add_segment(seg("Ben", "add a web app called storefront in the shop"));
        assert_eq!(s.model.elements.len(), 2);
        assert!(s.undo().unwrap());
        assert_eq!(s.model.elements.len(), 1);
        assert!(s.redo().unwrap());
        assert_eq!(s.model.elements.len(), 2);
        // Persisted.
        assert_eq!(workspace::load(&s.file).unwrap(), s.model);
        // Building on a suggestion that is still pending.
        s.settings.auto_apply = false;
        s.add_segment(seg("Ana", "add a queue called events in the shop"));
        s.add_segment(seg("Ben", "the storefront publishes events to the events queue"));
        let pending: Vec<_> = s.suggestions.iter().filter(|x| x.status == SuggestionStatus::Pending).collect();
        assert_eq!(
            pending.len(),
            2,
            "{:?}",
            pending.iter().map(|p| (&p.text, &p.summary)).collect::<Vec<_>>()
        );
        assert_eq!(load_transcript(&s.file).len(), 4);
    }

    #[test]
    fn external_edits_are_picked_up() {
        let (_d, mut s) = session();
        let mut rx = s.tx.subscribe();
        let snap = |t: &str| Some((t.to_string(), speculos_core::format::parse_any(t).map_err(|e| e.to_string())));
        s.external_change(snap("name: edited\nelements: []\nrelationships: []\n"));
        assert_eq!(s.model.name, "edited");
        assert!(rx.try_recv().unwrap().contains("\"source\":\"file\""));
        s.external_change(snap("name: [broken"));
        assert_eq!(s.model.name, "edited");
    }
}
