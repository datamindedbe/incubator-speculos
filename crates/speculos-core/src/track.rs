//! Tracks: the implementation of one feature, stage by stage down the C4 levels.
//!
//! A room is one stage of one track. Each stage is a C4 level and passes four
//! gates in order: who takes part ([`GateKind::Stakeholders`]), which decisions
//! the stage needs ([`GateKind::Proposals`]), those decisions made
//! ([`GateKind::Decisions`]) and the stage's spec ([`GateKind::Spec`]). The
//! spec of one stage is the input of the next; the intake (a Jira epic and its
//! stories) is the input of the first.
//!
//! Stage decision records belong to the track. Some are promoted to an
//! architecture decision record (an ADR in the model's `decisions/` folder);
//! the record then keeps that ADR's number. Artifacts (screenshots, videos,
//! ERD diffs, code diffs) are linked to a node of the C4 model; a node can
//! have several.
//!
//! A track is a YAML file in the model's `tracks/` folder, named
//! `0001-reviewable-artifacts.yaml`. Everything here is pure: the server loads
//! and saves the file and calls these methods.
//!
//! # Examples
//!
//! ```
//! use speculos_core::decision::Level;
//! use speculos_core::track::{GateKind, Intake, Stance, Track};
//!
//! let mut t = Track::new(1, "Reviewable artifacts", Intake::default(), "2026-12-18");
//! t.add_participant("jan", "Jan", speculos_core::track::ParticipantKind::Person, "Product owner");
//! t.answer("jan", Level::Context, Stance::In, "Owns the epic.").unwrap();
//! t.pass(Level::Context, GateKind::Stakeholders).unwrap();
//! let n = t.propose(Level::Context, "Artifacts live in the repository", "jan").unwrap();
//! t.pass(Level::Context, GateKind::Proposals).unwrap();
//! t.decide(n, speculos_core::track::RecordStatus::Accepted).unwrap();
//! t.pass(Level::Context, GateKind::Decisions).unwrap();
//! t.write_spec(Level::Context, "Reviewers see artifacts in SpeculOS.").unwrap();
//! t.pass(Level::Context, GateKind::Spec).unwrap();
//! assert_eq!(t.advance().unwrap(), Level::Container);
//! ```

// Rust guideline compliant 2026-07-18

use crate::decision::Level;
use serde::{Deserialize, Serialize};
use std::backtrace::Backtrace;
use std::collections::BTreeMap;
use std::fmt;

/// A ticket from the intake system, such as a Jira epic or story.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    /// The ticket's key, for example `SPEC-12`.
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// Where the ticket lives, when it came from Jira.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What a track starts from: an epic and the stories under it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intake {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epic: Option<Ticket>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stories: Vec<Ticket>,
}

impl fmt::Display for Intake {
    /// The intake as text, the spec the first stage starts from.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for t in self.epic.iter().chain(&self.stories) {
            writeln!(f, "{} {}\n{}\n", t.key, t.title, t.body)?;
        }
        Ok(())
    }
}

/// The four gates of a stage, in the order they are passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GateKind {
    /// Each stakeholder proxy said whether it takes part at this stage.
    Stakeholders,
    /// Who takes part listed the decisions this stage has to make.
    Proposals,
    /// No proposed decision of this stage is left open.
    Decisions,
    /// The stage's spec is written; it is the input of the next stage.
    Spec,
}

impl GateKind {
    pub const ALL: [GateKind; 4] = [GateKind::Stakeholders, GateKind::Proposals, GateKind::Decisions, GateKind::Spec];
}

/// Where a gate stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GateState {
    /// An earlier gate of the stage is not passed yet.
    Open,
    /// The gate the stage is working on.
    Active,
    Passed,
}

/// One gate of a stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub kind: GateKind,
    pub state: GateState,
}

/// One C4 level of a track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub level: Level,
    /// The view the room shows at this stage, such as `containers:speculos`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// The element ids of that view that matter at this stage; empty shows all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<String>,
    /// The same part as a sequence: who calls whom, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<crate::FlowStep>,
    pub gates: Vec<Gate>,
    /// The spec agreed at this stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<String>,
    /// Open questions that may need an artifact before they can be decided.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncertain: Vec<String>,
    /// True when people handed this stage to agents.
    #[serde(default)]
    pub delegated: bool,
}

