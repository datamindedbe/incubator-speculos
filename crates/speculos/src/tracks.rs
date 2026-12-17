//! The tracks of the running session: loading, actions and saving.
//!
//! Every action is one [`TrackAction`], sent to `POST /api/tracks` (to start a
//! track) or `POST /api/tracks/{n}` and by `speculos track ...` on the command
//! line, so the room's agent can do by voice what a person does by clicking.
//! After each action the track file is written, the web clients get the
//! tracks, and SpeculOS says what changed in the room.

// Rust guideline compliant 2026-07-18

use crate::state::{records_dir, Session};
use serde::Deserialize;
use serde_json::json;
use speculos_core::decision::{self, Decision, Draft, Level};
use speculos_core::track::{ArtifactKind, GateKind, Intake, ParticipantKind, RecordStatus, Stance, Ticket, Track};

/// Something to do to a track. `level` defaults to the track's current stage.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum TrackAction {
    /// Start a track from an intake.
    Start {
        title: String,
        #[serde(default)]
        epic: Option<Ticket>,
        #[serde(default)]
        stories: Vec<Ticket>,
        #[serde(default)]
        feature: Option<u32>,
    },
    /// Seat someone at the table, or update them.
    Join {
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default = "person")]
        kind: ParticipantKind,
        #[serde(default)]
        role: String,
    },
    /// Remove someone from the table.
    Leave { id: String },
    /// A participant's answer to the moderator: takes part at the stage or not.
    Answer {
        id: String,
        #[serde(default)]
        level: Option<Level>,
        stance: Stance,
        #[serde(default)]
        why: String,
    },
    /// Pass a gate of a stage.
    Pass {
        gate: GateKind,
        #[serde(default)]
        level: Option<Level>,
    },
    /// Propose a decision the stage has to make.
    Propose {
        title: String,
        by: String,
        #[serde(default)]
        level: Option<Level>,
    },
    /// Accept, reject or delegate a stage decision.
    Decide { record: u32, status: RecordStatus },
    /// Make an accepted stage decision an architecture decision record.
    Promote { record: u32 },
    /// Write the spec of a stage.
    Spec {
        text: String,
        #[serde(default)]
        level: Option<Level>,
    },
    /// Hand the next stages to agents.
    Delegate {
        #[serde(default)]
        level: Option<Level>,
    },
    /// Go to the next stage.
    Advance,
    /// Go back to an earlier stage.
    Review { level: Level },
    /// What the room shows at a stage: a view and the nodes that matter.
    Show {
        view: String,
        #[serde(default)]
        nodes: Vec<String>,
        /// The same part as a sequence: who calls whom, in order.
        #[serde(default)]
        steps: Vec<speculos_core::FlowStep>,
        /// Open questions that may need an artifact before they can be decided.
        #[serde(default)]
        uncertain: Vec<String>,
        #[serde(default)]
        level: Option<Level>,
    },
    /// Link an artifact to a node.
    Artifact {
        node: String,
        kind: ArtifactKind,
        title: String,
        by: String,
        source: String,
        #[serde(default)]
        unblocks: Option<u32>,
        #[serde(default)]
        level: Option<Level>,
    },
}

fn person() -> ParticipantKind {
    ParticipantKind::Person
}

/// Every track in the model's `tracks/` folder, in order.
pub fn load(model: &std::path::Path) -> Vec<Track> {
    let dir = records_dir(model, "tracks");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".yaml"))
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|n| {
            let text = std::fs::read_to_string(dir.join(n)).ok()?;
            Track::parse(n, &text).map_err(|e| eprintln!("{e}")).ok()
        })
        .collect()
}

