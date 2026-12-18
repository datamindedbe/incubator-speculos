//! A feature's proposed architecture (its change set on top of the shared
//! model) and its rule checks (the rules guard's latest verdict per ADR).
//!
//! While the room works on a feature on a floor where architecture is
//! designed, every model operation (voice, agents, `/api/ops`, the CLI) is
//! recorded in `features/<feature>/architecture.ops.json` instead of changing
//! the shared model. Merging the feature applies it; conflicts are reported.
//!
//! A child of `state`, so it works on the session directly.

use super::{now_stamp, records_dir, OpsError, OpsResult, Session};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use speculos_core::decision::{Level, Scope};
use speculos_core::overlay::{self, Conflict, Entry};
use speculos_core::{diff, ops, Model, Op};
use std::path::PathBuf;

/// The change set of a feature, in its folder.
pub const OPS_FILE: &str = "architecture.ops.json";
/// The rules guard's latest verdict per ADR, in the feature's folder.
pub const RULES_FILE: &str = "rules.json";

/// Where model operations go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Target {
    /// The room's feature when it designs architecture, else the shared model.
    #[default]
    Auto,
    /// The shared model, always.
    Main,
    /// This feature's change set.
    Feature(u32),
}

impl Target {
    /// `main`, `auto` (or empty), `feature:3` or `3`.
    pub fn parse(s: &str) -> Option<Target> {
        let s = s.trim().to_ascii_lowercase();
        match s.as_str() {
            "" | "auto" => Some(Target::Auto),
            "main" | "shared" => Some(Target::Main),
            _ => s.trim_start_matches("feature:").parse().ok().map(Target::Feature),
        }
    }
}

/// What undo and redo bring back: the shared model, a change set, or both.
#[derive(Debug, Clone)]
pub(super) struct Snap {
    pub main: Option<Model>,
    pub overlay: Option<(u32, Vec<Entry>)>,
}

/// A rule's state on a feature, as the rules guard last said it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleStatus {
    Ok,
    Broken,
    Applies,
}

/// The latest verdict on one ADR for one feature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleCheck {
    pub adr: u32,
    pub status: RuleStatus,
    #[serde(default)]
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<Level>,
    /// When the status became what it is, `YYYY-MM-DD HH:MM` UTC.
    pub since: String,
    /// When the guard last said it.
    pub at: String,
}

/// The `rules` of a rules guard reply: `[{"adr": 4, "status": "ok|broken|applies", "why": "..."}]`.
/// `adr` may also be written `"ADR-4"` or `"0004"`; unreadable lines are skipped.
pub fn parse_rules(v: &Value) -> Vec<(u32, RuleStatus, String)> {
    v["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let adr = r["adr"].as_u64().map(|n| n as u32).or_else(|| {
                r["adr"]
                    .as_str()
                    .map(|s| s.chars().filter(char::is_ascii_digit).collect::<String>())
                    .and_then(|d| d.parse().ok())
            })?;
            let status = serde_json::from_value(json!(r["status"].as_str()?.trim().to_ascii_lowercase())).ok()?;
            Some((adr, status, r["why"].as_str().unwrap_or_default().trim().to_string()))
        })
        .collect()
}

fn count(d: &diff::Diff, f: fn(&diff::Section) -> usize) -> usize {
    [&d.elements, &d.relationships, &d.flows, &d.contexts, &d.context_map, &d.terms]
        .into_iter()
        .map(f)
        .sum()
}

impl Session {
    fn folder_of(&self, number: u32) -> Option<PathBuf> {
        let f = self.features.iter().find(|f| f.number == number)?;
        Some(records_dir(&self.file, "features").join(f.folder()))
    }

