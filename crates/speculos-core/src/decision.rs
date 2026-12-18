//! Decisions: decision records in MADR form. A feature decision is a plain
//! decision record (DR); one with `scope: architecture` is an ADR, a house rule.
//!
//! A decision is a Markdown file in the model's `decisions/` folder, named
//! `0007-openrouter-for-the-chat-agent.md`. YAML front matter holds what tools
//! read (status, date, deciders, the elements it changes); the body is free
//! Markdown and is kept as written when the status changes.

use serde::{Deserialize, Serialize};

/// A level of the C4 model, top to bottom. Decisions are made at a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Why we build it, and for whom: the top floor of a feature.
    Idea,
    /// The words, rules and bounded contexts it needs (context map views).
    Domain,
    /// The system in its environment (landscape and system context views).
    Context,
    Container,
    Component,
    /// Files, types, functions and tests of one component.
    Code,
}

impl Level {
    pub const ALL: [Level; 6] = [
        Level::Idea,
        Level::Domain,
        Level::Context,
        Level::Container,
        Level::Component,
        Level::Code,
    ];

    /// The floor's name with a capital, for people.
    pub fn title(self) -> &'static str {
        match self {
            Level::Idea => "Idea",
            Level::Domain => "Domain",
            Level::Context => "Context",
            Level::Container => "Container",
            Level::Component => "Component",
            Level::Code => "Code",
        }
    }

    /// The level below, if any.
    pub fn below(self) -> Option<Level> {
        Level::ALL.into_iter().find(|l| *l > self)
    }

    /// The level above, if any.
    pub fn above(self) -> Option<Level> {
        Level::ALL.into_iter().rev().find(|l| *l < self)
    }

    /// The level a view key shows: `landscape`, `context:x`, `containers:x`, `components:x`, `code:x`.
    pub fn of_view(view: &str) -> Option<Level> {
        match view.split(':').next()? {
            "idea" => Some(Level::Idea),
            "contextmap" | "domain" => Some(Level::Domain),
            "landscape" | "context" => Some(Level::Context),
            "containers" => Some(Level::Container),
            "components" => Some(Level::Component),
            "code" => Some(Level::Code),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Idea => "idea",
            Level::Domain => "domain",
            Level::Context => "context",
            Level::Container => "container",
            Level::Component => "component",
            Level::Code => "code",
        }
    }
}

/// Where a decision stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Proposed,
    Accepted,
    Rejected,
    Implementing,
    Implemented,
    Superseded,
}

/// How far a decision reaches. Most decisions are feature decisions (a plain
/// decision record, "DR"); one that binds other features or the whole system
/// is an architecture decision record ("ADR"): a house rule.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    Feature,
    Architecture,
}

impl Scope {
    pub fn is_feature(&self) -> bool {
        *self == Scope::Feature
    }

    /// `DR` or `ADR`, for people.
    pub fn short(self) -> &'static str {
        match self {
            Scope::Feature => "DR",
            Scope::Architecture => "ADR",
        }
    }
}

/// The body sections of a decision, in the order [`Decision::new`] writes them.
pub const SECTIONS: [&str; 6] = [
    "Context and problem statement",
    "Decision",
    "Contract",
    "Consequences",
    "Model changes",
    "Conversation",
];

/// A body as the text before its first `## ` heading, and its sections.
fn split_sections(body: &str) -> (String, Vec<(String, String)>) {
    let mut pre = String::new();
    let mut sections: Vec<(String, String)> = vec![];
    for line in body.split_inclusive('\n') {
        if let Some(h) = line.strip_prefix("## ") {
            sections.push((h.trim().to_string(), String::new()));
        } else if let Some((_, t)) = sections.last_mut() {
            t.push_str(line);
        } else {
            pre.push_str(line);
        }
    }
    // Keep the preamble's text, without the blank lines before the first section.
    let pre = match pre.trim_end_matches('\n') {
        _ if sections.is_empty() => pre,
        "" => String::new(),
        p => format!("{p}\n"),
    };
    (pre, sections)
}

