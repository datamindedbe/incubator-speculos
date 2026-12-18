//! A feature's files: spec diffs (since the gate, the last commit or a
//! revision), the editable files in the feature's folder, and decision edits.
//!
//! A child of `state`, so it works on the session directly.

use super::{Session, Spec};
use serde::Deserialize;
use serde_json::{json, Value};
use speculos_core::decision::{Level, Scope, Status};
use speculos_core::diff;
use speculos_core::feature::Feature;
use std::path::{Component, Path, PathBuf};

/// Why a file could not be read or written; the server maps it to a status.
#[derive(Debug, PartialEq, Eq)]
pub enum FileError {
    /// 404: no such feature or file.
    NotFound(String),
    /// 400: a path outside the feature's folder, or not a `.md`/`.feature` file.
    Bad(String),
    /// 403: a read-only file (a gate snapshot, a session log).
    ReadOnly(String),
    /// 409: the file changed since the editor read it; `hash` is its hash now.
    Conflict { hash: String, text: String },
    /// 500.
    Io(String),
}

/// A short hash of a file's text, the `base` of an edit: FNV-1a, 64 bits, hex.
pub fn file_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Changes to a decision, all optional: `PUT /api/decisions/{number}`.
#[derive(Debug, Default, Deserialize)]
pub struct DecisionEdit {
    #[serde(default)]
    pub status: Option<Status>,
    #[serde(default)]
    pub title: Option<String>,
    /// `feature` (a DR) or `architecture` (an ADR).
    #[serde(default)]
    pub scope: Option<Scope>,
    /// Sections of the body; an empty string drops the section.
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub decision: Option<String>,
    #[serde(default)]
    pub contract: Option<String>,
    #[serde(default)]
    pub consequences: Option<String>,
    /// The whole Markdown body after the title, instead of sections.
    #[serde(default)]
    pub body: Option<String>,
    /// Who edits, for the feature's log.
    #[serde(default)]
    pub by: Option<String>,
    /// Why the scope changes, for a promotion.
    #[serde(default)]
    pub why: Option<String>,
}

/// What a file in a feature's folder is.
fn kind_of(rel: &str) -> (&'static str, Option<Level>, bool) {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let top = !rel.contains('/');
    if let Some(l) = Level::ALL.into_iter().find(|l| top && Spec::file_name(*l) == name) {
        return ("spec", Some(l), true);
    }
    if let Some(l) = Level::ALL.into_iter().find(|l| top && gate_name(*l) == name) {
        return ("gate", Some(l), false);
    }
    let lower = rel.to_ascii_lowercase();
    if ["session", "meeting", "transcript", "log"].iter().any(|w| lower.contains(w)) {
        return ("log", None, false);
    }
    if name == "decisions.md" {
        return ("decisions", None, true);
    }
    if name.ends_with(".feature") {
        return ("scenarios", None, true);
    }
    ("doc", None, true)
}

/// `02-domain.gate.md`: the spec of a floor as it passed its gate.
fn gate_name(level: Level) -> String {
    Spec::file_name(level).replace(".md", ".gate.md")
}

/// A relative path inside a feature's folder, or why not.
fn checked(rel: &str) -> Result<PathBuf, FileError> {
    let p = Path::new(rel);
    let bad = |why: &str| Err(FileError::Bad(format!("{rel}: {why}")));
    if rel.is_empty() || p.is_absolute() || rel.contains('\\') {
        return bad("give a path inside the feature's folder");
    }
    if !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return bad("no `..`, `.` or roots in the path");
    }
    if !(rel.ends_with(".md") || rel.ends_with(".feature")) {
        return bad("only .md and .feature files");
    }
    Ok(p.to_path_buf())
}

impl Session {
    fn feature_by(&self, number: u32) -> Result<Feature, FileError> {
        self.features
            .iter()
            .find(|f| f.number == number)
            .cloned()
            .ok_or_else(|| FileError::NotFound(format!("no feature {number}")))
    }

