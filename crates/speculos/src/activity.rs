//! What happened on a feature, for the monitoring pane: a timeline of events
//! and, per floor, when the feature was there, how often, who took part, how
//! long people spoke and how many tokens agents used.
//!
//! Sources: every feature's `log.jsonl` (moves, actions, decisions, agent runs
//! with their latency and tokens, promotions, speech) and the transcript. The
//! transcript is one stream for the whole server, so a turn belongs to the
//! feature and floor the room was on when it was said: the latest log line at
//! or before it, across all features.

use crate::state::Segment;
use serde_json::{json, Value};
use speculos_core::decision::Level;
use std::collections::BTreeMap;

/// The longest quiet stretch that still counts as time in the room: longer
/// than this and the room is taken to have stopped.
pub const IDLE_MS: u64 = 15 * 60_000;

/// Time in `[from, until)` that the room was active: the gaps between
/// `beats` (sorted times something happened), each at most [`IDLE_MS`].
fn active_ms(beats: &[u64], from: u64, until: u64) -> u64 {
    if until <= from {
        return 0;
    }
    let lo = beats.partition_point(|&b| b <= from);
    let hi = beats.partition_point(|&b| b < until);
    let mut prev = from;
    let mut sum = 0;
    for &b in beats[lo..hi].iter().chain(std::iter::once(&until)) {
        sum += (b - prev).min(IDLE_MS);
        prev = b;
    }
    sum
}

/// Words people say per second, to estimate speaking time when a turn has no timing.
const WORDS_PER_SECOND: f64 = 2.5;

/// One line of a feature's log.
#[derive(Debug, Clone)]
pub struct LogLine {
    /// Milliseconds since the epoch: `t`, or the minute of `at` in older lines.
    pub t: u64,
    pub feature: u32,
    pub kind: String,
    pub level: Option<Level>,
    pub data: Value,
}

impl LogLine {
    /// Reads one `log.jsonl` line; `stamp_ms` reads the older `at` stamps.
    pub fn parse(feature: u32, line: &str, stamp_ms: impl Fn(&str) -> u64) -> Option<LogLine> {
        let v: Value = serde_json::from_str(line).ok()?;
        let t = v["t"].as_u64().unwrap_or_else(|| stamp_ms(v["at"].as_str().unwrap_or("")));
        Some(LogLine {
            t,
            feature,
            kind: v["kind"].as_str().unwrap_or("").to_string(),
            level: serde_json::from_value(v["level"].clone()).ok(),
            data: v["data"].clone(),
        })
    }

    fn act(&self) -> &str {
        if self.kind == "action" {
            self.data["do"].as_str().unwrap_or("")
        } else {
            ""
        }
    }

    /// Where the room was at this line: `(feature, floor)`. `None` for lines
    /// that say nothing about it (a promotion is logged with the decision's feature).
    fn place(&self) -> Option<(u32, Option<Level>)> {
        match (self.kind.as_str(), self.act()) {
            ("promote", _) => None,
            ("action", "switch") => Some((u32::try_from(self.data["feature"].as_u64()?).ok()?, None)),
            ("move", _) => Some((self.feature, serde_json::from_value(self.data["to"].clone()).ok())),
            ("action", "feature") => Some((self.feature, Some(self.level.unwrap_or(Level::Idea)))),
            _ => Some((self.feature, self.level)),
        }
    }
}

/// Where the room was over time: `(from ms, feature, floor)`, in order.
fn timeline(logs: &[LogLine]) -> Vec<(u64, u32, Option<Level>)> {
    let mut lines: Vec<&LogLine> = logs.iter().collect();
    lines.sort_by_key(|l| l.t);
    let mut last_level: BTreeMap<u32, Level> = BTreeMap::new();
    let mut out = vec![];
    for l in lines {
        let Some((f, level)) = l.place() else { continue };
        let level = level.or_else(|| last_level.get(&f).copied());
        if let Some(lv) = level {
            last_level.insert(f, lv);
        }
        out.push((l.t, f, level));
    }
    out
}