impl Stage {
    fn new(level: Level) -> Stage {
        Stage {
            level,
            view: None,
            nodes: vec![],
            steps: vec![],
            gates: GateKind::ALL
                .iter()
                .map(|&kind| Gate {
                    kind,
                    state: GateState::Open,
                })
                .collect(),
            spec: None,
            uncertain: vec![],
            delegated: false,
        }
    }

    /// The state of one gate.
    #[must_use]
    pub fn gate(&self, kind: GateKind) -> GateState {
        self.gates.iter().find(|g| g.kind == kind).map_or(GateState::Open, |g| g.state)
    }

    /// True when every gate is passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.gates.iter().all(|g| g.state == GateState::Passed)
    }

    fn set(&mut self, kind: GateKind, state: GateState) {
        if let Some(g) = self.gates.iter_mut().find(|g| g.kind == kind) {
            g.state = state;
        }
    }
}

/// A person or an agent standing in for a stakeholder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParticipantKind {
    Person,
    /// An agent proxy, such as the security reviewer.
    Agent,
}

/// Whether a participant takes part at a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stance {
    In,
    Out,
}

/// What a participant answered when the moderator asked about a stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub stance: Stance,
    #[serde(default)]
    pub why: String,
}

/// Someone at the table: a person, or an agent proxy for a stakeholder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Participant {
    /// An agent id, or a person's name in lowercase.
    pub id: String,
    pub name: String,
    pub kind: ParticipantKind,
    /// The stakeholder role, such as `Security` or `Product owner`.
    #[serde(default)]
    pub role: String,
    /// The answers per stage; a stage without one was not asked yet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<Level, Answer>,
}

/// Where a stage decision record stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordStatus {
    Proposed,
    Accepted,
    Rejected,
    /// Handed to agents, who build an artifact to decide on.
    Delegated,
}

/// A decision record of one stage of a track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// Numbered per track: `DR-3` is number 3.
    pub number: u32,
    pub level: Level,
    pub title: String,
    /// The participant id that proposed it.
    pub by: String,
    pub status: RecordStatus,
    /// The ADR it was promoted to, by number in `decisions/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adr: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
}

/// What an artifact is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtifactKind {
    Screenshot,
    Video,
    ErdDiff,
    CodeDiff,
    /// Anything else, such as a document or a prototype link.
    Other,
}

/// Something built to show or unblock a stage, linked to a node of the C4 model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// Numbered per track.
    pub number: u32,
    /// The element id it belongs to.
    pub node: String,
    pub level: Level,
    pub kind: ArtifactKind,
    pub title: String,
    /// The participant id that made it.
    pub by: String,
    /// A file in the track's folder or a URL.
    pub source: String,
    /// The record number it helps decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unblocks: Option<u32>,
    /// What it looked like before, for a before/after diff: a file or a URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub date: String,
}

/// Where a track stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackStatus {
    Open,
    /// Every stage is passed: the track is ready for review.
    Done,
}

/// The implementation of one feature, stage by stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub number: u32,
    /// The file name in `tracks/`; not stored in the file itself.
    #[serde(skip)]
    pub file: String,
    pub title: String,
    pub status: TrackStatus,
    pub date: String,
    /// The feature it implements, by number in `features/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<u32>,
    pub intake: Intake,
    /// The stage the room is at.
    pub stage: Level,
    pub stages: Vec<Stage>,
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(default)]
    pub records: Vec<Record>,
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
}

/// A track's stages: the C4 levels. The intake stands in for the Idea and Domain floors.
pub const STAGES: [Level; 4] = [Level::Context, Level::Container, Level::Component, Level::Code];

impl Track {
    /// Starts a track at the context stage, with its first gate active.
    #[must_use]
    pub fn new(number: u32, title: &str, intake: Intake, date: &str) -> Track {
        let mut stages: Vec<Stage> = STAGES.iter().map(|&l| Stage::new(l)).collect();
        stages[0].set(GateKind::Stakeholders, GateState::Active);
        Track {
            number,
            file: format!("{number:04}-{}.yaml", crate::model::slugify(title)),
            title: title.trim().to_string(),
            status: TrackStatus::Open,
            date: date.to_string(),
            feature: None,
            intake,
            stage: Level::Context,
            stages,
            participants: vec![],
            records: vec![],
            artifacts: vec![],
        }
    }

