//! Decisions: architecture decision records (ADRs) in MADR form.
//!
//! A decision is a Markdown file in the model's `decisions/` folder, named
//! `0007-openrouter-for-the-chat-agent.md`. YAML front matter holds what tools
//! read (status, date, deciders, the elements it changes); the body is free
//! Markdown and is kept as written when the status changes.

use serde::{Deserialize, Serialize};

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
}

#[derive(Serialize, Deserialize)]
struct Front {
    status: Status,
    date: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deciders: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    elements: Vec<String>,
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
            elements: vec![],
            body,
        }
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let front = Front {
            status: self.status,
            date: self.date.clone(),
            deciders: self.deciders.clone(),
            elements: self.elements.clone(),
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
        assert_eq!(d.file, "0007-openrouter-for-the-chat-agent.md");
        assert_eq!(d.deciders, ["Ana", "Jan"]);
        let text = d.render();
        assert!(text.contains("## Decision\n\nThe chat agent runs on OpenRouter"));
        assert!(!text.contains("## Consequences"));
        assert!(text.contains("> **Jan:** Gebruik OpenRouter."));
        assert_eq!(Decision::parse(&d.file, &text).unwrap(), d);
    }

    #[test]
    fn a_status_change_keeps_the_body() {
        let text = "---\nstatus: accepted\ndate: 2026-12-17\n---\n\n# Use jj\n\nWritten by hand.\n";
        let mut d = Decision::parse("0002-use-jj.md", text).unwrap();
        d.status = Status::Implemented;
        assert_eq!(d.render(), text.replace("accepted", "implemented"));
        assert!(Decision::parse("use-jj.md", text).is_err());
    }
}
