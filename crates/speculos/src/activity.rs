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
                let (sign, item) = if d["add"].is_string() {
                    ("+", s("add"))
                } else {
                    ("−", s("remove"))
                };
                ("spec", actor, format!("{} {sign} {item}", s("section")))
            }
            "feature" => ("action", actor, format!("feature started: {}", s("title"))),
            other => ("action", actor, other.to_string()),
        },
        other => ("action", actor, other.to_string()),
    })
}

#[derive(Default)]
struct Floor {
    entered: Option<u64>,
    left: Option<u64>,
    laps: u32,
    human_seconds: f64,
    agent_tokens: u64,
    agent_ms: u64,
    people: Vec<String>,
    agents: Vec<String>,
}

fn add_name(list: &mut Vec<String>, name: &str) {
    if !name.is_empty() && name != "Unknown" && !list.iter().any(|x| x == name) {
        list.push(name.to_string());
    }
}

/// The activity of one feature. `logs` holds the log lines of every feature
/// (to tell when the room was elsewhere), `transcript` every turn, `open`
/// whether the feature is still being worked on, `now` the time in ms.
pub fn activity(feature: u32, logs: &[LogLine], transcript: &[Segment], open: bool, now: u64) -> Value {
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
                add_name(&mut fl.agents, l.data["actor"].as_str().unwrap_or(""));
            }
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
        let mut e =
            json!({"t": crate::state::iso(seg.at), "actor": seg.speaker, "kind": "turn", "floor": level, "text": short(&seg.text, 160)});
        if let Some(lv) = level {
            let fl = floors.entry(lv).or_default();
            if human(seg) {
                let secs = speaking_seconds(seg);
                fl.human_seconds += secs;
                add_name(&mut fl.people, &seg.speaker);
                e["ms"] = json!((secs * 1000.0).round() as u64);
            } else {
                add_name(&mut fl.agents, &seg.speaker);
            }
        }
        events.push((seg.at, e));
    }
    events.sort_by_key(|e| e.0);
    let keep = events.len().saturating_sub(2000);
    let first = tl.iter().find(|p| p.1 == feature).map(|p| p.0).or(mine.first().map(|l| l.t));
    let end = if open { now } else { last_t };
    let floors_json: Vec<Value> = floors
        .iter()
        .map(|(l, fl)| {
            json!({
                "floor": l,
                "entered": fl.entered.map(crate::state::iso),
                "left": fl.left.map(crate::state::iso),
                "laps": fl.laps,
                "humanSeconds": round1(fl.human_seconds),
                "agentTokens": fl.agent_tokens,
                "agentMs": fl.agent_ms,
                "people": fl.people,
                "agents": fl.agents,
            })
        })
        .collect();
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
        },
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
        let v = activity(1, &logs, &transcript, false, 100 * s);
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
}