/// The feature and floor the room was on at `t`.
fn at(timeline: &[(u64, u32, Option<Level>)], t: u64) -> Option<(u32, Option<Level>)> {
    let i = timeline.partition_point(|p| p.0 <= t);
    i.checked_sub(1).map(|i| (timeline[i].1, timeline[i].2))
}

fn human(seg: &Segment) -> bool {
    !seg.source.starts_with("agent:") && seg.source != crate::state::SPECULOS
}

/// Seconds a person spoke: the turn's timing, else estimated from its words.
pub fn speaking_seconds(seg: &Segment) -> f64 {
    match (seg.start, seg.end) {
        (Some(a), Some(b)) if b > a => b - a,
        _ => seg.text.split_whitespace().count() as f64 / WORDS_PER_SECOND,
    }
}

fn short(text: &str, n: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n {
        one
    } else {
        one.chars().take(n - 1).collect::<String>() + "…"
    }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// One log line as an event: `(kind, actor, text)`; `None` for lines shown otherwise.
fn describe(l: &LogLine) -> Option<(&'static str, String, String)> {
    let d = &l.data;
    let s = |k: &str| d[k].as_str().unwrap_or("").trim().to_string();
    let actor = d["actor"].as_str().filter(|a| !a.is_empty()).unwrap_or("room").to_string();
    let lvl = |k: &str| d[k].as_str().unwrap_or("?").to_string();
    Some(match l.kind.as_str() {
        "move" => ("move", actor, format!("{} → {}", lvl("from"), lvl("to"))),
        "agent" => ("agent", actor, s("note")),
        "tts" => ("tts", actor, format!("spoke {} words aloud", d["words"].as_u64().unwrap_or(0))),
        "decision" => {
            let kind = if d["scope"] == "architecture" { "ADR" } else { "DR" };
            let n = d["number"].as_u64().unwrap_or(0);
            ("decision", actor, format!("{kind} {n:04} {}: {}", s("status"), s("title")))
        }
        "promote" => {
            let n = d["number"].as_u64().unwrap_or(0);
            let why = s("why");
            let why = if why.is_empty() { String::new() } else { format!(": {why}") };
            let text = match d["do"].as_str() {
                Some("suggest") => format!("suggests promoting {n:04} to an ADR{why}"),
                Some("demote") => format!("{n:04} is a DR again"),
                _ => format!("promoted {n:04} to an ADR{why}"),
            };
            ("promote", actor, text)
        }
        "action" => match l.act() {
            // Logged again, with who and why, as a "promote" line.
            "promote" | "demote" => return None,
            "gate" => match d["override_reason"].as_str().filter(|r| !r.trim().is_empty()) {
                Some(r) => ("gate", actor, format!("gate overridden: {}", r.trim())),
                None => ("gate", actor, "gate passed".into()),
            },
            "invite" => {
                let cat = if d["cat"] == true { " (or their cat)" } else { "" };
                ("invite", actor, format!("invited {}{cat}: {}", s("person"), s("why")))
            }
            "down" | "up" | "level" | "skip" | "switch" | "sendback" | "sendback.confirm" | "sendback.dismiss" => {
                let what = match l.act() {
                    "level" => format!("ride to {}", s("level")),
                    "switch" => format!("switch to feature {:04}", d["feature"].as_u64().unwrap_or(0)),
                    "sendback" => format!("propose sending back to {}: {}", s("floor"), s("reason")),
                    a => a.replace('.', " "),
                };
                ("move", actor, what)
            }
            "spec" => {
                let text = if d["requirement"].is_string() {
                    format!("{} requirement: {}", s("id"), s("requirement"))
                } else if d["scenario"].is_object() {
                    format!("{} scenario: {}", s("id"), d["scenario"]["name"].as_str().unwrap_or(""))
                } else if d["remove"].is_string() {
                    format!("removed {}", s("remove"))
                } else {
                    let fields = ["title", "owner", "why"].iter().filter(|k| d[**k].is_string());
                    format!("changed the {}", fields.copied().collect::<Vec<_>>().join(", "))
                };
                ("spec", actor, text.trim().to_string())
            }
            "feature" => ("action", actor, format!("feature started: {}", s("title"))),
            other => ("action", actor, other.to_string()),
        },
        other => ("action", actor, other.to_string()),
    })
}

/// What people and agents cost: the rates in the settings.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rates {
    /// What one person costs for a day, in €.
    pub people_eur_per_day: f64,
    /// Hours in that day.
    pub hours_per_day: f64,
    /// € for one US dollar: model prices and the build job's cost are in dollars.
    pub usd_to_eur: f64,
}

