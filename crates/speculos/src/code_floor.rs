//! The Code floor: build a feature in the code repository and open its draft
//! pull request.
//!
//! When the room says "build it" and the server knows a code repository
//! (`--code-repo`) and the agent service (`--agent`), the server
//!
//! 1. fetches the remote and adds a git worktree on `speculos/<n>-<slug>`
//!    from the remote's default branch, next to the repository in
//!    `.speculos-worktrees/` (the repository's own working copy is never touched);
//! 2. sends every floor's spec, the decisions (DRs and ADRs) and the scenarios
//!    to the agent service (`POST /api/jobs/implement`), where the Claude Agent
//!    SDK builds, tests and commits; its steps come back into the room;
//! 3. pushes the branch and opens a draft pull request with `gh`, or, in a dry
//!    run (the default), only writes the pull request's body and the command
//!    that would open it.
//!
//! What happened is kept in the feature's folder, `code.json`, and shown with
//! the feature (`code`, `prPreview`, `artifacts`).
//!
//! A child of `state`, so it works on the session directly.

use super::Session;
use crate::server::Shared;
use anyhow::{anyhow, bail, Context as _, Result};
use serde::Serialize;
use serde_json::{json, Value};
use speculos_core::decision::{Level, Scope, Status};
use speculos_core::feature::Feature;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the code lives and whether pull requests are real.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSettings {
    /// A local clone of the code repository; no Code floor builds without it.
    pub repo: Option<PathBuf>,
    /// The git remote to fetch from and push to.
    pub remote: String,
    /// Do everything up to the local commit, then only show the PR command.
    pub dry_run: bool,
    /// `owner/name` on GitHub; from the remote's URL when not given.
    pub github: Option<String>,
}

impl Default for CodeSettings {
    fn default() -> Self {
        CodeSettings {
            repo: None,
            remote: "origin".into(),
            dry_run: true,
            github: None,
        }
    }
}

/// What the Code floor did for a feature: `features/<feature>/code.json`.
#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeRecord {
    pub branch: String,
    pub worktree: String,
    pub base: String,
    pub commits: Vec<String>,
    pub diff_stat: String,
    pub summary: String,
    pub tests_passed: Option<bool>,
    pub ms: u64,
    pub tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pr_preview: Option<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<Value>,
}

/// The job the agent service runs.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub feature: u32,
    pub title: String,
    pub why: String,
    pub what: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    pub specs: String,
    pub decisions: String,
    pub scenarios: String,
    pub workdir: String,
    pub branch: String,
    pub base: String,
    pub dry_run: bool,
}

/// The branch a feature's code lands on: `speculos/7-ping-owners`.
pub fn branch_name(number: u32, title: &str) -> String {
    format!("speculos/{number}-{}", speculos_core::model::slugify(title))
}

/// The feature's worktree, next to the repository, never inside it:
/// `<parent>/.speculos-worktrees/<repo>/<n>-<slug>`.
pub fn worktree_dir(repo: &Path, number: u32, title: &str) -> PathBuf {
    let name = repo.file_name().map_or("repo".into(), |n| n.to_string_lossy().to_string());
    repo.parent()
        .unwrap_or(Path::new("/"))
        .join(".speculos-worktrees")
        .join(name)
        .join(format!("{number}-{}", speculos_core::model::slugify(title)))
}

/// `owner/name` from a GitHub remote URL (https or ssh).
pub fn github_slug(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let rest = rest.trim_end_matches(".git");
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !name.is_empty() && parts.next().is_none()).then(|| format!("{owner}/{name}"))
}

/// A floor's spec sections: name and items.
pub type FloorSpec = (Level, Vec<(String, Vec<String>)>);

/// What goes into the pull request's description.
pub struct PrInput<'a> {
    pub feature: &'a Feature,
    /// Per floor that has one: the floor and its spec's sections.
    pub specs: Vec<FloorSpec>,
    /// `DR 0003 Title` and `ADR 0002 Title` lines.
    pub decisions: Vec<String>,
    /// Scenario names, from the `.feature` files.
    pub scenarios: Vec<String>,
    pub commits: &'a [String],
    pub diff_stat: &'a str,
    pub tests_passed: Option<bool>,
    pub summary: &'a str,
}