impl Session {
    /// Does one action to a track (`number` 0 starts one); returns the track and what SpeculOS said.
    ///
    /// # Errors
    ///
    /// Fails when the track does not exist or the action does not fit its state.
    pub fn track_act(&mut self, number: u32, a: TrackAction) -> Result<(Track, String), String> {
        if let TrackAction::Start {
            title,
            epic,
            stories,
            feature,
        } = a
        {
            let n = self.tracks.iter().map(|t| t.number).max().unwrap_or(0) + 1;
            let mut t = Track::new(n, &title, Intake { epic, stories }, &crate::state::today());
            t.feature = feature.or_else(|| self.feature().map(|f| f.number));
            let said = format!("Track {n} started: {}. Context stage: who takes part?", t.title);
            return Ok(self.save_track(t, said));
        }
        let mut t = self
            .tracks
            .iter()
            .find(|t| t.number == number)
            .cloned()
            .ok_or_else(|| format!("there is no track {number}"))?;
        let here = t.stage;
        let said = apply(&mut t, a, here, |r, track| self.promote(r, track)).map_err(|e| e.to_string())?;
        Ok(self.save_track(t, said))
    }

    /// Writes an accepted stage decision as an ADR; returns its number.
    fn promote(&mut self, record: u32, t: &Track) -> Result<u32, String> {
        let r = t
            .records
            .iter()
            .find(|r| r.number == record)
            .ok_or_else(|| format!("there is no DR-{record}"))?;
        if let Some(adr) = r.adr {
            return Ok(adr);
        }
        let draft = Draft {
            title: r.title.clone(),
            context: format!("Decided at the {} stage of track {}: {}.", r.level.name(), t.number, t.title),
            decision: if r.body.is_empty() { r.title.clone() } else { r.body.clone() },
            consequences: String::new(),
            contract: String::new(),
            elements: t.stage(r.level).nodes.clone(),
            supersedes: vec![],
        };
        let number = self.decisions.iter().map(|d| d.number).max().unwrap_or(0) + 1;
        let mut d = Decision::new(number, decision::Status::Accepted, &crate::state::today(), &draft, &[], &[]);
        d.level = Some(r.level);
        d.feature = t.feature;
        d.deciders = t.taking_part(r.level).map(|p| p.name.clone()).collect();
        self.write_decision(&d);
        self.decisions.push(d);
        self.broadcast_decisions();
        Ok(number)
    }

    /// The tracks, and what the moderator recommends next on each, by track number.
    pub fn tracks_message(&self) -> serde_json::Value {
        let next: std::collections::BTreeMap<u32, String> = self.tracks.iter().map(|t| (t.number, next_step(t, t.stage))).collect();
        json!({"type": "tracks", "tracks": self.tracks, "next": next})
    }

    fn save_track(&mut self, t: Track, said: String) -> (Track, String) {
        let dir = records_dir(&self.file, "tracks");
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&t.file), t.render()));
        if let Err(e) = written {
            eprintln!("tracks: cannot write {}: {e}", t.file);
        }
        match self.tracks.iter_mut().find(|x| x.number == t.number) {
            Some(x) => *x = t.clone(),
            None => self.tracks.push(t.clone()),
        }
        self.send(self.tracks_message());
        self.say(&said);
        (t, said)
    }
}