    /// Writes the track as YAML.
    #[must_use]
    pub fn render(&self) -> String {
        serde_yaml::to_string(self).unwrap_or_default()
    }

    /// Reads a track file.
    ///
    /// # Errors
    ///
    /// Fails when the YAML does not describe a track.
    pub fn parse(file: &str, text: &str) -> Result<Track, TrackError> {
        let mut t: Track = serde_yaml::from_str(text).map_err(|e| TrackError::new(Kind::Parse(format!("{file}: {e}"))))?;
        t.file = file.to_string();
        Ok(t)
    }

    /// One stage of the track.
    #[must_use]
    pub fn stage(&self, level: Level) -> &Stage {
        self.stages
            .iter()
            .find(|s| s.level == level)
            .expect("a track has a stage for every level")
    }

    fn stage_mut(&mut self, level: Level) -> &mut Stage {
        self.stages
            .iter_mut()
            .find(|s| s.level == level)
            .expect("a track has a stage for every level")
    }

    /// What a stage starts from: the previous stage's spec, or the intake.
    #[must_use]
    pub fn input(&self, level: Level) -> String {
        STAGES
            .iter()
            .take_while(|&&l| l != level)
            .last()
            .and_then(|&l| self.stage(l).spec.clone())
            .unwrap_or_else(|| self.intake.to_string())
    }

    /// The participants who take part at a stage.
    pub fn taking_part(&self, level: Level) -> impl Iterator<Item = &Participant> {
        self.participants
            .iter()
            .filter(move |p| p.answers.get(&level).is_some_and(|a| a.stance == Stance::In))
    }

    /// Adds someone to the table, or updates their name and role.
    pub fn add_participant(&mut self, id: &str, name: &str, kind: ParticipantKind, role: &str) {
        match self.participants.iter_mut().find(|p| p.id == id) {
            Some(p) => (p.name, p.kind, p.role) = (name.to_string(), kind, role.to_string()),
            None => self.participants.push(Participant {
                id: id.to_string(),
                name: name.to_string(),
                kind,
                role: role.to_string(),
                answers: BTreeMap::new(),
            }),
        }
    }

    /// Removes someone from the table.
    ///
    /// # Errors
    ///
    /// Fails when nobody has that id.
    pub fn remove_participant(&mut self, id: &str) -> Result<(), TrackError> {
        let before = self.participants.len();
        self.participants.retain(|p| p.id != id);
        if self.participants.len() == before {
            return Err(TrackError::new(Kind::NoParticipant(id.to_string())));
        }
        Ok(())
    }

