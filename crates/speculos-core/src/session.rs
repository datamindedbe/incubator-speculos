//! Sessions: one meeting of people and agents, by voice or chat.
//!
//! A session is a Markdown file in the model's `sessions/` folder, named
//! `0001-2026-12-17.md`. It lists who took part and which features it worked
//! on; decisions name the session they were made in.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub number: u32,
    pub file: String,
    pub title: String,
    /// `YYYY-MM-DD HH:MM`, UTC.
    pub started: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    /// People by name and agents by id, in order of arrival.
    #[serde(default)]
    pub participants: Vec<String>,
    #[serde(default)]
    pub features: Vec<u32>,
}

#[derive(Serialize, Deserialize)]
struct Front {
    started: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<String>,
    #[serde(default)]
    participants: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    features: Vec<u32>,
}

impl Session {
    pub fn new(number: u32, title: &str, started: &str) -> Session {
        let day = started.split(' ').next().unwrap_or(started);
        Session {
            number,
            file: format!("{number:04}-{day}.md"),
            title: title.trim().to_string(),
            started: started.to_string(),
            ended: None,
            participants: vec![],
            features: vec![],
        }
    }

    pub fn render(&self) -> String {
        let front = Front {
            started: self.started.clone(),
            ended: self.ended.clone(),
            participants: self.participants.clone(),
            features: self.features.clone(),
        };
        format!(
            "---\n{}---\n\n# {}\n",
            serde_yaml::to_string(&front).unwrap_or_default(),
            self.title
        )
    }

    /// Reads a session file.
    ///
    /// # Errors
    ///
    /// Fails when the name does not start with a number or the front matter is missing or invalid.
    pub fn parse(file: &str, text: &str) -> Result<Session, String> {
        let number = file
            .split('-')
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| format!("{file}: the name must start with a number"))?;
        let rest = text.strip_prefix("---\n").ok_or_else(|| format!("{file}: no front matter"))?;
        let (yaml, body) = rest
            .split_once("\n---\n")
            .ok_or_else(|| format!("{file}: front matter not closed"))?;
        let f: Front = serde_yaml::from_str(yaml).map_err(|e| format!("{file}: {e}"))?;
        let title = body
            .trim_start()
            .strip_prefix("# ")
            .and_then(|b| b.lines().next())
            .unwrap_or("")
            .trim();
        Ok(Session {
            number,
            file: file.to_string(),
            title: title.to_string(),
            started: f.started,
            ended: f.ended,
            participants: f.participants,
            features: f.features,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_reads_back_the_same() {
        let mut s = Session::new(3, "Notifications design", "2026-12-17 14:05");
        s.participants = vec!["Jan".into(), "Ana".into(), "security".into()];
        s.features = vec![1];
        assert_eq!(s.file, "0003-2026-12-17.md");
        assert_eq!(Session::parse(&s.file, &s.render()).unwrap(), s);
    }
}