/// The draft pull request's description.
pub fn pr_body(p: &PrInput) -> String {
    let f = p.feature;
    let mut out = String::new();
    if let Some(issue) = f.issue.as_deref().filter(|i| !i.trim().is_empty()) {
        out += &format!("Refs {}\n\n", issue.trim());
    }
    out += &format!("## Why\n\n{}\n", if f.why.trim().is_empty() { "(not given)" } else { f.why.trim() });
    if !f.what.trim().is_empty() {
        out += &format!("\n## What\n\n{}\n", f.what.trim());
    }
    if !p.specs.is_empty() {
        out += "\n## Specs\n";
        for (level, sections) in &p.specs {
            out += &format!("\n**{} floor**\n", level.title());
            for (name, items) in sections.iter().filter(|(_, i)| !i.is_empty()) {
                out += &format!("- {name}: {}\n", items.join("; "));
            }
        }
    }
    if !p.decisions.is_empty() {
        out += "\n## Decisions\n\n";
        for d in &p.decisions {
            out += &format!("- {d}\n");
        }
    }
    if !p.scenarios.is_empty() {
        out += "\n## Scenarios\n\n";
        for s in &p.scenarios {
            out += &format!("- {s}\n");
        }
    }
    out += "\n## Change\n\n";
    if !p.summary.trim().is_empty() {
        let summary: Vec<&str> = p.summary.lines().filter(|l| !l.trim_start().starts_with("TESTS:")).collect();
        out += &format!("{}\n\n", summary.join("\n").trim());
    }
    for c in p.commits {
        out += &format!("- {c}\n");
    }
    if !p.diff_stat.trim().is_empty() {
        out += &format!("\n```\n{}\n```\n", p.diff_stat.trim_matches('\n'));
    }
    out += &format!(
        "\nTests: {}\n",
        match p.tests_passed {
            Some(true) => "passed",
            Some(false) => "failed",
            None => "not run",
        }
    );
    out += &format!(
        "\n---\nMade by speculOS agents: specified floor by floor by the room (feature {:04}), built by the Implementer.\n",
        f.number
    );
    out
}