/// One decision record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub number: u32,
    /// File name inside the decisions folder.
    pub file: String,
    pub title: String,
    pub status: Status,
    /// `YYYY-MM-DD`.
    pub date: String,
    #[serde(default)]
    pub deciders: Vec<String>,
    /// Ids of the elements the decision adds or changes.
    #[serde(default)]
    pub elements: Vec<String>,
    /// The feature it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    /// Earlier decisions this one replaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supersedes: Vec<u32>,
    /// The session it was made in, and who took part in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participants: Vec<String>,
    /// `feature` (a DR, the default) or `architecture` (an ADR, a house rule).
    #[serde(default)]
    pub scope: Scope,
    /// An agent suggests promoting it to an ADR, and why; people decide.
    #[serde(default, rename = "promoteSuggested", skip_serializing_if = "Option::is_none")]
    pub promote_suggested: Option<String>,
    /// Who suggested the promotion.
    #[serde(default, rename = "promoteSuggestedBy", skip_serializing_if = "Option::is_none")]
    pub promote_suggested_by: Option<String>,
    /// Markdown after the title.
    pub body: String,
}

/// What a language model drafts when the room decides something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub title: String,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub decision: String,
    #[serde(default)]
    pub consequences: String,
    /// What it fixes that others build on: an endpoint, a message, a table, a
    /// function signature. Empty when it fixes none.
    #[serde(default)]
    pub contract: String,
    /// Elements it is about, when it changes none (a code spec names its component).
    #[serde(default)]
    pub elements: Vec<String>,
    /// Earlier decisions it replaces.
    #[serde(default)]
    pub supersedes: Vec<u32>,
}

#[derive(Serialize, Deserialize)]
struct Front {
    status: Status,
    date: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deciders: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    elements: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    feature: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level: Option<Level>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    supersedes: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    participants: Vec<String>,
    #[serde(default, skip_serializing_if = "Scope::is_feature")]
    scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    promote_suggested: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    promote_suggested_by: Option<String>,
}

impl Decision {
    /// A new record from a draft, with the model changes and the conversation it came from.
    pub fn new(number: u32, status: Status, date: &str, draft: &Draft, changes: &[String], said: &[(String, String)]) -> Decision {
        let mut body = String::new();
        let mut section = |heading: &str, text: &str| {
            if !text.trim().is_empty() {
                body += &format!("\n## {heading}\n\n{}\n", text.trim());
            }
        };
        section("Context and problem statement", &draft.context);
        section("Decision", &draft.decision);
        section("Contract", &draft.contract);
        section("Consequences", &draft.consequences);
        section(
            "Model changes",
            &changes.iter().map(|c| format!("- {c}")).collect::<Vec<_>>().join("\n"),
        );
        let quotes: Vec<String> = said.iter().map(|(who, text)| format!("> **{who}:** {text}")).collect();
        section("Conversation", &quotes.join("\n>\n"));
        let mut deciders: Vec<String> = said.iter().map(|(who, _)| who.clone()).collect();
        deciders.dedup();
        deciders.sort();
        deciders.dedup();
        Decision {
            number,
            file: format!("{number:04}-{}.md", crate::model::slugify(&draft.title)),
            title: draft.title.trim().to_string(),
            status,
            date: date.to_string(),
            deciders,
            elements: draft.elements.clone(),
            feature: None,
            level: None,
            supersedes: draft.supersedes.clone(),
            session: None,
            participants: vec![],
            scope: Scope::Feature,
            promote_suggested: None,
            promote_suggested_by: None,
            body,
        }
    }

    /// The Contract section: what the decision fixes that others build on.
    pub fn contract(&self) -> &str {
        self.body
            .split("## Contract\n")
            .nth(1)
            .and_then(|s| s.split("\n## ").next())
            .unwrap_or("")
            .trim()
    }