    /// Keeps the spec of a floor as it passed the gate, and logs the pass.
    pub(super) fn snapshot_gate(&self, f: &Feature, level: Level, forced: bool) {
        let dir = self.feature_dir(f);
        let text = std::fs::read_to_string(dir.join(Spec::file_name(level))).unwrap_or_default();
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(gate_name(level)), &text));
        if let Err(e) = written {
            eprintln!("features: cannot keep the {} gate of {}: {e}", level.name(), f.folder());
        }
        self.log_event(f, "gate", json!({"floor": level, "forced": forced, "file": gate_name(level)}));
    }

    /// The text a floor's spec is compared with, and what it is: `gate`,
    /// `commit` (HEAD), a revision, or `empty` when there is none.
    fn spec_base(&self, f: &Feature, level: Level, since: &str) -> (String, String) {
        let dir = self.feature_dir(f);
        let at = |rev: &str| crate::git::show(&dir.join(Spec::file_name(level)), rev).ok();
        let found = match since {
            "" | "gate" => std::fs::read_to_string(dir.join(gate_name(level))).ok(),
            "commit" => at("HEAD"),
            rev => at(rev),
        };
        match found {
            Some(t) => (t, if since.is_empty() { "gate".into() } else { since.into() }),
            None => (String::new(), "empty".into()),
        }
    }

    /// A floor's spec now against `since` (`gate`, the default; `commit`; or a
    /// git revision): `{floor, since, base, old, new, hunks: [{op, text}], added, removed}`.
    ///
    /// # Errors
    ///
    /// An unknown feature.
    pub fn spec_diff(&self, number: u32, level: Level, since: &str) -> Result<Value, FileError> {
        let f = self.feature_by(number)?;
        let (old, base) = self.spec_base(&f, level, since);
        let new = std::fs::read_to_string(self.feature_dir(&f).join(Spec::file_name(level))).unwrap_or_default();
        let hunks = diff::lines(&old, &new);
        let (added, removed) = diff::line_counts(&hunks);
        Ok(json!({
            "floor": level, "since": if since.is_empty() { "gate" } else { since }, "base": base,
            "old": old, "new": new, "hunks": hunks, "added": added, "removed": removed,
        }))
    }

    /// Lines added and removed per floor since `since`, for the Diff view.
    ///
    /// # Errors
    ///
    /// An unknown feature.
    pub fn spec_diff_summary(&self, number: u32, since: &str) -> Result<Vec<Value>, FileError> {
        Level::ALL
            .into_iter()
            .map(|l| {
                let d = self.spec_diff(number, l, since)?;
                Ok(json!({"floor": l, "on": self.floor_on(l), "base": d["base"], "added": d["added"], "removed": d["removed"]}))
            })
            .collect()
    }

    /// The `.md` and `.feature` files in a feature's folder, with the spec
    /// files of floors not written yet (`exists: false`):
    /// `[{path, kind, editable, exists, floor?}]`.
    ///
    /// # Errors
    ///
    /// An unknown feature.
    pub fn feature_files(&self, number: u32) -> Result<Vec<Value>, FileError> {
        let f = self.feature_by(number)?;
        let dir = self.feature_dir(&f);
        let mut found: Vec<String> = vec![];
        walk(&dir, "", 0, &mut found);
        for l in Level::ALL {
            if !found.contains(&Spec::file_name(l)) {
                found.push(Spec::file_name(l));
            }
        }
        found.sort();
        Ok(found
            .into_iter()
            .map(|rel| {
                let (kind, floor, editable) = kind_of(&rel);
                let exists = dir.join(&rel).is_file();
                let mut v = json!({"path": rel, "kind": kind, "editable": editable, "exists": exists});
                if let Some(l) = floor {
                    v["floor"] = json!(l);
                }
                v
            })
            .collect())
    }

    /// The full path of a file in a feature's folder, confined to it.
    fn confined(&self, f: &Feature, rel: &str) -> Result<PathBuf, FileError> {
        let rel = checked(rel)?;
        let dir = self.feature_dir(f);
        let path = dir.join(&rel);
        let io = |e: std::io::Error| FileError::Io(e.to_string());
        // Links (even inside the folder) are not followed: nothing escapes.
        let mut at = dir.clone();
        for c in rel.components() {
            at.push(c);
            if std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(FileError::Bad(format!("{}: a link", rel.display())));
            }
        }
        if path.exists() {
            let root = dir.canonicalize().map_err(io)?;
            if !path.canonicalize().map_err(io)?.starts_with(&root) {
                return Err(FileError::Bad(format!("{}: outside the feature", rel.display())));
            }
        }
        Ok(path)
    }

    /// A file's text and hash: `{path, kind, editable, text, hash}`.
    ///
    /// # Errors
    ///
    /// See [`FileError`]; a spec file not written yet reads as empty.
    pub fn read_feature_file(&self, number: u32, rel: &str) -> Result<Value, FileError> {
        let f = self.feature_by(number)?;
        let path = self.confined(&f, rel)?;
        let (kind, _, editable) = kind_of(rel);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(_) if kind == "spec" => String::new(),
            Err(_) => return Err(FileError::NotFound(format!("{rel}: no such file"))),
        };
        Ok(json!({"path": rel, "kind": kind, "editable": editable, "hash": file_hash(&text), "text": text}))
    }

    /// Writes a file of a feature, when its text is still `base` (a hash from
    /// [`Self::read_feature_file`]; none skips the check). Gates and clients
    /// update, and the edit is logged.
    ///
    /// # Errors
    ///
    /// See [`FileError`]. New files: only floor specs, `decisions.md` and `.feature` files.
    pub fn write_feature_file(
        &mut self,
        number: u32,
        rel: &str,
        text: &str,
        base: Option<&str>,
        by: Option<&str>,
    ) -> Result<Value, FileError> {
        let f = self.feature_by(number)?;
        let path = self.confined(&f, rel)?;
        let (kind, _, editable) = kind_of(rel);
        if !editable {
            return Err(FileError::ReadOnly(format!("{rel} is read-only")));
        }
        let now = std::fs::read_to_string(&path).ok();
        if now.is_none() && !matches!(kind, "spec" | "decisions" | "scenarios") {
            return Err(FileError::NotFound(format!("{rel}: no such file")));
        }
        let current = now.unwrap_or_default();
        if let Some(b) = base.filter(|b| !b.is_empty()) {
            if b != file_hash(&current) {
                return Err(FileError::Conflict {
                    hash: file_hash(&current),
                    text: current,
                });
            }
        }
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&path, text));
        written.map_err(|e| FileError::Io(e.to_string()))?;
        let by = by.map(str::trim).filter(|b| !b.is_empty()).unwrap_or("a person");
        let lines = diff::line_counts(&diff::lines(&current, text));
        self.log_event(
            &f,
            "edit",
            json!({"actor": by, "path": rel, "kind": kind, "added": lines.0, "removed": lines.1}),
        );
        self.broadcast_features();
        Ok(json!({"ok": true, "path": rel, "hash": file_hash(text)}))
    }

    /// Edits a decision: status, title, scope, body or its sections.
    ///
    /// # Errors
    ///
    /// An unknown decision.
    pub fn edit_decision(&mut self, number: u32, e: DecisionEdit) -> Result<(), String> {
        let d = self.decisions.iter_mut().find(|d| d.number == number).ok_or("unknown decision")?;
        let before = (d.title.clone(), d.body.clone());
        if let Some(t) = e.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            d.title = t.to_string();
        }
        if let Some(b) = &e.body {
            d.body = if b.starts_with('\n') { b.clone() } else { format!("\n{b}") };
        }
        for (heading, text) in [
            ("Context and problem statement", &e.context),
            ("Decision", &e.decision),
            ("Contract", &e.contract),
            ("Consequences", &e.consequences),
        ] {
            if let Some(t) = text {
                d.set_section(heading, t);
            }
        }
        let changed = before != (d.title.clone(), d.body.clone());
        let (d, scope) = (d.clone(), d.scope);
        if changed {
            self.write_decision(&d);
            self.broadcast_decisions();
            let f = d.feature.and_then(|n| self.features.iter().find(|f| f.number == n)).cloned();
            if let Some(f) = f {
                let by = e.by.as_deref().map(str::trim).filter(|b| !b.is_empty()).unwrap_or("a person");
                self.log_event(&f, "edit", json!({"actor": by, "decision": number, "title": d.title}));
            }
        }
        if let Some(s) = e.scope.filter(|s| *s != scope) {
            self.set_scope(number, s, e.why.as_deref(), e.by.as_deref())?;
        }
        if let Some(s) = e.status {
            self.set_decision_status(number, s)?;
        }
        Ok(())
    }
}