impl Default for Rates {
    fn default() -> Self {
        Rates {
            people_eur_per_day: 1000.0,
            hours_per_day: 8.0,
            usd_to_eur: 0.86,
        }
    }
}

impl Rates {
    /// What one person costs for an hour, in €.
    pub fn eur_per_hour(&self) -> f64 {
        if self.hours_per_day > 0.0 {
            self.people_eur_per_day / self.hours_per_day
        } else {
            0.0
        }
    }

    pub fn eur(&self, usd: f64) -> f64 {
        usd * self.usd_to_eur
    }
}

/// Model prices in US dollars per million tokens: `(model, input, output)`.
const PRICES: [(&str, f64, f64); 3] = [
    ("claude-haiku-5-5", 0.10, 0.50),
    ("claude-sonnet-5-5", 2.0, 10.0),
    ("claude-opus-5-5", 4.0, 20.0),
];

/// The price we charge a model we do not know: Sonnet's.
const UNKNOWN_PRICE: (f64, f64) = (2.0, 10.0);

/// A model id in one spelling: `anthropic/claude-haiku-5.5` (OpenRouter) and
/// `claude-haiku-5-5` (the SDK) are both `claude-haiku-5-5`.
pub fn normalise_model(model: &str) -> String {
    let m = model.trim().to_lowercase();
    m.rsplit('/').next().unwrap_or("").replace('.', "-")
}

/// A model's price in US dollars per million tokens, `(input, output)`, and
/// whether it is a guess (an unknown or missing model is priced as Sonnet).
pub fn price(model: Option<&str>) -> ((f64, f64), bool) {
    let m = model.map(normalise_model).unwrap_or_default();
    // A dated id (`claude-opus-5-5-20261001`) is the same model.
    PRICES
        .iter()
        .find(|(id, _, _)| m == *id || m.strip_prefix(id).is_some_and(|rest| rest.starts_with('-')))
        .map_or((UNKNOWN_PRICE, true), |&(_, i, o)| ((i, o), false))
}

/// What one agent run cost in US dollars, and whether that is a guess. The
/// build job reports its own cost (`costUsd`): that is used when it is there;
/// else the tokens times the model's price.
pub fn run_usd(data: &Value) -> (f64, bool) {
    if let Some(usd) = data["costUsd"].as_f64().filter(|c| *c > 0.0) {
        return (usd, false);
    }
    let ((pin, pout), guess) = price(data["model"].as_str());
    let (prompt, completion) = (data["prompt"].as_u64(), data["completion"].as_u64());
    match (prompt, completion) {
        (None, None) => {
            // Older lines have only the total: price it all as input.
            let total = data["tokens"].as_u64().unwrap_or(0);
            (total as f64 * pin / 1e6, guess || total > 0)
        }
        (p, c) => ((p.unwrap_or(0) as f64 * pin + c.unwrap_or(0) as f64 * pout) / 1e6, guess),
    }
}