    /// Records whether a participant takes part at a stage, and why.
    ///
    /// # Errors
    ///
    /// Fails when nobody has that id.
    pub fn answer(&mut self, id: &str, level: Level, stance: Stance, why: &str) -> Result<(), TrackError> {
        let p = self
            .participants
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| TrackError::new(Kind::NoParticipant(id.to_string())))?;
        p.answers.insert(
            level,
            Answer {
                stance,
                why: why.to_string(),
            },
        );
        Ok(())
    }

    /// Passes a gate and activates the next one of the stage.
    ///
    /// # Errors
    ///
    /// Fails when the gate is not the active one, or what it checks is not done:
    /// a participant was not asked, nobody takes part, a decision is still
    /// proposed, or the spec is empty.
    pub fn pass(&mut self, level: Level, gate: GateKind) -> Result<(), TrackError> {
        let stage = self.stage(level);
        if stage.gate(gate) != GateState::Active {
            return Err(TrackError::new(Kind::NotActive(level, gate)));
        }
        let why = match gate {
            GateKind::Stakeholders => {
                let unasked: Vec<&str> = self
                    .participants
                    .iter()
                    .filter(|p| !p.answers.contains_key(&level))
                    .map(|p| p.name.as_str())
                    .collect();
                if !unasked.is_empty() {
                    Some(format!("not asked yet: {}", unasked.join(", ")))
                } else if self.taking_part(level).next().is_none() {
                    Some("nobody takes part".to_string())
                } else {
                    None
                }
            }
            GateKind::Proposals => None,
            GateKind::Decisions => {
                let open: Vec<String> = self
                    .records
                    .iter()
                    .filter(|r| r.level == level && r.status == RecordStatus::Proposed)
                    .map(|r| format!("DR-{}", r.number))
                    .collect();
                (!open.is_empty()).then(|| format!("still proposed: {}", open.join(", ")))
            }
            GateKind::Spec => stage
                .spec
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
                .then(|| "the spec is empty".to_string()),
        };
        if let Some(why) = why {
            return Err(TrackError::new(Kind::NotDone(level, gate, why)));
        }
        let stage = self.stage_mut(level);
        stage.set(gate, GateState::Passed);
        if let Some(&next) = GateKind::ALL.iter().find(|&&g| g > gate) {
            if stage.gate(next) == GateState::Open {
                stage.set(next, GateState::Active);
            }
        }
        Ok(())
    }

    /// Proposes a decision this stage has to make; returns its number.
    ///
    /// # Errors
    ///
    /// Fails before the stakeholders gate of the stage is passed.
    pub fn propose(&mut self, level: Level, title: &str, by: &str) -> Result<u32, TrackError> {
        if self.stage(level).gate(GateKind::Stakeholders) != GateState::Passed {
            return Err(TrackError::new(Kind::NotDone(
                level,
                GateKind::Stakeholders,
                "who takes part is not settled".into(),
            )));
        }
        let number = self.records.iter().map(|r| r.number).max().unwrap_or(0) + 1;
        self.records.push(Record {
            number,
            level,
            title: title.trim().to_string(),
            by: by.to_string(),
            status: RecordStatus::Proposed,
            adr: None,
            body: String::new(),
        });
        Ok(number)
    }

    fn record_mut(&mut self, number: u32) -> Result<&mut Record, TrackError> {
        self.records
            .iter_mut()
            .find(|r| r.number == number)
            .ok_or_else(|| TrackError::new(Kind::NoRecord(number)))
    }

    /// Accepts, rejects or delegates a stage decision.
    ///
    /// # Errors
    ///
    /// Fails when the record does not exist.
    pub fn decide(&mut self, number: u32, status: RecordStatus) -> Result<(), TrackError> {
        self.record_mut(number)?.status = status;
        Ok(())
    }

    /// Notes that a stage decision became the ADR with this number.
    ///
    /// # Errors
    ///
    /// Fails when the record does not exist or is not accepted.
    pub fn promote(&mut self, number: u32, adr: u32) -> Result<(), TrackError> {
        let r = self.record_mut(number)?;
        if r.status != RecordStatus::Accepted {
            return Err(TrackError::new(Kind::NotAccepted(number)));
        }
        r.adr = Some(adr);
        Ok(())
    }

    /// Writes the spec of a stage.
    ///
    /// # Errors
    ///
    /// Fails while a stage decision is still proposed.
    pub fn write_spec(&mut self, level: Level, spec: &str) -> Result<(), TrackError> {
        if self.stage(level).gate(GateKind::Decisions) != GateState::Passed {
            return Err(TrackError::new(Kind::NotDone(
                level,
                GateKind::Decisions,
                "decisions are not made yet".into(),
            )));
        }
        self.stage_mut(level).spec = Some(spec.trim().to_string());
        Ok(())
    }

    /// Hands the stages after `level` to agents and lets them decide what this stage could not.
    ///
    /// The proposed decisions of `level` become [`RecordStatus::Delegated`], so
    /// its decisions gate can pass; agents add artifacts that unblock them.
    pub fn delegate(&mut self, level: Level) {
        for s in self.stages.iter_mut().filter(|s| s.level > level) {
            s.delegated = true;
        }
        for r in self
            .records
            .iter_mut()
            .filter(|r| r.level == level && r.status == RecordStatus::Proposed)
        {
            r.status = RecordStatus::Delegated;
        }
    }

    /// Moves to the next stage once every gate of the current one is passed.
    ///
    /// Returns the new stage. After the code stage the track is done and stays there.
    ///
    /// # Errors
    ///
    /// Fails while a gate of the current stage is not passed.
    pub fn advance(&mut self) -> Result<Level, TrackError> {
        let here = self.stage;
        if let Some(g) = self.stage(here).gates.iter().find(|g| g.state != GateState::Passed) {
            return Err(TrackError::new(Kind::NotDone(here, g.kind, "not passed yet".into())));
        }
        match STAGES.iter().find(|&&l| l > here) {
            Some(&next) => {
                self.stage = next;
                let s = self.stage_mut(next);
                if s.gates.iter().all(|g| g.state == GateState::Open) {
                    s.set(GateKind::Stakeholders, GateState::Active);
                }
                Ok(next)
            }
            None => {
                self.status = TrackStatus::Done;
                Ok(here)
            }
        }
    }

    /// Goes back to an earlier stage to review its decisions.
    ///
    /// Its decisions and spec gates open again; later stages keep what they had.
    pub fn review(&mut self, level: Level) {
        self.stage = level;
        self.status = TrackStatus::Open;
        let s = self.stage_mut(level);
        if s.gate(GateKind::Proposals) == GateState::Passed {
            s.set(GateKind::Decisions, GateState::Active);
            s.set(GateKind::Spec, GateState::Open);
        }
    }

    /// Links an artifact to a node; returns its number.
    #[expect(clippy::too_many_arguments, reason = "every field is required and has a different meaning")]
    pub fn add_artifact(
        &mut self,
        node: &str,
        level: Level,
        kind: ArtifactKind,
        title: &str,
        by: &str,
        source: &str,
        unblocks: Option<u32>,
        date: &str,
    ) -> u32 {
        let number = self.artifacts.iter().map(|a| a.number).max().unwrap_or(0) + 1;
        self.artifacts.push(Artifact {
            number,
            node: node.to_string(),
            level,
            kind,
            title: title.trim().to_string(),
            by: by.to_string(),
            source: source.to_string(),
            unblocks,
            before: None,
            date: date.to_string(),
        });
        number
    }

    /// The artifacts of one node, newest first.
    pub fn artifacts_of<'a>(&'a self, node: &'a str) -> impl Iterator<Item = &'a Artifact> {
        self.artifacts.iter().rev().filter(move |a| a.node == node)
    }
}

