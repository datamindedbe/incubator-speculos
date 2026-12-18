//! The agent layer: every agent, whatever it runs on, is started the same way
//! and talks back the same way.
//!
//! An agent is a Markdown file in the model's `agents/` folder: YAML front
//! matter says when it runs and on what, the body is its instructions. Adding
//! an agent is adding a file; edits apply at the next trigger.
//!
//! Triggers: a pause in the conversation (people only, not agents), a
//! decision accepted, handed to agents (`implementing`) or implemented, and a
//! manual run (UI, `speculos agents run`, the chat agent).
//!
//! Runtimes:
//! - `llm`: one chat completion. The agent may say something (a turn in the
//!   transcript), propose model changes and draft a decision; both go into the
//!   suggestion queue like anyone else's.
//! - `claude`: headless Claude Code with the agent's tool list, in the
//!   repository or in a jj workspace of its own per decision. Its final message
//!   becomes its turn in the transcript.

use crate::llm::{self, Backend};
use crate::server::Shared;
use crate::state::{Report, Segment, SuggestionStatus};
use anyhow::{anyhow, Context as _, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use speculos_core::decision::Draft;
use speculos_core::decision::{Level, Status};
use speculos_core::export;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;

/// When an agent runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    /// People paused after saying something new.
    #[serde(rename = "conversation")]
    Conversation,
    #[serde(rename = "decision.accepted")]
    DecisionAccepted,
    /// The room handed the decision to agents.
    #[serde(rename = "decision.implementing")]
    DecisionImplementing,
    #[serde(rename = "decision.implemented")]
    DecisionImplemented,
    #[serde(rename = "manual")]
    Manual,
    /// The room handed a level to agents and it is that level's turn.
    #[serde(rename = "level.delegated")]
    LevelDelegated,
    /// People asked to push the built feature: `agent` carries "main" or "pr".
    #[serde(rename = "ship")]
    Ship,
    /// People asked to restart the server on the latest main.
    #[serde(rename = "restart")]
    Restart,
    /// The room arrived at a level of the feature: the bellboy checks it.
    #[serde(rename = "level.entered")]
    LevelEntered,
    /// Someone was invited and sends their cat: the cat agent speaks for them.
    #[serde(rename = "person.invited")]
    PersonInvited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Llm,
    Claude,
}

/// Where a `claude` agent works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Workspace {
    /// The repository itself; for agents that only read.
    #[default]
    Repo,
    /// A jj workspace of its own per decision, next to the repository.
    Decision,
}

/// An agent definition, from `agents/<id>.md`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Def {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    pub runtime: Runtime,
    #[serde(default)]
    pub on: Vec<Trigger>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Model name; the server's default when empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// For `claude`: the tools it may use, as Claude Code permission rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// For `claude`: `tools` is all it may use. Your own Claude Code settings
    /// and the server's environment, with its keys, stay out (decision 0025).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restricted: bool,
    #[serde(default)]
    pub workspace: Workspace,
    /// The C4 levels it takes part in; every level when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<Level>,
    /// Picks which agents speak after a pause in the conversation, instead of all of them.
    #[serde(default)]
    pub moderates: bool,
    /// Watches the room on its triggers, whoever is on the floor and whatever
    /// the moderator picks, and is never routed by it (the rules guard).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub watches: bool,
    #[serde(skip)]
    pub instructions: String,
}

impl Def {
    pub fn for_level(&self, level: Level) -> bool {
        self.levels.is_empty() || self.levels.contains(&level)
    }
}

fn yes() -> bool {
    true
}

/// Something that may start agents.
#[derive(Debug, Clone)]
pub struct Event {
    pub trigger: Trigger,
    pub decision: Option<u32>,
    /// For a manual run: the one agent to start.
    pub agent: Option<String>,
    /// The level to work on, for a delegated level.
    pub level: Option<Level>,
    /// What people just said, for the conversation trigger.
    pub said: Vec<Segment>,
}

/// What an agent is doing, for the UI.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Run {
    pub status: RunStatus,
    /// Recent lines of what it did.
    pub log: Vec<String>,
    /// The feature the last run was for: its room shows the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<u32>,
    pub at: u64,
    /// The parts of a long job, from the agent's own task list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    /// How long the last run took, in ms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    /// Tokens the last run used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<llm::Usage>,
}

/// How far a long job is: parts done, the part in hand, and a guess at the time left.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub parts: Vec<String>,
    pub done: usize,
    pub current: Option<String>,
    pub started: u64,
    /// Milliseconds left, from the average time of the parts done so far.
    pub left_ms: Option<u64>,
}

