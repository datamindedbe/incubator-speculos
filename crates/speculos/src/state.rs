//! Live session state shared by every client of a running server: the model
//! with undo/redo, the transcript, and voice suggestions.

use crate::{specs, workspace};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use speculos_core::decision::{Decision, Draft, Level, Scope, Status};
use speculos_core::feature::{self, Feature};
use speculos_core::interpret::{self, Command, Context};
use speculos_core::session::Session as Meeting;
use speculos_core::spec::{self, Files, Report, Spec};
use speculos_core::{lint, ops, Model, Op, ViewKind};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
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
    /// The feature whose room it was said in; every feature has its own room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<u32>,
}

tokio::task_local! {
    /// The feature a request or a moderator turn is about: its room.
    pub static FEATURE: u32;
}

/// The feature of the running request or turn, when it names one.
pub fn scoped_feature() -> Option<u32> {
    FEATURE.try_with(|f| *f).ok()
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
        return Some(Action::Down { into: None, reason: None });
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

pub(crate) fn today() -> String {
    let (y, m, d) = civil(now_ms());
    format!("{y:04}-{m:02}-{d:02}")
}

/// An ISO 8601 UTC time, `2026-12-18T10:32:05Z`, of ms since the epoch.
pub fn iso(ms: u64) -> String {
    let (y, m, d) = civil(ms);
    let secs = ms / 1000 % 86_400;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs / 60 % 60, secs % 60)
}

/// Year, month and day (UTC) of ms since the epoch (Howard Hinnant's civil_from_days).
fn civil(ms: u64) -> (i64, i64, i64) {
    let days = (ms / 86_400_000) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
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
    Switch {
        feature: u32,
    },
    /// Change a spec of a feature: `{"do": "spec", "requirement": "A digest must
    /// be sent on Monday.", "scenario": {"name": "Monday morning", "steps":
    /// ["Given it is Monday", "Then the digest is sent"]}}`. A new `capability`
    /// starts a new spec, or a change to the product's spec of that name.
    Spec {
        /// The open feature when not given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feature: Option<u32>,
        /// The spec's id; the feature's only spec when not given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capability: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owner: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
        /// The text of a new requirement, or the new text of requirement `id`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        requirement: Option<String>,
        /// The requirement to rewrite, or the one the scenario is for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// A scenario for requirement `id`, or for the requirement added here.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scenario: Option<NewScenario>,
        /// The id of a requirement to drop. Its scenarios stay until someone edits the file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remove: Option<String>,
    },
    /// Fill a role on a floor: a person's name, `proxy:Name`, or an agent id.
    Crew {
        #[serde(default)]
        feature: Option<u32>,
        /// The room's floor when left out.
        #[serde(default)]
        level: Option<Level>,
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
        /// Why the room leaves although the floor's gate is closed.
        #[serde(default)]
        reason: Option<String>,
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
    /// Open a pull request for the built feature. Only when people ask.
    Ship {},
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
    /// Ask a person to join the current floor, or to send their cat (a proxy agent).
    Invite {
        person: String,
        #[serde(default)]
        why: String,
        #[serde(default)]
        cat: bool,
    },
    /// Propose sending the feature back to a floor; a person confirms it.
    #[serde(rename = "sendback")]
    SendBack {
        floor: Level,
        #[serde(default)]
        reason: String,
        #[serde(default)]
        proposed_by: Option<String>,
    },
    /// Confirm the pending send-back, to its floor or to another one.
    #[serde(rename = "sendback.confirm")]
    ConfirmSendBack {
        #[serde(default)]
        floor: Option<Level>,
    },
    /// Drop the pending send-back.
    #[serde(rename = "sendback.dismiss")]
    DismissSendBack {},
    /// Pass the floor's gate and ride down; with a reason, even when it is not green.
    Gate {
        #[serde(default, alias = "override")]
        override_reason: Option<String>,
    },
    /// Mark the feature complete: on its last floor, with the gate green (or overridden with a reason).
    Complete {
        #[serde(default, alias = "override")]
        override_reason: Option<String>,
    },
    /// Make a decision an ADR (`scope: architecture`): a house rule for every feature.
    Promote {
        #[serde(alias = "decision")]
        number: u32,
        #[serde(default)]
        why: Option<String>,
        /// Who promoted it.
        #[serde(default)]
        by: Option<String>,
    },
    /// The moderator's agenda for a floor of the open feature (the current floor when left out).
    Agenda {
        items: Vec<AgendaItem>,
        #[serde(default)]
        level: Option<Level>,
    },
    /// What the floor is discussing now, a summary of what was said, and the recommendations on the table.
    Focus {
        #[serde(default)]
        topic: Option<String>,
        #[serde(default)]
        summary: Option<String>,
        /// Replaces the recommendations when given; an empty list clears them.
        #[serde(default)]
        recommendations: Option<Vec<Recommendation>>,
        /// Replaces the proposed artifacts when given: screenshots, videos or GIFs that would show this floor's change.
        #[serde(default)]
        artifacts: Option<Vec<ProposedArtifact>>,
        #[serde(default)]
        level: Option<Level>,
    },
    /// Make an ADR a feature decision (DR) again.
    Demote {
        #[serde(alias = "decision")]
        number: u32,
        #[serde(default)]
        by: Option<String>,
    },
    /// Apply a feature's proposed architecture to the shared model (the open
    /// feature when not given); what no longer applies is reported and stays proposed.
    #[serde(rename = "architecture.merge", alias = "mergearchitecture")]
    MergeArchitecture {
        #[serde(default)]
        feature: Option<u32>,
    },
    /// Drop a feature's proposed architecture.
    #[serde(rename = "architecture.discard", alias = "discardarchitecture")]
    DiscardArchitecture {
        #[serde(default)]
        feature: Option<u32>,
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

/// A scenario to add to a spec.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewScenario {
    pub name: String,
    /// `Given …`, `When …`, `Then …`.
    pub steps: Vec<String>,
}

/// Who owns a spec: the person, also when their cat fills the role.
fn spec_owner(who: &str) -> &str {
    let who = who.trim();
    who.strip_prefix("proxy:").unwrap_or(who)
}

/// A spec id from a title or a name: lower case letters, digits and dashes.
fn spec_id(name: &str) -> String {
    let id: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let words: Vec<&str> = id.split('-').filter(|w| !w.is_empty()).collect();
    let id = words.join("-").trim_start_matches(|c: char| !c.is_ascii_alphabetic()).to_string();
    if id.is_empty() {
        "spec".into()
    } else {
        id
    }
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
    /// How the moderator runs the room.
    #[serde(default)]
    pub moderator: ModeratorSettings,
    /// The floors a feature stops at; the others are skipped when riding down or up.
    #[serde(default = "all_floors")]
    pub floors: Vec<Level>,
    /// How long the room must be quiet, in ms, before the moderator and the
    /// agents hear what was said (and the LLM interpreter reads it).
    #[serde(default = "default_pause_ms")]
    pub pause_ms: u64,
    /// Which agents speak out loud.
    #[serde(default)]
    pub voice: VoiceSettings,
    /// What people and agents cost, for the spend on features.
    #[serde(default)]
    pub rates: crate::activity::Rates,
    /// What this server offers, for the UI. Set by the server; ignored when a
    /// client sends settings.
    #[serde(default, skip_deserializing)]
    pub offers: Offers,
    /// The code repository the Code floor builds in. Set by the server; ignored
    /// when a client sends settings.
    #[serde(default, skip_deserializing)]
    pub code: code_floor::CodeSettings,
}

fn all_floors() -> Vec<Level> {
    Level::ALL.to_vec()
}

/// Floors from names (`idea,context,container,code`), top to bottom. Idea
/// and Code are always kept: a feature starts at the one and ends at the other.
pub fn parse_floors(names: &[String]) -> Result<Vec<Level>, String> {
    let mut out = vec![Level::Idea, Level::Code];
    for n in names.iter().map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) {
        let l: Level = serde_json::from_value(json!(n))
            .map_err(|_| format!("unknown floor `{n}`: use idea, domain, context, container, component, code"))?;
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out.sort();
    Ok(out)
}

/// The pause after which the room's agents answer.
pub const DEFAULT_PAUSE_MS: u64 = 1200;

fn default_pause_ms() -> u64 {
    DEFAULT_PAUSE_MS
}

/// Text to speech for the agents other than the moderator (which has its own setting).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    /// Speak every agent's turn, each with its own voice. Text is always shown too.
    pub agents: bool,
}

/// How direct the moderator is: the slider from very polite to off the chart.
/// Only the wording changes; the moderator decides the same at every stop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Jessy,
    #[default]
    Wim,
    Kris,
    Adrian,
}

impl Style {
    pub fn name(self) -> &'static str {
        match self {
            Style::Jessy => "jessy",
            Style::Wim => "wim",
            Style::Kris => "kris",
            Style::Adrian => "adrian",
        }
    }
}

/// The file in a feature's folder that keeps each floor's agenda and focus.
const ROOM_FILE: &str = "room.json";

/// One floor's agenda and focus, as saved in `room.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
struct FloorRoom {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    agenda: Vec<AgendaItem>,
    #[serde(default)]
    focus: Focus,
}

/// What a floor is discussing, kept by the moderator.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Focus {
    pub topic: String,
    pub summary: String,
    pub recommendations: Vec<Recommendation>,
    /// Artifacts the moderator proposes for this floor; one with a source is made.
    #[serde(default)]
    pub artifacts: Vec<ProposedArtifact>,
}

/// An artifact that would show a floor's change: what to make, and, once made, where it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposedArtifact {
    /// screenshot, video or gif.
    pub kind: String,
    pub title: String,
    /// The element it shows, when one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// Why it helps people review this floor.
    #[serde(default)]
    pub why: String,
    /// A file in the repository or a URL, once someone made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A recommendation from a person, a cat or an agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    pub by: String,
    pub text: String,
}

/// One item on the moderator's agenda for a floor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgendaItem {
    pub item: String,
    /// Who answers it: a person, a cat or an agent; empty when anyone may.
    #[serde(default)]
    pub who: String,
    #[serde(default)]
    pub done: bool,
}

