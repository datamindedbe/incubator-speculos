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
use crate::state::{Segment, SuggestionStatus};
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
    #[serde(default)]
    pub workspace: Workspace,
    /// The C4 levels it takes part in; every level when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<Level>,
    /// Picks which agents speak after a pause in the conversation, instead of all of them.
    #[serde(default)]
    pub moderates: bool,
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
    pub at: u64,
    /// The parts of a long job, from the agent's own task list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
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
    fn from_todos(todos: &Value, started: u64, now: u64) -> Option<Progress> {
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
- "spec": items for the spec of the floor the room is on (optional): [{"section": "Rules", "item": "An owner gets at most one reminder a week"}]. Use the floor's section names. Add only what the room agreed on or what is plainly missing; people can remove items.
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

/// Starts the agent layer: triggers in, runs out.
pub fn spawn(shared: Shared, mut rx: mpsc::UnboundedReceiver<Event>, openrouter: Option<(Arc<str>, String)>, repo: PathBuf) {
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            // Pushing is done by fixed commands, never by a model.
            if event.trigger == Trigger::Restart {
                restart(shared.clone(), repo.clone());
                continue;
            }
            if event.trigger == Trigger::Ship {
                ship(shared.clone(), repo.clone(), event.agent.clone().unwrap_or_default());
                continue;
            }
            let folder = dir(&shared.lock().await.file);
            // Who is in the room at this level, when there is a feature.
            let roster: Option<Vec<String>> = {
                let s = shared.lock().await;
                let level = s.level();
                s.feature().zip(level).map(|(f, l)| f.at(l).to_vec())
            };
            let defs = load(&folder);
            let mut chosen: Vec<Def> = vec![];
            for def in defs.iter().filter(|d| !d.moderates).cloned() {
                let wanted = match (&event.agent, event.trigger) {
                    (Some(id), _) => *id == def.id,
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
            tokio::spawn(async move {
                // A moderator answers questions itself or hands them to an expert:
                // one on the level's roster, or another one when the question needs it.
                let moderator = defs.iter().find(|d| d.moderates && d.enabled);
                if let (Some(m), None, Trigger::Conversation) = (moderator, &event.agent, event.trigger) {
                    let mut others = vec![];
                    for d in defs.iter().filter(|d| {
                        !d.moderates && d.enabled && d.on.contains(&Trigger::Conversation) && !chosen.iter().any(|c| c.id == d.id)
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
                }
                for def in chosen {
                    let (shared, event, openrouter, repo) = (shared.clone(), event.clone(), openrouter.clone(), repo.clone());
                    tokio::spawn(async move {
                        let id = def.id.clone();
                        shared
                            .lock()
                            .await
                            .agent_status(&id, RunStatus::Running, &format!("started on {:?}", event.trigger));
                        let result = match def.runtime {
                            Runtime::Llm => run_llm(&shared, &def, &event, openrouter).await,
                            Runtime::Claude => run_claude(&shared, &def, &event, &repo).await,
                        };
                        let mut s = shared.lock().await;
                        match result {
                            Ok(note) => {
                                if event.trigger == Trigger::DecisionImplementing {
                                    s.say(&format!("{}: {note}", def.name));
                                    s.implemented();
                                }
                                s.agent_status(&id, RunStatus::Done, &note)
                            }
                            Err(e) => {
                                eprintln!("agent {id}: {e:#}");
                                s.agent_status(&id, RunStatus::Failed, &format!("{e:#}"));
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
fn restart(shared: Shared, repo: PathBuf) {
    tokio::spawn(async move {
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
fn ship(shared: Shared, repo: PathBuf, to: String) {
    tokio::spawn(async move {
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
    let system = format!(
        "{}\n\nAnswer with JSON: {{\"route\": [\"<expert id>\", ...], \"say\": \"your answer, when you answer a question yourself\", \"do\": [{{\"do\": \"down\"}}], \"why\": \"one sentence\"}} and nothing else. \"do\" takes {{\"do\":\"down\"}}, {{\"do\":\"up\"}}, {{\"do\":\"check\"}} (the bellboy checks this level) and {{\"do\":\"implement\"}} (only when people want it built); leave it out otherwise.",
        m.instructions
    );
    let answer = match llm::complete(&backend, &system, &user, 1_200).await {
        Ok(a) => a,
        Err(e) => {
            let mut s = shared.lock().await;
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
    let route: Vec<&str> = v["route"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let why = v["why"].as_str().unwrap_or("");
    let say = v["say"].as_str().unwrap_or("").trim();
    let actions: Vec<crate::state::Action> = v["do"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| serde_json::from_value(a.clone()).ok())
        // Pushing and other outward steps are for people to ask for, not the moderator.
        .filter(|a| {
            use crate::state::Action::*;
            matches!(a, Down { .. } | Up | Check {} | Implement {})
        })
        .collect();
    let picked: Vec<Def> = roster
        .into_iter()
        .chain(others)
        .filter(|d| route.contains(&d.id.as_str()))
        .collect();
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
    for a in actions {
        if let Err(e) = s.act(a) {
            s.say(&e);
        }
    }
    s.agent_status(&m.id, RunStatus::Done, &note);
    picked
}

/// What the room and the model look like to an agent.
async fn briefing(shared: &Shared, event: &Event, new: &[Segment]) -> String {
    let s = shared.lock().await;
    let mut out = format!("Model:\n{}\n{}", export::outline(&s.preview()), s.room());
    // The feature's specs, floor by floor, down to where the room is.
    if let (Some(f), Some(here)) = (s.feature().cloned(), s.level()) {
        out += &format!("\nThe feature rides down six floors (idea, domain, context, container, component, code); the room is on the {} floor. Its specs so far:\n", here.name());
        for l in Level::ALL.into_iter().filter(|l| *l <= here) {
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
    let said = s.session_transcript();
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
async fn answer(backend: &Backend, system: &str, user: &str, decisions_due: bool) -> Result<Value> {
    // A turn in the conversation is a few sentences; a delegated level is many specs.
    let raw = llm::complete(backend, system, user, if decisions_due { 32_000 } else { 2_000 }).await?;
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

async fn run_llm(shared: &Shared, def: &Def, event: &Event, openrouter: Option<(Arc<str>, String)>) -> Result<String> {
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
    let system = format!("{RULES}{}\n\n{}", def.role, def.instructions);
    // A delegated level is worked out; on arrival the bellboy decides only the obvious.
    let entered = event.trigger == Trigger::LevelEntered;
    let delegated = event.trigger == Trigger::LevelDelegated || entered;
    // Decisions must come back as JSON: one more try when they do not.
    let mut tries = if delegated { 2 } else { 1 };
    let v: Value = loop {
        tries -= 1;
        match answer(&backend, &system, &user, delegated).await {
            Ok(v) => break v,
            Err(e) if tries == 0 => return Err(e),
            Err(e) => shared.lock().await.agent_log(&def.id, &format!("retrying: {e:#}")),
        }
    };
    let content = v.to_string();
    let say = v["say"].as_str().unwrap_or("").trim().to_string();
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
    for item in v["spec"].as_array().into_iter().flatten() {
        let (Some(section), Some(text)) = (item["section"].as_str(), item["item"].as_str()) else { continue };
        let add = crate::state::Action::Spec { level: None, section: section.into(), add: Some(text.into()), remove: None };
        if let Err(e) = s.act(add) {
            s.agent_log(&def.id, &format!("could not add to the spec: {e}"));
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
        if code_done {
            s.implement_feature();
        }
        if entered && open.is_empty() && review.is_empty() && s.level() == Some(level) {
            if level == Level::Code {
                s.implement_feature();
            } else if let Err(e) = s.act(crate::state::Action::Down { into: None, force: true }) {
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

async fn run_claude(shared: &Shared, def: &Def, event: &Event, repo: &Path) -> Result<String> {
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
    let prompt = format!("{}\n\nYou work in {}.\n\n{brief}", def.instructions, cwd.display());
    shared.lock().await.agent_log(&def.id, &format!("working in {}", cwd.display()));
    let mut cmd = tokio::process::Command::new("claude");
    cmd.arg("-p")
        .arg(&prompt)
        .args(["--output-format", "stream-json", "--verbose"])
        // Your own Claude Code settings: permissions, hooks, CLAUDE.md. A tool
        // list in the agent file only adds to them.
        .args([
            "--setting-sources",
            "user,project,local",
            "--strict-mcp-config",
            "--no-session-persistence",
        ])
        .current_dir(&cwd)
        .env("PATH", path_with_speculos())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if !def.tools.is_empty() {
        cmd.arg("--allowedTools").args(&def.tools);
    }
    if let Some(m) = &def.model {
        cmd.args(["--model", m]);
    }
    let mut child = cmd.spawn().context("cannot start claude (Claude Code)")?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut result: Option<(String, bool)> = None;
    let mut tasks: Vec<Value> = vec![];
    while let Some(line) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        match v["type"].as_str() {
            Some("assistant") => {
                for c in v["message"]["content"].as_array().into_iter().flatten() {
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
                result = Some((text, v["is_error"].as_bool().unwrap_or(false)));
            }
            _ => {}
        }
    }
    let status = child.wait().await?;
    let (text, failed) = result.ok_or_else(|| anyhow!("claude ended without a result ({status})"))?;
    if failed || !status.success() {
        return Err(anyhow!("claude: {text}"));
    }
    if !text.is_empty() {
        shared.lock().await.agent_turn(def, &text);
    }
    Ok(format!("finished in {}", cwd.display()))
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