/// Applies one action and says what changed. `promote` writes the ADR.
fn apply(
    t: &mut Track,
    a: TrackAction,
    here: Level,
    mut promote: impl FnMut(u32, &Track) -> Result<u32, String>,
) -> Result<String, Box<dyn std::error::Error>> {
    let at = |l: Option<Level>| l.unwrap_or(here);
    Ok(match a {
        TrackAction::Start { .. } => unreachable!("handled by track_act"),
        TrackAction::Join { id, name, kind, role } => {
            let name = name.unwrap_or_else(|| id.clone());
            t.add_participant(&id, &name, kind, &role);
            format!("{name} joins the table.")
        }
        TrackAction::Leave { id } => {
            t.remove_participant(&id)?;
            format!("{id} left the table.")
        }
        TrackAction::Answer { id, level, stance, why } => {
            let l = at(level);
            t.answer(&id, l, stance, &why)?;
            let unasked = t.participants.iter().filter(|p| !p.answers.contains_key(&l)).count();
            let who = t.participants.iter().find(|p| p.id == id).map_or(id.clone(), |p| p.name.clone());
            let what = if stance == Stance::In { "takes part" } else { "is not needed" };
            if unasked == 0 {
                format!("{who} {what}. Everyone answered: {} take part.", t.taking_part(l).count())
            } else {
                format!("{who} {what}.")
            }
        }
        TrackAction::Pass { gate, level } => {
            let l = at(level);
            t.pass(l, gate)?;
            format!("{gate:?} gate of the {} stage passed. {}", l.name(), next_step(t, l))
        }
        TrackAction::Propose { title, by, level } => {
            let n = t.propose(at(level), &title, &by)?;
            format!("DR-{n} proposed: {title}.")
        }
        TrackAction::Decide { record, status } => {
            t.decide(record, status)?;
            let l = t.records.iter().find(|r| r.number == record).map_or(here, |r| r.level);
            format!("DR-{record} {}. {}", status_word(status), next_step(t, l))
        }
        TrackAction::Promote { record } => {
            // Check first, so a record that cannot be promoted writes no ADR.
            if !t.records.iter().any(|r| r.number == record && r.status == RecordStatus::Accepted) {
                return Err(err(&format!("DR-{record} is not an accepted decision, so it cannot become an ADR")));
            }
            let adr = promote(record, t)?;
            t.promote(record, adr)?;
            format!("DR-{record} is now ADR {adr:04}.")
        }
        TrackAction::Spec { text, level } => {
            let l = at(level);
            t.write_spec(l, &text)?;
            format!("Spec of the {} stage written.", l.name())
        }
        TrackAction::Delegate { level } => {
            let l = at(level);
            t.delegate(l);
            format!(
                "Agents take the stages after {}; they build artifacts for the open decisions.",
                l.name()
            )
        }
        TrackAction::Advance => {
            let next = t.advance()?;
            if next == here {
                "All stages passed. The track is ready for review.".to_string()
            } else {
                format!("{} stage. {}", capital(next.name()), next_step(t, next))
            }
        }
        TrackAction::Review { level } => {
            t.review(level);
            format!("Back at the {} stage to review its decisions.", level.name())
        }
        TrackAction::Show {
            view,
            nodes,
            steps,
            uncertain,
            level,
        } => {
            let s = t
                .stages
                .iter_mut()
                .find(|s| s.level == at(level))
                .ok_or_else(|| err("no such stage"))?;
            s.view = Some(view);
            s.nodes = nodes;
            s.steps = steps;
            s.uncertain = uncertain;
            String::from("-")
        }
        TrackAction::Artifact {
            node,
            kind,
            title,
            by,
            source,
            unblocks,
            level,
        } => {
            let n = t.add_artifact(&node, at(level), kind, &title, &by, &source, unblocks, &crate::state::today());
            format!("Artifact {n} on {node}: {title}.")
        }
    })
}

fn err(s: &str) -> Box<dyn std::error::Error> {
    s.into()
}

fn status_word(s: RecordStatus) -> &'static str {
    match s {
        RecordStatus::Proposed => "is proposed",
        RecordStatus::Accepted => "accepted",
        RecordStatus::Rejected => "rejected",
        RecordStatus::Delegated => "handed to agents",
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// What the moderator recommends next at a stage.
pub fn next_step(t: &Track, l: Level) -> String {
    use speculos_core::track::GateState;
    let s = t.stage(l);
    let open: Vec<String> = t
        .records
        .iter()
        .filter(|r| r.level == l && r.status == RecordStatus::Proposed)
        .map(|r| format!("DR-{} ({})", r.number, r.title))
        .collect();
    match GateKind::ALL.iter().find(|&&g| s.gate(g) == GateState::Active) {
        Some(GateKind::Stakeholders) => {
            let unasked: Vec<&str> = t
                .participants
                .iter()
                .filter(|p| !p.answers.contains_key(&l))
                .map(|p| p.name.as_str())
                .collect();
            if unasked.is_empty() {
                "Everyone answered; pass the stakeholders gate?".into()
            } else {
                format!("Ask {} whether they take part.", unasked.join(", "))
            }
        }
        Some(GateKind::Proposals) => "Which decisions does this stage need? Propose them, then pass the gate.".into(),
        Some(GateKind::Decisions) if !open.is_empty() => format!("Decide {}.", open.join(", ")),
        Some(GateKind::Decisions) => "All decisions are made; pass the decisions gate?".into(),
        Some(GateKind::Spec) => "Write the spec of this stage.".into(),
        _ if s.passed() => "All gates passed; go to the next stage?".into(),
        _ => String::new(),
    }
}
