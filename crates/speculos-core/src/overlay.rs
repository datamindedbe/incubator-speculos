//! A feature's architecture change set: the operations a feature proposes on
//! top of the shared model, kept apart until the feature merges.
//!
//! The change set is a list of [`Entry`]s, replayed on the shared model as it
//! is now. An operation that no longer applies (its element was removed on
//! the shared model meanwhile) is a [`Conflict`]: reported, skipped in the
//! computed model, and never dropped from the change set by itself.

use crate::decision::Level;
use crate::diff::{Change as ViewChange, ViewDiff};
use crate::ops::{apply_op, summarize, Change, Op};
use crate::view::View;
use crate::Model;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One recorded operation: what, who, when and on which floor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub op: Op,
    #[serde(default)]
    pub who: String,
    /// `YYYY-MM-DD HH:MM` UTC.
    #[serde(default)]
    pub when: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<Level>,
}

/// An operation of the change set that does not apply to the shared model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Conflict {
    /// Its position in the change set.
    pub index: usize,
    /// The operation, for people.
    pub op: String,
    pub error: String,
}

/// The shared model with the change set on top, and what did not apply.
pub fn replay(base: &Model, entries: &[Entry]) -> (Model, Vec<Conflict>) {
    let mut m = base.clone();
    let mut conflicts = vec![];
    for (index, e) in entries.iter().enumerate() {
        let mut next = m.clone();
        match apply_op(&mut next, &e.op) {
            Ok(_) => m = next,
            Err(err) => conflicts.push(Conflict {
                index,
                op: summarize(&e.op),
                error: err.to_string(),
            }),
        }
    }
    (m, conflicts)
}

/// The operation with the ids it got when it was recorded, so replaying it
/// later yields the same element or relationship, or a conflict.
pub fn pin(op: &Op, change: &Change) -> Op {
    let mut op = op.clone();
    if let (Op::Add { id, .. }, Change::Added { id: got, .. }) | (Op::Relate { id, .. }, Change::Related { id: got }) = (&mut op, change) {
        id.get_or_insert_with(|| got.clone());
    }
    op
}

/// A merged view as JSON, every node and edge tagged with `change`:
/// `"added"`, `"changed"`, `"removed"` or `null`. A node unchanged itself
/// but with changes inside it is `null` with `inside` set. The view also
/// carries the [`ViewDiff`] as `diff`.
pub fn tag(view: &View, d: &ViewDiff) -> Value {
    let mut out = json!(view);
    let name = |c: ViewChange| match c {
        ViewChange::Added => json!("added"),
        ViewChange::Changed => json!("changed"),
        ViewChange::Removed => json!("removed"),
        ViewChange::Inside => Value::Null,
    };
    if let Some(nodes) = out["nodes"].as_array_mut() {
        for n in nodes {
            let id = n["id"].as_str().unwrap_or_default().to_string();
            let c = d.nodes.get(&id);
            n["change"] = c.map_or(Value::Null, |c| name(c.change));
            if let Some(c) = c.filter(|c| c.inside > 0) {
                n["inside"] = json!(c.inside);
            }
        }
    }
    if let Some(edges) = out["edges"].as_array_mut() {
        for e in edges {
            let id = e["id"].as_str().unwrap_or_default().to_string();
            e["change"] = d.edges.get(&id).map_or(Value::Null, |c| name(*c));
        }
    }
    out["diff"] = json!(d);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::merge_views;
    use crate::ops::{apply_all, parse_ops};
    use crate::view::{compute, Lens, ViewKind};

    fn apply(m: &Model, ops: &str) -> Model {
        apply_all(m, &parse_ops(ops).unwrap()).unwrap().0
    }

    fn entries(ops: &str) -> Vec<Entry> {
        parse_ops(ops)
            .unwrap()
            .into_iter()
            .map(|op| Entry {
                op,
                who: "test".into(),
                when: "2026-12-18 10:00".into(),
                floor: Some(Level::Container),
            })
            .collect()
    }

    fn base() -> Model {
        apply(
            &Model::new("Shop"),
            r#"[{"op":"add","kind":"system","name":"Shop"},
                {"op":"add","kind":"container","name":"Web","in":"shop"},
                {"op":"add","kind":"container","name":"Legacy","in":"shop"},
                {"op":"relate","from":"web","to":"legacy","label":"Calls"}]"#,
        )
    }

    #[test]
    fn replays_and_reports_what_no_longer_applies() {
        let set = entries(
            r#"[{"op":"add","kind":"container","name":"Orders","in":"shop"},
                {"op":"relate","from":"web","to":"orders","label":"Places"},
                {"op":"update","target":"legacy","set":{"technology":"COBOL"}}]"#,
        );
        let (m, conflicts) = replay(&base(), &set);
        assert!(conflicts.is_empty());
        assert!(m.element("orders").is_some());
        assert_eq!(m.element("legacy").unwrap().technology.as_deref(), Some("COBOL"));

        // Legacy was removed on the shared model meanwhile: a conflict, the rest applies.
        let main = apply(&base(), r#"{"op":"remove","target":"legacy"}"#);
        let (m, conflicts) = replay(&main, &set);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].index, 2);
        assert!(m.element("orders").is_some());
    }

    #[test]
    fn pinned_ids_survive_a_replay() {
        let op = parse_ops(r#"{"op":"add","kind":"container","name":"Orders","in":"shop"}"#)
            .unwrap()
            .remove(0);
        let mut m = base();
        let change = apply_op(&mut m, &op).unwrap();
        match pin(&op, &change) {
            Op::Add { id, .. } => assert_eq!(id.as_deref(), Some("orders")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_view_tags_each_node_and_edge() {
        let old = base();
        let (new, _) = replay(
            &old,
            &entries(
                r#"[{"op":"add","kind":"container","name":"Orders","in":"shop"},
                    {"op":"relate","from":"web","to":"orders","label":"Places"},
                    {"op":"update","target":"web","set":{"technology":"React"}},
                    {"op":"remove","target":"legacy"}]"#,
            ),
        );
        let kind = ViewKind::Containers("shop".into());
        let v = |m: &Model| compute(m, &kind, Lens::All, None).ok();
        let (view, d) = merge_views(v(&old), v(&new), &old, &new).unwrap();
        let out = tag(&view, &d);
        let node = |id: &str| out["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap()["change"].clone();
        assert_eq!(node("orders"), json!("added"));
        assert_eq!(node("web"), json!("changed"));
        assert_eq!(node("legacy"), json!("removed"));
        let edges: Vec<Value> = out["edges"].as_array().unwrap().iter().map(|e| e["change"].clone()).collect();
        assert!(edges.contains(&json!("added")) && edges.contains(&json!("removed")), "{edges:?}");
        assert!(out["diff"]["nodes"].is_object());
    }

    #[test]
    fn entries_round_trip_as_json() {
        let set = entries(r#"{"op":"add","kind":"container","name":"Orders","in":"shop"}"#);
        let text = serde_json::to_string(&set).unwrap();
        assert!(text.contains(r#""who":"test""#) && text.contains(r#""floor":"container""#));
        assert_eq!(serde_json::from_str::<Vec<Entry>>(&text).unwrap(), set);
    }
}