#[derive(Debug)]
enum Kind {
    Parse(String),
    NoParticipant(String),
    NoRecord(u32),
    NotAccepted(u32),
    NotActive(Level, GateKind),
    NotDone(Level, GateKind, String),
}

/// A track action that cannot be done in the track's current state.
#[derive(Debug)]
pub struct TrackError {
    kind: Kind,
    backtrace: Backtrace,
}

impl TrackError {
    fn new(kind: Kind) -> TrackError {
        TrackError {
            kind,
            backtrace: Backtrace::capture(),
        }
    }

    /// True when the track file could not be read.
    #[must_use]
    pub fn is_parse(&self) -> bool {
        matches!(self.kind, Kind::Parse(_))
    }

    /// True when a participant or record does not exist.
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        matches!(self.kind, Kind::NoParticipant(_) | Kind::NoRecord(_))
    }
}

impl fmt::Display for TrackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            Kind::Parse(e) => write!(f, "cannot read the track: {e}"),
            Kind::NoParticipant(id) => write!(f, "nobody called `{id}` is at the table"),
            Kind::NoRecord(n) => write!(f, "there is no DR-{n}"),
            Kind::NotAccepted(n) => write!(f, "DR-{n} is not accepted, so it cannot become an ADR"),
            Kind::NotActive(l, g) => write!(f, "the {g:?} gate of the {} stage is not the active one", l.name()),
            Kind::NotDone(l, g, why) => write!(f, "the {g:?} gate of the {} stage cannot pass: {why}", l.name()),
        }?;
        if self.backtrace.status() == std::backtrace::BacktraceStatus::Captured {
            write!(f, "\n{}", self.backtrace)?;
        }
        Ok(())
    }
}