    /// The text of a `## heading` section of the body, trimmed; empty when missing.
    pub fn section(&self, heading: &str) -> String {
        let (_, sections) = split_sections(&self.body);
        sections
            .into_iter()
            .find(|(h, _)| h.eq_ignore_ascii_case(heading))
            .map(|(_, t)| t.trim().to_string())
            .unwrap_or_default()
    }

    /// Sets a `## heading` section of the body: replaced where it is, added in
    /// the usual order (context, decision, contract, consequences, model
    /// changes, conversation) when new, dropped when `text` is empty.
    pub fn set_section(&mut self, heading: &str, text: &str) {
        let (pre, mut sections) = split_sections(&self.body);
        let text = text.trim().to_string();
        match sections.iter().position(|(h, _)| h.eq_ignore_ascii_case(heading)) {
            Some(i) if text.is_empty() => {
                sections.remove(i);
            }
            Some(i) => sections[i].1 = text,
            None if text.is_empty() => {}
            None => {
                let rank = |h: &str| SECTIONS.iter().position(|s| s.eq_ignore_ascii_case(h));
                let me = rank(heading).unwrap_or(SECTIONS.len());
                let at = sections
                    .iter()
                    .position(|(h, _)| rank(h).is_some_and(|r| r > me))
                    .unwrap_or(sections.len());
                sections.insert(at, (heading.trim().to_string(), text));
            }
        }
        let mut body = pre;
        for (h, t) in sections {
            body += &format!("\n## {h}\n\n{}\n", t.trim());
        }
        self.body = body;
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let front = Front {
            status: self.status,
            date: self.date.clone(),
            deciders: self.deciders.clone(),
            elements: self.elements.clone(),
            feature: self.feature,
            level: self.level,
            supersedes: self.supersedes.clone(),
            session: self.session,
            participants: self.participants.clone(),
            scope: self.scope,
            promote_suggested: self.promote_suggested.clone(),
            promote_suggested_by: self.promote_suggested_by.clone(),
        };
        let yaml = serde_yaml::to_string(&front).unwrap_or_default();
        format!("---\n{yaml}---\n\n# {}\n{}", self.title, self.body)
    }