impl Progress {
    /// From a TodoWrite call: [{content, status, activeForm}].
    pub(crate) fn from_todos(todos: &Value, started: u64, now: u64) -> Option<Progress> {
        let todos = todos.as_array().filter(|t| !t.is_empty())?;
        let parts: Vec<String> = todos.iter().filter_map(|t| t["content"].as_str().map(str::to_string)).collect();
        let done = todos.iter().filter(|t| t["status"] == "completed").count();
        let current = todos
            .iter()
            .find(|t| t["status"] == "in_progress")
            .and_then(|t| t["activeForm"].as_str().or(t["content"].as_str()))
            .map(str::to_string);
        // ponytail: linear guess from the parts done so far; parts differ in size.
        let left_ms = (done > 0).then(|| now.saturating_sub(started) / done as u64 * (parts.len() - done) as u64);
        Some(Progress {
            parts,
            done,
            current,
            started,
            left_ms,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    #[default]
    Idle,
    Running,
    Done,
    Failed,
}

/// The agents folder: inside a model folder, or next to a YAML file.
pub fn dir(model: &Path) -> PathBuf {
    if model.is_dir() {
        model.join("agents")
    } else {
        model.with_file_name("agents")
    }
}

/// Reads one definition; the id is the file name without `.md`.
///
/// # Errors
///
/// Fails when the front matter is missing or invalid.
pub fn parse(file: &str, text: &str) -> Result<Def, String> {
    let rest = text.strip_prefix("---\n").ok_or_else(|| format!("{file}: no front matter"))?;
    let (yaml, body) = rest
        .split_once("\n---\n")
        .ok_or_else(|| format!("{file}: front matter not closed"))?;
    let mut def: Def = serde_yaml::from_str(yaml).map_err(|e| format!("{file}: {e}"))?;
    def.id = file.trim_end_matches(".md").to_string();
    def.instructions = body.trim().to_string();
    Ok(def)
}

/// Every agent in the folder, by id. Bad files are reported and skipped.
pub fn load(dir: &Path) -> Vec<Def> {
    let mut out: Vec<Def> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.ends_with(".md") {
                return None;
            }
            let text = std::fs::read_to_string(e.path()).ok()?;
            parse(&name, &text).map_err(|err| eprintln!("agents: {err}")).ok()
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Turns an agent on or off by rewriting `enabled:` in its file.
///
/// # Errors
///
/// Fails when the file cannot be read or written.
pub fn set_enabled(dir: &Path, id: &str, enabled: bool) -> Result<()> {
    let path = dir.join(format!("{id}.md"));
    let text = std::fs::read_to_string(&path).with_context(|| format!("no agent `{id}`"))?;
    let (front, body) = text
        .strip_prefix("---\n")
        .and_then(|r| r.split_once("\n---\n"))
        .ok_or_else(|| anyhow!("{id}.md: no front matter"))?;
    let mut lines: Vec<String> = front.lines().filter(|l| !l.starts_with("enabled:")).map(str::to_string).collect();
    lines.push(format!("enabled: {enabled}"));
    std::fs::write(&path, format!("---\n{}\n---\n{body}", lines.join("\n")))?;
    Ok(())
}

/// What an `llm` agent can answer, whatever its role.
const RULES: &str = r#"You take part in a live software design session around a C4 architecture model and its domain model. People talk; the model is on screen.
Answer with JSON: {"say": "...", "ops": [...], "decision": {...}}
- "say": what you would say out loud to the room, in one or two short sentences, in the language people speak. Leave it empty ("") when you have nothing new to add: most of the time you stay silent. Never repeat yourself or others.
- "ops": model changes you propose, in the operation format below (optional). The room accepts or rejects them. Give new elements an "id" and a "context".
- "spec": items for the spec of the floor the room is on (optional): [{"section": "Rules", "item": "An owner gets at most one reminder a week"}]. Use the floor's section names. Whenever people clearly state something that belongs in a section (on the Idea floor: who has the problem, the problem, the outcome), add it as one short item in English, even when you say nothing. Skip what the spec already has; people can remove items.
- Decisions are drafted by the interpreter, not by you, unless the room delegated a level to you or you are the bellboy.
Stay at the room's level (see the room state): at the context level systems and people, at the container level containers of the system in view, at the component level components of the container in view. Save details for the level they belong to.
Do not repeat what the interpreter already proposed (pending suggestions) or what you said before.
Operations:
{"op":"add","id":"order-service","kind":"container","name":"Order Service","in":"<parent id>","context":"<context id>","type":"service","technology":"Go","description":"...","status":"proposed"}
{"op":"relate","from":"<id>","to":"<id>","label":"Places orders","technology":"HTTPS"}
{"op":"update","target":"<id>","set":{"description":"...","status":"proposed"}}
{"op":"define","name":"Invoice","context":"<context id>","kind":"entity","definition":"...","implementedBy":["<element id>"]}

Your role:
"#;

/// Runs work in the background, in a feature's room. A spawned task does not
/// know the room it was started from, so every task of the agent layer is told.
pub(crate) fn spawn_in_room(feature: Option<u32>, work: impl std::future::Future<Output = ()> + Send + 'static) {
    match feature {
        Some(n) => tokio::spawn(crate::state::FEATURE.scope(n, work)),
        None => tokio::spawn(work),
    };
}

/// What a run leaves behind.
struct Ran {
    note: String,
    /// It stopped with a question for the room.
    stuck: bool,
}

/// Starts the agent layer: triggers in, runs out.
pub fn spawn(shared: Shared, mut rx: mpsc::UnboundedReceiver<(Option<u32>, Event)>, openrouter: Option<(Arc<str>, String)>, repo: PathBuf) {
    tokio::spawn(async move {
        while let Some((feature, event)) = rx.recv().await {
            // Pushing is done by fixed commands, never by a model.
            if event.trigger == Trigger::Restart {
                restart(shared.clone(), repo.clone(), feature);
                continue;
            }
            if event.trigger == Trigger::Ship {
                ship(shared.clone(), repo.clone(), event.agent.clone().unwrap_or_default(), feature);
                continue;
            }
            // With a code repository, the Code floor builds through the agent service.
            if event.trigger == Trigger::DecisionImplementing && event.agent.is_none() && shared.lock().await.code_floor_ready() {
                crate::state::code_floor::build(shared.clone(), feature);
                continue;
            }
            let folder = dir(&shared.lock().await.file);
            // Who is in the room at this level, when there is a feature.
            let roster: Option<Vec<String>> = {
                let s = shared.lock().await;
                s.features.iter().find(|f| Some(f.number) == feature).map(|f| f.at(f.level).to_vec())
            };
            let defs = load(&folder);
            let mut chosen: Vec<Def> = vec![];
            for def in defs.iter().filter(|d| !d.moderates).cloned() {
                let wanted = match (&event.agent, event.trigger) {
                    (Some(id), _) => *id == def.id,
                    (None, Trigger::Conversation) if def.watches => def.enabled && def.on.contains(&Trigger::Conversation),
                    (None, Trigger::Conversation) => {
                        def.on.contains(&Trigger::Conversation)
                            && roster
                                .as_ref()
                                .map_or(def.enabled, |r| r.iter().any(|w| w.eq_ignore_ascii_case(&def.id)))
                    }
                    (None, Trigger::LevelDelegated | Trigger::LevelEntered) => {
                        def.enabled && def.on.contains(&event.trigger) && event.level.is_some_and(|l| def.for_level(l))
                    }
                    (None, t) => def.enabled && def.on.contains(&t),
                };
                let busy = shared
                    .lock()
                    .await
                    .agent_runs
                    .get(&def.id)
                    .is_some_and(|r| r.status == RunStatus::Running);
                if wanted && !busy {
                    chosen.push(def);
                }
            }
            // Moderating takes a model call: off the loop, so later events are not held up.
            let (shared, openrouter, repo) = (shared.clone(), openrouter.clone(), repo.clone());
            spawn_in_room(feature, async move {
                // A moderator answers questions itself or hands them to an expert:
                // one on the level's roster, or another one when the question needs it.
                let moderator = defs.iter().find(|d| d.moderates && d.enabled);
                if let (Some(m), None, Trigger::Conversation) = (moderator, &event.agent, event.trigger) {
                    // Watchers run anyway, once: the moderator never routes them.
                    let watchers: Vec<Def> = chosen.iter().filter(|d| d.watches).cloned().collect();
                    chosen.retain(|d| !d.watches);
                    let mut others = vec![];
                    for d in defs.iter().filter(|d| {
                        !d.moderates
                            && !d.watches
                            && d.enabled
                            && d.on.contains(&Trigger::Conversation)
                            && !chosen.iter().any(|c| c.id == d.id)
                    }) {
                        if !shared
                            .lock()
                            .await
                            .agent_runs
                            .get(&d.id)
                            .is_some_and(|r| r.status == RunStatus::Running)
                        {
                            others.push(d.clone());
                        }
                    }
                    // Someone named an expert: no need to ask the moderator.
                    let turns: Vec<String> = event.said.iter().map(|x| x.text.to_lowercase()).collect();
                    let named: Vec<Def> = chosen.iter().chain(&others).filter(|d| addressed(&turns, d)).cloned().collect();
                    chosen = if named.is_empty() {
                        moderate(&shared, m, &event, chosen, others, openrouter.clone()).await
                    } else {
                        named
                    };
                    chosen.extend(watchers);
                }
                for def in chosen {
                    let (shared, event, openrouter, repo) = (shared.clone(), event.clone(), openrouter.clone(), repo.clone());
                    spawn_in_room(feature, async move {
                        let id = def.id.clone();
                        let builds = event.trigger == Trigger::DecisionImplementing;
                        {
                            let mut s = shared.lock().await;
                            s.agent_status(&id, RunStatus::Running, &format!("started on {:?}", event.trigger));
                            if builds {
                                s.build_started(&def);
                            }
                        }
                        let started = std::time::Instant::now();
                        let mut usage = llm::Usage::default();
                        let result = match def.runtime {
                            Runtime::Llm => run_llm(&shared, &def, &event, openrouter, &mut usage)
                                .await
                                .map(|note| Ran { note, stuck: false }),
                            Runtime::Claude => run_claude(&shared, &def, &event, &repo, &mut usage).await,
                        };
                        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                        let mut s = shared.lock().await;
                        let note = match &result {
                            Ok(r) => r.note.clone(),
                            Err(e) => format!("failed: {e:#}"),
                        };
                        s.agent_ran(&def, ms, usage, &note, result.is_ok());
                        match result {
                            Ok(Ran { note, stuck }) => {
                                if builds {
                                    s.say(&if stuck {
                                        format!("{} waits for an answer. Answer it, then ask to build again.", def.name)
                                    } else {
                                        format!("{}: {note}", def.name)
                                    });
                                    s.build_ended(!stuck);
                                }
                                s.agent_status(&id, RunStatus::Done, &note)
                            }
                            Err(e) => {
                                eprintln!("agent {id}: {e:#}");
                                s.agent_status(&id, RunStatus::Failed, &format!("{e:#}"));
                                if builds {
                                    s.report(&def, Report::Failed, &format!("I could not build it: {e:#}"));
                                    s.build_ended(false);
                                }
                                // Never silence: the room hears that an answer is not coming.
                                if matches!(
                                    event.trigger,
                                    Trigger::Conversation | Trigger::LevelEntered | Trigger::LevelDelegated
                                ) {
                                    s.say(&format!("{} could not answer: {e}", def.name));
                                }
                            }
                        }
                    });
                }
            });
        }
    });
}

/// Rebuilds the server on the latest main and replaces this process with it.
/// Any failing step is said in the room, and the running server stays.
fn restart(shared: Shared, repo: PathBuf, feature: Option<u32>) {
    spawn_in_room(feature, async move {
        let steps: [(&str, &[&str], &str); 5] = [
            ("Moving the working copy onto main", &["jj", "rebase", "-s", "@", "-d", "main"], "."),
            ("Installing web packages", &["npm", "install", "--no-audit", "--no-fund"], "web"),
            ("Building the web app", &["npm", "run", "build"], "web"),
            ("Building the server", &["cargo", "build", "--release", "-p", "speculos"], "."),
            ("", &[], ""),
        ];
        for (what, args, dir) in steps.iter().filter(|s| !s.1.is_empty()) {
            shared.lock().await.say(&format!("Restart: {what}…"));
            let (args, cwd) = (args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), repo.join(dir));
            let out =
                tokio::task::spawn_blocking(move || std::process::Command::new(&args[0]).args(&args[1..]).current_dir(cwd).output()).await;
            let failed = match out {
                Ok(Ok(o)) if o.status.success() => None,
                Ok(Ok(o)) => Some(
                    String::from_utf8_lossy(&o.stderr)
                        .lines()
                        .rev()
                        .take(3)
                        .collect::<Vec<_>>()
                        .join(" / "),
                ),
                Ok(Err(e)) => Some(e.to_string()),
                Err(e) => Some(e.to_string()),
            };
            if let Some(e) = failed {
                shared
                    .lock()
                    .await
                    .say(&format!("Restart stopped at \"{what}\": {e}. The server keeps running as it was."));
                return;
            }
            if *what == "Moving the working copy onto main" {
                let conflict = std::process::Command::new("jj")
                    .args(["log", "--no-graph", "-r", "@", "-T", "conflict"])
                    .current_dir(&repo)
                    .output();
                if conflict.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true") {
                    shared
                        .lock()
                        .await
                        .say("Restart stopped: the working copy conflicts with main and needs a look. The server keeps running.");
                    return;
                }
            }
        }
        shared
            .lock()
            .await
            .say("Restarting now. Reload the page in a few seconds and join again.");
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        // Same binary path, same arguments, same environment (the keys included).
        use std::os::unix::process::CommandExt;
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("speculos"));
        let err = std::process::Command::new(exe).args(std::env::args_os().skip(1)).exec();
        shared
            .lock()
            .await
            .say(&format!("Restart failed: {err}. The server keeps running."));
    });
}

/// Pushes the feature's built change: onto main, or as a pull request.
fn ship(shared: Shared, repo: PathBuf, to: String, feature: Option<u32>) {
    spawn_in_room(feature, async move {
        let (f, title, why, numbers) = {
            let mut s = shared.lock().await;
            match s.feature() {
                Some(f) => (
                    f.number,
                    f.title.clone(),
                    f.why.clone(),
                    s.decisions
                        .iter()
                        .filter(|d| d.feature == Some(f.number))
                        .map(|d| d.number)
                        .collect::<Vec<_>>(),
                ),
                None => {
                    s.say("No feature to push.");
                    return;
                }
            }
        };
        let dir = build_dir(&repo, f, &numbers);
        let dry = std::env::var_os("SPECULOS_SHIP_DRY_RUN").is_some();
        let result = tokio::task::spawn_blocking(move || ship_now(&dir, &to, f, &title, &why, dry)).await;
        let text = match result {
            Ok(Ok(t)) => t,
            Ok(Err(e)) => format!("Could not push: {e}"),
            Err(e) => format!("Could not push: {e}"),
        };
        shared.lock().await.say(&text);
    });
}

fn ship_now(dir: &Path, to: &str, f: u32, title: &str, why: &str, dry: bool) -> Result<String> {
    if !dir.exists() {
        return Err(anyhow!("feature {f:04} is not built yet: say \"build it\" first"));
    }
    let run = |args: &[&str]| -> Result<String> {
        let out = std::process::Command::new(args[0])
            .args(&args[1..])
            .current_dir(dir)
            .output()
            .with_context(|| format!("cannot run {}", args[0]))?;
        if !out.status.success() {
            return Err(anyhow!(
                "{}: {}",
                args[..3.min(args.len())].join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    // The change is the workspace's working copy, or its parent when that is empty.
    let rev = if run(&["jj", "log", "--no-graph", "-r", "@", "-T", "empty"])? == "true" {
        "@-"
    } else {
        "@"
    };
    let summary = run(&["jj", "log", "--no-graph", "-r", rev, "-T", "description"])?;
    if summary.trim().is_empty() {
        return Err(anyhow!("the change has no description yet; is the Implementer done?"));
    }
    run(&["jj", "git", "fetch"])?;
    // Already on main: pushing it would move main back and drop newer work.
    if !run(&[
        "jj",
        "log",
        "--no-graph",
        "-r",
        &format!("{rev} & ::main@origin"),
        "-T",
        "commit_id",
    ])?
    .is_empty()
    {
        return Ok(format!(
            "\"{}\" is already on main: nothing new to push.",
            summary.lines().next().unwrap_or(title)
        ));
    }
    run(&["jj", "rebase", "-b", rev, "-d", "main@origin"])?;
    if run(&["jj", "log", "--no-graph", "-r", rev, "-T", "conflict"])? == "true" {
        return Err(anyhow!("the change conflicts with main; it needs a look before it can go"));
    }
    let head = summary.lines().next().unwrap_or(title).to_string();
    // A dry run stops here: the repository is shared, so bookmarks stay put.
    if dry {
        return Ok(format!(
            "Dry run: \"{head}\" is rebased on main with no conflicts and would go {}.",
            if to == "main" { "to main" } else { "out as a pull request" }
        ));
    }
    match to {
        "main" => {
            // Main only moves forward.
            if run(&[
                "jj",
                "log",
                "--no-graph",
                "-r",
                &format!("main@origin & ::{rev}"),
                "-T",
                "commit_id",
            ])?
            .is_empty()
            {
                return Err(anyhow!("the change does not build on main; it needs a look"));
            }
            run(&["jj", "bookmark", "set", "main", "-r", rev])?;
            run(&["jj", "git", "push", "-b", "main"])?;
            Ok(format!("Pushed to main: {head}."))
        }
        _ => {
            let branch = format!("speculos/feature-{f:04}-{}", speculos_core::model::slugify(title));
            run(&["jj", "bookmark", "set", &branch, "-r", rev])?;
            run(&["jj", "git", "push", "--allow-new", "-b", &branch])?;
            let body = format!(
                "Feature {f:04}: {title}\n\nWhy: {why}\n\n{summary}\n\nBuilt by the SpeculOS Implementer from the feature's decisions."
            );
            let url = run(&[
                "gh", "pr", "create", "--head", &branch, "--base", "main", "--title", &head, "--body", &body,
            ])?;
            Ok(format!("Pull request opened: {url}"))
        }
    }
}

/// Whether the room spoke to this agent: its full name anywhere, or the
/// first word of its name opening a turn ("Security, is ...").
fn addressed(turns: &[String], d: &Def) -> bool {
    let name = d.name.to_lowercase();
    let first = name.split_whitespace().next().unwrap_or("");
    turns.iter().any(|t| {
        let t = t.trim_start_matches(|c: char| !c.is_alphanumeric());
        t.contains(&name) || (first.len() > 3 && t.starts_with(first))
    })
}

/// Asks the moderator which of the candidate agents should speak now.
/// On any failure nobody speaks: silence is the safe default.
async fn moderate(
    shared: &Shared,
    m: &Def,
    event: &Event,
    roster: Vec<Def>,
    others: Vec<Def>,
    openrouter: Option<(Arc<str>, String)>,
) -> Vec<Def> {
    let Some((key, default)) = openrouter else { return vec![] };
    let backend = Backend::OpenRouter {
        key,
        model: m.model.clone().unwrap_or(default),
    };
    shared.lock().await.agent_status(&m.id, RunStatus::Running, "choosing who answers");
    let list = |ds: &[Def]| -> String { ds.iter().map(|d| format!("- {}: {}. {}\n", d.id, d.name, d.role)).collect() };
    let user = format!(
        "{}\nExperts at this level:\n{}\nOther experts you can hand a question to:\n{}",
        briefing(shared, event, &event.said).await,
        list(&roster),
        list(&others)
    );
    let (style, styles) = {
        let s = shared.lock().await;
        (s.settings.moderator.style, dir(&s.file).join("styles"))
    };
    let system = format!("{}{}\n\n{MODERATOR_JSON}", m.instructions, style_block(&styles, style));
    let started = std::time::Instant::now();
    let ms = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let answer = match llm::complete_usage(&backend, &system, &user, 4_000).await {
        Ok((a, usage)) => {
            shared.lock().await.agent_ran(m, ms(), usage, "moderated", true);
            a
        }
        Err(e) => {
            let mut s = shared.lock().await;
            s.agent_ran(m, ms(), llm::Usage::default(), &format!("failed: {e:#}"), false);
            s.agent_status(&m.id, RunStatus::Failed, &format!("failed: {e:#}"));
            s.say(&format!("The moderator could not answer: {e}"));
            return vec![];
        }
    };
    let json = match (answer.find('{'), answer.rfind('}')) {
        (Some(a), Some(b)) if a < b => &answer[a..=b],
        _ => "{}",
    };
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let reply = parse_moderator(&v, &m.id);
    let (why, say) = (reply.why.as_str(), reply.say.as_str());
    let picked: Vec<Def> = roster.into_iter().chain(others).filter(|d| reply.route.contains(&d.id)).collect();
    let names: Vec<&str> = picked.iter().map(|d| d.name.as_str()).collect();
    let mut s = shared.lock().await;
    let note = if !names.is_empty() {
        format!("{}: {why}", names.join(", "))
    } else if !say.is_empty() {
        s.agent_turn(m, say);
        format!("answered: {why}")
    } else {
        format!("nobody: {why}")
    };
    if let (Some(items), Some(level)) = (reply.agenda, s.level()) {
        s.set_agenda(level, items);
    }
    for a in reply.actions {
        if let Err(e) = s.act(a) {
            s.say(&e);
        }
    }
    for (number, why) in reply.promote {
        if let Err(e) = s.suggest_promote(number, &why, &m.name) {
            s.agent_log(&m.id, &format!("could not suggest promoting {number:04}: {e}"));
        }
    }
    s.agent_status(&m.id, RunStatus::Done, &note);
    picked
}

/// What the moderator answers with; appended to its instructions.
const MODERATOR_JSON: &str = r#"Answer with JSON and nothing else:
{"route": ["<expert id>", ...], "say": "your answer, when you answer a question yourself", "why": "one sentence",
 "agenda": [{"item": "HR rule when the owner left", "who": "Pieter", "done": false}],
 "do": [...]}
- "agenda": the open questions of this floor in order, each with who answers it; mark what was settled as done. Leave it out to keep the agenda as it is.
- "do" takes {"do":"down"}, {"do":"up"}, {"do":"check"} (the bellboy checks this level), {"do":"implement"} (only when people want it built),
  {"Invite": {"person": "Jan", "why": "the API shape changes", "cat": true}} (ask a person to join; "cat": true when their cat, a proxy agent, may come instead),
  {"SendBack": {"floor": "context", "reason": "contradicts context.md rule 2"}} (propose the floor to go back to; a person confirms or picks another),
  {"do":"spec","section":"Outcome","add":"Stale assets drop below 5% in a quarter"} (write what people clearly stated into a section of this floor's spec;
  use the floor's section names, one short item each, in English; skip what the spec already has). Do this even when you otherwise stay quiet.
  Leave "do" out otherwise.
- Before you call the floor settled or suggest going down, read "Gate to leave" in the room state: only when every item is [x] is it settled.
  Otherwise name what is still open.
- "promote": [{"decision": 8, "why": "one line"}] (optional): most decisions are feature decisions (DRs). Suggest promoting one to an ADR
  only when it binds other features or the whole system. People decide; leave it out otherwise."#;

/// The style block for the moderator: `styles/<style>.md` in the agents folder, when it exists.
pub(crate) fn style_block(styles: &Path, style: crate::state::Style) -> String {
    std::fs::read_to_string(styles.join(format!("{}.md", style.name())))
        .map(|t| format!("\n\n## Style\n{}", t.trim()))
        .unwrap_or_default()
}

/// What the moderator answered, checked.
#[derive(Debug, Default)]
pub struct ModeratorReply {
    pub route: Vec<String>,
    pub say: String,
    pub why: String,
    /// `None` keeps the agenda as it is.
    pub agenda: Option<Vec<crate::state::AgendaItem>>,
    pub actions: Vec<crate::state::Action>,
    /// Decisions it suggests promoting to an ADR, with why.
    pub promote: Vec<(u32, String)>,
}

/// Reads the moderator's JSON. `do` mixes the tagged form `{"do":"down"}` and
/// the object form `{"Invite": {...}}` / `{"SendBack": {...}}`, and spec edits
/// for the current floor; anything else (pushing, gates) is for people to ask
/// for and is dropped.
pub fn parse_moderator(v: &Value, moderator: &str) -> ModeratorReply {
    use crate::state::{Action, AgendaItem};
    let text = |x: &Value| x.as_str().unwrap_or("").trim().to_string();
    let agenda = v["agenda"].as_array().map(|items| {
        items
            .iter()
            .filter_map(|x| {
                let item = match x {
                    Value::String(s) => s.trim().to_string(),
                    _ => text(&x["item"]),
                };
                (!item.is_empty()).then(|| AgendaItem {
                    item,
                    who: text(&x["who"]),
                    done: x["done"].as_bool().unwrap_or(false),
                })
            })
            .collect()
    });
    let mut actions: Vec<Action> = vec![];
    for a in v["do"].as_array().into_iter().flatten() {
        if a["do"].as_str().is_some_and(|d| d.eq_ignore_ascii_case("spec")) {
            continue;
        }
        let parsed = if a.get("do").is_some() {
            serde_json::from_value::<Action>(a.clone()).ok()
        } else {
            a.as_object()
                .and_then(|o| o.iter().next())
                .and_then(|(k, body)| match k.to_lowercase().replace(['_', '-'], "").as_str() {
                    "invite" => invite_of(body),
                    "sendback" => send_back_of(body, moderator),
                    _ => None,
                })
        };
        let parsed = match parsed {
            Some(Action::SendBack { floor, reason, .. }) => Some(Action::SendBack {
                floor,
                reason,
                proposed_by: Some(moderator.to_string()),
            }),
            p => p,
        };
        if let Some(a) = parsed.filter(|a| {
            matches!(
                a,
                Action::Down { .. }
                    | Action::Up
                    | Action::Check {}
                    | Action::Implement {}
                    | Action::Invite { .. }
                    | Action::SendBack { .. }
            )
        }) {
            // The moderator never forces a gate: overriding is for people.
            actions.push(match a {
                Action::Down { into, .. } => Action::Down { into, force: false },
                a => a,
            });
        }
    }
    actions.extend(invites(v));
    // What people stated for this floor goes into its spec.
    actions.extend(spec_actions(v));
    ModeratorReply {
        route: v["route"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        say: text(&v["say"]),
        why: text(&v["why"]),
        agenda,
        actions,
        promote: promotions(v),
    }
}

/// The `"promote": [{"decision": 8, "why": "..."}]` list of an answer: decisions
/// an agent suggests promoting to an ADR. Never applied by itself; a person promotes.
pub fn promotions(v: &Value) -> Vec<(u32, String)> {
    v["promote"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let n = ["decision", "number", "dr"]
                .iter()
                .map(|k| &p[*k])
                .find(|x| !x.is_null())
                .unwrap_or(p);
            let number = n
                .as_u64()
                .or_else(|| {
                    n.as_str()
                        .and_then(|t| t.trim().trim_start_matches(['D', 'R', 'A', '-', ' ']).parse().ok())
                })
                .and_then(|n| u32::try_from(n).ok())?;
            Some((number, p["why"].as_str().unwrap_or("").trim().to_string()))
        })
        .collect()
}

/// Spec edits in an agent's answer, for the floor the room is on: the
/// `"spec": [{"section", "item"}]` list and `{"do": "spec", "section", "add"}`
/// entries in `"do"`. Empty sections and items are dropped.
pub fn spec_actions(v: &Value) -> Vec<crate::state::Action> {
    let text = |x: &Value| x.as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let mut out = vec![];
    let listed = v["spec"].as_array().into_iter().flatten();
    let done = v["do"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["do"].as_str().is_some_and(|d| d.eq_ignore_ascii_case("spec")));
    for item in listed.chain(done) {
        let Some(section) = text(&item["section"]) else { continue };
        let add = text(&item["add"]).or_else(|| text(&item["item"]));
        let remove = text(&item["remove"]);
        if add.is_none() && remove.is_none() {
            continue;
        }
        out.push(crate::state::Action::Spec {
            feature: None,
            level: None,
            section,
            add,
            remove,
            replace: None,
        });
    }
    out
}

/// An `Invite` from `{"person", "why", "cat"}`.
fn invite_of(body: &Value) -> Option<crate::state::Action> {
    let person = body["person"].as_str().or(body["who"].as_str())?.trim().to_string();
    (!person.is_empty()).then(|| crate::state::Action::Invite {
        person,
        why: body["why"].as_str().unwrap_or("").trim().to_string(),
        cat: body["cat"].as_bool().unwrap_or(false),
    })
}

/// A `SendBack` from `{"floor", "reason"}`.
fn send_back_of(body: &Value, by: &str) -> Option<crate::state::Action> {
    let floor: Level = serde_json::from_value(json!(body["floor"].as_str()?.trim().to_lowercase())).ok()?;
    Some(crate::state::Action::SendBack {
        floor,
        reason: body["reason"].as_str().unwrap_or("").trim().to_string(),
        proposed_by: Some(by.to_string()),
    })
}

/// The `invite` list of an agent's answer (the scout's, the moderator's).
pub fn invites(v: &Value) -> Vec<crate::state::Action> {
    v["invite"].as_array().into_iter().flatten().filter_map(invite_of).collect()
}

/// Fills an agent's placeholders: `{name}` (the person a cat speaks for) and `<f>` (the feature's folder).
fn fill(instructions: &str, s: &crate::state::Session) -> String {
    let mut out = instructions.to_string();
    if let Some(f) = s.feature() {
        out = out.replace("<f>", &f.folder());
        if let Some(i) = s.invites.iter().rev().find(|i| i.cat && i.feature == f.number) {
            out = out.replace("{name}", &i.person);
        }
    }
    out
}

/// What the room and the model look like to an agent.
async fn briefing(shared: &Shared, event: &Event, new: &[Segment]) -> String {
    let s = shared.lock().await;
    let mut out = format!("Model:\n{}\n{}", export::outline(&s.preview()), s.room());
    // The feature's specs, floor by floor, down to where the room is.
    if let (Some(f), Some(here)) = (s.feature().cloned(), s.level()) {
        let floors: Vec<&str> = s.floors_on().into_iter().map(Level::name).collect();
        out += &format!(
            "\nThe feature rides down {} floors ({}); the room is on the {} floor. Its specs so far:\n",
            floors.len(),
            floors.join(", "),
            here.name()
        );
        for l in s.floors_on().into_iter().filter(|l| *l <= here) {
            out += &format!("\n{}", s.spec_of(&f, l).render(&f.title));
        }
    }
    if let Some(l) = event.level {
        out += &if event.trigger == Trigger::LevelEntered {
            format!("\nThe room just arrived at the {} level. Check it now.\n", l.name())
        } else {
            format!("\nThe room delegated the {} level to agents: work it out now.\n", l.name())
        };
        // The levels above in full: a skipped level is written from them, and
        // the code level is implemented from them.
        let f = s.feature().map(|f| f.number);
        let above: String = s
            .decisions
            .iter()
            .filter(|d| d.feature.is_some() && d.feature == f && d.status == Status::Accepted && d.level.is_some_and(|x| x < l))
            .map(|d| {
                format!(
                    "\n### Decision {:04} ({} level): {}\n{}\n",
                    d.number,
                    d.level.map_or("?", Level::name),
                    d.title,
                    d.body.trim()
                )
            })
            .collect();
        if !above.is_empty() {
            out += &format!("\nThe feature's accepted decisions above this level, in full:\n{above}");
        }
        if l == Level::Code {
            out += &format!("\nFiles in the repository:\n{}\n", repo_files(&s.file));
        }
    }
    let pending: Vec<String> = s
        .suggestions
        .iter()
        .filter(|x| x.status == SuggestionStatus::Pending)
        .map(|x| format!("- {}: {}", x.id, x.summary.join("; ")))
        .collect();
    if !pending.is_empty() {
        out += &format!("\nPending suggestions:\n{}\n", pending.join("\n"));
    }
    // What was said in this feature's room, without the Moderator's tool calls.
    let here = s.feature().map(|f| f.number);
    let said: Vec<&Segment> = s
        .session_transcript()
        .iter()
        .filter(|x| x.tool.is_none() && (x.feature.is_none() || x.feature == here))
        .collect();
    let earlier: String = said[said.len().saturating_sub(40)..]
        .iter()
        .filter(|x| !new.iter().any(|n| n.id == x.id))
        .map(|x| format!("{}: {}\n", x.speaker, x.text))
        .collect();
    if !earlier.is_empty() {
        out += &format!("\nEarlier conversation:\n{earlier}");
    }
    if !new.is_empty() {
        out += &format!(
            "\nJust said:\n{}",
            new.iter().map(|x| format!("{}: {}\n", x.speaker, x.text)).collect::<String>()
        );
    }
    if event.trigger == Trigger::DecisionImplementing {
        let f = s.feature().map(|f| f.number);
        let specs: String = s
            .decisions
            .iter()
            .filter(|d| f.is_some() && d.feature == f && d.status == Status::Implementing)
            .map(|d| {
                format!(
                    "\n### Decision {:04} ({} level): {}\n{}\n",
                    d.number,
                    d.level.map_or("?", Level::name),
                    d.title,
                    d.body.trim()
                )
            })
            .collect();
        let missing: Vec<&str> = Level::ALL
            .into_iter()
            .filter(|l| {
                !s.decisions
                    .iter()
                    .any(|d| d.feature == f && d.level == Some(*l) && d.status == Status::Implementing)
            })
            .map(Level::name)
            .collect();
        out += &if specs.is_empty() {
            "\nBuild the feature in this run. Nothing is decided yet: work from its why and what.\n".to_string()
        } else {
            format!("\nBuild the feature from these decisions, in this run:\n{specs}")
        };
        if !missing.is_empty() {
            out += &format!(
                "\nNobody specified the {} level: design it yourself, in line with the decisions above, and say what you chose in the change description.\n",
                missing.join(" and ")
            );
        }
    }
    if let Some(d) = event.decision.and_then(|n| s.decisions.iter().find(|d| d.number == n)) {
        let dir = crate::state::decisions_dir(&s.file);
        out += &format!(
            "\nDecision {:04} ({:?}), file {}:\n# {}\n{}\nElements: {}\n",
            d.number,
            d.status,
            dir.join(&d.file).display(),
            d.title,
            d.body,
            d.elements.join(", ")
        );
    }
    out
}

/// One answer from the model as JSON. Plain prose counts as what the agent
/// says, except when decisions are due or it is tool-call markup.
async fn answer(backend: &Backend, system: &str, user: &str, decisions_due: bool, usage: &mut llm::Usage) -> Result<Value> {
    // A turn in the conversation is a few sentences; a delegated level is many specs.
    let (raw, used) = llm::complete_usage(backend, system, user, if decisions_due { 32_000 } else { 2_000 }).await?;
    usage.add(used);
    // Models sometimes wrap the JSON in prose or a code fence.
    let content = match (raw.find('{'), raw.rfind('}')) {
        (Some(a), Some(b)) if a < b => &raw[a..=b],
        _ => raw.as_str(),
    };
    match serde_json::from_str(content) {
        Ok(v) => Ok(v),
        Err(_)
            if !decisions_due
                && !content.trim_start().starts_with('{')
                && !content.contains("<invoke")
                && !content.contains("<parameter") =>
        {
            Ok(json!({"say": content.trim()}))
        }
        Err(e) => Err(anyhow!("answer is not valid JSON ({e}), {} characters", content.len())),
    }
}

async fn run_llm(
    shared: &Shared,
    def: &Def,
    event: &Event,
    openrouter: Option<(Arc<str>, String)>,
    usage: &mut llm::Usage,
) -> Result<String> {
    let (key, default) = openrouter.ok_or_else(|| anyhow!("llm agents need OPENROUTER_API_KEY"))?;
    let backend = Backend::OpenRouter {
        key,
        model: def.model.clone().unwrap_or(default),
    };
    let new = &event.said;
    let mut user = briefing(shared, event, new).await;
    let turns: Vec<String> = new.iter().map(|x| x.text.to_lowercase()).collect();
    if addressed(&turns, def) {
        user += "\nYou were asked directly: answer the question in \"say\", briefly, even if you said something like it before.\n";
    }
    let instructions = fill(&def.instructions, &*shared.lock().await);
    let mut system = format!("{RULES}{}\n\n{instructions}", def.role);
    // The scout is the moderator preparing a floor: same voice, same style.
    if def.id == "bellboy" {
        let (style, styles) = {
            let s = shared.lock().await;
            (s.settings.moderator.style, dir(&s.file).join("styles"))
        };
        system += &style_block(&styles, style);
    }
    // A delegated level is worked out; on arrival the bellboy decides only the obvious.
    let entered = event.trigger == Trigger::LevelEntered;
    let delegated = event.trigger == Trigger::LevelDelegated || entered;
    // Decisions must come back as JSON: one more try when they do not.
    let mut tries = if delegated { 2 } else { 1 };
    let v: Value = loop {
        tries -= 1;
        match answer(&backend, &system, &user, delegated, usage).await {
            Ok(v) => break v,
            Err(e) if tries == 0 => return Err(e),
            Err(e) => shared.lock().await.agent_log(&def.id, &format!("retrying: {e:#}")),
        }
    };
    let content = v.to_string();
    let mut say = v["say"].as_str().unwrap_or("").trim().to_string();
    // The rules guard's verdicts, kept per feature and ADR; it speaks only when one is broken.
    let checks = crate::state::overlay::parse_rules(&v);
    if !checks.is_empty() {
        let mut s = shared.lock().await;
        if let Err(e) = s.record_rules(&checks) {
            s.agent_log(&def.id, &format!("could not keep the rule checks: {e}"));
        }
    }
    if def.watches && !checks.iter().any(|c| c.1 == crate::state::RuleStatus::Broken) {
        say.clear();
    }
    // One decision, or several (a code spec per component).
    let mut drafts: Vec<Draft> = llm::draft(&content).into_iter().collect();
    drafts.extend(
        v["decisions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| serde_json::from_value::<Draft>(d.clone()).ok())
            .filter(|d| !d.title.trim().is_empty()),
    );
    // Some models escape their line breaks twice.
    let unescape = |t: &str| t.replace("\\n", "\n");
    for d in &mut drafts {
        d.context = unescape(&d.context);
        d.decision = unescape(&d.decision);
        d.consequences = unescape(&d.consequences);
        d.contract = unescape(&d.contract);
    }
    let mut s = shared.lock().await;
    for add in spec_actions(&v) {
        if let Err(e) = s.act(add) {
            s.agent_log(&def.id, &format!("could not add to the spec: {e}"));
        }
    }
    // A suggestion to promote a decision to an ADR waits on the decision for a person.
    for (number, why) in promotions(&v) {
        if let Err(e) = s.suggest_promote(number, &why, &def.name) {
            s.agent_log(&def.id, &format!("could not suggest promoting {number:04}: {e}"));
        }
    }
    let mut ops = llm::validate(&s.preview(), &content);
    let turn = (!say.is_empty()).then(|| s.agent_turn(def, &say));
    if !delegated {
        drafts.clear();
    }
    let source = format!("agent:{}", def.id);
    let said: Vec<(String, String)> = new.iter().map(|x| (x.speaker.clone(), x.text.clone())).collect();
    let seg = turn.clone().unwrap_or_else(|| s.agent_segment(def, &say));
    let mut made = 0;
    if drafts.is_empty() && !ops.is_empty() {
        drafts.push(Draft {
            title: String::new(),
            context: String::new(),
            decision: String::new(),
            consequences: String::new(),
            contract: String::new(),
            elements: vec![],
            supersedes: vec![],
        });
    }
    for d in drafts {
        let draft = (!d.title.is_empty()).then_some(d);
        s.suggest_decision(&source, &seg, std::mem::take(&mut ops), draft, said.clone());
        let id = s.suggestions.last().map(|x| x.id).unwrap_or(0);
        if let Some(x) = s.suggestions.last_mut() {
            x.level = event.level;
        }
        made += 1;
        // A delegated level needs no human approval.
        if delegated {
            if let Err(e) = s.decide(id, true) {
                s.agent_log(&def.id, &format!("could not apply: {e}"));
            }
        }
    }
    // What is still open at this level, and whether the room can move on.
    if let Some(level) = event.level {
        let list = |k: &str| -> Vec<String> {
            v[k].as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| {
                    x.as_str()
                        .map(str::to_string)
                        .or_else(|| x.get("question").or(x.get("why")).and_then(Value::as_str).map(str::to_string))
                })
                .filter(|x| !x.trim().is_empty())
                .collect()
        };
        let open = if entered { list("open") } else { vec![] };
        // A delegated code level is complete when the Specifier is done.
        let code_done = !entered && level == Level::Code && s.feature().is_some_and(|f| f.delegated.contains(&Level::Code));
        let review = list("review");
        s.set_open(level, open.clone());
        // The scout names who must answer what is open.
        let invited = if entered { invites(&v) } else { vec![] };
        let waiting = !invited.is_empty();
        for a in invited {
            if let Err(e) = s.act(a) {
                s.agent_log(&def.id, &format!("could not invite: {e}"));
            }
        }
        let mut build = code_done;
        if entered && open.is_empty() && review.is_empty() && !waiting && s.level() == Some(level) {
            if level == Level::Code {
                build = true;
            } else if let Err(e) = s.act(crate::state::Action::Down { into: None, force: true }) {
                s.say(&e);
            }
        }
        if build {
            if let Err(e) = s.implement_feature() {
                s.say(&e);
            }
        }
    }
    Ok(match (made, say.is_empty()) {
        (0, true) => "nothing to add".into(),
        (0, false) => format!("said: {say}"),
        (n, _) => format!("{n} proposal(s){}", if delegated { ", accepted" } else { "" }),
    })
}

/// The repository's tracked files, for specs that name real paths.
fn repo_files(model: &Path) -> String {
    let dir = model.parent().unwrap_or(model);
    let list = |cmd: &str, args: &[&str]| {
        let out = std::process::Command::new(cmd).args(args).current_dir(dir).output();
        out.ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default()
    };
    // A jj workspace has no .git of its own.
    let mut text = list("git", &["ls-files"]);
    if text.is_empty() {
        text = list("jj", &["file", "list"]);
    }
    // ponytail: first 600 paths; enough for this repo, a tree summary when repos grow.
    text.lines()
        .filter(|l| !l.contains("node_modules"))
        .take(600)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A jj workspace of its own for a decision, created on first use.
fn decision_workspace(repo: &Path, number: u32) -> Result<PathBuf> {
    agent_workspace(repo, &format!("d{number:04}"))
}

/// A jj workspace of the agents beside the repository, created on first use.
/// Adding one snapshots the repository's working copy, which keeps its files;
/// a stale working copy is reported, never updated, since that can drop files.
pub fn agent_workspace(repo: &Path, name: &str) -> Result<PathBuf> {
    let path = agents_dir(repo).join(name);
    if !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let out = std::process::Command::new("jj")
            .args(["workspace", "add", "--name", name])
            .arg(&path)
            .current_dir(repo)
            .output()
            .context("cannot run jj")?;
        if !out.status.success() {
            return Err(anyhow!("jj workspace add: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    Ok(path)
}

/// Where the Implementer built a feature: per feature, or per decision in older runs.
pub(crate) fn build_dir(repo: &Path, f: u32, decisions: &[u32]) -> PathBuf {
    let base = agents_dir(repo);
    std::iter::once(format!("f{f:04}"))
        .chain(decisions.iter().map(|n| format!("d{n:04}")))
        .map(|name| base.join(name))
        .find(|p| p.exists())
        .unwrap_or_else(|| base.join(format!("f{f:04}")))
}

/// The code diff of the open feature: the Implementer's change, or else the
/// repository's uncommitted code (records under speculos/ left out).
pub(crate) fn feature_diff(repo: &Path, f: Option<(u32, Vec<u32>)>) -> (String, String) {
    let jj = |dir: &Path, args: &[&str]| {
        std::process::Command::new("jj")
            .args(args)
            .current_dir(dir)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default()
    };
    if let Some((f, ds)) = f {
        let dir = build_dir(repo, f, &ds);
        if dir.exists() {
            let rev = if jj(&dir, &["log", "--no-graph", "-r", "@", "-T", "empty"]).trim() == "true" {
                "@-"
            } else {
                "@"
            };
            return (format!("built in {}", dir.display()), jj(&dir, &["diff", "--git", "-r", rev]));
        }
    }
    let root = jj(repo, &["root"]).trim().to_string();
    let root = if root.is_empty() { repo.to_path_buf() } else { PathBuf::from(root) };
    (
        "uncommitted in the repository".into(),
        jj(&root, &["diff", "--git", "-r", "@", "~glob:speculos/**", "~glob:**/*.c4"]),
    )
}

fn agents_dir(repo: &Path) -> PathBuf {
    let name = repo.file_name().map_or("repo".into(), |n| n.to_string_lossy().to_string());
    repo.with_file_name(format!("{name}-agents"))
}

/// The environment a restricted agent gets: what a shell and Claude Code's own
/// login need. A list of what may pass, so a new key never leaks by default.
const PLAIN_ENV: [&str; 7] = ["HOME", "USER", "LOGNAME", "TERM", "TMPDIR", "LANG", "LC_ALL"];

/// Commands that get around a restricted agent's list: pushing, and running
/// any program through jj.
const DENIED: [&str; 4] = [
    "Bash(jj *git push*)",
    "Bash(jj *util exec*)",
    "Bash(jj *--config*)",
    "Bash(jj *--tool*)",
];

/// The Claude Code flags for a run that has only these tools, whatever your own
/// settings, hooks and MCP servers say. A rule for an MCP server is allowed as
/// it is; any other tool that no rule names does not exist.
pub(crate) fn restricted_args(rules: &[String], denied: &[&str]) -> Vec<String> {
    // `Bash(jj *)` gives Bash.
    let mut names: Vec<&str> = rules
        .iter()
        .filter_map(|t| t.split('(').next())
        .filter(|t| !t.starts_with("mcp__"))
        .collect();
    names.sort_unstable();
    names.dedup();
    let mut args = ["--restricted", "--strict-mcp-config", "--permission-mode", "dontAsk", "--tools"]
        .map(String::from)
        .to_vec();
    args.push(names.join(","));
    args.push("--disallowedTools".into());
    args.extend(denied.iter().map(|d| d.to_string()));
    args
}

/// The Claude Code flags for what an agent may do.
fn permission_args(def: &Def) -> Vec<String> {
    let mut args: Vec<String> = vec![];
    if def.restricted {
        args = restricted_args(&def.tools, &DENIED);
    } else {
        // Your own Claude Code settings: permissions, hooks, CLAUDE.md. A tool
        // list in the agent file only adds to them.
        args.extend(["--strict-mcp-config", "--setting-sources", "user,project,local"].map(String::from));
    }
    if !def.tools.is_empty() {
        args.push("--allowedTools".into());
        args.extend(def.tools.iter().cloned());
    }
    args
}

async fn run_claude(shared: &Shared, def: &Def, event: &Event, repo: &Path, usage: &mut llm::Usage) -> Result<Ran> {
    let cwd = match (def.workspace, event.decision) {
        // Building a feature: one workspace per feature.
        (Workspace::Decision, _) if event.trigger == Trigger::DecisionImplementing => {
            let f = shared
                .lock()
                .await
                .feature()
                .map(|f| f.number)
                .ok_or_else(|| anyhow!("no open feature"))?;
            agent_workspace(repo, &format!("f{f:04}"))?
        }
        (Workspace::Decision, Some(n)) => decision_workspace(repo, n)?,
        (Workspace::Decision, None) => return Err(anyhow!("{} works per decision; run it on one", def.name)),
        (Workspace::Repo, _) => repo.to_path_buf(),
    };
    let brief = briefing(shared, event, &[]).await;
    let instructions = fill(&def.instructions, &*shared.lock().await);
    let prompt = format!("{instructions}\n\nYou work in {}.\n\n{brief}", cwd.display());
    shared.lock().await.agent_log(&def.id, &format!("working in {}", cwd.display()));
    let mut cmd = tokio::process::Command::new("claude");
    cmd.arg("-p")
        .arg(&prompt)
        .args(["--output-format", "stream-json", "--verbose"])
        .args(["--no-session-persistence"])
        .args(permission_args(def))
        .current_dir(&cwd);
    if def.restricted {
        cmd.env_clear()
            .envs(PLAIN_ENV.iter().filter_map(|k| Some((k, std::env::var_os(k)?))))
            // Not your own shell: zsh reads ~/.zshenv for every command, and
            // keys exported there would come back in.
            .env("SHELL", "/bin/bash");
    }
    cmd.env("PATH", path_with_speculos())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(m) = &def.model {
        cmd.args(["--model", m]);
    }
    let mut child = cmd.spawn().context("cannot start claude (Claude Code)")?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut result: Option<(String, bool)> = None;
    let mut tasks: Vec<Value> = vec![];
    // What a builder wrote last: a step once something follows it, else its final message.
    let builds = event.trigger == Trigger::DecisionImplementing;
    let mut step: Option<String> = None;
    while let Some(line) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        match v["type"].as_str() {
            Some("assistant") => {
                for c in v["message"]["content"].as_array().into_iter().flatten() {
                    if let Some(t) = step.take() {
                        shared.lock().await.report(def, Report::Step, &t);
                    }
                    if builds && c["type"] == "text" {
                        step = c["text"].as_str().map(str::to_string);
                    }
                    let note = match c["type"].as_str() {
                        Some("text") => c["text"].as_str().map(|t| t.trim().to_string()),
                        // Its task list, kept with TodoWrite or with TaskCreate and TaskUpdate.
                        Some("tool_use") if matches!(c["name"].as_str(), Some("TodoWrite" | "TaskCreate" | "TaskUpdate")) => {
                            let input = &c["input"];
                            match c["name"].as_str() {
                                Some("TodoWrite") => tasks = input["todos"].as_array().cloned().unwrap_or_default(),
                                Some("TaskCreate") => tasks.push(json!({
                                    "content": input["subject"].as_str().or(input["description"].as_str()).unwrap_or("part"),
                                    "activeForm": input["activeForm"],
                                    "status": "pending",
                                })),
                                _ => {
                                    let i = input["taskId"]
                                        .as_str()
                                        .and_then(|n| n.parse::<usize>().ok())
                                        .or(input["taskId"].as_u64().map(|n| n as usize));
                                    if let Some(t) = i.and_then(|i| tasks.get_mut(i.saturating_sub(1))) {
                                        if let Some(st) = input["status"].as_str() {
                                            t["status"] = json!(st);
                                        }
                                    }
                                }
                            }
                            let mut s = shared.lock().await;
                            let now = crate::state::now_ms();
                            let started = s.agent_runs.get(&def.id).map_or(now, |r| r.at);
                            let p = Progress::from_todos(&Value::Array(tasks.clone()), started, now);
                            let line = p.as_ref().map(|p| format!("{}/{} parts done", p.done, p.parts.len()));
                            if let Some(r) = s.agent_runs.get_mut(&def.id) {
                                r.progress = p;
                            }
                            line
                        }
                        Some("tool_use") => Some(format!("{} {}", c["name"].as_str().unwrap_or("tool"), brief_input(&c["input"]))),
                        _ => None,
                    };
                    if let Some(n) = note.filter(|n| !n.is_empty()) {
                        shared.lock().await.agent_log(&def.id, &n);
                    }
                }
            }
            Some("result") => {
                let text = v["result"].as_str().unwrap_or("").trim().to_string();
                usage.add(llm::Usage::of(&v["usage"]));
                result = Some((text, v["is_error"].as_bool().unwrap_or(false)));
            }
            _ => {}
        }
    }
    let status = child.wait().await?;
    if let Some(t) = step.filter(|t| result.as_ref().is_none_or(|(text, _)| text != t.trim())) {
        shared.lock().await.report(def, Report::Step, &t);
    }
    let (text, failed) = result.ok_or_else(|| anyhow!("claude ended without a result ({status})"))?;
    if failed || !status.success() {
        return Err(anyhow!("claude: {text}"));
    }
    let stuck = builds && asks(&text);
    if builds {
        let kind = if stuck { Report::Stuck } else { Report::Done };
        let text = if text.is_empty() { "I am done." } else { &text };
        shared.lock().await.report(def, kind, text);
    } else if !text.is_empty() {
        shared.lock().await.agent_turn(def, &text);
    }
    let note = format!("{} in {}", if stuck { "stopped with a question" } else { "finished" }, cwd.display());
    Ok(Ran { note, stuck })
}

/// Whether a builder's last message is a question it cannot go on without: it
/// starts with `Question:`, as its instructions say.
fn asks(text: &str) -> bool {
    text.trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
        .starts_with("question:")
}

/// PATH with this speculos binary first, so agents can run `speculos`.
pub(crate) fn path_with_speculos() -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .into_iter()
        .collect();
    dirs.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    std::env::join_paths(dirs).unwrap_or_default()
}

/// A tool call in one short line: the command, path or pattern it was given.
fn brief_input(input: &Value) -> String {
    let s = ["command", "file_path", "pattern", "path", "description"]
        .iter()
        .find_map(|k| input[k].as_str())
        .unwrap_or("");
    let s: String = s.chars().take(120).collect();
    s.replace('\n', " ")
}

/// Lists agents with what they are doing, for the API.
pub fn listing(folder: &Path, runs: &std::collections::HashMap<String, Run>) -> Value {
    json!(load(folder)
        .into_iter()
        .map(|d| {
            let run = runs.get(&d.id).cloned().unwrap_or_default();
            json!({"agent": d, "run": run})
        })
        .collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    #[test]
    fn progress_follows_the_task_list() {
        let todos = serde_json::json!([
            {"content": "Theme colours", "status": "completed", "activeForm": "Adding theme colours"},
            {"content": "Canvas", "status": "in_progress", "activeForm": "Colouring the canvas"},
            {"content": "Tests", "status": "pending", "activeForm": "Running tests"}
        ]);
        let p = super::Progress::from_todos(&todos, 0, 60_000).unwrap();
        assert_eq!((p.done, p.parts.len(), p.left_ms), (1, 3, Some(120_000)));
        assert_eq!(p.current.as_deref(), Some("Colouring the canvas"));
    }

    #[test]
    fn an_expert_is_addressed_by_name() {
        let d = super::parse("security", "---\nname: Security reviewer\nrole: r\nruntime: llm\n---\n").unwrap();
        let t = |s: &str| vec![s.to_lowercase()];
        assert!(super::addressed(&t("Security, mag dat?"), &d));
        assert!(super::addressed(&t("Wat vindt de security reviewer?"), &d));
        assert!(!super::addressed(&t("De security van de webhook is goed."), &d));
    }

    use super::*;

    #[test]
    fn the_moderator_keeps_an_agenda_and_invites() {
        use crate::state::Action;
        let v = json!({
            "route": ["architect"],
            "say": "HR rule first; Pieter?",
            "agenda": [{"item": "HR rule", "who": "Pieter", "done": false}, {"item": "Slack or mail", "done": true}, {"who": "x"}],
            "do": [
                {"do": "down"},
                {"Invite": {"person": "Jan", "why": "API shape", "cat": true}},
                {"SendBack": {"floor": "Context", "reason": "contradicts context.md rule 2"}},
                {"do": "ship", "to": "main"},
                {"do": "gate", "override_reason": "trust me"},
                {"SendBack": {"floor": "basement"}}
            ],
            "invite": [{"person": "Sofie", "why": "owner"}]
        });
        let r = parse_moderator(&v, "moderator");
        assert_eq!(r.route, ["architect"]);
        let agenda = r.agenda.unwrap();
        assert_eq!(agenda.len(), 2);
        assert_eq!((agenda[0].who.as_str(), agenda[1].done), ("Pieter", true));
        assert_eq!(r.actions.len(), 4, "{:?}", r.actions);
        assert!(matches!(r.actions[0], Action::Down { force: false, .. }));
        assert!(matches!(&r.actions[1], Action::Invite { person, cat: true, .. } if person == "Jan"));
        assert!(matches!(&r.actions[2], Action::SendBack { floor: Level::Context, proposed_by: Some(p), .. } if p == "moderator"));
        assert!(matches!(&r.actions[3], Action::Invite { person, cat: false, .. } if person == "Sofie"));
        // No agenda key: the agenda stays as it is.
        assert!(parse_moderator(&json!({"say": "hi"}), "m").agenda.is_none());
    }

    #[test]
    fn the_moderator_and_the_rules_guard_suggest_promoting_never_promote() {
        use crate::state::Action;
        let v = json!({
            "say": "",
            "do": [{"do": "promote", "number": 8}, {"do": "down"}],
            "promote": [{"decision": 8, "why": "Every feature links out the same way"}, {"decision": "ADR-3"}, {"title": "no number"}]
        });
        let r = parse_moderator(&v, "moderator");
        assert_eq!(
            r.promote,
            [(8, "Every feature links out the same way".to_string()), (3, String::new())]
        );
        // Promoting is for people: a promote in "do" is dropped.
        assert!(r.actions.iter().all(|a| !matches!(a, Action::Promote { .. })));
        assert_eq!(r.actions.len(), 1);
        assert!(promotions(&json!({"say": "hi"})).is_empty());
    }

    #[test]
    fn the_moderator_and_experts_write_the_spec() {
        use crate::state::Action;
        let v = json!({
            "say": "",
            "do": [{"do": "spec", "section": "Outcome", "add": "Fewer stale assets"}, {"do": "down"}],
            "spec": [{"section": "Who", "item": "Asset owners"}, {"section": "", "item": "dropped"}]
        });
        let r = parse_moderator(&v, "moderator");
        let specs: Vec<(String, Option<String>)> = r
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::Spec { section, add, .. } => Some((section.clone(), add.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            specs,
            [
                ("Who".to_string(), Some("Asset owners".to_string())),
                ("Outcome".to_string(), Some("Fewer stale assets".to_string()))
            ]
        );
        assert!(r.actions.iter().any(|a| matches!(a, Action::Down { force: false, .. })));
        assert_eq!(spec_actions(&v).len(), 2);
    }

    #[test]
    fn the_scout_invites_who_must_answer() {
        let v = json!({"open": ["HR rule"], "invite": [{"person": "pieter", "why": "HR rule", "question": 1}, {"why": "nobody"}]});
        let got = invites(&v);
        assert_eq!(got.len(), 1);
        assert!(matches!(&got[0], crate::state::Action::Invite { person, .. } if person == "pieter"));
    }

    #[test]
    fn a_missing_style_file_adds_nothing() {
        let dir = std::env::temp_dir().join(format!("speculos-styles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("kris.md"), "Short and clear.\n").unwrap();
        assert_eq!(style_block(&dir, crate::state::Style::Kris), "\n\n## Style\nShort and clear.");
        assert_eq!(style_block(&dir, crate::state::Style::Jessy), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_example_rules_guard_watches_on_its_own() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/knowledge-hub/speculos/agents/rules-guard.md"
        );
        // The demo workspace is private and not checked in.
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let d = parse("rules-guard.md", &text).unwrap();
        assert!(d.enabled && d.watches && !d.moderates);
        assert_eq!(d.on, [Trigger::DecisionAccepted, Trigger::Conversation]);
        assert_eq!(d.model.as_deref(), Some("anthropic/claude-haiku-5.5"));
    }

    #[test]
    fn the_implementer_gets_only_its_list() {
        let text = include_str!("../../../speculos/agents/implementer.md");
        let args = permission_args(&parse("implementer.md", text).unwrap());
        assert!(args.contains(&"--restricted".to_string()) && !args.contains(&"--setting-sources".to_string()));
        let allowed = &args[args.iter().position(|a| a == "--allowedTools").unwrap() + 1..];
        let commands: Vec<&str> = allowed
            .iter()
            .filter(|a| a.starts_with("Bash") || a.starts_with("Web"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            commands,
            [
                "Bash(npm ci --ignore-scripts)",
                "Bash(npm test)",
                "Bash(npm test *)",
                "Bash(cargo build)",
                "Bash(cargo build *)",
                "Bash(cargo test)",
                "Bash(cargo test *)",
                "Bash(tsc *)",
                "Bash(npx --no-install tsc *)",
                "Bash(jj *)",
                "WebFetch(domain:registry.npmjs.org)",
            ]
        );
        assert!(PLAIN_ENV.iter().all(|k| !k.contains("KEY") && !k.contains("TOKEN")));
    }

    #[test]
    fn a_question_is_the_start_of_the_last_message() {
        assert!(asks("**Question:** which port?") && asks("question: mail or Slack?"));
        assert!(!asks("Done. Tests pass.\nQuestion: none") && !asks(""));
    }

    #[test]
    fn an_agent_without_restricted_keeps_your_settings() {
        let d = parse("t.md", "---\nname: T\nruntime: claude\ntools: [Read]\n---\n").unwrap();
        assert_eq!(
            permission_args(&d),
            ["--strict-mcp-config", "--setting-sources", "user,project,local", "--allowedTools", "Read"]
        );
    }

    #[test]
    fn a_definition_reads_and_toggles() {
        let text = "---\nname: Security reviewer\nruntime: llm\non: [conversation, decision.accepted]\nenabled: true\n---\n\nLook for missing authentication.\n";
        let d = parse("security.md", text).unwrap();
        assert_eq!((d.id.as_str(), d.runtime, d.workspace), ("security", Runtime::Llm, Workspace::Repo));
        assert_eq!(d.on, [Trigger::Conversation, Trigger::DecisionAccepted]);
        assert_eq!(d.instructions, "Look for missing authentication.");
        assert!(parse("x.md", "no front matter").is_err());

        let dir = std::env::temp_dir().join(format!("speculos-agents-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("security.md"), text).unwrap();
        set_enabled(&dir, "security", false).unwrap();
        let back = load(&dir);
        assert!(!back[0].enabled);
        assert_eq!(back[0].instructions, d.instructions);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