    /// A feature's change set, oldest first; empty when it has none.
    pub fn overlay_entries(&self, number: u32) -> Vec<Entry> {
        self.folder_of(number)
            .and_then(|d| std::fs::read_to_string(d.join(OPS_FILE)).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Writes a change set; an empty one removes the file.
    fn write_overlay(&self, number: u32, entries: &[Entry]) -> Result<(), String> {
        let dir = self.folder_of(number).ok_or("unknown feature")?;
        let file = dir.join(OPS_FILE);
        if entries.is_empty() {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let text = serde_json::to_string_pretty(entries).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(&file, text + "\n"))
            .map_err(|e| format!("cannot write {}: {e}", file.display()))
    }

    /// The feature whose change set takes the room's operations: the open
    /// feature, while the room is on a floor that designs architecture.
    pub fn overlay_target(&self) -> Option<u32> {
        let level = self.level()?;
        let designs = matches!(level, Level::Context | Level::Container | Level::Component | Level::Code);
        (designs && self.floor_on(level)).then(|| self.feature().map(|f| f.number))?
    }

    /// The shared model with a feature's change set on top, and its conflicts.
    pub fn effective(&self, number: u32) -> (Model, Vec<Conflict>) {
        overlay::replay(&self.model, &self.overlay_entries(number))
    }

    /// The model the room works on: with its feature's proposed changes when
    /// it designs architecture, else the shared model.
    pub fn working_model(&self) -> Model {
        match self.overlay_target() {
            Some(n) => self.effective(n).0,
            None => self.model.clone(),
        }
    }

    /// Where operations sent to `target` go: `None` for the shared model.
    pub fn resolve_target(&self, target: Target) -> Option<u32> {
        match target {
            Target::Auto => self.overlay_target(),
            Target::Main => None,
            Target::Feature(n) => Some(n),
        }
    }

    /// Records operations in a feature's change set, checked against the
    /// model with the change set so far.
    pub(super) fn apply_overlay(&mut self, number: u32, ops_: &[Op], source: &str) -> Result<OpsResult, OpsError> {
        if !self.features.iter().any(|f| f.number == number) {
            return Err(OpsError {
                error: format!("no feature {number}"),
                index: None,
            });
        }
        let before = self.overlay_entries(number);
        let (mut m, _) = overlay::replay(&self.model, &before);
        let (floor, when) = (self.level(), now_stamp());
        let mut entries = before.clone();
        let mut described = vec![];
        for (i, op) in ops_.iter().enumerate() {
            let change = ops::apply_op(&mut m, op).map_err(|e| OpsError {
                error: e.to_string(),
                index: Some(i),
            })?;
            described.push(change.describe(&m));
            entries.push(Entry {
                op: overlay::pin(op, &change),
                who: source.to_string(),
                when: when.clone(),
                floor,
            });
        }
        self.write_overlay(number, &entries)
            .map_err(|error| OpsError { error, index: None })?;
        self.push_undo(super::overlay::Snap {
            main: None,
            overlay: Some((number, before)),
        });
        if let Some(f) = self.features.iter().find(|f| f.number == number).cloned() {
            self.log_event(&f, "architecture", json!({"by": source, "changes": described}));
        }
        let changes: Vec<String> = described.iter().map(|c| format!("proposed for feature {number:04}: {c}")).collect();
        self.version += 1;
        self.send(self.model_message(source, &changes));
        self.send(json!({"type": "features", "features": self.features_json()}));
        Ok(OpsResult {
            version: self.version,
            changes: described,
            feature: Some(number),
        })
    }

    pub(super) fn push_undo(&mut self, snap: Snap) {
        self.undo.push(snap);
        if self.undo.len() > super::UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Puts back what a snapshot holds; returns what was there, for the
    /// other stack.
    pub(super) fn restore(&mut self, snap: Snap, source: &str) -> anyhow::Result<Snap> {
        let mut back = Snap { main: None, overlay: None };
        if let Some((n, entries)) = snap.overlay {
            back.overlay = Some((n, self.overlay_entries(n)));
            self.write_overlay(n, &entries).map_err(anyhow::Error::msg)?;
        }
        if let Some(m) = snap.main {
            back.main = Some(std::mem::replace(&mut self.model, m));
            self.persist_and_broadcast(source, &[source.into()])?;
        } else {
            self.version += 1;
            self.send(self.model_message(source, &[source.into()]));
        }
        if back.overlay.is_some() {
            self.send(json!({"type": "features", "features": self.features_json()}));
        }
        Ok(back)
    }

    /// Applies a feature's change set to the shared model and clears it.
    /// Operations that no longer apply stay in the change set and are
    /// reported: `{feature, applied, conflicts: [{index, op, error}]}`.
    pub fn merge_architecture(&mut self, number: u32) -> Result<Value, String> {
        let entries = self.overlay_entries(number);
        if self.folder_of(number).is_none() {
            return Err(format!("no feature {number}"));
        }
        if entries.is_empty() {
            return Ok(json!({"feature": number, "applied": 0, "conflicts": []}));
        }
        let (next, conflicts) = overlay::replay(&self.model, &entries);
        let kept: Vec<Entry> = conflicts.iter().map(|c| entries[c.index].clone()).collect();
        let applied = entries.len() - kept.len();
        self.write_overlay(number, &kept)?;
        let prev = std::mem::replace(&mut self.model, next);
        let changes = vec![format!("merged the architecture of feature {number:04}: {applied} change(s)")];
        if let Err(e) = self.persist_and_broadcast("merge", &changes) {
            self.model = prev;
            let _ = self.write_overlay(number, &entries);
            return Err(e.to_string());
        }
        self.push_undo(Snap {
            main: Some(prev),
            overlay: Some((number, entries)),
        });
        let report = json!({"feature": number, "applied": applied, "conflicts": conflicts});
        if let Some(f) = self.features.iter().find(|f| f.number == number).cloned() {
            self.log_event(&f, "architecture.merge", report.clone());
        }
        self.say(&if conflicts.is_empty() {
            format!("Merged the architecture of feature {number:04} into the shared model ({applied} change(s)).")
        } else {
            format!(
                "Merged {applied} change(s) of feature {number:04}; {} could not be applied and stay proposed: {}",
                conflicts.len(),
                conflicts
                    .iter()
                    .map(|c| format!("{} ({})", c.op, c.error))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        self.send(json!({"type": "features", "features": self.features_json()}));
        Ok(report)
    }

    /// Drops a feature's change set.
    pub fn discard_architecture(&mut self, number: u32) -> Result<(), String> {
        let entries = self.overlay_entries(number);
        if self.folder_of(number).is_none() {
            return Err(format!("no feature {number}"));
        }
        if entries.is_empty() {
            return Ok(());
        }
        self.write_overlay(number, &[])?;
        self.push_undo(Snap {
            main: None,
            overlay: Some((number, entries)),
        });
        if let Some(f) = self.features.iter().find(|f| f.number == number).cloned() {
            self.log_event(&f, "architecture.discard", json!({}));
        }
        self.version += 1;
        self.send(self.model_message("discard", &[format!("discarded the architecture of feature {number:04}")]));
        self.send(json!({"type": "features", "features": self.features_json()}));
        self.say(&format!("Discarded the proposed architecture of feature {number:04}."));
        Ok(())
    }

    /// The room's feature's change set for the model message, or `null`:
    /// `{feature, active, ops, changes, conflicts, diff, model}`.
    pub fn overlay_json(&self) -> Value {
        let active = self.overlay_target();
        let Some(n) = active.or_else(|| self.feature().map(|f| f.number)) else {
            return Value::Null;
        };
        let entries = self.overlay_entries(n);
        if entries.is_empty() && active.is_none() {
            return Value::Null;
        }
        let (m, conflicts) = overlay::replay(&self.model, &entries);
        json!({
            "feature": n,
            "active": active.is_some(),
            "ops": entries.len(),
            "changes": entries.iter().map(|e| ops::summarize(&e.op)).collect::<Vec<_>>(),
            "conflicts": conflicts,
            "diff": diff::diff(&self.model, &m),
            "model": m,
        })
    }

    /// The architecture part of a feature's Diff: the shared model against
    /// the shared model with the change set, with a line diff of the model
    /// files as they would be written.
    pub fn architecture_diff(&self, number: u32) -> Value {
        let entries = self.overlay_entries(number);
        let (m, conflicts) = overlay::replay(&self.model, &entries);
        let d = diff::diff(&self.model, &m);
        let render = |x: &Model| crate::workspace::render(&self.file, x).unwrap_or_default();
        let hunks = if entries.is_empty() {
            vec![]
        } else {
            diff::lines(&render(&self.model), &render(&m))
        };
        let (text_added, text_removed) = diff::line_counts(&hunks);
        // Only the changed lines, with three lines around each.
        let keep: Vec<bool> = (0..hunks.len())
            .map(|i| {
                let lo = i.saturating_sub(3);
                let hi = (i + 4).min(hunks.len());
                hunks[lo..hi].iter().any(|l| l.op != diff::LineOp::Same)
            })
            .collect();
        let text: Vec<&diff::Line> = hunks.iter().zip(keep).filter(|(_, k)| *k).map(|(l, _)| l).collect();
        json!({
            "since": "main",
            "ops": entries.len(),
            "added": count(&d, |x| x.added.len()),
            "removed": count(&d, |x| x.removed.len()),
            "changed": count(&d, |x| x.changed.len()),
            "diff": d,
            "conflicts": conflicts,
            "text": {"added": text_added, "removed": text_removed, "hunks": text},
        })
    }

    /// The change set in words, for agents: "Proposed architecture changes for this feature".
    pub fn overlay_room(&self, number: u32) -> String {
        let entries = self.overlay_entries(number);
        if entries.is_empty() {
            return String::new();
        }
        let (_, conflicts) = overlay::replay(&self.model, &entries);
        let mut out = format!(
            "Proposed architecture changes for this feature (not in the shared model until the feature merges; the model above includes them):\n{}\n",
            entries
                .iter()
                .map(|e| format!(
                    "- {} ({}{})",
                    ops::summarize(&e.op),
                    e.who,
                    e.floor.map(|f| format!(", {} floor", f.name())).unwrap_or_default()
                ))
                .collect::<Vec<_>>()
                .join("\n")
        );
        if !conflicts.is_empty() {
            out += &format!(
                "These no longer apply to the shared model:\n{}\n",
                conflicts
                    .iter()
                    .map(|c| format!("- {}: {}", c.op, c.error))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
        out
    }

    /// A feature's latest rule checks, by ADR.
    pub fn rule_checks(&self, number: u32) -> Vec<RuleCheck> {
        self.folder_of(number)
            .and_then(|d| std::fs::read_to_string(d.join(RULES_FILE)).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// How many ADRs a feature breaks, as the rules guard last said.
    pub fn violations(&self, number: u32) -> usize {
        self.rule_checks(number).iter().filter(|c| c.status == RuleStatus::Broken).count()
    }

    /// Keeps the rules guard's verdicts for the room's feature, the latest per
    /// ADR. `since` moves only when a rule's status changes.
    pub fn record_rules(&mut self, checks: &[(u32, RuleStatus, String)]) -> Result<(), String> {
        let n = self.feature().map(|f| f.number).ok_or("no feature")?;
        let (floor, now) = (self.level(), now_stamp());
        let mut all = self.rule_checks(n);
        let before = all.clone();
        for (adr, status, why) in checks {
            match all.iter_mut().find(|c| c.adr == *adr) {
                Some(c) => {
                    if c.status != *status {
                        c.since = now.clone();
                    }
                    c.status = *status;
                    c.why = why.clone();
                    c.floor = floor;
                    c.at = now.clone();
                }
                None => all.push(RuleCheck {
                    adr: *adr,
                    status: *status,
                    why: why.clone(),
                    floor,
                    since: now.clone(),
                    at: now.clone(),
                }),
            }
        }
        all.sort_by_key(|c| c.adr);
        let dir = self.folder_of(n).ok_or("unknown feature")?;
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join(RULES_FILE), text + "\n"))
            .map_err(|e| e.to_string())?;
        let broken = |cs: &[RuleCheck]| {
            cs.iter()
                .filter(|c| c.status == RuleStatus::Broken)
                .map(|c| c.adr)
                .collect::<Vec<_>>()
        };
        if broken(&before) != broken(&all) {
            if let Some(f) = self.features.iter().find(|f| f.number == n).cloned() {
                self.log_event(&f, "rules", json!({"broken": broken(&all)}));
            }
        }
        self.send(json!({"type": "features", "features": self.features_json()}));
        Ok(())
    }

    /// The ADRs with the features that break them:
    /// `[{adr, title, scope, status, violations: [{feature, floor, why, since}]}]`.
    pub fn rules_json(&self) -> Value {
        let checks: Vec<(u32, Vec<RuleCheck>)> = self.features.iter().map(|f| (f.number, self.rule_checks(f.number))).collect();
        let list: Vec<Value> = self
            .decisions
            .iter()
            .filter(|d| d.scope == Scope::Architecture)
            .map(|d| {
                let violations: Vec<Value> = checks
                    .iter()
                    .flat_map(|(n, cs)| {
                        cs.iter()
                            .filter(|c| c.adr == d.number && c.status == RuleStatus::Broken)
                            .map(move |c| json!({"feature": n, "floor": c.floor, "why": c.why, "since": c.since}))
                    })
                    .collect();
                json!({"adr": d.number, "title": d.title, "scope": d.scope, "status": d.status, "violations": violations})
            })
            .collect();
        json!(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::session;
    use crate::state::Action;
    use speculos_core::ops::parse_ops;

    fn ops(s: &str) -> Vec<Op> {
        parse_ops(s).unwrap()
    }

    /// A session with a system on the shared model and a feature on the container floor.
    fn on_container_floor() -> (impl Drop, Session, u32) {
        let (d, mut s) = session();
        s.apply(
            &ops(r#"[{"op":"add","kind":"system","name":"Shop"},
                     {"op":"add","kind":"container","name":"Web","in":"shop"},
                     {"op":"add","kind":"container","name":"Legacy","in":"shop"}]"#),
            "test",
        )
        .unwrap();
        let n = s.start_feature("Orders", "people want to order", None);
        s.set_view("containers:shop");
        (d, s, n)
    }

    #[test]
    fn targets_parse() {
        assert_eq!(Target::parse("main"), Some(Target::Main));
        assert_eq!(Target::parse(""), Some(Target::Auto));
        assert_eq!(Target::parse("feature:3"), Some(Target::Feature(3)));
        assert_eq!(Target::parse("bogus"), None);
    }

    #[test]
    fn ops_on_an_architecture_floor_go_to_the_feature() {
        let (_d, mut s, n) = on_container_floor();
        assert_eq!(s.overlay_target(), Some(n));
        let r = s
            .apply(&ops(r#"{"op":"add","kind":"container","name":"Orders","in":"shop"}"#), "voice:Ann")
            .unwrap();
        assert_eq!(r.feature, Some(n));
        assert!(s.model.element("orders").is_none(), "the shared model is untouched");
        assert!(crate::workspace::load(&s.file).unwrap().element("orders").is_none());
        let e = s.overlay_entries(n);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].who, "voice:Ann");
        assert_eq!(e[0].floor, Some(Level::Container));
        assert!(
            matches!(&e[0].op, Op::Add { id: Some(id), .. } if id == "orders"),
            "the id is pinned"
        );
        assert!(s.working_model().element("orders").is_some());
        assert!(s.room().contains("Proposed architecture changes for this feature"));
        assert_eq!(s.model_message("t", &[])["overlay"]["ops"], 1);

        // Explicitly on the shared model.
        let r = s
            .apply_to(&ops(r#"{"op":"add","kind":"person","name":"Clerk"}"#), "api", Target::Main)
            .unwrap();
        assert_eq!(r.feature, None);
        assert!(s.model.element("clerk").is_some());

        // On the idea floor operations go to the shared model.
        s.set_view("idea");
        assert_eq!(s.overlay_target(), None);
    }

    #[test]
    fn undo_and_redo_work_on_the_change_set() {
        let (_d, mut s, n) = on_container_floor();
        s.apply(&ops(r#"{"op":"add","kind":"container","name":"Orders","in":"shop"}"#), "t")
            .unwrap();
        s.apply(&ops(r#"{"op":"remove","target":"legacy"}"#), "t").unwrap();
        assert_eq!(s.overlay_entries(n).len(), 2);
        assert!(s.undo().unwrap());
        assert_eq!(s.overlay_entries(n).len(), 1);
        assert!(s.undo().unwrap());
        assert!(s.overlay_entries(n).is_empty());
        assert!(s.redo().unwrap());
        assert_eq!(s.overlay_entries(n).len(), 1);
        assert!(s.model.element("orders").is_none());
    }

    #[test]
    fn the_diff_compares_the_shared_model_with_the_proposal() {
        let (_d, mut s, n) = on_container_floor();
        s.apply(
            &ops(r#"[{"op":"add","kind":"container","name":"Orders","in":"shop"},
                     {"op":"update","target":"web","set":{"technology":"React"}},
                     {"op":"remove","target":"legacy"}]"#),
            "t",
        )
        .unwrap();
        let d = s.architecture_diff(n);
        assert_eq!(d["ops"], 3);
        assert_eq!(d["diff"]["elements"]["added"][0]["id"], "orders");
        assert_eq!(d["diff"]["elements"]["removed"][0]["id"], "legacy");
        assert_eq!(d["diff"]["elements"]["changed"][0]["id"], "web");
        assert!(d["text"]["added"].as_u64().unwrap() > 0, "{d}");
        assert!(d["text"]["hunks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["op"] == "add" && l["text"].as_str().unwrap().contains("Orders")));
        // Nothing proposed: an empty diff.
        s.discard_architecture(n).unwrap();
        assert_eq!(s.architecture_diff(n)["added"], 0);
    }

    #[test]
    fn merging_applies_the_proposal_and_reports_conflicts() {
        let (_d, mut s, n) = on_container_floor();
        s.apply(
            &ops(r#"[{"op":"add","kind":"container","name":"Orders","in":"shop"},
                     {"op":"update","target":"legacy","set":{"technology":"COBOL"}}]"#),
            "t",
        )
        .unwrap();
        // Meanwhile Legacy is removed from the shared model.
        s.apply_to(&ops(r#"{"op":"remove","target":"legacy"}"#), "t", Target::Main).unwrap();
        assert_eq!(s.effective(n).1.len(), 1);
        s.act(Action::MergeArchitecture { feature: Some(n) }).unwrap();
        assert!(s.model.element("orders").is_some());
        assert!(crate::workspace::load(&s.file).unwrap().element("orders").is_some());
        // The conflicting operation stays proposed.
        let left = s.overlay_entries(n);
        assert_eq!(left.len(), 1);
        assert!(matches!(&left[0].op, Op::Update { target, .. } if target == "legacy"));
        assert!(s.transcript.iter().any(|t| t.text.contains("could not be applied")));
        // Undo brings back both sides.
        s.undo().unwrap();
        assert!(s.model.element("orders").is_none());
        assert_eq!(s.overlay_entries(n).len(), 2);

        let discard: Action = serde_json::from_value(json!({"do": "architecture.discard"})).unwrap();
        assert!(matches!(discard, Action::DiscardArchitecture { feature: None }));
        s.act(discard).unwrap();
        assert!(s.overlay_entries(n).is_empty());
    }

    #[test]
    fn rules_guard_replies_are_kept_per_feature_and_adr() {
        let v = json!({"say": "", "rules": [
            {"adr": 4, "status": "broken", "why": "mails owners"},
            {"adr": "ADR-0002", "status": "OK", "why": "uses Slack"},
            {"adr": 5, "status": "maybe"},
            {"status": "ok"}
        ]});
        let parsed = parse_rules(&v);
        assert_eq!(
            parsed,
            vec![
                (4, RuleStatus::Broken, "mails owners".into()),
                (2, RuleStatus::Ok, "uses Slack".into())
            ]
        );

        let (_d, mut s, n) = on_container_floor();
        let mut adr = speculos_core::decision::Decision::new(
            4,
            speculos_core::decision::Status::Accepted,
            "2026-12-18",
            &speculos_core::decision::Draft {
                title: "Notifications go through Slack".into(),
                context: String::new(),
                decision: String::new(),
                consequences: String::new(),
                contract: String::new(),
                elements: vec![],
                supersedes: vec![],
            },
            &[],
            &[],
        );
        adr.scope = Scope::Architecture;
        s.decisions.push(adr);
        s.record_rules(&parsed).unwrap();
        assert_eq!(s.violations(n), 1);
        let since = s.rule_checks(n)[1].since.clone();
        // Still broken: `since` stays; then fixed.
        s.record_rules(&[(4, RuleStatus::Broken, "still mails".into())]).unwrap();
        assert_eq!(s.rule_checks(n)[1].since, since);
        let rules = s.rules_json();
        assert_eq!(rules[0]["adr"], 4);
        assert_eq!(rules[0]["violations"][0]["feature"], n);
        assert_eq!(rules[0]["violations"][0]["floor"], "container");
        assert_eq!(rules[0]["violations"][0]["why"], "still mails");
        assert_eq!(s.features_json()[0]["violations"], 1);
        s.record_rules(&[(4, RuleStatus::Ok, "fixed".into())]).unwrap();
        assert_eq!(s.violations(n), 0);
        assert!(s.rules_json()[0]["violations"].as_array().unwrap().is_empty());
    }
}