/// Someone the room asked to join a floor, in person or by sending their cat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Invite {
    pub feature: u32,
    pub level: Option<Level>,
    pub person: String,
    #[serde(default)]
    pub why: String,
    /// They send their cat: a proxy agent that speaks for them.
    #[serde(default)]
    pub cat: bool,
    pub at: u64,
}

/// A proposal to send the feature back to a floor; a person confirms it or picks another floor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendBack {
    pub feature: u32,
    pub floor: Level,
    pub reason: String,
    pub proposed_by: String,
    /// The floor the room was on when it was proposed.
    pub from: Option<Level>,
    pub at: u64,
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
    /// The server can speak (it has an ElevenLabs key).
    pub tts: bool,
}

/// How the moderator runs the room and speaks.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModeratorSettings {
    /// How direct it is: the slider from Jessy to Adrian.
    pub style: Style,
    /// Speak the moderator's turns out loud (ElevenLabs text to speech).
    pub voice: bool,
    /// ElevenLabs voice id.
    pub voice_id: String,
}

impl Default for ModeratorSettings {
    fn default() -> Self {
        ModeratorSettings {
            style: Style::default(),
            voice: false,
            voice_id: crate::tts::DEFAULT_VOICE.into(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            interpreter: InterpreterMode::Rules,
            auto_apply: false,
            ollama_url: std::env::var("SPECULOS_OLLAMA_URL").unwrap_or_else(|_| "http://127.0.0.1:11434".into()),
            ollama_model: std::env::var("SPECULOS_OLLAMA_MODEL").unwrap_or_else(|_| "qwen2.5:7b".into()),
            voice_url: std::env::var("SPECULOS_VOICE_URL").unwrap_or_else(|_| "ws://127.0.0.1:4322".into()),
            moderator: ModeratorSettings::default(),
            floors: all_floors(),
            pause_ms: DEFAULT_PAUSE_MS,
            voice: VoiceSettings::default(),
            rates: crate::activity::Rates::default(),
            offers: Offers::default(),
            code: code_floor::CodeSettings::default(),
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
    undo: Vec<overlay::Snap>,
    redo: Vec<overlay::Snap>,
    /// Last text we wrote, so the file watcher can ignore our own writes.
    pub last_written: String,
    pub transcript: Vec<Segment>,
    pub suggestions: Vec<Suggestion>,
    pub settings: Settings,
    /// The view most recently opened by any client: context for voice.
    pub shared_view: Option<String>,
    /// Segments not yet seen by the LLM interpreter.
    pub llm_pending: Vec<Segment>,
    /// What people said since the moderator and the agents last heard the room.
    pub turn_pending: Vec<Segment>,
    /// Speaker names by (source, speaker id); `true` when a person typed it.
    speaker_names: HashMap<(String, String), (String, bool)>,
    /// The decision records, by number.
    pub decisions: Vec<Decision>,
    /// Feature requests, by number; the last open one is the one the room works on.
    pub features: Vec<Feature>,
    /// Tracks: features implemented stage by stage, by number.
    pub tracks: Vec<speculos_core::track::Track>,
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
    /// The moderator's voice, when the server has an ElevenLabs key.
    pub tts: Option<crate::tts::Handle>,
    /// The moderator's agenda, per feature and floor.
    pub agendas: HashMap<(u32, Level), Vec<AgendaItem>>,
    /// The topic, summary and recommendations per feature floor; saved with the agenda in `room.json`.
    pub focus: HashMap<(u32, Level), Focus>,
    /// People asked to join, per feature.
    pub invites: Vec<Invite>,
    /// A send-back waiting for a person to confirm it.
    pub send_back: Option<SendBack>,
    /// The OpenRouter key and default model, for agents that run outside the agent layer.
    pub openrouter: Option<(std::sync::Arc<str>, String)>,
}

#[derive(Debug, Serialize)]
pub struct OpsResult {
    pub version: u64,
    pub changes: Vec<String>,
    /// The feature whose proposed architecture took the operations; `null`: the shared model.
    pub feature: Option<u32>,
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
        let tracks = crate::tracks::load(&file);
        let mut agendas = HashMap::new();
        let mut focus = HashMap::new();
        for f in &features {
            let path = records_dir(&file, "features").join(f.folder()).join(ROOM_FILE);
            let floors: BTreeMap<Level, FloorRoom> = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            for (l, r) in floors {
                if !r.agenda.is_empty() {
                    agendas.insert((f.number, l), r.agenda);
                }
                if r.focus != Focus::default() {
                    focus.insert((f.number, l), r.focus);
                }
            }
        }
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
            turn_pending: vec![],
            speaker_names: HashMap::new(),
            decisions,
            features,
            tracks,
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
            tts: None,
            agendas,
            focus,
            invites: vec![],
            send_back: None,
            openrouter: None,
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
            "overlay": self.overlay_json(),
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
            "tracks": self.tracks_message(),
            "sessions": self.sessions,
            "reviewing": self.reviewing,
        })
    }