impl std::error::Error for TrackError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        let intake = Intake {
            epic: Some(Ticket {
                key: "SPEC-12".into(),
                title: "Review by artifacts".into(),
                body: "Reviewers want to see what was built.".into(),
                url: None,
            }),
            stories: vec![],
        };
        let mut t = Track::new(1, "Reviewable artifacts", intake, "2026-12-18");
        t.add_participant("jan", "Jan", ParticipantKind::Person, "Product owner");
        t.add_participant("security", "Security reviewer", ParticipantKind::Agent, "Security");
        t
    }

    #[test]
    fn gates_pass_in_order_and_check_their_work() {
        let mut t = track();
        assert!(t.pass(Level::Context, GateKind::Proposals).is_err(), "not the active gate");
        t.answer("jan", Level::Context, Stance::In, "Owns the epic.").unwrap();
        let e = t.pass(Level::Context, GateKind::Stakeholders).unwrap_err();
        assert!(e.to_string().contains("Security reviewer"), "{e}");
        t.answer("security", Level::Context, Stance::Out, "No new data.").unwrap();
        t.pass(Level::Context, GateKind::Stakeholders).unwrap();
        assert_eq!(t.taking_part(Level::Context).count(), 1);
        let n = t.propose(Level::Context, "Artifacts live in the repository", "jan").unwrap();
        t.pass(Level::Context, GateKind::Proposals).unwrap();
        assert!(t.pass(Level::Context, GateKind::Decisions).is_err(), "DR-1 is still proposed");
        assert!(t.advance().is_err());
        t.decide(n, RecordStatus::Accepted).unwrap();
        t.promote(n, 21).unwrap();
        t.pass(Level::Context, GateKind::Decisions).unwrap();
        assert!(t.pass(Level::Context, GateKind::Spec).is_err(), "no spec yet");
        t.write_spec(Level::Context, "Reviewers see artifacts in SpeculOS.").unwrap();
        t.pass(Level::Context, GateKind::Spec).unwrap();
        assert_eq!(t.advance().unwrap(), Level::Container);
        assert_eq!(t.stage(Level::Container).gate(GateKind::Stakeholders), GateState::Active);
        assert_eq!(t.input(Level::Container), "Reviewers see artifacts in SpeculOS.");
        assert!(t.input(Level::Context).contains("SPEC-12"));
        assert_eq!(t.records[0].adr, Some(21));
    }

    #[test]
    fn delegating_unblocks_the_decisions_gate() {
        let mut t = track();
        t.answer("jan", Level::Context, Stance::In, "").unwrap();
        t.answer("security", Level::Context, Stance::In, "").unwrap();
        t.pass(Level::Context, GateKind::Stakeholders).unwrap();
        let n = t.propose(Level::Context, "Videos are links", "security").unwrap();
        t.pass(Level::Context, GateKind::Proposals).unwrap();
        t.delegate(Level::Context);
        assert_eq!(t.records[0].status, RecordStatus::Delegated);
        assert!(t.stage(Level::Code).delegated && !t.stage(Level::Context).delegated);
        t.pass(Level::Context, GateKind::Decisions).unwrap();
        let a = t.add_artifact(
            "web",
            Level::Container,
            ArtifactKind::Screenshot,
            "Inspector",
            "implementer",
            "artifacts/1.png",
            Some(n),
            "2026-12-18",
        );
        t.add_artifact(
            "web",
            Level::Container,
            ArtifactKind::Video,
            "Selecting a node",
            "implementer",
            "https://example.com/v",
            Some(n),
            "2026-12-18",
        );
        assert_eq!(t.artifacts_of("web").map(|x| x.number).collect::<Vec<_>>(), [a + 1, a]);
        assert!(t.promote(n, 3).is_err(), "only accepted records become ADRs");
    }

    #[test]
    fn review_reopens_an_earlier_stage() {
        let mut t = track();
        t.answer("jan", Level::Context, Stance::In, "").unwrap();
        t.answer("security", Level::Context, Stance::Out, "").unwrap();
        for g in GateKind::ALL {
            if g == GateKind::Spec {
                t.write_spec(Level::Context, "spec").unwrap();
            }
            t.pass(Level::Context, g).unwrap();
        }
        t.advance().unwrap();
        t.review(Level::Context);
        assert_eq!(t.stage, Level::Context);
        assert_eq!(t.stage(Level::Context).gate(GateKind::Decisions), GateState::Active);
        assert_eq!(t.stage(Level::Context).gate(GateKind::Spec), GateState::Open);
    }

    #[test]
    fn a_track_reads_back_the_same() {
        let mut t = track();
        t.answer("jan", Level::Context, Stance::In, "Owns the epic.").unwrap();
        t.stage_mut(Level::Container).view = Some("containers:speculos".into());
        let back = Track::parse(&t.file, &t.render()).unwrap();
        assert_eq!(back, t);
        assert_eq!(back.file, "0001-reviewable-artifacts.yaml");
        assert!(Track::parse("x.yaml", "nope: [").unwrap_err().is_parse());
    }
}
