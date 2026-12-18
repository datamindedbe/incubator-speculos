//! Features: the thread a design session follows, from a request and its why
//! down to code-level specs.
//!
//! A feature is a Markdown file in the model's `features/` folder, named
//! `0001-decision-notifications.md`. Front matter holds the level the room is
//! working at, who takes part at each level, and which levels are delegated
//! to agents; the body starts with the why.

use crate::decision::Level;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Open,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub number: u32,
    pub file: String,
    pub title: String,
    pub status: Status,
    pub date: String,
    /// `YYYY-MM-DD HH:MM` UTC, when the room started on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    /// The level the room is working at.
    pub level: Level,
    /// Who takes part at each level: agent ids and people's names.
    #[serde(default)]
    pub participants: BTreeMap<Level, Vec<String>>,
    /// Levels the humans handed to agents.
    #[serde(default)]
    pub delegated: Vec<Level>,
    /// What still needs the room's decision at each level, as the bellboy found it.
    #[serde(default)]
    pub open: BTreeMap<Level, Vec<String>>,
    /// Why the feature is wanted: the problem and who has it.
    pub why: String,
    /// What the feature does, as people described it.
    #[serde(default)]
    pub what: String,
    /// Who fills each role on each floor (see `spec::template`).
    #[serde(default)]
    pub crew: BTreeMap<Level, crate::spec::Crew>,
    /// The GitHub issue it came from, as a URL or `#46`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    /// The branch its specs, decisions and code land on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Its draft pull request, as a URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<String>,
    /// Markdown after the why and the what.
    #[serde(default)]
    pub body: String,
}

#[derive(Serialize, Deserialize)]
struct Front {
    status: Status,
    date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started: Option<String>,
    level: Level,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    participants: BTreeMap<Level, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    delegated: Vec<Level>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    open: BTreeMap<Level, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    crew: BTreeMap<Level, crate::spec::Crew>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    issue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pr: Option<String>,
}

const WHY: &str = "## Why\n";
const WHAT: &str = "## What\n";

impl Feature {
    pub fn new(number: u32, title: &str, why: &str, date: &str) -> Feature {
        Feature {
            number,
            file: format!("{number:04}-{}.md", crate::model::slugify(title)),
            title: title.trim().to_string(),
            status: Status::Open,
            date: date.to_string(),
            started: None,
            level: Level::Idea,
            participants: BTreeMap::new(),
            delegated: vec![],
            open: BTreeMap::new(),
            crew: BTreeMap::new(),
            issue: None,
            branch: None,
            pr: None,
            why: why.trim().to_string(),
            what: String::new(),
            body: String::new(),
        }
    }

    pub fn render(&self) -> String {
        let front = Front {
            status: self.status,
            date: self.date.clone(),
            started: self.started.clone(),
            level: self.level,
            participants: self.participants.clone(),
            delegated: self.delegated.clone(),
            open: self.open.clone(),
            crew: self.crew.clone(),
            issue: self.issue.clone(),
            branch: self.branch.clone(),
            pr: self.pr.clone(),
        };
        let yaml = serde_yaml::to_string(&front).unwrap_or_default();
        let what = if self.what.is_empty() {
            String::new()
        } else {
            format!("\n{WHAT}\n{}\n", self.what)
        };
        format!("---\n{yaml}---\n\n# {}\n\n{WHY}\n{}\n{what}{}", self.title, self.why, self.body)
    }

    /// Reads a feature file.
    ///
    /// # Errors
    ///
    /// Fails when the name does not start with a number or the front matter is missing or invalid.
    pub fn parse(file: &str, text: &str) -> Result<Feature, String> {
        let number = file
            .split('-')
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| format!("{file}: the name must start with a number"))?;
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
        let body = body.trim_start_matches('\n');
        let (why, rest) = match body.strip_prefix(WHY) {
            // The why runs to the next heading.
            Some(b) => match b.find("\n## ") {
                Some(i) => (b[..i].trim(), &b[i + 1..]),
                None => (b.trim(), ""),
            },
            None => ("", body),
        };
        let rest = rest.trim_start_matches('\n');
        let (what, rest) = match rest.strip_prefix(WHAT) {
            Some(b) => match b.find("\n## ") {
                Some(i) => (b[..i].trim(), &b[i + 1..]),
                None => (b.trim(), ""),
            },
            None => ("", rest),
        };
        Ok(Feature {
            number,
            file: file.to_string(),
            title: title.trim().to_string(),
            status: front.status,
            date: front.date,
            started: front.started,
            level: front.level,
            participants: front.participants,
            delegated: front.delegated,
            open: front.open,
            crew: front.crew,
            issue: front.issue,
            branch: front.branch,
            pr: front.pr,
            why: why.to_string(),
            what: what.to_string(),
            body: rest.to_string(),
        })
    }

    /// The folder next to the feature file that holds its specs, proof,
    /// meeting logs and event log: `0007-ping-owners`.
    pub fn folder(&self) -> String {
        self.file.trim_end_matches(".md").to_string()
    }

    /// Who fills the roles on a floor: what was chosen, over the floor's defaults.
    pub fn crew_at(&self, level: Level, owner: Option<&str>) -> crate::spec::Crew {
        let mut crew = crate::spec::default_crew(level, owner);
        if let Some(chosen) = self.crew.get(&level) {
            for (role, who) in chosen {
                crew.insert(role.clone(), who.clone());
            }
        }
        crew.retain(|_, w| !w.trim().is_empty());
        crew
    }

    /// The people and agents taking part at a level.
    pub fn at(&self, level: Level) -> &[String] {
        self.participants.get(&level).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_reads_back_the_same() {
        let mut f = Feature::new(
            1,
            "Decision notifications",
            "People who miss the meeting do not know what was decided.",
            "2026-12-17",
        );
        f.level = Level::Component;
        f.started = Some("2026-12-17 14:05".into());
        f.participants.insert(Level::Container, vec!["Jan".into(), "security".into()]);
        f.delegated = vec![Level::Code];
        f.open.insert(Level::Component, vec!["Queue or direct call?".into()]);
        f.what = "Posts the title and a link of each accepted decision to the team channel.".into();
        f.body = "## Notes\n\nSlack first.\n".into();
        f.issue = Some("#46".into());
        f.crew.insert(Level::Idea, [("Owner".to_string(), "Jonny".to_string())].into());
        assert_eq!(f.file, "0001-decision-notifications.md");
        let back = Feature::parse(&f.file, &f.render()).unwrap();
        assert_eq!(back, f);
        assert_eq!(back.at(Level::Container), ["Jan", "security"]);
        assert!(back.at(Level::Code).is_empty());
    }

    #[test]
    fn levels_of_views() {
        assert_eq!(Level::of_view("landscape"), Some(Level::Context));
        assert_eq!(Level::of_view("components:server"), Some(Level::Component));
        assert_eq!(Level::of_view("code:server-api"), Some(Level::Code));
        assert_eq!(Level::of_view("contextmap"), Some(Level::Domain));
        assert_eq!(Level::of_view("idea"), Some(Level::Idea));
        assert_eq!(Level::Idea.below(), Some(Level::Domain));
        assert_eq!(Level::Idea.above(), None);
        assert_eq!(Level::Code.below(), None);
        assert!(Level::Container < Level::Code);
    }
}