    fn commit(&mut self, next: Model, source: &str, changes: Vec<String>) -> anyhow::Result<()> {
        let prev = std::mem::replace(&mut self.model, next);
        if let Err(e) = self.persist_and_broadcast(source, &changes) {
            // Not written: keep memory and disk the same.
            self.model = prev;
            return Err(e);
        }
        self.push_undo(overlay::Snap {
            main: Some(prev),
            overlay: None,
        });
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

    /// Applies operations where the room works: the open feature's proposed
    /// architecture on a floor that designs it, else the shared model.
    pub fn apply(&mut self, ops_: &[Op], source: &str) -> Result<OpsResult, OpsError> {
        self.apply_to(ops_, source, Target::Auto)
    }

    /// Applies operations to the shared model or to a feature's proposal.
    pub fn apply_to(&mut self, ops_: &[Op], source: &str, target: Target) -> Result<OpsResult, OpsError> {
        if let Some(n) = self.resolve_target(target) {
            return self.apply_overlay(n, ops_, source);
        }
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
            feature: None,
        })
    }

    /// Undoes the last change, to the shared model or a feature's proposal.
    pub fn undo(&mut self) -> anyhow::Result<bool> {
        let Some(prev) = self.undo.pop() else { return Ok(false) };
        let cur = self.restore(prev, "undo")?;
        self.redo.push(cur);
        Ok(true)
    }

    pub fn redo(&mut self) -> anyhow::Result<bool> {
        let Some(next) = self.redo.pop() else { return Ok(false) };
        let cur = self.restore(next, "redo")?;
        self.undo.push(cur);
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
                self.push_undo(overlay::Snap {
                    main: Some(prev),
                    overlay: None,
                });
                self.version += 1;
                self.last_written = text;
                self.send(self.model_message("file", &["model file changed on disk".into()]));
            }
            Err(e) => self.send(json!({"type": "error", "message": format!("{}: {e}", self.file.display())})),
        }
    }

    pub fn set_settings(&mut self, mut s: Settings) {
        s.offers = std::mem::take(&mut self.settings.offers);
        s.code = self.settings.code.clone();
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
        let before = self.working_model();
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
            let diff = speculos_core::diff::diff(&before, &self.working_model());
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
            if let Some(f) = self.feature().cloned() {
                self.log_event(
                    &f,
                    "decision",
                    json!({"number": d.number, "title": d.title, "status": d.status, "scope": d.scope,
                           "actor": if by_people { d.deciders.join(", ") } else { self.suggestions[idx].source.trim_start_matches("agent:").to_string() }}),
                );
            }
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
        // In a feature's own room: that feature.
        if let Some(f) = scoped_feature().and_then(|n| self.features.iter().find(|f| f.number == n)) {
            return Some(f);
        }
        self.features.iter().rev().find(|f| f.status == feature::Status::Open)
    }

    /// The level the room is at: its feature's floor in a feature's own room, else the shared view's, else the feature's.
    pub fn level(&self) -> Option<Level> {
        if scoped_feature().is_some() {
            if let Some(f) = self.feature() {
                return Some(f.level);
            }
        }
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

    /// The folder with the specs a feature adds or changes.
    fn drafts_dir(&self, f: &Feature) -> PathBuf {
        self.feature_dir(f).join("specs")
    }

    /// The specs a feature adds or changes, by id.
    pub fn drafts(&self, f: &Feature) -> Vec<(String, Files)> {
        specs::read_all(&self.drafts_dir(f))
    }

    /// A feature's spec to change: its draft, else the product's spec of that
    /// name, else a new one.
    fn draft(&self, f: &Feature, id: &str) -> Files {
        for folder in [self.drafts_dir(f).join(id), specs::dir(&self.file).join(id)] {
            if folder.is_dir() {
                return specs::read(&folder);
            }
        }
        let owner = f.crew.get(&Level::Idea).and_then(|c| c.get("Owner")).map_or("", |o| spec_owner(o));
        let new = Spec {
            id: id.to_string(),
            title: f.title.clone(),
            owner: owner.to_string(),
            why: f.why.clone(),
            requirements: vec![],
        };
        Files {
            spec: new.render(),
            scenarios: spec::new_scenarios(&f.title),
        }
    }

    fn save_draft(&mut self, f: &Feature, id: &str, files: &Files) -> Result<(), String> {
        let folder = self.drafts_dir(f).join(id);
        specs::write(&folder, files).map_err(|e| format!("cannot write {}: {e}", folder.display()))?;
        self.broadcast_features();
        Ok(())
    }

    /// A feature's specs, checked, with the results of its own build when there is one.
    pub fn spec_reports(&self, f: &Feature) -> Vec<Report> {
        let drafts = self.drafts(f);
        if drafts.is_empty() {
            return vec![];
        }
        let decisions: Vec<u32> = self
            .decisions
            .iter()
            .filter(|d| d.feature == Some(f.number))
            .map(|d| d.number)
            .collect();
        let repo = self.repo_dir();
        let built = crate::agents::build_dir(&repo, f.number, &decisions);
        let results = specs::results(&built.join(specs::RESULTS_FILE)).or_else(|| specs::results(&repo.join(specs::RESULTS_FILE)));
        drafts.iter().map(|(id, files)| Report::new(id, files, results.as_ref())).collect()
    }

    /// The product's specs, checked against the last test run.
    pub fn product_specs(&self) -> Vec<Report> {
        let results = specs::results(&self.repo_dir().join(specs::RESULTS_FILE));
        specs::read_all(&specs::dir(&self.file))
            .iter()
            .map(|(id, files)| Report::new(id, files, results.as_ref()))
            .collect()
    }

    /// The feature's new owner also owns its specs, unless somebody else was named there.
    fn own_drafts(&mut self, f: &Feature, before: &str, who: &str) -> Result<(), String> {
        for (id, mut files) in self.drafts(f) {
            // A file that cannot be read stays as it is; the gate says what is wrong with it.
            let Ok(mut spec) = Spec::parse(&files.spec) else { continue };
            if spec.owner.is_empty() || spec.owner == spec_owner(before) {
                spec.owner = spec_owner(who).to_string();
                files.spec = spec.render();
                self.save_draft(f, &id, &files)?;
            }
        }
        Ok(())
    }

    /// The folder the model is in.
    fn repo_dir(&self) -> PathBuf {
        self.file.parent().map(std::path::Path::to_path_buf).unwrap_or_default()
    }

    /// Whether a feature may leave a floor, line by line.
    pub fn gate_of(&self, f: &Feature, level: Level) -> Vec<spec::Check> {
        self.gate_with(f, level, &self.spec_reports(f))
    }

    fn gate_with(&self, f: &Feature, level: Level, specs: &[Report]) -> Vec<spec::Check> {
        let open = self
            .decisions
            .iter()
            .filter(|d| d.feature == Some(f.number) && d.level == Some(level) && d.status == Status::Proposed)
            .count();
        spec::gate(level, specs, &f.crew_at(level, None), open)
    }

    /// Leaves the room's floor through its gate, and keeps the specs as they passed it.
    fn pass_gate(&mut self, into: Option<&str>, reason: Option<&str>) -> Result<(), String> {
        let leaving = self.feature().cloned().zip(self.level());
        let mut overridden = None;
        if let Some((f, level)) = &leaving {
            let checks = self.gate_of(f, *level);
            spec::leave(*level, &checks, reason)?;
            overridden = reason.filter(|_| checks.iter().any(|c| !c.ok)).map(str::trim);
        }
        self.ride_down(into)?;
        if let Some((f, level)) = leaving {
            if let Some(r) = overridden {
                self.say(&format!("Gate of the {} floor overridden: {r}", level.name()));
            }
            self.snapshot_gate(&f, level, overridden);
        }
        Ok(())
    }

    /// Features with their specs and, per floor, the crew and the gate.
    pub fn features_json(&self) -> Value {
        let logs = self.all_logs();
        let list: Vec<Value> = self
            .features
            .iter()
            .map(|f| {
                let specs = self.spec_reports(f);
                let floors: Vec<Value> = Level::ALL
                    .iter()
                    .map(|&l| {
                        let t = spec::template(l);
                        let gate = self.gate_with(f, l, &specs);
                        json!({
                            "level": l,
                            "roles": t.roles.iter().map(|r| r.name).collect::<Vec<_>>(),
                            "crew": f.crew_at(l, None),
                            "gateLeft": gate.iter().filter(|c| !c.ok).count(),
                            "gate": gate,
                            "agenda": self.agendas.get(&(f.number, l)).cloned().unwrap_or_default(),
                            "focus": self.focus.get(&(f.number, l)).cloned().unwrap_or_default(),
                            "on": self.floor_on(l),
                        })
                    })
                    .collect();
                let mut v = serde_json::to_value(f).unwrap_or_default();
                v["floors"] = json!(floors);
                v["specs"] = json!(specs);
                v["invites"] = json!(self.invites.iter().filter(|i| i.feature == f.number).collect::<Vec<_>>());
                v["sendBack"] = json!(self.send_back.as_ref().filter(|b| b.feature == f.number));
                self.decorate_code(f, &mut v);
                v["violations"] = json!(self.violations(f.number));
                v["architectureOps"] = json!(self.overlay_entries(f.number).len());
                v["spend"] = crate::activity::spend(
                    f.number,
                    &logs,
                    &self.transcript,
                    f.status == feature::Status::Open,
                    now_ms(),
                    &self.settings.rates,
                );
                v
            })
            .collect();
        json!(list)
    }

    /// Appends one event to the feature's log, `features/<feature>/log.jsonl`.
    pub fn log_event(&self, f: &Feature, kind: &str, data: Value) {
        use std::io::Write;
        let dir = self.feature_dir(f);
        let line = json!({"at": now_stamp(), "t": now_ms(), "kind": kind, "level": self.level(), "data": data});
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

    /// Every feature's log lines. Agent runs logged without their model
    /// (older lines) get the model of the agent's definition, to price them.
    fn all_logs(&self) -> Vec<crate::activity::LogLine> {
        let models: HashMap<String, String> = crate::agents::load(&crate::agents::dir(&self.file))
            .into_iter()
            .filter_map(|d| d.model.map(|m| (d.id, m)))
            .collect();
        let mut logs: Vec<crate::activity::LogLine> = self
            .features
            .iter()
            .flat_map(|x| {
                let text = std::fs::read_to_string(self.feature_dir(x).join("log.jsonl")).unwrap_or_default();
                text.lines()
                    .filter_map(|l| crate::activity::LogLine::parse(x.number, l, stamp_ms))
                    .collect::<Vec<_>>()
            })
            .collect();
        for l in logs.iter_mut().filter(|l| l.kind == "agent" && l.data["model"].is_null()) {
            let id = l.data["agent"].as_str().unwrap_or("");
            // The Code floor's build job runs on Opus unless told otherwise.
            let model = models
                .get(id)
                .map(String::as_str)
                .or((id == "implementer").then_some("claude-opus-5-5"));
            if let Some(m) = model {
                l.data["model"] = json!(m);
            }
        }
        logs
    }

    /// What happened on a feature, floor by floor: see [`crate::activity`].
    pub fn activity(&self, number: u32) -> Option<Value> {
        let f = self.features.iter().find(|f| f.number == number)?;
        Some(crate::activity::activity(
            number,
            &self.all_logs(),
            &self.transcript,
            f.status == feature::Status::Open,
            now_ms(),
            &self.settings.rates,
        ))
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
        let model = self.working_model();
        use speculos_core::model::Kind;
        let first = |kind: Kind| {
            model
                .elements
                .iter()
                .find(|e| e.kind == kind && !e.external && model.elements.iter().any(|c| c.parent.as_deref() == Some(e.id.as_str())))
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
        let id = spec_id(title);
        let files = self.draft(&first, &id);
        if let Err(e) = self.save_draft(&first, &id, &files) {
            eprintln!("features: {e}");
        }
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
                self.log_event(&f, "move", json!({"from": f.level, "to": level}));
                let delegated = f.delegated.contains(&level);
                let open = f.open.get(&level).is_some_and(|o| !o.is_empty());
                self.save_feature(Feature { level, ..f });
                if before != Some(level) && self.floor_on(level) {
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
        let model = self.working_model();
        let e = model.element(d.elements.first()?)?;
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
        let next = level.and_then(|l| Level::ALL.into_iter().find(|n| *n > l && self.floor_on(*n)));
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
        // Everything the room does is logged with the feature it was done on;
        // starting a feature is the first line of the new feature's own log.
        let logged = serde_json::to_value(&a).unwrap_or_default();
        if !matches!(a, Action::Feature { .. }) {
            if let Some(f) = self.feature().cloned() {
                self.log_event(&f, "action", logged.clone());
            }
        }
        match a {
            Action::Feature { title, why, what, issue } => {
                let number = self.start_feature(&title, &why, issue);
                if let Some(f) = self.features.iter().find(|f| f.number == number).cloned() {
                    self.log_event(&f, "action", logged);
                }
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
            Action::Down { into, reason } => self.pass_gate(into.as_deref(), reason.as_deref())?,
            Action::Switch { feature } => self.switch_feature(feature)?,
            Action::Spec {
                feature,
                capability,
                title,
                owner,
                why,
                requirement,
                id,
                scenario,
                remove,
            } => {
                if [&title, &owner, &why, &requirement, &remove].iter().all(|x| x.is_none()) && scenario.is_none() {
                    return Err("nothing to change: give a title, owner, why, requirement, scenario or remove".into());
                }
                let f = match feature {
                    Some(n) => self.features.iter().find(|f| f.number == n).cloned().ok_or("unknown feature")?,
                    None => self.feature().cloned().ok_or("no feature yet: start one with its why")?,
                };
                let name = match (capability, self.drafts(&f).as_slice()) {
                    (Some(c), _) => spec_id(&c),
                    (None, []) => spec_id(&f.title),
                    (None, [(only, _)]) => only.clone(),
                    (None, many) => {
                        let ids: Vec<&str> = many.iter().map(|(id, _)| id.as_str()).collect();
                        return Err(format!("which capability: {}?", ids.join(", ")));
                    }
                };
                let mut files = self.draft(&f, &name);
                let mut spec = Spec::parse(&files.spec)?;
                for (field, new) in [(&mut spec.title, title), (&mut spec.owner, owner), (&mut spec.why, why)] {
                    if let Some(v) = new {
                        *field = v.trim().to_string();
                    }
                }
                let mut about = id;
                if let Some(text) = requirement {
                    about = Some(spec.require(about.as_deref(), &text)?);
                }
                if let Some(s) = scenario {
                    let r = about.ok_or("say which requirement the scenario is for, as \"id\"")?;
                    if !spec.requirements.iter().any(|x| x.id == r) {
                        return Err(format!("no requirement {r}"));
                    }
                    files.scenarios = spec::add_scenario(&files.scenarios, &r, &s.name, &s.steps)?;
                }
                if let Some(r) = remove {
                    let before = spec.requirements.len();
                    spec.requirements.retain(|x| x.id != r);
                    if spec.requirements.len() == before {
                        return Err(format!("no requirement {r}"));
                    }
                }
                files.spec = spec.render();
                self.save_draft(&f, &name, &files)?;
            }
            Action::Crew { feature, level, role, who } => {
                let level = level.or(self.level()).ok_or("no floor: say which one")?;
                let n = feature.or_else(|| self.feature().map(|f| f.number)).ok_or("no feature")?;
                let mut f = self.features.iter().find(|f| f.number == n).cloned().ok_or("unknown feature")?;
                let before = f.crew.entry(level).or_default().insert(role.clone(), who.trim().to_string());
                if role == "Owner" {
                    self.own_drafts(&f, before.as_deref().unwrap_or(""), &who)?;
                }
                self.save_feature(f);
                self.say(&format!(
                    "{role} on the {} floor: {}",
                    level.name(),
                    if who.trim().is_empty() { "nobody" } else { who.trim() }
                ));
            }
            Action::Up => self.ride_up()?,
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
            Action::MergeArchitecture { feature } => {
                let n = feature.or_else(|| self.feature().map(|f| f.number)).ok_or("no feature")?;
                self.merge_architecture(n)?;
            }
            Action::DiscardArchitecture { feature } => {
                let n = feature.or_else(|| self.feature().map(|f| f.number)).ok_or("no feature")?;
                self.discard_architecture(n)?;
            }
            Action::Ship {} => {
                // A shipped feature's architecture is the shared one from now on.
                if let Some(n) = self.feature().map(|f| f.number) {
                    if !self.overlay_entries(n).is_empty() {
                        self.merge_architecture(n)?;
                    }
                }
                self.say("Opening a pull request for the feature.");
                self.start_agents(crate::agents::Event {
                    trigger: crate::agents::Trigger::Ship,
                    decision: None,
                    agent: None,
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
                for _ in 0..Level::ALL.len() {
                    match self.level().unwrap_or(Level::Context) {
                        l if l < level => {
                            // Coming back down through a gate that was passed before asks nothing.
                            let passed = self.feature().is_some_and(|f| self.gate_file(f, l).is_file());
                            if passed {
                                self.ride_down(None)?;
                            } else {
                                self.pass_gate(None, None)?;
                            }
                        }
                        l if l > level => self.ride_up()?,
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
            Action::Invite { person, why, cat } => self.invite(&person, &why, cat)?,
            Action::SendBack {
                floor,
                reason,
                proposed_by,
            } => {
                let f = self.feature().map(|f| f.number).ok_or("no feature yet: start one with its why")?;
                let by = proposed_by.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| "moderator".into());
                self.say(&format!(
                    "{by} proposes sending it back to the {} floor: {}. Confirm, or pick another floor.",
                    floor.name(),
                    if reason.trim().is_empty() {
                        "no reason given"
                    } else {
                        reason.trim()
                    }
                ));
                self.send_back = Some(SendBack {
                    feature: f,
                    floor,
                    reason: reason.trim().to_string(),
                    proposed_by: by,
                    from: self.level(),
                    at: now_ms(),
                });
                self.broadcast_features();
            }
            Action::ConfirmSendBack { floor } => {
                let p = self.send_back.clone().ok_or("nothing to send back")?;
                let to = floor.unwrap_or(p.floor);
                self.send_back = None;
                if self.feature().map(|f| f.number) != Some(p.feature) {
                    self.switch_feature(p.feature)?;
                }
                self.say(&format!("Sent back to the {} floor: {}", to.name(), p.reason));
                self.act(Action::Level { level: to })?;
                self.broadcast_features();
            }
            Action::DismissSendBack {} => {
                if self.send_back.take().is_some() {
                    self.say("The send-back is dropped; the feature stays where it is.");
                    self.broadcast_features();
                }
            }
            Action::Promote { number, why, by } => self.set_scope(number, Scope::Architecture, why.as_deref(), by.as_deref())?,
            Action::Agenda { items, level } => {
                let l = level.or(self.level()).ok_or("no feature is open")?;
                self.set_agenda(l, items);
            }
            Action::Focus {
                topic,
                summary,
                recommendations,
                artifacts,
                level,
            } => {
                let l = level.or(self.level()).ok_or("no feature is open")?;
                let f = self.feature().map(|f| f.number).ok_or("no feature is open")?;
                let focus = self.focus.entry((f, l)).or_default();
                if let Some(t) = topic {
                    focus.topic = t.trim().to_string();
                }
                if let Some(s) = summary {
                    focus.summary = s.trim().to_string();
                }
                if let Some(r) = recommendations {
                    focus.recommendations = r;
                }
                if let Some(a) = artifacts {
                    focus.artifacts = a;
                }
                self.save_room(f);
                self.broadcast_features();
            }
            Action::Demote { number, by } => self.set_scope(number, Scope::Feature, None, by.as_deref())?,
            Action::Complete { override_reason } => self.complete(override_reason)?,
            Action::Gate { override_reason } => {
                // Nothing is below the last floor: passing its gate completes the feature.
                if self.level().is_some_and(|l| self.is_last_floor(l)) {
                    return self.complete(override_reason);
                }
                self.act(Action::Down {
                    into: None,
                    reason: override_reason,
                })?;
            }
        }
        Ok(())
    }

    /// The element one level down to open, from what the feature decided.
    fn go_down(&mut self, into: Option<&str>) -> Result<(), String> {
        let model = self.working_model();
        use speculos_core::model::Kind;
        let level = self.level().unwrap_or(Level::Context);
        // Leaving a level with nothing decided: the Specifier writes it from the
        // levels above, in the background, so the code level has a full chain.
        let unfinished = self.floor_on(level) && self.feature().is_some_and(|f| !f.delegated.contains(&level)) && !self.level_done(level);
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
            if self.floor_on(next) {
                self.say(&format!("Down to the {} floor.", next.name()));
            }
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
            let mut e = model.element(id)?;
            loop {
                if e.kind == kind && !e.external {
                    return Some(e.id.clone());
                }
                e = model.element(e.parent.as_deref()?)?;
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
        let linked = model.relationships.iter().filter_map(|r| {
            if named.contains(&r.from) {
                Some(r.to.clone())
            } else if named.contains(&r.to) {
                Some(r.from.clone())
            } else {
                None
            }
        });
        let candidates: Vec<String> = named.iter().cloned().chain(linked).filter_map(|id| up_to(&id)).collect();
        let has_parts = |id: &String| model.elements.iter().any(|e| e.parent.as_deref() == Some(id.as_str()));
        let target = into
            .and_then(up_to)
            .or_else(|| candidates.iter().find(|c| has_parts(c)).or(candidates.first()).cloned());
        // Nothing decided points anywhere: the one of that kind with parts, then any.
        let own = |id: &&speculos_core::model::Element| id.kind == kind && !id.external;
        let target = target
            .or_else(|| model.elements.iter().filter(own).find(|e| has_parts(&e.id)).map(|e| e.id.clone()))
            .or_else(|| model.elements.iter().find(own).map(|e| e.id.clone()));
        // Nothing to open, but every floor between here and Code is skipped:
        // ride straight to the code of what is in view. Skipped floors never
        // need an element of their own.
        let straight_to_code = Level::ALL
            .into_iter()
            .filter(|n| *n > level && *n < Level::Code)
            .all(|n| !self.floor_on(n));
        let target = match target {
            Some(t) => t,
            None if straight_to_code => {
                let here = self
                    .shared_view
                    .as_deref()
                    .and_then(|v| v.split_once(':'))
                    .map(|(_, id)| id.to_string())
                    .filter(|id| model.element(id).is_some())
                    .unwrap_or_default();
                if unfinished {
                    self.delegate_run(level);
                }
                self.say("Down to the code level.");
                self.navigate(&format!("code:{here}"));
                return Ok(());
            }
            None => return Err(format!("there is no {} to open in the model", kind.as_str())),
        };
        if unfinished {
            self.delegate_run(level);
        }
        let name = model.element(&target).map(|e| e.name.clone()).unwrap_or_default();
        let next = Level::ALL.into_iter().find(|n| *n > level).unwrap_or(Level::Code);
        if self.floor_on(next) {
            self.say(&format!("Down to the {} level of {name}.", next.name()));
        }
        self.navigate(&format!("{prefix}:{target}"));
        Ok(())
    }

    fn go_up(&mut self) -> Result<(), String> {
        let model = self.working_model();
        let view = self.shared_view.clone().unwrap_or_else(|| "landscape".into());
        let parent = |id: &str| model.element(id).and_then(|e| e.parent.clone());
        let up = match view.split_once(':') {
            // The code of a component, or of a container or system when the
            // floors between were skipped.
            Some(("code", c)) => match model.element(c).map(|e| e.kind) {
                Some(speculos_core::model::Kind::Container) => Some(format!("components:{c}")),
                Some(speculos_core::model::Kind::System) => Some(format!("containers:{c}")),
                Some(_) => parent(c).map(|p| format!("components:{p}")),
                None => Some("landscape".to_string()),
            },
            Some(("components", c)) => parent(c).map(|p| format!("containers:{p}")),
            Some(("containers", _)) => Some("landscape".to_string()),
            _ if Level::of_view(&view) == Some(Level::Context) => Some("contextmap".to_string()),
            _ => Some("idea".to_string()),
        };
        let up = up.unwrap_or_else(|| "landscape".into());
        if Level::of_view(&up).is_none_or(|l| self.floor_on(l)) {
            self.say(&format!("Up to the {} level.", Level::of_view(&up).map_or("context", Level::name)));
        }
        self.navigate(&up);
        Ok(())
    }

    /// Whether features stop at a floor (the `floors` setting); every floor when the list is empty.
    /// Whether no floor features stop at lies below this one.
    pub fn is_last_floor(&self, level: Level) -> bool {
        !Level::ALL.into_iter().any(|l| l > level && self.floor_on(l))
    }

    /// Marks the feature complete: on its last floor, when the gate is green or overridden with a reason.
    fn complete(&mut self, override_reason: Option<String>) -> Result<(), String> {
        let mut f = self.feature().cloned().ok_or("no feature is open")?;
        if f.status == feature::Status::Done {
            return Err(format!("feature {:04} is already complete", f.number));
        }
        if !self.is_last_floor(f.level) {
            return Err(format!("the feature is on the {} floor; it completes on the last floor", f.level.name()));
        }
        let reason = override_reason.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
        let open: Vec<String> = self.gate_of(&f, f.level).into_iter().filter(|c| !c.ok).map(|c| c.what).collect();
        if !open.is_empty() && reason.is_none() {
            return Err(format!("the gate is not green yet: {}", open.join("; ")));
        }
        f.status = feature::Status::Done;
        let (number, title) = (f.number, f.title.clone());
        self.log_event(&f, "complete", json!({"override": reason}));
        self.save_feature(f);
        self.say(&format!(
            "Feature {number:04} is complete: {title}.{}",
            reason.map(|r| format!(" Gate overridden: {r}")).unwrap_or_default()
        ));
        Ok(())
    }

    pub fn floor_on(&self, level: Level) -> bool {
        self.settings.floors.is_empty() || self.settings.floors.contains(&level)
    }

    /// The floors features stop at, top to bottom.
    pub fn floors_on(&self) -> Vec<Level> {
        Level::ALL.into_iter().filter(|l| self.floor_on(*l)).collect()
    }

    /// One floor down, riding past the floors that are skipped.
    fn ride_down(&mut self, into: Option<&str>) -> Result<(), String> {
        self.go_down(into)?;
        for _ in 0..Level::ALL.len() {
            match self.level() {
                Some(l) if !self.floor_on(l) && l != Level::Code => self.go_down(None)?,
                _ => break,
            }
        }
        Ok(())
    }

    /// One floor up, riding past the floors that are skipped.
    fn ride_up(&mut self) -> Result<(), String> {
        self.go_up()?;
        for _ in 0..Level::ALL.len() {
            match self.level() {
                Some(l) if !self.floor_on(l) && l != Level::Idea => self.go_up()?,
                _ => break,
            }
        }
        Ok(())
    }

    fn broadcast_features(&self) {
        self.send(json!({"type": "features", "features": self.features_json()}));
    }

    /// The moderator's agenda for a floor of the open feature.
    pub fn set_agenda(&mut self, level: Level, items: Vec<AgendaItem>) {
        let Some(f) = self.feature().map(|f| f.number) else { return };
        if self.agendas.get(&(f, level)) == Some(&items) {
            return;
        }
        self.agendas.insert((f, level), items);
        self.save_room(f);
        self.broadcast_features();
    }

    /// Writes a feature's agendas and focus per floor to its `room.json`.
    fn save_room(&self, number: u32) {
        let Some(f) = self.features.iter().find(|f| f.number == number) else {
            return;
        };
        let floors: BTreeMap<Level, FloorRoom> = Level::ALL
            .iter()
            .filter_map(|&l| {
                let r = FloorRoom {
                    agenda: self.agendas.get(&(number, l)).cloned().unwrap_or_default(),
                    focus: self.focus.get(&(number, l)).cloned().unwrap_or_default(),
                };
                (!r.agenda.is_empty() || r.focus != Focus::default()).then_some((l, r))
            })
            .collect();
        let dir = self.feature_dir(f);
        let text = serde_json::to_string_pretty(&floors).unwrap_or_default();
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(ROOM_FILE), text)) {
            eprintln!("room: cannot write {}: {e}", dir.display());
        }
    }

    /// Asks a person to join the floor the room is on, or to send their cat.
    pub fn invite(&mut self, person: &str, why: &str, cat: bool) -> Result<(), String> {
        let person = person.trim();
        if person.is_empty() {
            return Err("invite whom?".into());
        }
        let f = self.feature().map(|f| f.number).ok_or("no feature yet: start one with its why")?;
        let level = self.level();
        let inv = Invite {
            feature: f,
            level,
            person: person.to_string(),
            why: why.trim().to_string(),
            cat,
            at: now_ms(),
        };
        match self
            .invites
            .iter_mut()
            .find(|i| i.feature == f && i.level == level && i.person.eq_ignore_ascii_case(person))
        {
            Some(i) if i.cat == cat && i.why == inv.why => return Ok(()),
            Some(i) => *i = inv,
            None => self.invites.push(inv),
        }
        let seat = if cat { format!("proxy:{person}") } else { person.to_string() };
        if let (Some(mut feat), Some(l)) = (self.feature().cloned(), level) {
            let who = feat.participants.entry(l).or_default();
            who.retain(|w| !w.eq_ignore_ascii_case(person) && !w.eq_ignore_ascii_case(&format!("proxy:{person}")));
            who.push(seat);
            self.save_feature(feat);
        }
        let why = if why.trim().is_empty() {
            String::new()
        } else {
            format!(": {}", why.trim())
        };
        self.say(&if cat {
            format!("{person} sends their cat{why}")
        } else {
            format!("Inviting {person}{why}")
        });
        if cat {
            // The person's own cat (agents/cat-<person>.md) when there is one, else the generic cat.
            let own = format!("cat-{}", person.trim().to_lowercase().replace(' ', "-"));
            let agents = crate::agents::dir(&self.file);
            let id = if agents.join(format!("{own}.md")).exists() {
                own
            } else {
                "cat".to_string()
            };
            self.start_agents(crate::agents::Event {
                trigger: crate::agents::Trigger::PersonInvited,
                decision: None,
                agent: Some(id),
                level,
                said: vec![],
            });
        }
        self.broadcast_features();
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
        let rules = self.house_rules();
        let Some(f) = self.feature() else {
            return format!("{rules}\nNo feature yet. When someone asks for one, start it with its why.\n");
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
        out += "Spec form: the why is one sentence; each requirement is one sentence with one \"must\" (one rule); each scenario is Given, When, Then.\n";
        let open: Vec<String> = self.gate_of(f, level).into_iter().filter(|c| !c.ok).map(|c| if c.needed.is_empty() { c.what } else { c.needed }).collect();
        if !open.is_empty() {
            out += &format!("The gate still needs: {}\n", open.join("; "));
        }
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
        out += &rules;
        out += &self.overlay_room(f.number);
        let ds: Vec<String> = self
            .decisions
            .iter()
            .filter(|d| d.feature == Some(f.number) && d.scope == Scope::Feature)
            .map(|d| {
                format!(
                    "- DR {:04} [{:?}, {} level] {}: {} (elements: {})",
                    d.number,
                    d.status,
                    d.level.map_or("?", Level::name),
                    d.title,
                    decision_text(&d.body),
                    d.elements.join(", ")
                ) + &match d.contract() {
                    "" => String::new(),
                    c => format!("\n  Agreed contract:\n  {}", c.replace('\n', "\n  ")),
                } + &match &d.promote_suggested {
                    Some(w) => format!("\n  Suggested for promotion to an ADR: {w}"),
                    None => String::new(),
                }
            })
            .collect();
        if !ds.is_empty() {
            out += &format!("This feature's decisions (DRs) so far:\n{}\n", ds.join("\n"));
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
        if let Some(items) = self.agendas.get(&(f.number, level)).filter(|a| !a.is_empty()) {
            out += "Your agenda for this floor:\n";
            for a in items {
                out += &format!(
                    "- [{}] {}{}\n",
                    if a.done { "x" } else { " " },
                    a.item,
                    if a.who.is_empty() { String::new() } else { format!(" ({})", a.who) }
                );
            }
        }
        let invited: Vec<String> = self
            .invites
            .iter()
            .filter(|i| i.feature == f.number)
            .map(|i| format!("- {}{}: {}", i.person, if i.cat { " (sends their cat)" } else { "" }, i.why))
            .collect();
        if !invited.is_empty() {
            out += &format!("Invited:\n{}\n", invited.join("\n"));
        }
        let gate = self.gate_of(f, level);
        if !gate.is_empty() {
            let open = gate.iter().filter(|c| !c.ok).count();
            out += &format!(
                "Gate to leave the {} floor ({}):\n",
                level.name(),
                if open == 0 {
                    "green: the room may go down".to_string()
                } else {
                    format!("{open} item(s) still open: the floor is not settled")
                }
            );
            for c in &gate {
                let needed = if c.ok { String::new() } else { format!(": {}", c.needed) };
                out += &format!("- [{}] {}{needed}\n", if c.ok { "x" } else { " " }, c.what);
            }
        }
        if let Some(b) = self.send_back.as_ref().filter(|b| b.feature == f.number) {
            out += &format!(
                "Waiting for a person to confirm: send back to the {} floor ({}).\n",
                b.floor.name(),
                b.reason
            );
        }
        out
    }

    /// The house rules: accepted ADRs (`scope: architecture`), for every feature.
    fn house_rules(&self) -> String {
        let rules: Vec<String> = self
            .decisions
            .iter()
            .filter(|d| d.scope == Scope::Architecture && matches!(d.status, Status::Accepted | Status::Implementing | Status::Implemented))
            .map(|d| format!("- ADR {:04} {}: {}", d.number, d.title, decision_text(&d.body)))
            .collect();
        if rules.is_empty() {
            String::new()
        } else {
            format!("House rules (ADRs, they bind every feature):\n{}\n", rules.join("\n"))
        }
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
            feature: None,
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
            feature: None,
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
            feature: None,
        }
    }

    /// Adds an agent's turn to the transcript and returns it as stored.
    pub fn agent_turn(&mut self, def: &crate::agents::Def, text: &str) -> Segment {
        let seg = self.agent_segment(def, text);
        self.add_segment(seg);
        let seg = self.transcript.last().cloned().unwrap_or_else(|| self.agent_segment(def, text));
        // The moderator (and, with `voice.agents`, every agent) speaks out
        // loud, each with its own voice; the turn is the caption.
        // The scout (bellboy) is the moderator preparing a floor: it speaks as the moderator.
        let as_moderator = def.moderates || def.id == "bellboy";
        let speaks = (as_moderator && self.settings.moderator.voice) || self.settings.voice.agents;
        if speaks && !seg.text.is_empty() {
            if let Some(tts) = &self.tts {
                let voice = if as_moderator {
                    self.settings.moderator.voice_id.clone()
                } else {
                    crate::tts::agent_voice(&def.id).to_string()
                };
                tts.say(seg.id, &seg.text, &voice);
                if let Some(f) = self.feature().cloned() {
                    let words = seg.text.split_whitespace().count();
                    self.log_event(
                        &f,
                        "tts",
                        json!({"actor": def.name, "agent": def.id, "chars": seg.text.chars().count(), "words": words}),
                    );
                }
            }
        }
        seg
    }

    /// An agent run ended: how long it took and the tokens it used, on the run
    /// and in the feature's log.
    pub fn agent_ran(&mut self, def: &crate::agents::Def, ms: u64, usage: crate::llm::Usage, note: &str, ok: bool) {
        self.agent_ran_priced(def, ms, usage, note, ok, def.model.as_deref(), None);
    }

    /// [`Session::agent_ran`] with the model the run used and, when the run
    /// reports it (the Code floor's build job), what it cost in US dollars.
    #[allow(clippy::too_many_arguments)]
    pub fn agent_ran_priced(
        &mut self,
        def: &crate::agents::Def,
        ms: u64,
        usage: crate::llm::Usage,
        note: &str,
        ok: bool,
        model: Option<&str>,
        cost_usd: Option<f64>,
    ) {
        let run = self.agent_runs.entry(def.id.clone()).or_default();
        run.ms = Some(ms);
        run.tokens = Some(usage);
        if let Some(f) = self.feature().cloned() {
            let mut line = json!({"actor": def.name, "agent": def.id, "ms": ms, "prompt": usage.prompt,
                   "completion": usage.completion, "tokens": usage.total(), "ok": ok,
                   "note": note.chars().take(200).collect::<String>()});
            if let Some(m) = model {
                line["model"] = json!(m);
            }
            if let Some(c) = cost_usd {
                line["costUsd"] = json!(c);
            }
            self.log_event(&f, "agent", line);
        }
    }

    /// Makes a decision an ADR (`Architecture`) or a DR (`Feature`), writes
    /// it, and logs who did it in its feature's log.
    pub fn set_scope(&mut self, number: u32, scope: Scope, why: Option<&str>, by: Option<&str>) -> Result<(), String> {
        let d = self.decisions.iter_mut().find(|d| d.number == number).ok_or("unknown decision")?;
        let was = d.scope;
        d.scope = scope;
        let suggested = d.promote_suggested.take();
        d.promote_suggested_by = None;
        let d = d.clone();
        self.write_decision(&d);
        self.broadcast_decisions();
        let by = by.map(str::trim).filter(|b| !b.is_empty()).unwrap_or("a person");
        let why = why.map(str::trim).filter(|w| !w.is_empty()).map(str::to_string).or(suggested);
        let f = d
            .feature
            .and_then(|n| self.features.iter().find(|f| f.number == n))
            .or_else(|| self.feature())
            .cloned();
        if let Some(f) = f {
            self.log_event(
                &f,
                "promote",
                json!({"do": if scope == Scope::Architecture { "promote" } else { "demote" },
                       "number": number, "title": d.title, "from": was, "to": scope, "why": why, "actor": by}),
            );
        }
        self.say(&match scope {
            Scope::Architecture => format!(
                "Decision {number:04} is now an ADR: a house rule for every feature{}.",
                why.map(|w| format!(" ({w})")).unwrap_or_default()
            ),
            Scope::Feature => format!("Decision {number:04} is a feature decision (DR) again."),
        });
        Ok(())
    }

    /// An agent suggests promoting a decision to an ADR. It waits on the
    /// decision (`promoteSuggested`) until a person promotes it; never automatic.
    pub fn suggest_promote(&mut self, number: u32, why: &str, by: &str) -> Result<(), String> {
        let d = self.decisions.iter_mut().find(|d| d.number == number).ok_or("unknown decision")?;
        if d.scope == Scope::Architecture {
            return Err("already an ADR".into());
        }
        if d.promote_suggested.is_some() {
            return Ok(());
        }
        d.promote_suggested = Some(why.trim().to_string());
        d.promote_suggested_by = Some(by.to_string());
        let d = d.clone();
        self.write_decision(&d);
        self.broadcast_decisions();
        let f = d
            .feature
            .and_then(|n| self.features.iter().find(|f| f.number == n))
            .or_else(|| self.feature())
            .cloned();
        if let Some(f) = f {
            self.log_event(
                &f,
                "promote",
                json!({"do": "suggest", "number": number, "title": d.title, "why": why.trim(), "actor": by}),
            );
        }
        Ok(())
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

    pub(crate) fn write_decision(&self, d: &Decision) {
        let dir = decisions_dir(&self.file);
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&d.file), d.render()));
        if let Err(e) = written {
            eprintln!("decisions: cannot write {}: {e}", d.file);
        }
    }

    pub(crate) fn broadcast_decisions(&self) {
        self.send(json!({"type": "decisions", "decisions": self.decisions}));
    }

    /// The model with every pending suggestion applied (best effort).
    pub fn preview(&self) -> Model {
        let mut m = self.working_model();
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
        for seg in self
            .transcript
            .iter_mut()
            .chain(self.llm_pending.iter_mut())
            .chain(self.turn_pending.iter_mut())
        {
            if seg.source == source && seg.speaker_id.as_deref() == Some(from) {
                seg.speaker_id = Some(to.to_string());
                seg.speaker = name.to_string();
            }
        }
        self.send(json!({"type": "transcript", "transcript": self.session_transcript()}));
        self.session_touch();
    }

    /// What people said, once the room has been quiet for the pause
    /// (`pauseMs`): the moderator and the agents hear it as one batch.
    pub fn take_turns(&mut self, now: u64) -> Option<Vec<Segment>> {
        let last = self.turn_pending.last()?;
        (now.saturating_sub(last.at) >= self.settings.pause_ms).then(|| std::mem::take(&mut self.turn_pending))
    }

    /// What the LLM interpreter should read, once the room has been quiet for the pause.
    pub fn llm_quiet(&self, now: u64) -> bool {
        self.llm_pending
            .last()
            .is_some_and(|l| now.saturating_sub(l.at) >= self.settings.pause_ms)
    }

    /// A new transcript segment arrived. Returns true when the LLM
    /// interpreter should look at the conversation.
    pub fn add_segment(&mut self, mut seg: Segment) -> bool {
        seg.id = self.id();
        if seg.feature.is_none() {
            seg.feature = self.feature().map(|f| f.number);
        }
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
        // The moderator and the agents hear every turn after a pause, whatever
        // the interpreter is and whether or not it understood the turn.
        self.turn_pending.push(seg.clone());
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

/// A feature's files, their diffs and edits.
#[path = "feature_files.rs"]
mod feature_files;
pub use feature_files::{DecisionEdit, FileError};

/// The Code floor: a worktree, the agent service's build, the draft pull request.
#[path = "code_floor.rs"]
pub mod code_floor;

/// A feature's proposed architecture and its rule checks.
#[path = "overlay.rs"]
pub mod overlay;
pub use overlay::{RuleStatus, Target};

#[cfg(test)]
mod tests {
    #[test]
    fn moderator_voice_is_off_by_default_and_old_settings_still_load() {
        let s = super::Settings::default();
        assert!(!s.moderator.voice);
        assert_eq!(s.moderator.voice_id, crate::tts::DEFAULT_VOICE);
        let old = serde_json::json!({"interpreter": "rules", "autoApply": false, "ollamaUrl": "", "ollamaModel": "", "voiceUrl": ""});
        let s: super::Settings = serde_json::from_value(old).unwrap();
        assert_eq!(s.moderator, super::ModeratorSettings::default());
        let on: super::Settings = serde_json::from_value(serde_json::json!({"interpreter": "rules", "autoApply": false, "ollamaUrl": "", "ollamaModel": "", "voiceUrl": "", "moderator": {"voice": true}})).unwrap();
        assert!(on.moderator.voice);
        assert_eq!(on.moderator.voice_id, crate::tts::DEFAULT_VOICE);
    }

    use super::*;

    /// Down through a closed gate, for tests about something else.
    fn go_anyway() -> Action {
        Action::Down {
            into: None,
            reason: Some("a test".into()),
        }
    }

    fn act(s: &mut Session, action: Value) -> Result<(), String> {
        s.act(serde_json::from_value(action).expect("an action"))
    }

    #[test]
    fn a_closed_gate_opens_only_with_a_written_reason() {
        let (_d, mut s) = session();
        act(
            &mut s,
            json!({"do": "feature", "title": "Digest", "why": "leads want one overview"}),
        )
        .unwrap();
        // Every way down asks the same gate.
        for a in [
            json!({"do": "down"}),
            json!({"do": "down", "force": true}),
            json!({"do": "down", "reason": " "}),
            json!({"do": "gate"}),
            json!({"do": "gate", "override": ""}),
            json!({"do": "level", "level": "domain"}),
        ] {
            let err = act(&mut s, a.clone()).expect_err(&a.to_string());
            assert!(err.starts_with("not ready to leave the idea floor"), "{err}");
            assert_eq!(s.level(), Some(Level::Idea), "{a}");
        }
        act(&mut s, json!({"do": "gate", "override": "Jan decides on Monday"})).unwrap();
        assert_eq!(s.level(), Some(Level::Domain));
        let log = std::fs::read_to_string(s.feature_dir(&s.features[0].clone()).join("log.jsonl")).unwrap();
        assert!(
            log.contains(r#""forced":true"#) && log.contains(r#""reason":"Jan decides on Monday""#),
            "{log}"
        );
        // Back up and down again: that gate was passed before.
        act(&mut s, json!({"do": "up"})).unwrap();
        act(&mut s, json!({"do": "level", "level": "domain"})).unwrap();
        assert_eq!(s.level(), Some(Level::Domain));
    }

    #[test]
    fn a_feature_takes_its_spec_through_the_gates() {
        let (_d, mut s) = session();
        act(
            &mut s,
            json!({"do": "feature", "title": "2 weekly digests!", "why": "leads want one overview"}),
        )
        .unwrap();
        let spec = |s: &Session| s.spec_reports(&s.features[0].clone()).remove(0);
        assert_eq!(spec(&s).id, "weekly-digests");
        act(&mut s, json!({"do": "crew", "role": "Owner", "who": "proxy:Sofie"})).unwrap();
        assert_eq!(spec(&s).owner, "Sofie");
        // An idea needs no requirements yet; the next floor does.
        act(&mut s, json!({"do": "down"})).unwrap();
        let err = act(&mut s, json!({"do": "down"})).unwrap_err();
        assert!(err.contains("The spec is complete"), "{err}");
        assert!(
            s.room().contains("- [ ] The spec is complete: weekly-digests: /requirements"),
            "{}",
            s.room()
        );

        let scenario = json!({"name": "Monday", "steps": ["Given it is Monday", "Then the digest is sent"]});
        act(
            &mut s,
            json!({"do": "spec", "requirement": "A digest must be sent on Monday.", "scenario": scenario}),
        )
        .unwrap();
        assert_eq!(spec(&s).errors, Vec::<String>::new());
        assert!(s.gate_of(&s.features[0].clone(), Level::Domain).iter().all(|c| c.ok));

        // What cannot be read or does not exist changes nothing.
        let before = s.drafts(&s.features[0].clone());
        for bad in [
            json!({"do": "spec"}),
            json!({"do": "spec", "section": "Rules", "add": "the old format"}),
            json!({"do": "spec", "id": "R7", "requirement": "x must y"}),
            json!({"do": "spec", "scenario": scenario}),
            json!({"do": "spec", "id": "R1", "scenario": {"name": "No keyword", "steps": ["it is Monday"]}}),
            json!({"do": "spec", "remove": "R7"}),
        ] {
            assert!(act(&mut s, bad.clone()).is_err(), "{bad}");
        }
        assert_eq!(s.drafts(&s.features[0].clone()), before);

        // A second capability: a new one, and never outside the feature's folder.
        act(&mut s, json!({"do": "spec", "capability": "../../mail", "title": "Mail"})).unwrap();
        let ids: Vec<String> = s.drafts(&s.features[0].clone()).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, ["mail", "weekly-digests"]);
        assert!(act(&mut s, json!({"do": "spec", "title": "Which?"}))
            .unwrap_err()
            .contains("mail, weekly-digests"));
    }

    #[test]
    fn changing_a_spec_of_the_product_starts_from_it() {
        let (_d, mut s) = session();
        let product = Files {
            spec: "id: digest\ntitle: Digest\nowner: Ana\nrequirements:\n  - {id: R1, text: It must be short.}\n".into(),
            scenarios: "Feature: Digest\n\n  @R1\n  Scenario: Short\n    Then it fits on a page\n".into(),
        };
        specs::write(&specs::dir(&s.file).join("digest"), &product).unwrap();
        act(&mut s, json!({"do": "feature", "title": "Digest", "why": "too long"})).unwrap();
        act(&mut s, json!({"do": "crew", "role": "Owner", "who": "Sofie"})).unwrap();
        act(&mut s, json!({"do": "spec", "requirement": "It must name the week."})).unwrap();
        let draft = s.spec_reports(&s.features[0].clone()).remove(0);
        assert_eq!((draft.owner.as_str(), draft.requirements.len()), ("Ana", 2));
        // The product's spec changes when the feature merges, not before.
        assert_eq!(specs::read(&specs::dir(&s.file).join("digest")), product);
        assert_eq!(s.product_specs()[0].requirements.len(), 1);
    }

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
        // A new feature starts on the Idea floor, whose gate needs an owner.
        assert_eq!(s.level(), Some(Level::Idea));
        let err = s.act(Action::Down { into: None, reason: None }).unwrap_err();
        assert!(err.contains("Owner is filled") && err.contains("an owner and a why"), "{err}");
        s.act(go_anyway()).unwrap();
        assert_eq!(s.level(), Some(Level::Domain));
        s.act(go_anyway()).unwrap();
        // Going down never waits for a decision; this empty model just has nowhere to go.
        let err = s.act(go_anyway()).unwrap_err();
        assert!(err.contains("no system to open"), "{err}");
        s.act(Action::Skip { level: None }).unwrap();
        assert!(s.feature().unwrap().delegated.contains(&Level::Context));
        assert!(s.act(Action::Skip { level: Some(Level::Code) }).is_err());
    }

    #[test]
    fn four_floors_skip_domain_and_component() {
        let (_d, mut s) = session();
        let ops: Vec<Op> = serde_json::from_value(json!([
            {"op": "add", "id": "hub", "kind": "system", "name": "Hub"},
            {"op": "add", "id": "api", "kind": "container", "name": "API", "in": "hub"},
            {"op": "add", "id": "owners", "kind": "component", "name": "Owners", "in": "api"}
        ]))
        .unwrap();
        s.apply(&ops, "test").unwrap();
        s.settings.floors = vec![Level::Idea, Level::Context, Level::Container, Level::Code];
        s.act(Action::Feature {
            title: "Ping owners".into(),
            why: "stale assets".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        assert_eq!(s.level(), Some(Level::Idea));
        // The gate is not green: a person overrides it, with a reason.
        assert!(s.act(Action::Gate { override_reason: None }).is_err());
        s.act(Action::Gate {
            override_reason: Some("demo".into()),
        })
        .unwrap();
        assert_eq!(s.level(), Some(Level::Context));
        s.act(go_anyway()).unwrap();
        assert_eq!(s.level(), Some(Level::Container));
        s.act(go_anyway()).unwrap();
        assert_eq!(s.shared_view.as_deref(), Some("code:owners"));
        s.act(Action::Up).unwrap();
        assert_eq!(s.level(), Some(Level::Container));
        s.act(Action::Level { level: Level::Idea }).unwrap();
        assert_eq!(s.level(), Some(Level::Idea));
        // Six floors stay the default.
        assert_eq!(Settings::default().floors, Level::ALL.to_vec());
        let old: Settings =
            serde_json::from_value(json!({"interpreter": "rules", "autoApply": false, "ollamaUrl": "", "ollamaModel": "", "voiceUrl": ""}))
                .unwrap();
        assert_eq!((old.floors.len(), old.moderator.style), (6, Style::Wim));
    }

    #[test]
    fn the_pause_is_configurable_and_short_by_default() {
        assert_eq!(Settings::default().pause_ms, 1200);
        let old: Settings =
            serde_json::from_value(json!({"interpreter": "rules", "autoApply": false, "ollamaUrl": "", "ollamaModel": "", "voiceUrl": ""}))
                .unwrap();
        assert_eq!(old.pause_ms, 1200);
        assert!(!old.voice.agents);
        let set: Settings = serde_json::from_value(
            json!({"interpreter": "rules", "autoApply": false, "ollamaUrl": "", "ollamaModel": "", "voiceUrl": "", "pauseMs": 800, "voice": {"agents": true}}),
        )
        .unwrap();
        assert_eq!(set.pause_ms, 800);
        assert!(set.voice.agents);
        let (_d, mut s) = session();
        s.settings.pause_ms = 800;
        s.add_segment(seg("Ana", "who has this problem, really?"));
        let at = s.turn_pending[0].at;
        assert!(s.take_turns(at + 799).is_none());
        assert_eq!(s.take_turns(at + 800).map(|t| t.len()), Some(1));
        assert!(s.take_turns(at + 5000).is_none());
    }

    #[test]
    fn the_room_hears_every_turn_in_rules_mode_even_when_understood() {
        let (_d, mut s) = session();
        assert_eq!(s.settings.interpreter, InterpreterMode::Rules);
        // The rule interpreter understands this one and drafts a suggestion...
        s.add_segment(seg("Ana", "add a system called shop"));
        assert_eq!(s.suggestions.len(), 1);
        // ...and the moderator and the agents still hear it, with what came after.
        s.add_segment(seg("Ben", "the owners are the ones who suffer"));
        assert!(s.llm_pending.is_empty());
        let turns = s.take_turns(now_ms() + s.settings.pause_ms).unwrap();
        assert_eq!(turns.iter().map(|t| t.speaker.as_str()).collect::<Vec<_>>(), ["Ana", "Ben"]);
        // Agents' own turns do not wake them up again.
        s.say("Feature updated.");
        assert!(s.take_turns(now_ms() + 10_000).is_none());
        // Hybrid: understood turns reach the agents but not the LLM interpreter.
        s.settings.interpreter = InterpreterMode::Hybrid;
        s.add_segment(seg("Ana", "add a system called billing"));
        assert!(s.llm_pending.is_empty());
        assert_eq!(s.turn_pending.len(), 1);
    }

    #[test]
    fn container_rides_to_code_without_a_component() {
        let (_d, mut s) = session();
        let ops: Vec<Op> = serde_json::from_value(json!([
            {"op": "add", "id": "hub", "kind": "system", "name": "Hub"},
            {"op": "add", "id": "api", "kind": "container", "name": "API", "in": "hub"}
        ]))
        .unwrap();
        s.apply(&ops, "test").unwrap();
        s.settings.floors = parse_floors(&["idea".into(), "context".into(), "container".into(), "code".into()]).unwrap();
        assert_eq!(s.settings.floors, [Level::Idea, Level::Context, Level::Container, Level::Code]);
        s.act(Action::Feature {
            title: "Ping owners".into(),
            why: "stale assets".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        s.act(go_anyway()).unwrap();
        assert_eq!(s.level(), Some(Level::Context));
        s.act(go_anyway()).unwrap();
        assert_eq!(s.level(), Some(Level::Container));
        // No component anywhere: the skipped Component floor needs none.
        s.act(go_anyway()).unwrap();
        assert_eq!(s.level(), Some(Level::Code));
        assert_eq!(s.shared_view.as_deref(), Some("code:api"));
        s.act(Action::Up).unwrap();
        assert_eq!(s.level(), Some(Level::Container));
        // Even with no container at all, Container goes straight to Code.
        s.navigate("containers:hub");
        s.model.elements.retain(|e| e.id != "api");
        s.act(go_anyway()).unwrap();
        assert_eq!(s.shared_view.as_deref(), Some("code:hub"));
        assert!(parse_floors(&["attic".into()]).is_err());
    }

    #[test]
    fn a_new_feature_logs_to_its_own_log() {
        let (_d, mut s) = session();
        let start = |s: &mut Session, title: &str| {
            s.act(Action::Feature {
                title: title.into(),
                why: "because".into(),
                what: None,
                issue: None,
            })
            .unwrap();
        };
        start(&mut s, "First");
        act(&mut s, json!({"do": "spec", "owner": "Asset owners"})).unwrap();
        start(&mut s, "Second");
        let log = |n: usize| {
            let f = s.features[n].clone();
            std::fs::read_to_string(s.feature_dir(&f).join("log.jsonl")).unwrap_or_default()
        };
        let (first, second) = (log(0), log(1));
        assert_eq!(first.lines().count(), 2, "{first}");
        assert!(first.contains("\"First\"") && !first.contains("\"Second\""), "{first}");
        assert_eq!(second.lines().count(), 1, "{second}");
        assert!(second.contains("\"Second\""), "{second}");
        assert_eq!(s.spec_reports(&s.features[0].clone())[0].owner, "Asset owners");
    }

    #[test]
    fn a_dr_is_promoted_to_an_adr_by_a_person_after_an_agent_suggests_it() {
        let (_d, mut s) = session();
        s.act(Action::Feature {
            title: "HubSpot link".into(),
            why: "jump to touchpoints".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        let text = "---\nstatus: accepted\ndate: 2026-12-18\nfeature: 1\nlevel: idea\n---\n\n# Link out, no sync\n\n## Decision\n\nWe link out to HubSpot.\n";
        let d = Decision::parse("0008-link-out-no-sync.md", text).unwrap();
        s.write_decision(&d);
        s.decisions.push(d);
        assert!(s.room().contains("- DR 0008"), "{}", s.room());
        assert!(!s.room().contains("House rules"));

        // An agent's suggestion waits on the decision; nothing is promoted.
        s.suggest_promote(8, "every feature should link out the same way", "Rules guard")
            .unwrap();
        assert_eq!(s.decisions[0].scope, Scope::Feature);
        assert_eq!(
            s.decisions[0].promote_suggested.as_deref(),
            Some("every feature should link out the same way")
        );
        assert!(s.room().contains("Suggested for promotion to an ADR"));
        assert!(s.suggest_promote(99, "", "x").is_err());

        // A person promotes it, through /api/act.
        let a: Action = serde_json::from_value(json!({"do": "promote", "number": 8, "by": "Jonny"})).unwrap();
        s.act(a).unwrap();
        let on_disk = std::fs::read_to_string(decisions_dir(&s.file).join("0008-link-out-no-sync.md")).unwrap();
        assert!(on_disk.contains("scope: architecture"), "{on_disk}");
        assert!(!on_disk.contains("promote_suggested"), "{on_disk}");
        let room = s.room();
        assert!(
            room.contains("House rules (ADRs, they bind every feature):\n- ADR 0008 Link out, no sync"),
            "{room}"
        );
        assert!(!room.contains("- DR 0008"), "{room}");
        assert!(s.suggest_promote(8, "", "x").is_err(), "already an ADR");

        let log = std::fs::read_to_string(s.feature_dir(&s.features[0].clone()).join("log.jsonl")).unwrap();
        assert!(log.contains("\"kind\":\"promote\"") && log.contains("\"actor\":\"Jonny\""), "{log}");
        let v = s.activity(1).unwrap();
        let promotes: Vec<&Value> = v["events"].as_array().unwrap().iter().filter(|e| e["kind"] == "promote").collect();
        assert_eq!(promotes.len(), 2, "{v}");
        assert!(promotes[1]["text"].as_str().unwrap().starts_with("promoted 0008 to an ADR"));
        assert!(s.activity(42).is_none());

        s.act(Action::Demote { number: 8, by: None }).unwrap();
        assert_eq!(s.decisions[0].scope, Scope::Feature);
        assert!(s
            .act(Action::Promote {
                number: 9,
                why: None,
                by: None
            })
            .is_err());
    }

    #[test]
    fn the_room_state_shows_the_gate() {
        let (_d, mut s) = session();
        s.act(Action::Feature {
            title: "Ping owners".into(),
            why: "stale assets".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        let room = s.room();
        assert!(room.contains("Gate to leave the idea floor"), "{room}");
        assert!(
            room.contains("- [ ] The spec has a title, an owner and a why: ping-owners: fill in owner"),
            "{room}"
        );
        assert!(room.contains("- [x] Facilitator is filled"), "{room}");
    }

    #[test]
    fn invites_and_a_send_back_a_person_confirms() {
        let (_d, mut s) = session();
        s.act(Action::Feature {
            title: "Ping owners".into(),
            why: "stale assets".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        s.act(go_anyway()).unwrap();
        assert_eq!(s.level(), Some(Level::Domain));
        s.act(Action::Invite {
            person: "Jan".into(),
            why: "API shape".into(),
            cat: true,
        })
        .unwrap();
        s.act(Action::Invite {
            person: "Jan".into(),
            why: "API shape".into(),
            cat: true,
        })
        .unwrap();
        assert_eq!(s.invites.len(), 1);
        assert!(s.feature().unwrap().at(Level::Domain).contains(&"proxy:Jan".to_string()));
        s.set_agenda(
            Level::Domain,
            vec![AgendaItem {
                item: "HR rule".into(),
                who: "Pieter".into(),
                done: false,
            }],
        );
        let fs = s.features_json();
        assert_eq!(fs[0]["floors"][1]["agenda"][0]["who"], "Pieter");
        assert_eq!(fs[0]["invites"][0]["person"], "Jan");
        // The moderator proposes; nothing moves until a person confirms, here to another floor.
        let sb: Action =
            serde_json::from_value(json!({"do": "sendback", "floor": "idea", "reason": "outcome unclear", "proposed_by": "moderator"}))
                .unwrap();
        s.act(sb).unwrap();
        assert_eq!(s.level(), Some(Level::Domain));
        assert_eq!(s.features_json()[0]["sendBack"]["proposedBy"], "moderator");
        s.act(Action::ConfirmSendBack { floor: Some(Level::Idea) }).unwrap();
        assert_eq!(s.level(), Some(Level::Idea));
        assert!(s.send_back.is_none());
        assert!(s.act(Action::ConfirmSendBack { floor: None }).is_err());
    }

    #[test]
    fn a_feature_completes_on_its_last_floor() {
        let (_d, mut s) = session();
        s.act(Action::Feature { title: "Digest".into(), why: "leads want one overview".into(), what: None, issue: None }).unwrap();
        assert!(s.act(Action::Complete { override_reason: None }).unwrap_err().contains("completes on the last floor"));
        // A team that stops at the first floor: it is also the last.
        s.settings.floors = vec![Level::Idea];
        assert!(s.is_last_floor(Level::Idea));
        assert!(s.act(Action::Complete { override_reason: None }).unwrap_err().starts_with("the gate is not green yet"));
        // Passing the gate of the last floor completes it, here with a reason.
        s.act(Action::Gate { override_reason: Some("demo".into()) }).unwrap();
        assert_eq!(s.features[0].status, feature::Status::Done);
        assert!(s.transcript.last().unwrap().text.starts_with("Feature 0001 is complete: Digest."));
        assert!(s.act(Action::Complete { override_reason: Some("again".into()) }).is_err());
    }

    #[test]
    fn each_feature_has_its_own_room() {
        let (_d, mut s) = session();
        for (title, why) in [("Digest", "leads want one overview"), ("Search", "people cannot find decisions")] {
            s.act(Action::Feature {
                title: title.into(),
                why: why.into(),
                what: None,
                issue: None,
            })
            .unwrap();
        }
        // The newest open feature is the default room; a scoped call works in its own.
        assert_eq!(s.feature().map(|f| f.number), Some(2));
        FEATURE.sync_scope(1, || {
            assert_eq!(s.feature().map(|f| f.title.as_str()), Some("Digest"));
            s.add_segment(seg("Jan", "who reads the digest?"));
        });
        s.add_segment(seg("Sofie", "search by title first"));
        let said: Vec<_> = s
            .transcript
            .iter()
            .filter(|x| x.source == "test")
            .map(|x| (x.feature, x.text.as_str()))
            .collect();
        assert_eq!(said, [(Some(1), "who reads the digest?"), (Some(2), "search by title first")]);
    }

    #[test]
    fn the_agenda_and_focus_survive_a_restart() {
        let (_d, mut s) = session();
        s.act(Action::Feature {
            title: "Digest".into(),
            why: "leads want one overview".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        let l = s.level().unwrap();
        let agenda: Action = serde_json::from_value(json!({"do": "agenda", "items": [{"item": "Who reads it", "who": "Sofie"}]})).unwrap();
        s.act(agenda).unwrap();
        let focus: Action = serde_json::from_value(json!({"do": "focus", "topic": "Who reads it", "summary": "Leads, weekly.", "recommendations": [{"by": "proxy:Jan", "text": "Mail it"}]})).unwrap();
        s.act(focus).unwrap();
        let text = workspace::save(&s.file, &s.model).unwrap();
        let again = Session::new(s.file.clone(), s.model.clone(), text);
        assert_eq!(again.agendas[&(1, l)][0].item, "Who reads it");
        assert_eq!(again.focus[&(1, l)].summary, "Leads, weekly.");
        assert_eq!(again.focus[&(1, l)].recommendations[0].text, "Mail it");
    }

    pub(crate) fn session() -> (tempdir::Dir, Session) {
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
            feature: None,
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