fn cents(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[derive(Default)]
struct Floor {
    entered: Option<u64>,
    left: Option<u64>,
    laps: u32,
    /// How long the room was on this feature and floor, in ms, over all laps.
    room_ms: u64,
    human_seconds: f64,
    agent_tokens: u64,
    agent_ms: u64,
    agent_usd: f64,
    /// Some agent cost is a guess (a model without a known price).
    estimated: bool,
    people: Vec<String>,
    agents: Vec<String>,
}

impl Floor {
    /// What the people cost: everyone who spoke here, for all the time the
    /// room was here.
    fn people_eur(&self, rates: &Rates) -> f64 {
        self.room_ms as f64 / 3_600_000.0 * self.people.len() as f64 * rates.eur_per_hour()
    }
}

fn add_name(list: &mut Vec<String>, name: &str) {
    if !name.is_empty() && name != "Unknown" && !name.starts_with("proxy:") && !list.iter().any(|x| x == name) {
        list.push(name.to_string());
    }
}

/// Per floor, what happened on a feature, and its events when `events` is set.
struct Collected {
    floors: BTreeMap<Level, Floor>,
    events: Vec<(u64, Value)>,
    first: Option<u64>,
    end: u64,
}

fn collect(feature: u32, logs: &[LogLine], transcript: &[Segment], open: bool, now: u64, with_events: bool) -> Collected {
    let tl = timeline(logs);
    let mine: Vec<&LogLine> = {
        let mut v: Vec<&LogLine> = logs.iter().filter(|l| l.feature == feature).collect();
        v.sort_by_key(|l| l.t);
        v
    };
    let mut floors: BTreeMap<Level, Floor> = BTreeMap::new();
    // Visits: each time the feature's floor changes, a new lap of that floor.
    let mut here: Option<(Level, u64)> = None;
    let mut last_t = 0;
    for &(t, _, level) in tl.iter().filter(|p| p.1 == feature) {
        last_t = last_t.max(t);
        let Some(level) = level else { continue };
        if here.map(|h| h.0) != Some(level) {
            if let Some((prev, _)) = here {
                floors.entry(prev).or_default().left = Some(t);
            }
            let fl = floors.entry(level).or_default();
            fl.entered.get_or_insert(t);
            fl.laps += 1;
            here = Some((level, t));
        }
    }
    // Still on the floor it is on: it has not left it.
    if let Some((level, _)) = here {
        if let Some(fl) = floors.get_mut(&level) {
            fl.left = None;
        }
    }
    // Room time: from each line where the room was on this feature and floor
    // to the next line anywhere (the room may move to another feature); the
    // last stretch runs to now while the feature is open. Quiet stretches
    // (nothing logged, nobody spoke) count for at most `IDLE_MS`: the room
    // went home.
    let mut beats: Vec<u64> = tl.iter().map(|p| p.0).chain(transcript.iter().map(|s| s.at)).collect();
    beats.sort_unstable();
    for (i, &(t, f, level)) in tl.iter().enumerate() {
        let (true, Some(level)) = (f == feature, level) else { continue };
        let until = match tl.get(i + 1) {
            Some(next) => next.0,
            None if open => now.max(t),
            None => t,
        };
        floors.entry(level).or_default().room_ms += active_ms(&beats, t, until);
    }
    let mut events: Vec<(u64, Value)> = vec![];
    for l in &mine {
        last_t = last_t.max(l.t);
        let floor = if l.kind == "move" {
            serde_json::from_value(l.data["to"].clone()).ok()
        } else {
            l.level
        };
        if l.kind == "agent" {
            if let Some(lv) = l.level {
                let fl = floors.entry(lv).or_default();
                fl.agent_tokens += l.data["tokens"].as_u64().unwrap_or(0);
                fl.agent_ms += l.data["ms"].as_u64().unwrap_or(0);
                let (usd, guess) = run_usd(&l.data);
                fl.agent_usd += usd;
                fl.estimated |= guess;
                add_name(&mut fl.agents, l.data["actor"].as_str().unwrap_or(""));
            }
        }
        if !with_events {
            continue;
        }
        let Some((kind, actor, text)) = describe(l) else { continue };
        let mut e = json!({"t": crate::state::iso(l.t), "actor": actor, "kind": kind, "floor": floor, "text": short(&text, 160)});
        if let Some(ms) = l.data["ms"].as_u64() {
            e["ms"] = json!(ms);
        }
        if let Some(tok) = l.data["tokens"].as_u64() {
            e["tokens"] = json!(tok);
        }
        events.push((l.t, e));
    }
    for seg in transcript.iter().filter(|s| s.source != crate::state::SPECULOS) {
        let Some((f, level)) = at(&tl, seg.at) else { continue };
        if f != feature {
            continue;
        }
        last_t = last_t.max(seg.at);
        let mut e = with_events.then(
            || json!({"t": crate::state::iso(seg.at), "actor": seg.speaker, "kind": "turn", "floor": level, "text": short(&seg.text, 160)}),
        );
        if let Some(lv) = level {
            let fl = floors.entry(lv).or_default();
            if human(seg) {
                let secs = speaking_seconds(seg);
                fl.human_seconds += secs;
                add_name(&mut fl.people, &seg.speaker);
                if let Some(e) = e.as_mut() {
                    e["ms"] = json!((secs * 1000.0).round() as u64);
                }
            } else {
                add_name(&mut fl.agents, &seg.speaker);
            }
        }
        if let Some(e) = e {
            events.push((seg.at, e));
        }
    }
    events.sort_by_key(|e| e.0);
    let first = tl.iter().find(|p| p.1 == feature).map(|p| p.0).or(mine.first().map(|l| l.t));
    let end = if open { now } else { last_t };
    Collected {
        floors,
        events,
        first,
        end,
    }
}

/// What a feature cost so far, in €: `{people, agents, total, estimated}`.
fn spend_json(floors: &BTreeMap<Level, Floor>, rates: &Rates) -> Value {
    let people: f64 = floors.values().map(|f| f.people_eur(rates)).sum();
    let agents: f64 = rates.eur(floors.values().map(|f| f.agent_usd).sum());
    json!({
        "people": cents(people),
        "agents": cents(agents),
        "total": cents(people + agents),
        "estimated": floors.values().any(|f| f.estimated),
    })
}

/// What a feature cost so far, in € (see [`activity`]), without its events:
/// light enough for every card on Home.
pub fn spend(feature: u32, logs: &[LogLine], transcript: &[Segment], open: bool, now: u64, rates: &Rates) -> Value {
    spend_json(&collect(feature, logs, transcript, open, now, false).floors, rates)
}

/// The activity of one feature. `logs` holds the log lines of every feature
/// (to tell when the room was elsewhere), `transcript` every turn, `open`
/// whether the feature is still being worked on, `now` the time in ms.
///
/// Spend, in €: people cost the hours the room was on a floor (a quiet
/// stretch counts for at most [`IDLE_MS`]) times the people who spoke there
/// times the hourly rate; agents cost their tokens
/// times their model's price (or the cost the build job reports), in dollars
/// turned into €.
pub fn activity(feature: u32, logs: &[LogLine], transcript: &[Segment], open: bool, now: u64, rates: &Rates) -> Value {
    let Collected {
        floors,
        events,
        first,
        end,
    } = collect(feature, logs, transcript, open, now, true);
    let keep = events.len().saturating_sub(2000);
    let floors_json: Vec<Value> = floors
        .iter()
        .map(|(l, fl)| {
            json!({
                "floor": l,
                "entered": fl.entered.map(crate::state::iso),
                "left": fl.left.map(crate::state::iso),
                "laps": fl.laps,
                "roomSeconds": fl.room_ms / 1000,
                "humanSeconds": round1(fl.human_seconds),
                "agentTokens": fl.agent_tokens,
                "agentMs": fl.agent_ms,
                "people": fl.people,
                "agents": fl.agents,
                "peopleEur": cents(fl.people_eur(rates)),
                "agentEur": cents(rates.eur(fl.agent_usd)),
                "estimated": fl.estimated,
            })
        })
        .collect();
    let spend = spend_json(&floors, rates);
    json!({
        "feature": feature,
        "events": events.into_iter().skip(keep).map(|e| e.1).collect::<Vec<_>>(),
        "floors": floors_json,
        "totals": {
            "humanSeconds": round1(floors.values().map(|f| f.human_seconds).sum()),
            "agentTokens": floors.values().map(|f| f.agent_tokens).sum::<u64>(),
            "agentMs": floors.values().map(|f| f.agent_ms).sum::<u64>(),
            // Times the feature came back to a floor it had left.
            "laps": floors.values().map(|f| f.laps.saturating_sub(1)).sum::<u32>(),
            "elapsedSeconds": first.map_or(0, |s| end.saturating_sub(s) / 1000),
            "roomSeconds": floors.values().map(|f| f.room_ms).sum::<u64>() / 1000,
            "peopleEur": spend["people"],
            "agentEur": spend["agents"],
            "eur": spend["total"],
            "estimated": spend["estimated"],
        },
        "rates": rates,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(feature: u32, t: u64, kind: &str, level: &str, data: Value) -> LogLine {
        LogLine::parse(
            feature,
            &json!({"t": t, "kind": kind, "level": level, "data": data}).to_string(),
            |_| 0,
        )
        .unwrap()
    }

    fn seg(source: &str, speaker: &str, text: &str, at: u64) -> Segment {
        serde_json::from_value(json!({"source": source, "speaker": speaker, "text": text, "at": at})).unwrap()
    }

    #[test]
    fn turns_tokens_and_laps_land_on_the_floor_the_room_was_on() {
        let s = 1_000;
        let logs = vec![
            line(1, s, "action", "idea", json!({"do": "feature", "title": "HubSpot link"})),
            line(
                1,
                10 * s,
                "agent",
                "idea",
                json!({"actor": "Moderator", "ms": 700, "tokens": 1500, "note": "moderated"}),
            ),
            line(1, 20 * s, "move", "idea", json!({"from": "idea", "to": "domain"})),
            // Another feature in between: what is said then is not feature 1's.
            line(1, 30 * s, "action", "domain", json!({"do": "switch", "feature": 2})),
            line(2, 30 * s, "move", "context", json!({"from": "idea", "to": "context"})),
            line(2, 40 * s, "action", "context", json!({"do": "switch", "feature": 1})),
            line(1, 50 * s, "move", "domain", json!({"from": "domain", "to": "idea"})),
            line(
                1,
                55 * s,
                "promote",
                "idea",
                json!({"do": "suggest", "number": 8, "why": "binds all", "actor": "Rules guard"}),
            ),
            line(1, 56 * s, "action", "idea", json!({"do": "promote", "number": 8})),
            line(
                1,
                57 * s,
                "promote",
                "idea",
                json!({"do": "promote", "number": 8, "actor": "Jonny"}),
            ),
        ];
        let transcript = vec![
            seg("mic", "Jonny", "one two three four five", 5 * s), // 2 s on idea
            seg("agent:moderator", "Moderator", "Owner?", 6 * s),
            seg("mic", "Ana", "ten words here ten words here ten words here ok", 25 * s), // domain
            seg("mic", "Jan", "not this feature", 35 * s),
            seg("mic", "Jonny", "back up", 52 * s), // idea again
            seg(crate::state::SPECULOS, "SpeculOS", "Up to the idea level.", 53 * s),
        ];
        let v = activity(1, &logs, &transcript, false, 100 * s, &Rates::default());
        let floor = |name: &str| v["floors"].as_array().unwrap().iter().find(|f| f["floor"] == name).unwrap().clone();
        let idea = floor("idea");
        assert_eq!(idea["laps"], 2);
        assert_eq!(idea["humanSeconds"], 2.8);
        assert_eq!(idea["agentTokens"], 1500);
        assert_eq!(idea["people"], json!(["Jonny"]));
        assert_eq!(idea["agents"], json!(["Moderator"]));
        assert!(idea["left"].is_null(), "the feature is still on the idea floor");
        let domain = floor("domain");
        assert_eq!((domain["laps"].as_u64(), domain["humanSeconds"].as_f64()), (Some(1), Some(4.0)));
        assert_eq!(domain["left"], crate::state::iso(50 * s));
        assert_eq!(v["totals"]["laps"], 1);
        assert_eq!(v["totals"]["agentTokens"], 1500);
        assert_eq!(v["totals"]["elapsedSeconds"], 56);
        let events = v["events"].as_array().unwrap();
        assert!(!events.iter().any(|e| e["text"] == "not this feature"));
        assert!(!events.iter().any(|e| e["actor"] == "SpeculOS"));
        let kinds: Vec<&str> = events.iter().map(|e| e["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds.iter().filter(|k| **k == "promote").count(), 2, "{kinds:?}");
        let run = events.iter().find(|e| e["kind"] == "agent").unwrap();
        assert_eq!((run["ms"].as_u64(), run["tokens"].as_u64()), (Some(700), Some(1500)));
        assert!(events.iter().any(|e| e["kind"] == "move" && e["text"] == "idea → domain"));
    }

    #[test]
    fn timed_turns_use_their_timing() {
        let mut s = seg("mic", "Jonny", "a b c d e f g h i j", 0);
        assert!((speaking_seconds(&s) - 4.0).abs() < 1e-9);
        s.start = Some(1.0);
        s.end = Some(2.5);
        assert!((speaking_seconds(&s) - 1.5).abs() < 1e-9);
    }

    const MIN: u64 = 60_000;

    #[test]
    fn people_cost_the_time_in_the_room_not_the_time_they_spoke() {
        let t0 = 1_700_000_000_000;
        let logs = vec![
            line(1, t0, "action", "idea", json!({"do": "feature", "title": "HubSpot link"})),
            line(1, t0 + 30 * MIN, "move", "idea", json!({"from": "idea", "to": "context"})),
        ];
        let mut transcript: Vec<Segment> = (1..6)
            .map(|k| seg("mic", "Jonny", "who has this problem", t0 + k * 5 * MIN))
            .collect();
        transcript.extend([
            seg("mic", "Ana", "the data stewards", t0 + 2 * MIN),
            // Cats and agents are not people.
            seg("agent:cat", "Jan's cat", "Jan would say no", t0 + 3 * MIN),
            seg("mic", "proxy:Jan", "Jan would say yes", t0 + 4 * MIN),
        ]);
        transcript.sort_by_key(|s| s.at);
        let v = activity(1, &logs, &transcript, false, t0 + 90 * MIN, &Rates::default());
        let idea = &v["floors"][0];
        assert_eq!(idea["floor"], "idea");
        assert_eq!(idea["people"], json!(["Ana", "Jonny"]));
        assert_eq!(idea["roomSeconds"], 1800);
        // 2 people × ½ hour × €125.
        assert_eq!(idea["peopleEur"], 125.0);
        assert_eq!(v["totals"]["peopleEur"], 125.0);
        // The feature is closed: no time runs on the Context floor, where nobody spoke.
        assert_eq!(v["floors"][1]["peopleEur"], 0.0);
        assert_eq!(
            spend(1, &logs, &transcript, false, t0 + 90 * MIN, &Rates::default())["total"],
            125.0
        );
    }

    #[test]
    fn room_time_stops_while_the_room_is_on_another_feature_and_runs_to_now_while_open() {
        let t0 = 1_700_000_000_000;
        let logs = vec![
            line(1, t0, "action", "idea", json!({"do": "feature", "title": "A"})),
            line(1, t0 + 12 * MIN, "action", "idea", json!({"do": "switch", "feature": 2})),
            line(2, t0 + 12 * MIN, "action", "idea", json!({"do": "feature", "title": "B"})),
            line(2, t0 + 40 * MIN, "action", "idea", json!({"do": "switch", "feature": 1})),
        ];
        let transcript = vec![
            seg("mic", "Jonny", "hello", t0 + MIN),
            seg("mic", "Jonny", "still here", t0 + 50 * MIN),
        ];
        let v = activity(1, &logs, &transcript, true, t0 + 52 * MIN, &Rates::default());
        // 12 minutes, then 12 more after coming back: 24 minutes, one person.
        assert_eq!(v["floors"][0]["roomSeconds"], 24 * 60);
        assert_eq!(v["totals"]["peopleEur"], 50.0);
        // Hours later, nobody said anything since: only the first quiet quarter counts.
        let v = activity(1, &logs, &transcript, true, t0 + 600 * MIN, &Rates::default());
        assert_eq!(v["floors"][0]["roomSeconds"], (12 + 10 + 15) * 60);
    }

    #[test]
    fn quiet_stretches_count_for_at_most_a_quarter_of_an_hour() {
        let beats = [10 * MIN, 50 * MIN];
        // 0→10, 10→50 capped at 15, 50→60.
        assert_eq!(active_ms(&beats, 0, 60 * MIN), (10 + 15 + 10) * MIN);
        assert_eq!(active_ms(&beats, 20 * MIN, 30 * MIN), 10 * MIN);
        assert_eq!(active_ms(&beats, 5, 5), 0);
    }

    #[test]
    fn model_ids_are_normalised_and_unknown_models_priced_as_sonnet() {
        assert_eq!(normalise_model("anthropic/claude-haiku-5.5"), "claude-haiku-5-5");
        assert_eq!(price(Some("anthropic/claude-haiku-5.5")), price(Some("claude-haiku-5-5")));
        assert_eq!(price(Some("claude-haiku-5-5")), ((0.10, 0.50), false));
        assert_eq!(price(Some("anthropic/claude-sonnet-5.5")), ((2.0, 10.0), false));
        assert_eq!(price(Some("claude-opus-5-5")), ((4.0, 20.0), false));
        assert_eq!(price(Some("claude-opus-5-5-20261001")), ((4.0, 20.0), false));
        assert_eq!(price(Some("qwen2.5:7b")), ((2.0, 10.0), true));
        assert_eq!(price(None), ((2.0, 10.0), true));
        let usd = |d: Value| run_usd(&d);
        let (opus, guess) = usd(json!({"model": "claude-opus-5-5", "prompt": 1_000_000, "completion": 1_000_000}));
        assert!((opus - 24.0).abs() < 1e-9 && !guess);
        let (haiku, _) = usd(json!({"model": "anthropic/claude-haiku-5.5", "prompt": 2_000_000, "completion": 200_000}));
        assert!((haiku - 0.3).abs() < 1e-9);
        let (unknown, guess) = usd(json!({"model": "mystery-1", "prompt": 1_000_000, "completion": 0}));
        assert!((unknown - 2.0).abs() < 1e-9 && guess);
    }

    #[test]
    fn the_build_jobs_own_cost_wins_over_its_tokens() {
        let (c, guess) = run_usd(&json!({"model": "claude-opus-5-5", "prompt": 1_000_000, "completion": 1_000_000, "costUsd": 1.5}));
        assert!((c - 1.5).abs() < 1e-9 && !guess);
        // No cost reported (a failed run): the tokens are priced.
        let (c, _) = run_usd(&json!({"model": "claude-opus-5-5", "prompt": 1_000_000, "completion": 0, "costUsd": 0}));
        assert!((c - 4.0).abs() < 1e-9);
    }

    #[test]
    fn dollars_turn_into_euros_at_the_settings_rate() {
        let rates = Rates::default();
        assert!((rates.eur(100.0) - 86.0).abs() < 1e-9);
        assert!((rates.eur_per_hour() - 125.0).abs() < 1e-9);
        let t0 = 1_700_000_000_000;
        let logs = vec![
            line(1, t0, "action", "code", json!({"do": "feature", "title": "A"})),
            line(
                1,
                t0 + 1,
                "agent",
                "code",
                json!({"actor": "Implementer", "model": "claude-opus-5-5", "prompt": 10, "completion": 10, "tokens": 20, "costUsd": 10.0}),
            ),
            line(
                1,
                t0 + 2,
                "agent",
                "code",
                json!({"actor": "Moderator", "model": "anthropic/claude-haiku-5.5", "prompt": 1_000_000, "completion": 1_000_000, "tokens": 2_000_000}),
            ),
        ];
        let v = activity(1, &logs, &[], false, t0 + 2, &rates);
        // ($10 + $0.60) × 0.86.
        assert_eq!(v["totals"]["agentEur"], 9.12);
        assert_eq!(v["totals"]["eur"], 9.12);
        assert_eq!(v["totals"]["estimated"], false);
        let half = Rates { usd_to_eur: 0.5, ..rates };
        assert_eq!(activity(1, &logs, &[], false, t0 + 2, &half)["floors"][0]["agentEur"], 5.3);
    }
}