    /// Reads a decision file.
    ///
    /// # Errors
    ///
    /// Fails when the name does not start with a number or the front matter is missing or invalid.
    pub fn parse(file: &str, text: &str) -> Result<Decision, String> {
        let number = file
            .split('-')
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| format!("{file}: the name must start with a number, like 0001-title.md"))?;
        let rest = text.strip_prefix("---\n").ok_or_else(|| format!("{file}: no front matter"))?;
        let (yaml, body) = rest
            .split_once("\n---\n")
            .ok_or_else(|| format!("{file}: front matter not closed"))?;
        let front: Front = serde_yaml::from_str(yaml).map_err(|e| format!("{file}: {e}"))?;
        let body = body.trim_start_matches('\n');
        let (title, body) = match body.strip_prefix("# ") {
            Some(b) => b.split_once('\n').unwrap_or((b, "")),
            None => ("", body),
        };
        Ok(Decision {
            number,
            file: file.to_string(),
            title: title.trim().to_string(),
            status: front.status,
            date: front.date,
            deciders: front.deciders,
            elements: front.elements,
            feature: front.feature,
            level: front.level,
            supersedes: front.supersedes,
            session: front.session,
            participants: front.participants,
            scope: front.scope,
            promote_suggested: front.promote_suggested,
            promote_suggested_by: front.promote_suggested_by,
            body: body.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_decision_reads_back_the_same() {
        let draft = Draft {
            title: "OpenRouter for the chat agent".into(),
            context: "One key for many models.".into(),
            decision: "The chat agent runs on OpenRouter, behind a setting.".into(),
            consequences: String::new(),
            contract: "POST /api/act {\"do\": \"skip\"}".into(),
            elements: vec![],
            supersedes: vec![],
        };
        let said = [
            ("Jan".to_string(), "Gebruik OpenRouter.".to_string()),
            ("Ana".to_string(), "Agreed.".to_string()),
        ];
        let mut d = Decision::new(
            7,
            Status::Accepted,
            "2026-12-17",
            &draft,
            &["chat-agent → openrouter".into()],
            &said,
        );
        d.elements = vec!["chat-agent".into()];
        d.feature = Some(2);
        d.level = Some(Level::Container);
        d.session = Some(4);
        d.participants = vec!["Jan".into(), "security".into()];
        assert_eq!(d.file, "0007-openrouter-for-the-chat-agent.md");
        assert_eq!(d.deciders, ["Ana", "Jan"]);
        let text = d.render();
        assert!(text.contains("## Decision\n\nThe chat agent runs on OpenRouter"));
        assert!(!text.contains("## Consequences"));
        assert!(text.contains("> **Jan:** Gebruik OpenRouter."));
        let back = Decision::parse(&d.file, &text).unwrap();
        assert_eq!(back, d);
        assert_eq!(back.contract(), "POST /api/act {\"do\": \"skip\"}");
    }

    #[test]
    fn a_status_change_keeps_the_body() {
        let text = "---\nstatus: accepted\ndate: 2026-12-17\n---\n\n# Use jj\n\nWritten by hand.\n";
        let mut d = Decision::parse("0002-use-jj.md", text).unwrap();
        d.status = Status::Implemented;
        assert_eq!(d.render(), text.replace("accepted", "implemented"));
        assert!(Decision::parse("use-jj.md", text).is_err());
    }

    #[test]
    fn scope_defaults_to_a_feature_decision_and_reads_back() {
        let text = "---\nstatus: accepted\ndate: 2026-12-17\n---\n\n# Use jj\n\nBody.\n";
        let mut d = Decision::parse("0002-use-jj.md", text).unwrap();
        assert_eq!(d.scope, Scope::Feature);
        assert_eq!(d.scope.short(), "DR");
        // A feature decision writes no scope line: old files stay as they are.
        assert!(!d.render().contains("scope"));
        d.scope = Scope::Architecture;
        d.promote_suggested = Some("binds every feature".into());
        let out = d.render();
        assert!(out.contains("scope: architecture\n"), "{out}");
        let back = Decision::parse("0002-use-jj.md", &out).unwrap();
        assert_eq!(back, d);
        let json = serde_json::to_value(&back).unwrap();
        assert_eq!(json["scope"], "architecture");
        assert_eq!(json["promoteSuggested"], "binds every feature");
    }

    #[test]
    fn sections_are_set_in_place_and_in_order() {
        let draft = Draft {
            title: "Use jj".into(),
            context: "Many agents".into(),
            decision: "Use jj".into(),
            consequences: String::new(),
            contract: String::new(),
            elements: vec![],
            supersedes: vec![],
        };
        let mut d = Decision::new(2, Status::Proposed, "2026-12-17", &draft, &[], &[("Jan".into(), "jj".into())]);
        let before = d.body.clone();
        d.set_section("Decision", "Use jj");
        assert_eq!(d.body, before, "same text, same body");
        d.set_section("Consequences", "Agents work in parallel");
        d.set_section("decision", "Use jj workspaces");
        assert_eq!(d.section("Decision"), "Use jj workspaces");
        let order: Vec<usize> = ["## Context", "## Decision", "## Consequences", "## Conversation"]
            .iter()
            .map(|h| d.body.find(h).unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{}", d.body);
        d.set_section("Context and problem statement", "");
        assert!(!d.body.contains("## Context"));
        let back = Decision::parse(&d.file, &d.render()).unwrap();
        assert_eq!(back, d);
        let mut hand = Decision::parse(
            "0003-x.md",
            "---\nstatus: accepted\ndate: 2026-12-17\n---\n\n# X\n\nWritten by hand.\n",
        )
        .unwrap();
        hand.set_section("Decision", "Y");
        assert_eq!(hand.body, "\nWritten by hand.\n\n## Decision\n\nY\n");
        hand.set_section("Decision", "Z");
        assert_eq!(hand.body, "\nWritten by hand.\n\n## Decision\n\nZ\n");
    }
}