/// The command that opens the draft pull request; the body is read from a file.
pub fn pr_command(github: &str, branch: &str, base: &str, title: &str, body_file: &Path) -> Vec<String> {
    [
        "gh",
        "pr",
        "create",
        "--draft",
        "--repo",
        github,
        "--head",
        branch,
        "--base",
        base,
        "--title",
        title,
        "--body-file",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([body_file.display().to_string()])
    .collect()
}

/// A command as one line a person can paste in a shell.
pub fn shell_line(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@".contains(c)) {
                a.clone()
            } else {
                format!("'{}'", a.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Scenario names in Gherkin text.
pub fn scenario_names(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix("Scenario:").or_else(|| l.strip_prefix("Scenario Outline:")))
        .map(|s| s.trim().to_string())
        .collect()
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .context("cannot run git")?;
    if !out.status.success() {
        bail!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The worktree the agent builds in.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub worktree: PathBuf,
    pub branch: String,
    /// The remote's default branch, e.g. `main`.
    pub default_branch: String,
    /// The commit the branch started from.
    pub base: String,
}

/// Fetches, then adds (or reuses) the feature's worktree and branch.
pub fn prepare(repo: &Path, remote: &str, number: u32, title: &str) -> Result<Prepared> {
    git(repo, &["fetch", "--quiet", remote]).context("fetching the remote")?;
    let head = git(repo, &["symbolic-ref", "--short", &format!("refs/remotes/{remote}/HEAD")]).unwrap_or_else(|_| format!("{remote}/main"));
    let default_branch = head.strip_prefix(&format!("{remote}/")).unwrap_or("main").to_string();
    let branch = branch_name(number, title);
    let worktree = worktree_dir(repo, number, title);
    if !worktree.join(".git").exists() {
        std::fs::create_dir_all(worktree.parent().unwrap_or(repo))?;
        let wt = worktree.display().to_string();
        if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
            git(repo, &["worktree", "add", &wt, &branch])?;
        } else {
            git(repo, &["worktree", "add", "--no-track", "-b", &branch, &wt, &head])?;
        }
        // Checks need the packages; installing them is not the agent's job.
        // A link is no folder to `.gitignore`: the agent stages files by name.
        let modules = repo.join("node_modules");
        if modules.is_dir() && !worktree.join("node_modules").exists() {
            let _ = std::os::unix::fs::symlink(&modules, worktree.join("node_modules"));
        }
    }
    let base = git(&worktree, &["merge-base", "HEAD", &head])?;
    Ok(Prepared {
        worktree,
        branch,
        default_branch,
        base,
    })
}

/// The remote's URL, for the GitHub `owner/name`.
fn remote_url(repo: &Path, remote: &str) -> Option<String> {
    git(repo, &["remote", "get-url", remote]).ok()
}

/// Pushes the branch and opens the draft pull request; returns its URL.
fn open_pr(p: &Prepared, remote: &str, cmd: &[String]) -> Result<String> {
    if git(&p.worktree, &["ls-files", "--", "node_modules"]).is_ok_and(|o| !o.is_empty()) {
        bail!("the change includes node_modules; not pushing it");
    }
    git(&p.worktree, &["push", "-u", remote, &p.branch]).context("pushing the branch")?;
    let out = Command::new(&cmd[0])
        .args(&cmd[1..])
        .current_dir(&p.worktree)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .context("cannot run gh")?;
    if !out.status.success() {
        bail!("gh pr create: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .rev()
        .find(|l| l.starts_with("https://"))
        .map(str::to_string)
        .ok_or_else(|| anyhow!("gh did not print the pull request's URL"))
}

impl Session {
    /// The Code floor builds through the agent service when both are set up.
    pub fn code_floor_ready(&self) -> bool {
        self.settings.code.repo.is_some() && self.agent.is_some()
    }

    fn code_record(&self, f: &Feature) -> Option<CodeRecord> {
        let text = std::fs::read_to_string(self.feature_dir(f).join("code.json")).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn save_code_record(&self, f: &Feature, r: &CodeRecord) {
        let dir = self.feature_dir(f);
        let text = serde_json::to_string_pretty(r).unwrap_or_default();
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("code.json"), text)) {
            eprintln!("code floor: cannot write code.json of {}: {e}", f.folder());
        }
    }

    /// Adds the Code floor's record to a feature's JSON for the UI.
    pub(super) fn decorate_code(&self, f: &Feature, v: &mut Value) {
        if let Some(r) = self.code_record(f) {
            v["prPreview"] = r.pr_preview.clone().unwrap_or(Value::Null);
            v["artifacts"] = json!(r.artifacts);
            v["code"] = json!(r);
        }
    }

    /// Every floor's spec that has something in it, with its sections.
    fn code_specs(&self, f: &Feature) -> Vec<FloorSpec> {
        Level::ALL
            .into_iter()
            .map(|l| (l, self.spec_of(f, l)))
            .filter(|(_, s)| !s.is_empty())
            .map(|(l, s)| (l, s.sections))
            .collect()
    }

    /// The feature's live decisions and the house rules, as one-liners and as text.
    fn code_decisions(&self, f: &Feature) -> (Vec<String>, String) {
        let live = |s: Status| matches!(s, Status::Accepted | Status::Implementing | Status::Implemented);
        let mut lines = vec![];
        let mut text = String::new();
        for d in &self.decisions {
            let kind = match d.scope {
                Scope::Architecture if live(d.status) => "ADR",
                Scope::Feature if d.feature == Some(f.number) && live(d.status) => "DR",
                _ => continue,
            };
            lines.push(format!("{kind} {:04} {}", d.number, d.title));
            text += &format!("## {kind} {:04}: {}\n\n{}\n\n", d.number, d.title, d.body.trim());
        }
        (lines, text)
    }

    /// The `.feature` files in the feature's folder: names and full text.
    fn code_scenarios(&self, f: &Feature) -> (Vec<String>, String) {
        let mut found = vec![];
        super::feature_files::walk(&self.feature_dir(f), "", 0, &mut found);
        found.retain(|p| p.ends_with(".feature"));
        found.sort();
        let (mut names, mut text) = (vec![], String::new());
        for p in found {
            let t = std::fs::read_to_string(self.feature_dir(f).join(&p)).unwrap_or_default();
            names.extend(scenario_names(&t));
            text += &format!("### {p}\n\n```gherkin\n{}\n```\n\n", t.trim());
        }
        (names, text)
    }
}

/// The agent service's job endpoint, from its AG-UI URL.
fn jobs_url(agent: &str) -> Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(agent).context("the agent URL")?;
    url.set_path("/api/jobs/implement");
    url.set_query(None);
    Ok(url)
}

/// The Implementer's definition, for its run record in the activity log.
fn implementer(s: &Session) -> crate::agents::Def {
    crate::agents::load(&crate::agents::dir(&s.file))
        .into_iter()
        .find(|d| d.id == "implementer")
        .or_else(|| crate::agents::parse("implementer", "---\nname: Implementer\nruntime: claude\n---\n").ok())
        .expect("a built-in definition parses")
}

/// Builds a feature on the Code floor, in the background and in its room.
pub fn build(shared: Shared, feature: Option<u32>) {
    crate::agents::spawn_in_room(feature, async move {
        let started = std::time::Instant::now();
        let id = "implementer";
        let ready = {
            let mut s = shared.lock().await;
            s.agent_status(id, crate::agents::RunStatus::Running, "building on the Code floor");
            let def = implementer(&s);
            s.build_started(&def);
            s.feature().cloned().zip(s.settings.code.repo.clone()).zip(s.agent.clone())
        };
        let Some(((f, repo), agent)) = ready else {
            let mut s = shared.lock().await;
            s.agent_status(id, crate::agents::RunStatus::Failed, "no feature, code repository or agent service");
            s.build_ended(false);
            return;
        };
        let result = run(&shared, &f, &repo, &agent).await;
        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut s = shared.lock().await;
        let def = implementer(&s);
        match result {
            Ok(Built {
                note,
                usage,
                model,
                cost_usd,
            }) => {
                s.agent_ran_priced(&def, ms, usage, &note, true, model.as_deref(), cost_usd);
                s.agent_status(id, crate::agents::RunStatus::Done, &note);
                s.build_ended(true);
            }
            Err(e) => {
                s.agent_ran(&def, ms, crate::llm::Usage::default(), &format!("failed: {e:#}"), false);
                s.agent_status(id, crate::agents::RunStatus::Failed, &format!("{e:#}"));
                s.report(&def, super::Report::Failed, &format!("I could not build it: {e:#}"));
                s.build_ended(false);
            }
        }
    });
}

/// A finished build: what to log, the tokens, the model and what the job says it cost.
struct Built {
    note: String,
    usage: crate::llm::Usage,
    model: Option<String>,
    cost_usd: Option<f64>,
}

async fn run(shared: &Shared, f: &Feature, repo: &Path, agent: &str) -> Result<Built> {
    let code = shared.lock().await.settings.code.clone();
    let (repo2, remote, n, title) = (repo.to_path_buf(), code.remote.clone(), f.number, f.title.clone());
    let p = tokio::task::spawn_blocking(move || prepare(&repo2, &remote, n, &title)).await??;
    let (job, specs, decisions, scenarios) = {
        let mut s = shared.lock().await;
        s.say(&format!(
            "The Implementer builds \"{}\" on branch {} in a worktree of its own{}.",
            f.title,
            p.branch,
            if code.dry_run { " (dry run: no push, no pull request)" } else { "" }
        ));
        s.log_event(
            f,
            "code",
            json!({"step": "worktree", "branch": p.branch, "worktree": p.worktree, "base": p.base}),
        );
        let specs = s.code_specs(f);
        let spec_text: String = specs
            .iter()
            .map(|(l, _)| format!("## {} floor\n\n{}\n", l.title(), s.spec_of(f, *l).render(&f.title)))
            .collect();
        let (decisions, decision_text) = s.code_decisions(f);
        let (scenarios, scenario_text) = s.code_scenarios(f);
        let job = Job {
            feature: f.number,
            title: f.title.clone(),
            why: f.why.clone(),
            what: f.what.clone(),
            issue: f.issue.clone(),
            specs: spec_text,
            decisions: decision_text,
            scenarios: scenario_text,
            workdir: p.worktree.display().to_string(),
            branch: p.branch.clone(),
            base: p.base.clone(),
            dry_run: code.dry_run,
        };
        (job, specs, decisions, scenarios)
    };
    let done = stream_job(shared, agent, &job).await?;
    if !done["ok"].as_bool().unwrap_or(false) {
        bail!("{}", done["error"].as_str().unwrap_or("the agent failed"));
    }
    let usage = crate::llm::Usage {
        prompt: done["tokens"]["prompt"].as_u64().unwrap_or(0),
        completion: done["tokens"]["completion"].as_u64().unwrap_or(0),
    };
    let commits: Vec<String> = done["commits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str().map(str::to_string))
        .collect();
    let diff_stat = done["diffStat"].as_str().unwrap_or("").to_string();
    let summary = done["summary"].as_str().unwrap_or("").to_string();
    let tests_passed = done["testsPassed"].as_bool();
    let body = pr_body(&PrInput {
        feature: f,
        specs,
        decisions,
        scenarios,
        commits: &commits,
        diff_stat: &diff_stat,
        tests_passed,
        summary: &summary,
    });
    let github = code
        .github
        .clone()
        .or_else(|| remote_url(repo, &code.remote).as_deref().and_then(github_slug))
        .ok_or_else(|| anyhow!("cannot tell the GitHub repository from remote {}", code.remote))?;
    let body_file = {
        let s = shared.lock().await;
        let dir = s.feature_dir(f);
        std::fs::create_dir_all(&dir)?;
        dir.join("pr-body.md")
    };
    std::fs::write(&body_file, &body)?;
    let cmd = pr_command(&github, &p.branch, &p.default_branch, &f.title, &body_file);
    let line = shell_line(&cmd);
    let mut record = CodeRecord {
        branch: p.branch.clone(),
        worktree: p.worktree.display().to_string(),
        base: p.base.clone(),
        commits: commits.clone(),
        diff_stat,
        summary: summary.clone(),
        tests_passed,
        ms: done["ms"].as_u64().unwrap_or(0),
        tokens: usage.total(),
        ..Default::default()
    };
    let tests = match tests_passed {
        Some(true) => "tests pass",
        Some(false) => "tests fail",
        None => "tests not run",
    };
    let note = if code.dry_run {
        record.pr_preview = Some(json!({"branch": p.branch, "command": line, "body": body}));
        println!("code floor (dry run): {line}");
        let mut s = shared.lock().await;
        s.save_code_record(f, &record);
        s.log_event(f, "pr-preview", json!({"branch": p.branch, "command": line, "commits": commits}));
        let mut ff = s
            .features
            .iter()
            .find(|x| x.number == f.number)
            .cloned()
            .unwrap_or_else(|| f.clone());
        ff.branch = Some(p.branch.clone());
        s.save_feature(ff);
        s.say(&format!(
            "The Implementer committed {} change(s) on {}, {tests}. Dry run: the draft pull request is ready to open, nothing was pushed.",
            commits.len(),
            p.branch
        ));
        format!("dry run: {} commit(s) on {}", commits.len(), p.branch)
    } else {
        let (p2, remote, cmd2) = (p.clone(), code.remote.clone(), cmd.clone());
        let url = tokio::task::spawn_blocking(move || open_pr(&p2, &remote, &cmd2)).await??;
        record
            .artifacts
            .push(json!({"kind": "pr", "url": url, "status": "in-review", "branch": p.branch}));
        let mut s = shared.lock().await;
        s.save_code_record(f, &record);
        s.log_event(f, "pr", json!({"url": url, "branch": p.branch, "commits": commits}));
        let mut ff = s
            .features
            .iter()
            .find(|x| x.number == f.number)
            .cloned()
            .unwrap_or_else(|| f.clone());
        ff.branch = Some(p.branch.clone());
        ff.pr = Some(url.clone());
        s.save_feature(ff);
        s.say(&format!(
            "The Implementer committed {} change(s), {tests}. Draft pull request: {url}",
            commits.len()
        ));
        format!("draft pull request {url}")
    };
    {
        let text: String = summary.lines().filter(|l| !l.starts_with("TESTS:")).collect::<Vec<_>>().join(" ");
        let text = if text.trim().is_empty() { "I am done." } else { text.trim() };
        let mut s = shared.lock().await;
        let def = implementer(&s);
        s.report(&def, super::Report::Done, text);
    }
    Ok(Built {
        note,
        usage,
        model: done["model"].as_str().map(str::to_string),
        cost_usd: done["costUsd"].as_f64(),
    })
}

/// Sends the job and relays its events into the room; returns the `done` event.
async fn stream_job(shared: &Shared, agent: &str, job: &Job) -> Result<Value> {
    let id = "implementer";
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()?;
    let mut resp = client
        .post(jobs_url(agent)?)
        .json(job)
        .send()
        .await
        .context("cannot reach the agent service")?;
    if !resp.status().is_success() {
        let status = resp.status();
        bail!("agent service: {status} {}", resp.text().await.unwrap_or_default().trim());
    }
    let (mut buf, mut current, mut done) = (Vec::<u8>::new(), None::<String>, None::<Value>);
    let started = super::now_ms();
    // A job that says nothing for this long is stuck.
    let idle = std::time::Duration::from_secs(20 * 60);
    while let Some(chunk) = tokio::time::timeout(idle, resp.chunk()).await.context("the agent went quiet")?? {
        buf.extend_from_slice(&chunk);
        while let Some(i) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
            let mut s = shared.lock().await;
            match v["type"].as_str() {
                Some("step" | "text") => {
                    let t: String = v["text"].as_str().unwrap_or("").chars().take(300).collect();
                    s.agent_log(id, &t);
                }
                Some("todos") => {
                    let p = crate::agents::Progress::from_todos(&v["todos"], started, super::now_ms());
                    let now = p.as_ref().and_then(|p| p.current.clone());
                    if let Some(p) = &p {
                        s.agent_log(id, &format!("{}/{} parts done", p.done, p.parts.len()));
                    }
                    if let Some(r) = s.agent_runs.get_mut(id) {
                        r.progress = p;
                    }
                    // One short line in the room when the agent starts a new part.
                    if now.is_some() && now != current {
                        s.say(&format!("Implementer: {}", now.clone().unwrap_or_default()));
                        current = now;
                    }
                }
                Some("done") => done = Some(v),
                _ => {}
            }
        }
    }
    done.ok_or_else(|| anyhow!("the agent service ended without a result"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feature() -> Feature {
        let mut f = Feature::new(
            7,
            "Block search engines from indexing the dev sites",
            "Dev pages compete with prod.",
            "2026-12-18",
        );
        f.issue = Some("#132".into());
        f.what = "Only prod is indexable.".into();
        f
    }

    #[test]
    fn names_and_places() {
        assert_eq!(branch_name(7, "Block search engines!"), "speculos/7-block-search-engines");
        assert_eq!(
            worktree_dir(Path::new("/w/Knowledge/incubator-knowledge-hub"), 7, "Block it"),
            Path::new("/w/Knowledge/.speculos-worktrees/incubator-knowledge-hub/7-block-it")
        );
        assert_eq!(
            github_slug("https://github.com/datamindedbe/incubator-knowledge-hub").as_deref(),
            Some("datamindedbe/incubator-knowledge-hub")
        );
        assert_eq!(github_slug("git@github.com:o/n.git").as_deref(), Some("o/n"));
        assert_eq!(github_slug("https://gitlab.com/o/n"), None);
        assert_eq!(
            scenario_names("Feature: x\n  Scenario: dev disallows\n  Scenario Outline: y\n"),
            ["dev disallows", "y"]
        );
    }

    #[test]
    fn the_pr_body_says_why_what_was_decided_and_who_made_it() {
        let f = feature();
        let commits = vec!["abc123 Block indexing outside prod".to_string()];
        let body = pr_body(&PrInput {
            feature: &f,
            specs: vec![(
                Level::Idea,
                vec![
                    ("Acceptance".into(), vec!["dev robots.txt disallows all".into()]),
                    ("Empty".into(), vec![]),
                ],
            )],
            decisions: vec![
                "DR 0004 One isIndexable helper".into(),
                "ADR 0002 Notifications live in the server".into(),
            ],
            scenarios: vec!["dev disallows crawlers".into()],
            commits: &commits,
            diff_stat: " src/lib/build-audience.ts | 6 ++++++\n 1 file changed",
            tests_passed: Some(true),
            summary: "Added isIndexable().\nTESTS: passed",
        });
        assert!(body.starts_with("Refs #132\n\n## Why\n\nDev pages compete with prod.\n"));
        assert!(body.contains("## What\n\nOnly prod is indexable."));
        assert!(body.contains("- Acceptance: dev robots.txt disallows all\n"));
        assert!(!body.contains("Empty"));
        assert!(body.contains("- DR 0004 One isIndexable helper\n- ADR 0002"));
        assert!(body.contains("## Scenarios\n\n- dev disallows crawlers"));
        assert!(body.contains("Added isIndexable().") && !body.contains("TESTS:"));
        assert!(body.contains("- abc123 Block indexing outside prod"));
        assert!(body.contains("Tests: passed"));
        assert!(body.contains("Made by speculOS agents"));
    }

    #[test]
    fn the_dry_run_command_opens_a_draft_on_the_real_repository() {
        let cmd = pr_command(
            "datamindedbe/incubator-knowledge-hub",
            "speculos/7-block-it",
            "main",
            "Block search engines from indexing the dev sites",
            Path::new("/tmp/x/pr-body.md"),
        );
        assert_eq!(&cmd[..4], ["gh", "pr", "create", "--draft"]);
        assert_eq!(
            shell_line(&cmd),
            "gh pr create --draft --repo datamindedbe/incubator-knowledge-hub --head speculos/7-block-it --base main \
             --title 'Block search engines from indexing the dev sites' --body-file /tmp/x/pr-body.md"
        );
        assert_eq!(shell_line(&["it's".into()]), r"'it'\''s'");
    }

    #[test]
    fn code_settings_default_to_a_dry_run() {
        let c = CodeSettings::default();
        assert!(c.dry_run && c.repo.is_none() && c.remote == "origin");
        assert_eq!(
            jobs_url("http://127.0.0.1:4323/api/copilotkit").unwrap().as_str(),
            "http://127.0.0.1:4323/api/jobs/implement"
        );
    }

    #[test]
    fn a_worktree_is_added_from_the_remote_and_reused() {
        let tmp = std::env::temp_dir().join(format!("speculos-code-floor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (origin, repo) = (tmp.join("origin"), tmp.join("clone"));
        std::fs::create_dir_all(&origin).unwrap();
        let sh = |dir: &Path, args: &[&str]| {
            let ok = Command::new("git")
                .args(args)
                .current_dir(dir)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        sh(&origin, &["init", "-q", "-b", "main"]);
        std::fs::write(origin.join("README.md"), "hi\n").unwrap();
        sh(&origin, &["add", "README.md"]);
        sh(&origin, &["commit", "-q", "-m", "first"]);
        sh(&tmp, &["clone", "-q", origin.to_str().unwrap(), "clone"]);
        let p = prepare(&repo, "origin", 3, "Do a thing").unwrap();
        assert_eq!(p.branch, "speculos/3-do-a-thing");
        assert_eq!(p.default_branch, "main");
        assert!(p.worktree.starts_with(tmp.join(".speculos-worktrees")));
        assert!(p.worktree.join("README.md").exists());
        // The clone's own working copy stays on main.
        assert_eq!(git(&repo, &["branch", "--show-current"]).unwrap(), "main");
        let again = prepare(&repo, "origin", 3, "Do a thing").unwrap();
        assert_eq!((again.worktree, again.base), (p.worktree, p.base));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
