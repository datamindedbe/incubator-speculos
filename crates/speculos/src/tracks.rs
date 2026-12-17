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
    /// Ask the agent proxies at the table, each its own LLM call: whether they take part
    /// (stakeholders), which decisions the stage needs (proposals), or what they think of
    /// the open decisions (decisions). Answers arrive in the room as they come.
    Consult {
        gate: GateKind,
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
        /// What it looked like before: a file or a URL, for a before/after diff.
        #[serde(default)]
        before: Option<String>,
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
        TrackAction::Start { .. } | TrackAction::Consult { .. } => unreachable!("handled before apply"),
        TrackAction::Join { id, name, kind, role } => {
            let name = name.unwrap_or_else(|| id.clone());
            t.add_participant(&id, &name, kind, &role);
            format!("{name} joins the table.")
        }
        TrackAction::Leave { id } => {
            let name = t.participants.iter().find(|p| p.id == id).map_or(id.clone(), |p| p.name.clone());
            t.remove_participant(&id)?;
            format!("{name} left the table.")
        }
        TrackAction::Answer { id, level, stance, why } => {
            let l = at(level);
            t.answer(&id, l, stance, &why)?;
            let unasked = t.participants.iter().filter(|p| !p.answers.contains_key(&l)).count();
            let who = t.participants.iter().find(|p| p.id == id).map_or(id.clone(), |p| p.name.clone());
            let what = if stance == Stance::In { "takes part" } else { "is not needed" };
            let why = if why.trim().is_empty() {
                String::new()
            } else {
                format!(": {}", why.trim().trim_end_matches('.'))
            };
            if unasked == 0 {
                format!("{who} {what}{why}. Everyone answered: {} take part.", t.taking_part(l).count())
            } else {
                format!("{who} {what}{why}.")
            }
        }
        TrackAction::Pass { gate, level } => {
            let l = at(level);
            t.pass(l, gate)?;
            format!("{gate:?} gate of the {} stage passed. {}", l.name(), next_step(t, l))
        }
        TrackAction::Propose { title, by, level } => {
            let n = t.propose(at(level), &title, &by)?;
            format!("DR-{n} proposed: {}.", title.trim().trim_end_matches('.'))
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
            before,
        } => {
            let n = t.add_artifact(&node, at(level), kind, &title, &by, &source, unblocks, &crate::state::today());
            if let Some(a) = t.artifacts.iter_mut().find(|a| a.number == n) {
                a.before = before;
            }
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
        .map(|r| format!("DR-{}", r.number))
        .collect();
    match GateKind::ALL.iter().find(|&&g| s.gate(g) == GateState::Active) {
        Some(GateKind::Stakeholders) if t.participants.is_empty() => "Seat the stakeholders: people and agent proxies.".into(),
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

/// What one proxy is asked, by gate, and how many tokens its answer may take.
fn question(gate: GateKind, t: &Track, l: Level) -> String {
    let records: String = t
        .records
        .iter()
        .filter(|r| r.level <= l)
        .map(|r| format!("- DR-{} ({} stage, {:?}): {}\n", r.number, r.level.name(), r.status, r.title))
        .collect();
    let brief = format!(
        "Track {}: {}\nStage: {}\n\nWhat this stage starts from:\n{}\n\nDecision records so far:\n{}",
        t.number,
        t.title,
        l.name(),
        t.input(l),
        if records.is_empty() { "none\n".into() } else { records }
    );
    let scope = match l {
        Level::Idea => "the problem, who has it and the outcome",
        Level::Domain => "domain rules, terms and scenarios",
        Level::Context => "the system in its environment: which people use it and which external systems it talks to",
        Level::Container => "the deployable parts (apps, services, stores) and how they talk to each other",
        Level::Component => "the parts inside one container and their responsibilities",
        Level::Code => "files, types, functions and tests",
    };
    let brief = format!(
        "{brief}\nThe {} stage decides only about {scope}; details of lower levels wait for their stage.\n",
        l.name()
    );
    let ask = match gate {
        GateKind::Stakeholders => format!(
            "Should you take part in the {} stage, from your stakeholder's point of view? Take part only when \
             something at this stage concerns you. Answer only JSON: {{\"stance\": \"in\" or \"out\", \"why\": \"at most 20 words\"}}",
            l.name()
        ),
        GateKind::Proposals => format!(
            "Which decisions must the {} stage make, from your point of view? At most two, each at most 25 words \
             that can be accepted or rejected; none when nothing concerns you; never repeat a record above. \
             Answer only JSON: {{\"decisions\": [\"...\"]}}",
            l.name()
        ),
        _ => "Give your view on each proposed decision of this stage. Answer only JSON: \
              {\"opinions\": [{\"record\": 4, \"vote\": \"accept\" or \"reject\" or \"unsure\", \"why\": \"at most 15 words\"}]}"
            .to_string(),
    };
    format!("{brief}\n{ask}")
}

/// The first JSON object in a model's answer.
fn json_in(text: &str) -> Option<serde_json::Value> {
    let (a, b) = (text.find('{')?, text.rfind('}')?);
    serde_json::from_str(text.get(a..=b)?).ok()
}

/// Asks every agent proxy at the table, in parallel; applies and says each answer as it arrives.
///
/// The moderator is the room's own agent: it takes part at every stage without being asked.
///
/// # Errors
///
/// Fails when the track does not exist or no agent proxy can be asked at this gate.
pub async fn consult(shared: crate::server::Shared, number: u32, gate: GateKind, level: Option<Level>) -> Result<String, String> {
    let (t, defs, backend, people) = {
        let s = shared.lock().await;
        let t = s
            .tracks
            .iter()
            .find(|t| t.number == number)
            .cloned()
            .ok_or_else(|| format!("there is no track {number}"))?;
        let defs = crate::agents::load(&crate::agents::dir(&s.file));
        let people = people_dir(&s.file);
        let backend = |model: Option<String>| match &s.openrouter {
            Some((key, default)) => crate::llm::Backend::OpenRouter {
                key: key.clone(),
                model: model.unwrap_or_else(|| default.clone()),
            },
            None => crate::llm::Backend::Ollama {
                url: s.settings.ollama_url.clone(),
                model: s.settings.ollama_model.clone(),
            },
        };
        let backends: Vec<_> = t
            .participants
            .iter()
            .map(|p| backend(defs.iter().find(|d| d.id == p.id).and_then(|d| d.model.clone())))
            .collect();
        (t, defs, backends, people)
    };
    let l = level.unwrap_or(t.stage);
    if gate == GateKind::Spec {
        return Err("the spec is written by the moderator, not by the proxies".into());
    }
    let proxies: Vec<(usize, &speculos_core::track::Participant)> = t
        .participants
        .iter()
        .enumerate()
        .filter(|(_, p)| p.kind == ParticipantKind::Agent && p.id != "moderator")
        .filter(|(_, p)| match gate {
            GateKind::Stakeholders => !p.answers.contains_key(&l),
            _ => p.answers.get(&l).is_some_and(|a| a.stance == Stance::In),
        })
        .collect();
    {
        let mut s = shared.lock().await;
        if gate == GateKind::Stakeholders && t.participants.iter().any(|p| p.id == "moderator" && !p.answers.contains_key(&l)) {
            let _ = s.track_act(
                number,
                TrackAction::Answer {
                    id: "moderator".into(),
                    level: Some(l),
                    stance: Stance::In,
                    why: "Runs the gates".into(),
                },
            );
        }
    }
    if proxies.is_empty() {
        return Err(match gate {
            GateKind::Stakeholders => "every agent proxy already answered for this stage".into(),
            _ => "no agent proxy takes part at this stage".into(),
        });
    }
    let names: Vec<String> = proxies.iter().map(|(_, p)| p.name.clone()).collect();
    let user = question(gate, &t, l);
    for (i, p) in proxies {
        let (shared, user, backend) = (shared.clone(), user.clone(), backend[i].clone());
        // A person's cat: its own definition or the generic cat, plus the person's rules.
        let person = p.id.strip_prefix("cat-");
        let def = defs
            .iter()
            .find(|d| d.id == p.id)
            .or_else(|| person.and_then(|_| defs.iter().find(|d| d.id == "cat")));
        let rules = person
            .and_then(|who| std::fs::read_to_string(people.join(format!("{who}.md"))).ok())
            .map(|r| format!("\n\nThe person you stand in for, and their rules:\n{}", r.trim()))
            .unwrap_or_default();
        let system = format!(
            "You are {}, an agent standing in for a stakeholder ({}) in a SpeculOS design room. {}\n\n{}\n\nBe brief and concrete.",
            p.name,
            if p.role.is_empty() {
                def.map_or("", |d| d.role.as_str())
            } else {
                p.role.as_str()
            },
            def.map_or("", |d| d.role.as_str()),
            def.map_or("", |d| d.instructions.as_str()),
        ) + &rules;
        let (id, name) = (p.id.clone(), p.name.clone());
        tokio::spawn(async move {
            let answer = crate::llm::complete(&backend, &system, &user, 600).await;
            let mut s = shared.lock().await;
            let Some(v) = answer.ok().as_deref().and_then(json_in) else {
                s.say(&format!("{name} did not answer."));
                return;
            };
            match gate {
                GateKind::Stakeholders => {
                    let stance = if v["stance"] == "in" { Stance::In } else { Stance::Out };
                    let why = v["why"].as_str().unwrap_or("").to_string();
                    let _ = s.track_act(
                        number,
                        TrackAction::Answer {
                            id,
                            level: Some(l),
                            stance,
                            why,
                        },
                    );
                }
                GateKind::Proposals => {
                    for d in v["decisions"].as_array().into_iter().flatten().filter_map(|d| d.as_str()).take(2) {
                        if let Err(e) = s.track_act(
                            number,
                            TrackAction::Propose {
                                title: d.to_string(),
                                by: id.clone(),
                                level: Some(l),
                            },
                        ) {
                            s.say(&format!("{name}: {e}"));
                        }
                    }
                }
                _ => {
                    let said: Vec<String> = v["opinions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|o| {
                            format!(
                                "DR-{} {} ({})",
                                o["record"],
                                o["vote"].as_str().unwrap_or("unsure"),
                                o["why"].as_str().unwrap_or("")
                            )
                        })
                        .collect();
                    if !said.is_empty() {
                        s.say(&format!("{name}: {}", said.join("; ")));
                    }
                }
            }
        });
    }
    let what = match gate {
        GateKind::Stakeholders => "whether they take part",
        GateKind::Proposals => "which decisions this stage needs",
        _ => "what they think of the open decisions",
    };
    let said = format!("Asking {} {what}.", names.join(", "));
    shared.lock().await.say(&said);
    Ok(said)
}

/// The people folder next to the agents folder: one file per person, with their rules.
fn people_dir(model: &std::path::Path) -> std::path::PathBuf {
    crate::agents::dir(model).with_file_name("people")
}

/// The people the model knows, from `people/<id>.md`: id, name and role, for seating them.
pub fn people(model: &std::path::Path) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = std::fs::read_dir(people_dir(model))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().to_string();
            let id = file.strip_suffix(".md")?.to_string();
            let text = std::fs::read_to_string(e.path()).ok()?;
            let front: serde_yaml::Value = serde_yaml::from_str(text.strip_prefix("---\n")?.split_once("\n---")?.0).ok()?;
            let name = front["name"].as_str().unwrap_or(&id).to_string();
            Some(json!({"id": id, "name": name, "role": front["role"].as_str().unwrap_or(""), "cat": front["cat"].as_bool().unwrap_or(false)}))
        })
        .collect();
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    out
}