/// Collects `.md` and `.feature` files under `dir`, a few levels deep, not
/// following links.
pub(super) fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), &rel, depth + 1, out),
            Ok(t) if t.is_file() && (name.ends_with(".md") || name.ends_with(".feature")) => out.push(rel),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::session;
    use super::*;
    use crate::state::Action;

    fn feature(s: &mut Session) -> Feature {
        s.act(Action::Feature {
            title: "HubSpot link".into(),
            why: "jump to touchpoints".into(),
            what: None,
            issue: None,
        })
        .unwrap();
        s.features[0].clone()
    }

    fn spec(s: &mut Session, section: &str, add: &str) {
        let a: Action = serde_json::from_value(json!({"do": "spec", "level": "idea", "section": section, "add": add})).unwrap();
        s.act(a).unwrap();
    }

    #[test]
    fn the_spec_diff_is_against_the_gate_snapshot() {
        let (_d, mut s) = session();
        let f = feature(&mut s);
        spec(&mut s, "Problem", "No link to HubSpot");
        let d = s.spec_diff(1, Level::Idea, "gate").unwrap();
        assert_eq!(d["base"], "empty");
        assert!(d["added"].as_u64().unwrap() > 0 && d["removed"] == 0, "{d}");
        s.snapshot_gate(&f, Level::Idea, false);
        let d = s.spec_diff(1, Level::Idea, "").unwrap();
        assert_eq!(
            (d["base"].as_str(), d["added"].as_u64(), d["removed"].as_u64()),
            (Some("gate"), Some(0), Some(0))
        );
        spec(&mut s, "Outcome", "One click to HubSpot");
        let d = s.spec_diff(1, Level::Idea, "gate").unwrap();
        assert_eq!(d["added"], 1, "{d}");
        let added: Vec<&Value> = d["hunks"].as_array().unwrap().iter().filter(|h| h["op"] == "add").collect();
        assert_eq!(added[0]["text"], "- One click to HubSpot");
        // Not committed anywhere: the base is empty.
        assert_eq!(s.spec_diff(1, Level::Idea, "commit").unwrap()["base"], "empty");
        let sum = s.spec_diff_summary(1, "gate").unwrap();
        assert_eq!(sum.len(), Level::ALL.len());
        assert_eq!(sum[0]["added"], 1);
        assert!(s.spec_diff(9, Level::Idea, "gate").is_err());
        let log = std::fs::read_to_string(s.feature_dir(&f).join("log.jsonl")).unwrap();
        assert!(log.contains("\"kind\":\"gate\""), "{log}");
    }

    #[test]
    fn spec_items_are_replaced_through_act() {
        let (_d, mut s) = session();
        let f = feature(&mut s);
        spec(&mut s, "Problem", "No lnk");
        let a: Action = serde_json::from_value(
            json!({"do": "spec", "feature": 1, "level": "idea", "section": "Problem", "replace": {"old": "No lnk", "new": "No link"}}),
        )
        .unwrap();
        s.act(a).unwrap();
        let items = s.spec_of(&f, Level::Idea).items("Problem").to_vec();
        assert!(
            items.contains(&"No link".to_string()) && !items.contains(&"No lnk".to_string()),
            "{items:?}"
        );
        let a: Action =
            serde_json::from_value(json!({"do": "spec", "section": "Problem", "replace": {"old": "gone", "new": "x"}})).unwrap();
        assert!(s.act(a).is_err());
    }

    #[test]
    fn files_are_listed_read_and_written_inside_the_feature_only() {
        let (_d, mut s) = session();
        let f = feature(&mut s);
        let dir = s.feature_dir(&f);
        std::fs::create_dir_all(dir.join("meetings")).unwrap();
        std::fs::write(dir.join("meetings/session-1.md"), "# Session 1\n").unwrap();
        std::fs::write(dir.join("01-idea.gate.md"), "").unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let files = s.feature_files(1).unwrap();
        let get = |p: &str| files.iter().find(|v| v["path"] == p).cloned();
        assert_eq!(get("02-domain.md").unwrap()["exists"], false);
        assert_eq!(get("02-domain.md").unwrap()["floor"], "domain");
        assert_eq!(get("01-idea.md").unwrap()["editable"], true);
        assert_eq!(get("01-idea.gate.md").unwrap()["kind"], "gate");
        assert_eq!(get("meetings/session-1.md").unwrap()["editable"], false);
        assert!(get("notes.txt").is_none() && get("log.jsonl").is_none());

        // Write a spec that did not exist; the gate sees it.
        let r = s.read_feature_file(1, "02-domain.md").unwrap();
        assert_eq!(r["text"], "");
        let text = "# Domain\n\n## Rules\n\n- No link\n";
        let w = s
            .write_feature_file(1, "02-domain.md", text, r["hash"].as_str(), Some("Jonny"))
            .unwrap();
        assert_eq!(w["hash"], file_hash(text));
        assert_eq!(s.spec_of(&f, Level::Domain).items("Rules"), ["No link"]);
        // Hand edits count for the gate.
        let r = s.read_feature_file(1, "01-idea.md").unwrap();
        let idea = format!("{}\n## Outcome\n\n- One click\n", r["text"].as_str().unwrap());
        s.write_feature_file(1, "01-idea.md", &idea, r["hash"].as_str(), Some("Jonny"))
            .unwrap();
        assert!(s.gate_of(&f, Level::Idea).iter().any(|c| c.ok && c.what.starts_with("Outcome")));
        // A stale base is a conflict; the current text comes back.
        let stale = s.write_feature_file(1, "02-domain.md", "x", r["hash"].as_str(), None).unwrap_err();
        assert!(matches!(stale, FileError::Conflict { ref text, .. } if text.contains("No link")));
        let log = std::fs::read_to_string(dir.join("log.jsonl")).unwrap();
        assert!(log.contains("\"kind\":\"edit\"") && log.contains("\"actor\":\"Jonny\""), "{log}");

        // Read-only and confined.
        assert!(matches!(
            s.write_feature_file(1, "meetings/session-1.md", "x", None, None),
            Err(FileError::ReadOnly(_))
        ));
        assert!(matches!(
            s.write_feature_file(1, "01-idea.gate.md", "x", None, None),
            Err(FileError::ReadOnly(_))
        ));
        for bad in [
            "../0001-hubspot-link.md",
            "/etc/passwd.md",
            "./01-idea.md",
            "a/../../x.md",
            "notes.txt",
            "",
        ] {
            assert!(matches!(s.read_feature_file(1, bad), Err(FileError::Bad(_))), "{bad}");
        }
        assert!(matches!(
            s.write_feature_file(1, "new.md", "x", None, None),
            Err(FileError::NotFound(_))
        ));
        assert!(matches!(s.read_feature_file(1, "missing.md"), Err(FileError::NotFound(_))));
        #[cfg(unix)]
        {
            let outside = dir.parent().unwrap().join("secret.md");
            std::fs::write(&outside, "secret").unwrap();
            std::os::unix::fs::symlink(&outside, dir.join("link.md")).unwrap();
            assert!(matches!(s.read_feature_file(1, "link.md"), Err(FileError::Bad(_))));
            assert!(matches!(
                s.write_feature_file(1, "link.md", "x", None, None),
                Err(FileError::Bad(_))
            ));
            assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");
        }
    }

    #[test]
    fn a_decision_is_edited_section_by_section() {
        let (_d, mut s) = session();
        feature(&mut s);
        let text = "---\nstatus: proposed\ndate: 2026-12-18\nfeature: 1\nlevel: idea\n---\n\n# Link out\n\n## Decision\n\nWe link out.\n";
        let d = speculos_core::decision::Decision::parse("0008-link-out.md", text).unwrap();
        s.write_decision(&d);
        s.decisions.push(d);
        let e: DecisionEdit = serde_json::from_value(json!({
            "title": "Link out, no sync", "context": "Owners need HubSpot", "decision": "We link out to HubSpot.",
            "consequences": "No sync job", "scope": "architecture", "status": "accepted", "by": "Jonny"
        }))
        .unwrap();
        s.edit_decision(8, e).unwrap();
        let d = &s.decisions[0];
        assert_eq!(
            (d.title.as_str(), d.status, d.scope),
            ("Link out, no sync", Status::Accepted, Scope::Architecture)
        );
        assert_eq!(d.section("Decision"), "We link out to HubSpot.");
        assert!(d.body.find("## Context").unwrap() < d.body.find("## Decision").unwrap());
        let on_disk = std::fs::read_to_string(super::super::decisions_dir(&s.file).join("0008-link-out.md")).unwrap();
        assert!(
            on_disk.contains("## Consequences\n\nNo sync job") && on_disk.contains("scope: architecture"),
            "{on_disk}"
        );
        assert!(s.edit_decision(99, DecisionEdit::default()).is_err());
    }
}
