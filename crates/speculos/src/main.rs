//! `speculos` — command line and server.
//!
//! Every mutating command produces core operations. When a server is running
//! on the same model file the operations are sent to it (so every open
//! browser updates live); otherwise the file is edited directly.

mod activity;
mod agents;
mod git;
mod llm;
mod mcp;
mod scribe;
mod server;
mod specs;
mod state;
mod tracks;
mod tts;
mod workspace;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};
use speculos_core::interpret::{self, Command as VoiceCommand};
use speculos_core::lint::Severity;
use speculos_core::ops::{ElementPatch, Op};
use speculos_core::{
    export, lint, ops, view, ContextPattern, FlowStep, Interaction, Kind, Lens, Model, Status, SubdomainType, TermKind, ViewKind,
};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

const SKILL: &str = include_str!("../../../skills/speculos/SKILL.md");

#[derive(Parser)]
#[command(name = "speculos", version, about = "Shared understanding of software architecture", long_about = None)]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Clone)]
struct Global {
    /// Model folder or deprecated YAML file (default: nearest speculos/ folder or speculos.yaml)
    #[arg(short, long, global = true, env = "SPECULOS_FILE")]
    file: Option<PathBuf>,
    /// Running speculos server to send changes to
    #[arg(long, global = true, env = "SPECULOS_SERVER", default_value = "http://127.0.0.1:4321")]
    server: String,
    /// Never talk to a server; edit the file directly
    #[arg(long, global = true)]
    offline: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a model: a speculos/ folder of LikeC4 files
    Init {
        #[arg(long)]
        name: Option<String>,
        /// Start from a small example model
        #[arg(long)]
        example: bool,
    },
    /// Write the model as a folder of LikeC4 files, one per system, context and flow.
    /// The YAML file is left in place; delete it once you have checked the folder.
    Convert {
        /// The folder to create (default: `speculos/` next to the file)
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Serve the web UI, the API and live voice integration
    Serve {
        #[arg(short, long, default_value_t = 4321, env = "SPECULOS_PORT")]
        port: u16,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Directory with the built web UI
        #[arg(long)]
        web_dir: Option<PathBuf>,
        /// Voice interpreter: off, rules, llm, hybrid, or claude (one Claude Code session with your settings does everything)
        #[arg(long, default_value = "rules")]
        interpreter: String,
        /// Apply voice suggestions without review
        #[arg(long)]
        auto_apply: bool,
        /// Serve the model from a remote git repository: clone it, then commit
        /// and push every edit and pull remote changes. `--file` is then the
        /// path inside the repository (default: its speculos/ folder, or its
        /// speculos.yaml).
        #[arg(long)]
        repo: Option<String>,
        /// Branch to clone with --repo (default: the remote's default branch)
        #[arg(long, requires = "repo")]
        branch: Option<String>,
        /// Where to keep the clone (default: ~/.cache/speculos/<repo>)
        #[arg(long, requires = "repo")]
        checkout: Option<PathBuf>,
        /// AG-UI endpoint of the chat agent (see agent/); shows the Chat tab
        #[arg(long, env = "SPECULOS_AGENT_URL")]
        agent: Option<String>,
        /// ElevenLabs API key: transcribe voice with Scribe v3 Live through
        /// this server instead of the local voice service
        #[arg(long, env = "ELEVENLABS_API_KEY", hide_env_values = true)]
        elevenlabs_key: Option<String>,
        /// OpenRouter API key: run the LLM interpreter on OpenRouter instead
        /// of a local Ollama
        #[arg(long, env = "OPENROUTER_API_KEY", hide_env_values = true)]
        openrouter_key: Option<String>,
        /// Model for the LLM interpreter on OpenRouter [default: anthropic/claude-haiku-5.5]
        #[arg(long, env = "SPECULOS_LLM_MODEL")]
        llm_model: Option<String>,
        /// The floors features stop at, top to bottom, e.g. `idea,context,container,code`
        /// (default: all six); the others are skipped
        #[arg(long, value_delimiter = ',')]
        floors: Vec<String>,
        /// Speak the moderator's turns out loud (needs an ElevenLabs key)
        #[arg(long)]
        moderator_voice: bool,
        /// Speak every agent's turns out loud, each with its own voice (needs an ElevenLabs key)
        #[arg(long)]
        agent_voices: bool,
        /// Quiet time in ms before the moderator and the agents answer
        #[arg(long, default_value_t = state::DEFAULT_PAUSE_MS)]
        pause_ms: u64,
        /// A local clone of the code repository: on the Code floor the agent
        /// service (--agent) builds the feature in a worktree next to it
        #[arg(long, env = "SPECULOS_CODE_REPO")]
        code_repo: Option<PathBuf>,
        /// The git remote of --code-repo to fetch from and push to
        #[arg(long, default_value = "origin")]
        code_remote: String,
        /// Stop at the local commit and only show the `gh pr create --draft`
        /// command; `false` pushes the branch and opens the draft pull request
        #[arg(long, env = "SPECULOS_CODE_DRY_RUN", default_value_t = true, action = clap::ArgAction::Set)]
        code_dry_run: bool,
        /// GitHub `owner/name` for the pull request (default: from the remote's URL)
        #[arg(long)]
        code_github: Option<String>,
    },
    /// Print the model as an outline (the best way for an agent to read it)
    Show {
        #[arg(long)]
        json: bool,
    },
    /// Compute a view: landscape, context:<system>, containers:<system>, components:<container>
    View {
        #[arg(default_value = "landscape")]
        view: String,
        #[arg(long, default_value = "all")]
        lens: String,
        #[arg(long)]
        flow: Option<String>,
    },
    /// List the views that exist for this model
    Views,
    /// Check the model for problems
    Lint {
        /// Exit with an error on warnings too
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        json: bool,
    },
    /// Check the specs in speculos/specs and the results of their scenarios; fails when one is
    /// broken, failed or did not run. Run the tests first
    CheckSpecs {
        /// The Cucumber JSON the tests wrote (default: target/cucumber.json next to the model)
        #[arg(long)]
        results: Option<PathBuf>,
    },
    /// Apply JSON operations (argument or stdin)
    Apply {
        /// JSON op, array of ops, or {"ops": [...]}; `-` or empty reads stdin
        ops: Option<String>,
        /// Validate only
        #[arg(long)]
        dry_run: bool,
    },
    /// Add an element
    Add {
        /// person, system, container or component
        kind: String,
        name: String,
        /// Parent element (id or name)
        #[arg(long = "in")]
        parent: Option<String>,
        /// Archetype, e.g. service, database, queue, webapp
        #[arg(long = "type", short = 't')]
        archetype: Option<String>,
        #[arg(long)]
        tech: Option<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        external: bool,
        #[arg(long)]
        id: Option<String>,
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Bounded context the element belongs to
        #[arg(long)]
        context: Option<String>,
    },
    /// Relate two elements
    Relate {
        from: String,
        to: String,
        label: Option<String>,
        #[arg(long)]
        tech: Option<String>,
        /// sync, async or data
        #[arg(long, short = 'i')]
        interaction: Option<String>,
        #[arg(long)]
        status: Option<String>,
    },
    /// Change fields of an element (empty string clears a field)
    Update {
        target: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long = "type", short = 't')]
        archetype: Option<String>,
        #[arg(long)]
        tech: Option<String>,
        /// Logo: a technology name (`python`, `postgresql`) or an image URL; empty clears
        #[arg(long)]
        logo: Option<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        external: Option<bool>,
        /// Bounded context ("" clears)
        #[arg(long)]
        context: Option<String>,
    },
    /// Remove an element (with its children and relationships)
    Remove { target: String },
    /// Remove the relationships between two elements
    Unrelate { from: String, to: String },
    /// Move an element to another parent
    Move {
        target: String,
        #[arg(long = "in")]
        parent: Option<String>,
    },
    /// Define a flow: speculos flow "Checkout" --step "customer>web:Places order" --step ...
    Flow {
        name: String,
        #[arg(long = "step", required = true)]
        steps: Vec<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        /// How to draw it: diagram (numbered arrows on the boxes) or sequence
        #[arg(long)]
        style: Option<String>,
    },
    /// Add or update a bounded context
    Context {
        name: String,
        /// core, supporting or generic
        #[arg(long = "type", short = 't')]
        subdomain: Option<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        id: Option<String>,
        /// IRI namespace of the context's ontology
        #[arg(long)]
        namespace: Option<String>,
        /// Remove the context, its terms and its context-map relations
        #[arg(long)]
        remove: bool,
    },
    /// Relate two bounded contexts on the context map
    Map {
        upstream: String,
        downstream: String,
        /// Patterns: partnership, shared-kernel, customer-supplier, conformist,
        /// anticorruption-layer, open-host-service, published-language, separate-ways
        #[arg(long = "pattern", short = 'p')]
        patterns: Vec<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// Define a term of the ubiquitous language (or update it)
    Define {
        name: String,
        /// The definition
        definition: Option<String>,
        #[arg(long, short = 'c')]
        context: Option<String>,
        /// concept, entity, value-object, aggregate, domain-event, command, policy, service, read-model, role
        #[arg(long, short = 'k')]
        kind: Option<String>,
        #[arg(long = "alias", short = 'a')]
        aliases: Vec<String>,
        /// A word not to use for this concept
        #[arg(long = "avoid")]
        avoid: Vec<String>,
        #[arg(long)]
        aggregate: Option<String>,
        #[arg(long = "is-a")]
        is_a: Option<String>,
        /// Corresponding term in another context
        #[arg(long = "maps-to")]
        maps_to: Vec<String>,
        /// Element implementing the concept
        #[arg(long = "implemented-by")]
        implemented_by: Vec<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// Associate two terms: speculos relate-terms order contains "order line" --card "1..*"
    RelateTerms {
        from: String,
        verb: String,
        to: String,
        #[arg(long = "card")]
        cardinality: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// Print the ubiquitous language, per bounded context
    Glossary { context: Option<String> },
    /// Import a domain ontology (Turtle/OWL) as terms of a bounded context
    Import {
        /// owl (Turtle)
        format: String,
        file: PathBuf,
        /// Bounded context for terms whose ontology doesn't name one
        #[arg(long, short = 'c')]
        context: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Interpret a sentence as a voice command would (dry run unless --apply)
    Say {
        text: String,
        #[arg(long)]
        apply: bool,
        /// View the speaker is looking at (gives context to "add a cache")
        #[arg(long)]
        view: Option<String>,
    },
    /// Show the live transcript from the running server
    Transcript {
        #[arg(long)]
        since: Option<u64>,
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// List voice suggestions from the running server
    Suggestions {
        #[arg(long)]
        all: bool,
    },
    /// Accept a voice suggestion
    Accept { id: u64 },
    /// Reject a voice suggestion
    Reject { id: u64 },
    /// Propose a decision (an ADR); it waits as a suggestion until the room accepts it
    Decide {
        /// The choice made, e.g. "OpenRouter for the chat agent"
        title: String,
        /// What was decided
        #[arg(long)]
        decision: String,
        /// Why it came up: the problem, options and forces
        #[arg(long, default_value = "")]
        context: String,
        /// What follows from it
        #[arg(long, default_value = "")]
        consequences: String,
        /// What it fixes that others build on: an endpoint, message or signature
        #[arg(long, default_value = "")]
        contract: String,
        /// Model changes that carry it out, as a JSON array of operations
        #[arg(long)]
        ops: Option<String>,
        /// Element ids it is about, e.g. the component a code spec is for
        #[arg(long, value_delimiter = ',')]
        elements: Vec<String>,
        /// Numbers of earlier decisions it replaces
        #[arg(long, value_delimiter = ',')]
        supersedes: Vec<u32>,
    },
    /// Start a feature request: `speculos feature "Decision notifications" --why "..."`
    Feature {
        title: String,
        /// The problem and who has it
        #[arg(long)]
        why: String,
        /// What it does
        #[arg(long)]
        what: Option<String>,
    },
    /// Change the open feature's title, why or what
    Describe {
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        why: Option<String>,
        #[arg(long)]
        what: Option<String>,
    },
    /// One C4 level down, into an element or the one the last decisions are about
    Down { into: Option<String> },
    /// One C4 level up
    Up,
    /// End the session and start a new one
    Session { title: Option<String> },
    /// Reopen an earlier decision; the next decision on it supersedes it
    Review { decision: u32 },
    /// Hand levels to agents: `speculos delegate component code` (`--back` takes them back)
    Delegate {
        /// context, container, component or code
        levels: Vec<String>,
        #[arg(long)]
        back: bool,
    },
    /// Build the open feature from its accepted decisions: the Implementer designs missing levels
    Implement,
    /// Rebuild the running server on the latest main and restart it
    Restart,
    /// Model Context Protocol server on stdio: track tools for agents (see `speculos::mcp`)
    Mcp,
    /// Open a pull request for the built feature
    Ship,
    /// Skip a level (the current one when not given): the Specifier writes its decisions
    Skip {
        /// context, container or component
        level: Option<String>,
    },
    /// Invite a person to the floor: `speculos invite Jan --why "API shape changes" --cat`
    Invite {
        person: String,
        #[arg(long, default_value = "")]
        why: String,
        /// Their cat (a proxy agent) may come instead
        #[arg(long)]
        cat: bool,
    },
    /// Propose sending the feature back to a floor; `--confirm` confirms the pending one
    /// (to its floor, or to the floor given), `--dismiss` drops it
    #[command(name = "sendback")]
    SendBack {
        /// idea, domain, context, container, component or code
        floor: Option<String>,
        #[arg(long, default_value = "")]
        reason: String,
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        dismiss: bool,
    },
    /// Promote a decision to an ADR (a house rule for every feature): `speculos promote 8 --why "..."`
    Promote {
        number: u32,
        #[arg(long)]
        why: Option<String>,
        /// Who promotes it (default: $USER)
        #[arg(long)]
        by: Option<String>,
    },
    /// Make an ADR a feature decision (DR) again
    Demote {
        number: u32,
        #[arg(long)]
        by: Option<String>,
    },
    /// Pass the floor's gate and ride down; `--override "reason"` when it is not green
    Gate {
        #[arg(long = "override")]
        override_reason: Option<String>,
    },
    /// Add or remove people and agents at a level: `speculos participants --add security --remove Ana`
    Participants {
        /// context, container, component or code; the current level when left out
        #[arg(long)]
        level: Option<String>,
        #[arg(long)]
        add: Vec<String>,
        #[arg(long)]
        remove: Vec<String>,
    },
    /// List decisions, or set one's status: `speculos decisions 7 implemented`
    Decisions {
        number: Option<u32>,
        /// accepted, rejected, implementing, implemented or superseded
        status: Option<String>,
    },
    /// List agents, or start one: `speculos agents run implementer --decision 7`
    Agents {
        /// `run`
        action: Option<String>,
        /// The agent to run
        id: Option<String>,
        /// Run it on this decision
        #[arg(long)]
        decision: Option<u32>,
    },
    /// Undo the last change (running server)
    Undo,
    /// Redo (running server)
    Redo,
    /// Export: json, outline, glossary, owl (Turtle), mermaid, structurizr
    Export {
        format: String,
        #[arg(long, default_value = "landscape")]
        view: String,
        /// With mermaid: a sequence flow, drawn at the level of --view
        #[arg(long)]
        flow: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Manage the agent skill
    Skill {
        #[command(subcommand)]
        cmd: SkillCmd,
    },
}

#[derive(Subcommand)]
enum SkillCmd {
    /// Install the speculos agent skill into a project (default .claude/skills/speculos)
    Install {
        #[arg(long, default_value = ".claude/skills")]
        dir: PathBuf,
    },
    /// Print the skill
    Print,
}

fn parse_opt<T: std::str::FromStr<Err = String>>(v: Option<String>) -> Result<Option<T>> {
    v.map(|s| s.parse::<T>().map_err(|e| anyhow!(e))).transpose()
}

struct Ctx {
    g: Global,
    file: PathBuf,
    http: reqwest::Client,
}

impl Ctx {
    /// The server, if one is running on the same file.
    async fn server(&self) -> Option<String> {
        if self.g.offline {
            return None;
        }
        let base = self.g.server.trim_end_matches('/').to_string();
        let info: Value = self
            .http
            .get(format!("{base}/api/info"))
            .timeout(Duration::from_millis(500))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        let theirs = PathBuf::from(info["file"].as_str()?);
        (workspace::canonical(&theirs) == workspace::canonical(&self.file)).then_some(base)
    }

    async fn require_server(&self) -> Result<String> {
        self.server().await.ok_or_else(|| {
            anyhow!(
                "no speculos server is running for {} (start one with `speculos serve`)",
                self.file.display()
            )
        })
    }

    async fn mutate(&self, ops_: Vec<Op>, source: &str) -> Result<()> {
        if let Some(base) = self.server().await {
            // `SPECULOS_TARGET=main` changes the shared model even while the
            // room designs a feature's architecture (`feature:<n>` for a feature).
            let mut body = json!({"ops": ops_, "source": source});
            if let Ok(t) = std::env::var("SPECULOS_TARGET") {
                body["target"] = json!(t);
            }
            let resp = self.http.post(format!("{base}/api/ops")).json(&body).send().await?;
            let ok = resp.status().is_success();
            let v: Value = resp.json().await?;
            if !ok {
                bail!("{}", describe_error(&v));
            }
            for c in v["changes"].as_array().into_iter().flatten() {
                println!("{}", c.as_str().unwrap_or_default());
            }
            return Ok(());
        }
        let model = workspace::load(&self.file)?;
        let (next, changes) = ops::apply_all(&model, &ops_).map_err(|(i, e)| anyhow!("operation {i}: {e}"))?;
        workspace::save(&self.file, &next)?;
        for c in &changes {
            println!("{}", c.describe(&next));
        }
        Ok(())
    }
}

fn describe_error(v: &Value) -> String {
    match (v["error"].as_str(), v["index"].as_u64()) {
        (Some(e), Some(i)) => format!("operation {i}: {e}"),
        (Some(e), None) => e.to_string(),
        _ => v.to_string(),
    }
}

fn print_lint(model: &Model) -> (usize, usize) {
    let issues = lint::lint(model);
    let (mut errors, mut warnings) = (0, 0);
    for i in &issues {
        let tag = match i.severity {
            Severity::Error => {
                errors += 1;
                "error"
            }
            Severity::Warning => {
                warnings += 1;
                "warn "
            }
            Severity::Info => "info ",
        };
        println!("{tag} [{}] {}", i.rule, i.message);
    }
    if issues.is_empty() {
        println!("no issues");
    }
    (errors, warnings)
}

fn example_model(name: &str) -> Model {
    let src = r#"[
      {"op":"meta","description":"An example to get started; replace it with your own architecture."},
      {"op":"add","kind":"person","name":"Customer","description":"Buys things online"},
      {"op":"add","kind":"system","name":"Shop","description":"Lets customers browse and order products","team":"Commerce"},
      {"op":"add","kind":"system","name":"Payment Provider","external":true,"description":"Card payments"},
      {"op":"add","kind":"container","name":"Storefront","in":"shop","type":"webapp","technology":"React","description":"Product catalogue and checkout UI"},
      {"op":"add","kind":"container","name":"Order Service","in":"shop","type":"service","technology":"Go","description":"Takes and tracks orders"},
      {"op":"add","kind":"container","name":"Orders DB","in":"shop","type":"database","technology":"PostgreSQL","description":"Orders and their state"},
      {"op":"relate","from":"customer","to":"storefront","label":"Browses and orders","technology":"HTTPS"},
      {"op":"relate","from":"storefront","to":"order-service","label":"Places orders","technology":"JSON/HTTPS"},
      {"op":"relate","from":"order-service","to":"orders-db","label":"Stores orders","technology":"SQL"},
      {"op":"relate","from":"order-service","to":"payment-provider","label":"Charges cards","technology":"HTTPS"},
      {"op":"context","name":"Sales","type":"core","description":"Selling products: catalogue, cart and orders"},
      {"op":"context","name":"Payments","type":"generic","description":"Taking card payments through the provider"},
      {"op":"mapContexts","upstream":"payments","downstream":"sales","patterns":["open-host-service","anticorruption-layer"]},
      {"op":"update","target":"storefront","set":{"context":"sales"}},
      {"op":"update","target":"order-service","set":{"context":"sales"}},
      {"op":"update","target":"orders-db","set":{"context":"sales"}},
      {"op":"define","name":"Order","context":"sales","kind":"aggregate","definition":"A customer's commitment to buy a set of products","avoid":["basket"],"implementedBy":["order-service"]},
      {"op":"define","name":"Order Line","context":"sales","kind":"entity","aggregate":"sales.order","definition":"One product and its quantity in an order"},
      {"op":"relateTerms","from":"sales.order","verb":"contains","to":"sales.order-line","cardinality":"1..*"},
      {"op":"define","name":"Place Order","context":"sales","kind":"command","definition":"The customer confirms the cart"},
      {"op":"define","name":"Order Placed","context":"sales","kind":"domain-event","definition":"An order was accepted and can be paid"},
      {"op":"relateTerms","from":"sales.place-order","verb":"results in","to":"sales.order-placed"},
      {"op":"define","name":"Payment","context":"payments","kind":"aggregate","definition":"Money taken for an order, with its state at the provider","mapsTo":["sales.order"]}
    ]"#;
    let ops_ = ops::parse_ops(src).expect("example ops");
    let mut m = ops::apply_all(&Model::new(name), &ops_).expect("example applies").0;
    m.name = name.to_string();
    m
}

fn parse_step(s: &str) -> Result<FlowStep> {
    let (pair, label) = match s.split_once(':') {
        Some((p, l)) => (p, Some(l.trim().to_string())),
        None => (s, None),
    };
    let (from, to) = pair
        .split_once('>')
        .ok_or_else(|| anyhow!("step `{s}` must look like from>to[:label]"))?;
    Ok(FlowStep {
        from: from.trim().into(),
        to: to.trim().into(),
        label,
    })
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let file = workspace::locate(cli.global.file.as_deref());
    if let Some(note) = workspace::deprecation(&file) {
        eprintln!("{note}");
    }
    let ctx = Ctx {
        g: cli.global.clone(),
        file,
        http: reqwest::Client::new(),
    };

    match cli.cmd {
        Cmd::Init { name, example } => {
            if ctx.file.exists() {
                bail!("{} already exists", ctx.file.display());
            }
            let name = name.unwrap_or_else(|| workspace::default_name(&ctx.file));
            let m = if example { example_model(&name) } else { Model::new(name) };
            workspace::save(&ctx.file, &m)?;
            println!("created {}", ctx.file.display());
        }
        Cmd::Convert { out } => {
            if workspace::is_folder(&ctx.file) {
                bail!("{} is already a folder", ctx.file.display());
            }
            let m = workspace::load(&ctx.file)?;
            let dir = out.unwrap_or_else(|| workspace::canonical(&ctx.file).with_file_name(workspace::DEFAULT_DIR));
            if dir.exists() {
                bail!("{} already exists", dir.display());
            }
            workspace::save(&dir, &m)?;
            let back = workspace::load(&dir).context("reading the new folder back")?;
            if !speculos_core::likec4::same_model(&m, &back) {
                bail!(
                    "{} does not read back as the same model; {} is unchanged",
                    dir.display(),
                    ctx.file.display()
                );
            }
            println!(
                "wrote {} and checked it reads back as the same model. {} is unchanged: delete it when you are happy with the folder.",
                dir.display(),
                ctx.file.display()
            );
        }
        Cmd::Serve {
            port,
            host,
            web_dir,
            interpreter,
            auto_apply,
            repo,
            branch,
            checkout,
            agent,
            elevenlabs_key,
            openrouter_key,
            llm_model,
            floors,
            moderator_voice,
            agent_voices,
            pause_ms,
            code_repo,
            code_remote,
            code_dry_run,
            code_github,
        } => {
            let file = match &repo {
                Some(url) => {
                    let dir = checkout.unwrap_or_else(|| git::default_checkout(url));
                    eprintln!("checking out {url} in {}", dir.display());
                    git::checkout(url, branch.as_deref(), &dir)?;
                    match ctx.g.file.clone() {
                        Some(f) if f.is_absolute() => bail!("with --repo, --file is a path inside the repository"),
                        Some(f) => dir.join(f),
                        None => workspace::model_in(&dir).unwrap_or_else(|| dir.join(workspace::DEFAULT_DIR)),
                    }
                }
                None => ctx.file.clone(),
            };
            let mut settings = state::Settings {
                interpreter: serde_json::from_value(json!(interpreter))
                    .map_err(|_| anyhow!("--interpreter must be off, rules, llm, hybrid or claude"))?,
                auto_apply,
                pause_ms,
                ..Default::default()
            };
            if !floors.is_empty() {
                settings.floors = state::parse_floors(&floors).map_err(|e| anyhow!(e))?;
            }
            settings.moderator.voice = moderator_voice;
            settings.voice.agents = agent_voices;
            settings.code = state::code_floor::CodeSettings {
                repo: code_repo.map(|r| r.canonicalize().unwrap_or(r)),
                remote: code_remote,
                dry_run: code_dry_run,
                github: code_github,
            };
            server::serve(server::ServeOptions {
                file,
                host,
                port,
                web_dir,
                settings,
                remote: repo,
                agent,
                elevenlabs_key,
                openrouter_key,
                llm_model,
            })
            .await?;
        }
        Cmd::Show { json } => {
            let m = workspace::load(&ctx.file)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                print!("{}", export::outline(&m));
            }
        }
        Cmd::View { view: v, lens, flow } => {
            let m = workspace::load(&ctx.file)?;
            let kind = ViewKind::parse(&v).map_err(|e| anyhow!(e))?;
            let lens = Lens::parse(&lens).map_err(|e| anyhow!(e))?;
            let computed = view::compute(&m, &kind, lens, flow.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&computed)?);
        }
        Cmd::Views => {
            let m = workspace::load(&ctx.file)?;
            for (k, t) in view::available_views(&m) {
                println!("{k:40} {t}");
            }
        }
        Cmd::Lint { strict, json } => {
            let m = workspace::load(&ctx.file)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&lint::lint(&m))?);
                return Ok(());
            }
            let (errors, warnings) = print_lint(&m);
            if errors > 0 || (strict && warnings > 0) {
                std::process::exit(2);
            }
        }
        Cmd::CheckSpecs { results } => {
            let model = workspace::canonical(&ctx.file);
            let dir = specs::dir(&model);
            let results = results.unwrap_or_else(|| model.with_file_name(specs::RESULTS_FILE));
            let reports = specs::check(&dir, &results)?;
            if reports.is_empty() {
                println!("no specs in {}", dir.display());
            }
            let mut blocked = 0;
            for r in &reports {
                let wrong = r.blockers();
                blocked += wrong.len();
                println!("{} {}: {}", if wrong.is_empty() { "ok   " } else { "error" }, r.id, r.title);
                for w in wrong {
                    println!("      {w}");
                }
            }
            if blocked > 0 {
                bail!("{blocked} problem(s): the code does not follow the specs");
            }
        }
        Cmd::Apply { ops: src, dry_run } => {
            let src = match src.as_deref() {
                None | Some("-") => {
                    let mut s = String::new();
                    std::io::stdin().read_to_string(&mut s)?;
                    s
                }
                Some(s) => s.to_string(),
            };
            let ops_ = ops::parse_ops(&src).map_err(|e| anyhow!(e))?;
            if dry_run {
                let m = workspace::load(&ctx.file)?;
                let (next, changes) = ops::apply_all(&m, &ops_).map_err(|(i, e)| anyhow!("operation {i}: {e}"))?;
                for c in changes {
                    println!("would have {}", c.describe(&next));
                }
            } else {
                ctx.mutate(ops_, "cli").await?;
            }
        }
        Cmd::Add {
            kind,
            name,
            parent,
            archetype,
            tech,
            desc,
            team,
            status,
            external,
            id,
            tags,
            context,
        } => {
            let kind: Kind = kind.parse().map_err(|e: String| anyhow!(e))?;
            let op = Op::Add {
                id,
                kind,
                name,
                parent,
                archetype,
                description: desc,
                technology: tech,
                team,
                status: parse_opt::<Status>(status)?,
                external,
                tags,
                context,
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Relate {
            from,
            to,
            label,
            tech,
            interaction,
            status,
        } => {
            let op = Op::Relate {
                id: None,
                from,
                to,
                label,
                technology: tech,
                interaction: parse_opt::<Interaction>(interaction)?,
                status: parse_opt::<Status>(status)?,
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Update {
            target,
            name,
            archetype,
            tech,
            logo,
            desc,
            team,
            status,
            external,
            context,
        } => {
            let set = ElementPatch {
                name,
                archetype,
                description: desc,
                technology: tech,
                icon: logo,
                team,
                status: parse_opt::<Status>(status)?,
                external,
                tags: None,
                context,
            };
            ctx.mutate(vec![Op::Update { target, set }], "cli").await?;
        }
        Cmd::Remove { target } => ctx.mutate(vec![Op::Remove { target }], "cli").await?,
        Cmd::Unrelate { from, to } => {
            ctx.mutate(
                vec![Op::Unrelate {
                    id: None,
                    from: Some(from),
                    to: Some(to),
                }],
                "cli",
            )
            .await?
        }
        Cmd::Move { target, parent } => ctx.mutate(vec![Op::Move { target, parent }], "cli").await?,
        Cmd::Flow { name, steps, desc, style } => {
            let steps = steps.iter().map(|s| parse_step(s)).collect::<Result<Vec<_>>>()?;
            let style = style
                .map(|s| {
                    serde_json::from_value(serde_json::Value::String(s.clone()))
                        .map_err(|_| anyhow!("unknown style `{s}` (diagram or sequence)"))
                })
                .transpose()?;
            ctx.mutate(
                vec![Op::Flow {
                    id: None,
                    name,
                    description: desc,
                    style,
                    steps,
                }],
                "cli",
            )
            .await?;
        }
        Cmd::Say { text, apply, view: v } => {
            let m = workspace::load(&ctx.file)?;
            let ictx = interpret::Context {
                view: v.as_deref().map(ViewKind::parse).transpose().map_err(|e| anyhow!(e))?,
            };
            let result = interpret::interpret(&m, &text, &ictx);
            if result.is_empty() {
                println!("(not understood by the rule interpreter)");
            }
            let mut all = vec![];
            for i in &result {
                match &i.command {
                    VoiceCommand::Ops { ops: o } => {
                        for op in o {
                            println!("{}", ops::summarize(op));
                            println!("  {}", serde_json::to_string(op)?);
                        }
                        all.extend(o.clone());
                    }
                    VoiceCommand::Navigate { view } => println!("navigate to {view}"),
                    VoiceCommand::Undo => println!("undo"),
                }
            }
            if apply && !all.is_empty() {
                ctx.mutate(all, "say").await?;
            }
        }
        Cmd::Transcript { since, limit, json } => {
            let base = ctx.require_server().await?;
            let mut url = format!("{base}/api/transcript?limit={limit}");
            if let Some(s) = since {
                url += &format!("&since={s}");
            }
            let v: Value = ctx.http.get(url).send().await?.json().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                for s in v.as_array().into_iter().flatten() {
                    println!(
                        "[{}] {}: {}",
                        s["id"],
                        s["speaker"].as_str().unwrap_or("?"),
                        s["text"].as_str().unwrap_or("")
                    );
                }
            }
        }
        Cmd::Suggestions { all } => {
            let base = ctx.require_server().await?;
            let v: Value = ctx.http.get(format!("{base}/api/suggestions")).send().await?.json().await?;
            for s in v.as_array().into_iter().flatten() {
                if !all && s["status"] != "pending" {
                    continue;
                }
                println!(
                    "#{} [{}] {} said: “{}”",
                    s["id"],
                    s["status"].as_str().unwrap_or(""),
                    s["speaker"].as_str().unwrap_or(""),
                    s["text"].as_str().unwrap_or("")
                );
                for line in s["summary"].as_array().into_iter().flatten() {
                    println!("    {}", line.as_str().unwrap_or(""));
                }
            }
        }
        Cmd::Accept { id } => decide(&ctx, id, "accept").await?,
        Cmd::Reject { id } => decide(&ctx, id, "reject").await?,
        Cmd::Decide {
            title,
            decision,
            context,
            consequences,
            contract,
            ops,
            elements,
            supersedes,
        } => {
            let base = ctx.require_server().await?;
            let ops: Value = match ops {
                Some(o) => serde_json::from_str(&o).context("--ops is not a JSON array of operations")?,
                None => json!([]),
            };
            let body = json!({"title": title, "decision": decision, "context": context, "consequences": consequences, "contract": contract, "ops": ops, "elements": elements, "supersedes": supersedes});
            let v: Value = ctx
                .http
                .post(format!("{base}/api/decisions"))
                .json(&body)
                .send()
                .await?
                .json()
                .await?;
            match v["suggestion"].as_u64() {
                Some(id) => println!("decision proposed as suggestion #{id}; accept it to record the ADR"),
                None => bail!("{}", describe_error(&v)),
            }
        }
        Cmd::Feature { title, why, what } => act(&ctx, json!({"do": "feature", "title": title, "why": why, "what": what})).await?,
        Cmd::Describe { title, why, what } => act(&ctx, json!({"do": "describe", "title": title, "why": why, "what": what})).await?,
        Cmd::Down { into } => act(&ctx, json!({"do": "down", "into": into})).await?,
        Cmd::Up => act(&ctx, json!({"do": "up"})).await?,
        Cmd::Session { title } => act(&ctx, json!({"do": "session", "title": title})).await?,
        Cmd::Review { decision } => act(&ctx, json!({"do": "review", "decision": decision})).await?,
        Cmd::Delegate { levels, back } => act(&ctx, json!({"do": if back { "takeback" } else { "delegate" }, "levels": levels})).await?,
        Cmd::Implement => act(&ctx, json!({"do": "implement"})).await?,
        Cmd::Restart => act(&ctx, json!({"do": "restart"})).await?,
        Cmd::Mcp => mcp::serve(&ctx.g.server).await?,
        Cmd::Ship => act(&ctx, json!({"do": "ship"})).await?,
        Cmd::Skip { level } => act(&ctx, json!({"do": "skip", "level": level})).await?,
        Cmd::Invite { person, why, cat } => act(&ctx, json!({"do": "invite", "person": person, "why": why, "cat": cat})).await?,
        Cmd::SendBack {
            floor,
            reason,
            confirm,
            dismiss,
        } => {
            let body = if dismiss {
                json!({"do": "sendback.dismiss"})
            } else if confirm {
                json!({"do": "sendback.confirm", "floor": floor})
            } else {
                let Some(floor) = floor else {
                    bail!("which floor? speculos sendback context --reason ...")
                };
                json!({"do": "sendback", "floor": floor, "reason": reason, "proposed_by": "cli"})
            };
            act(&ctx, body).await?
        }
        Cmd::Promote { number, why, by } => {
            let by = by.or_else(|| std::env::var("USER").ok());
            act(&ctx, json!({"do": "promote", "number": number, "why": why, "by": by})).await?
        }
        Cmd::Demote { number, by } => {
            let by = by.or_else(|| std::env::var("USER").ok());
            act(&ctx, json!({"do": "demote", "number": number, "by": by})).await?
        }
        Cmd::Gate { override_reason } => act(&ctx, json!({"do": "gate", "override_reason": override_reason})).await?,
        Cmd::Participants { level, add, remove } => {
            act(&ctx, json!({"do": "participants", "level": level, "add": add, "remove": remove})).await?
        }
        Cmd::Decisions { number, status } => {
            let base = ctx.require_server().await?;
            if let (Some(n), Some(st)) = (number, status) {
                let resp = ctx
                    .http
                    .put(format!("{base}/api/decisions/{n}"))
                    .json(&json!({"status": st}))
                    .send()
                    .await?;
                let ok = resp.status().is_success();
                let v: Value = resp.json().await.unwrap_or(json!({}));
                if !ok {
                    bail!("{}", describe_error(&v));
                }
                println!("decision {n:04}: {st}");
            } else {
                let v: Value = ctx.http.get(format!("{base}/api/decisions")).send().await?.json().await?;
                for d in v.as_array().into_iter().flatten() {
                    println!(
                        "{:04} [{}] {}  ({})",
                        d["number"].as_u64().unwrap_or(0),
                        d["status"].as_str().unwrap_or(""),
                        d["title"].as_str().unwrap_or(""),
                        d["file"].as_str().unwrap_or("")
                    );
                }
            }
        }
        Cmd::Agents { action, id, decision } => {
            let base = ctx.require_server().await?;
            match (action.as_deref(), id) {
                (Some("run"), Some(id)) => {
                    ctx.http
                        .post(format!("{base}/api/agents/{id}/run"))
                        .json(&json!({"decision": decision}))
                        .send()
                        .await?;
                    println!("started {id}; follow it in the Agents tab or the transcript");
                }
                (None, _) => {
                    let v: Value = ctx.http.get(format!("{base}/api/agents")).send().await?.json().await?;
                    for a in v.as_array().into_iter().flatten() {
                        let d = &a["agent"];
                        println!(
                            "{} [{}{}] {} ({}): on {}",
                            d["id"].as_str().unwrap_or(""),
                            a["run"]["status"].as_str().unwrap_or(""),
                            if d["enabled"] == true { "" } else { ", off" },
                            d["name"].as_str().unwrap_or(""),
                            d["runtime"].as_str().unwrap_or(""),
                            d["on"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|t| t.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                }
                _ => bail!("usage: speculos agents [run <id> [--decision N]]"),
            }
        }
        Cmd::Undo | Cmd::Redo => {
            let base = ctx.require_server().await?;
            let which = if matches!(cli.cmd, Cmd::Undo) { "undo" } else { "redo" };
            let v: Value = ctx.http.post(format!("{base}/api/{which}")).send().await?.json().await?;
            println!(
                "{}",
                if v["done"] == true {
                    format!("{which} done")
                } else {
                    format!("nothing to {which}")
                }
            );
        }
        Cmd::Context {
            name,
            subdomain,
            desc,
            team,
            id,
            namespace,
            remove,
        } => {
            let op = if remove {
                Op::RemoveContext { target: name }
            } else {
                Op::Context {
                    id,
                    name,
                    subdomain: parse_opt::<SubdomainType>(subdomain)?,
                    description: desc,
                    team,
                    namespace,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Map {
            upstream,
            downstream,
            patterns,
            desc,
            remove,
        } => {
            let op = if remove {
                Op::UnmapContexts { upstream, downstream }
            } else {
                Op::MapContexts {
                    upstream,
                    downstream,
                    patterns: patterns
                        .iter()
                        .flat_map(|p| p.split(','))
                        .map(|p| p.parse::<ContextPattern>().map_err(|e| anyhow!(e)))
                        .collect::<Result<_>>()?,
                    description: desc,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Define {
            name,
            definition,
            context,
            kind,
            aliases,
            avoid,
            aggregate,
            is_a,
            maps_to,
            implemented_by,
            id,
            remove,
        } => {
            let op = if remove {
                Op::Undefine {
                    target: match context {
                        Some(c) => format!("{c}.{name}"),
                        None => name,
                    },
                }
            } else {
                Op::Define {
                    id,
                    name,
                    context,
                    kind: parse_opt::<TermKind>(kind)?,
                    definition,
                    aliases,
                    avoid,
                    aggregate,
                    is_a,
                    maps_to,
                    implemented_by,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::RelateTerms {
            from,
            verb,
            to,
            cardinality,
            remove,
        } => {
            let op = if remove {
                Op::UnrelateTerms {
                    from,
                    to,
                    verb: Some(verb),
                }
            } else {
                Op::RelateTerms {
                    from,
                    verb,
                    to,
                    cardinality,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Glossary { context } => {
            let m = workspace::load(&ctx.file)?;
            let c = match context {
                Some(c) => Some(speculos_core::resolve::resolve_context(&m, &c)?),
                None => None,
            };
            print!("{}", export::glossary(&m, c.as_deref()));
        }
        Cmd::Import {
            format: f,
            file,
            context,
            dry_run,
        } => {
            if f != "owl" && f != "ttl" && f != "turtle" {
                bail!("unknown import format `{f}` (owl)");
            }
            let src = std::fs::read_to_string(&file).with_context(|| format!("cannot read {}", file.display()))?;
            let m = workspace::load(&ctx.file)?;
            let ops = speculos_core::owl::import(&m, &src, context.as_deref()).map_err(|e| anyhow!(e))?;
            if dry_run {
                println!("{}", serde_json::to_string_pretty(&ops)?);
            } else {
                ctx.mutate(ops, "import").await?;
            }
        }
        Cmd::Export {
            format: f,
            view: v,
            flow,
            output,
        } => {
            let m = workspace::load(&ctx.file)?;
            let text = match f.as_str() {
                "json" => serde_json::to_string_pretty(&m)?,
                "outline" => export::outline(&m),
                "glossary" => export::glossary(&m, None),
                "owl" | "ttl" | "turtle" => speculos_core::owl::export(&m),
                "structurizr" | "dsl" => export::structurizr(&m),
                "mermaid" => {
                    let kind = ViewKind::parse(&v).map_err(|e| anyhow!(e))?;
                    export::mermaid_for(&m, &kind, flow.as_deref())?
                }
                other => bail!("unknown format `{other}` (json, outline, glossary, owl, mermaid, structurizr)"),
            };
            match output {
                Some(p) => {
                    std::fs::write(&p, text).with_context(|| format!("cannot write {}", p.display()))?;
                    println!("wrote {}", p.display());
                }
                None => print!("{text}"),
            }
        }
        Cmd::Skill { cmd } => match cmd {
            SkillCmd::Install { dir } => {
                let target = dir.join("speculos");
                std::fs::create_dir_all(&target)?;
                let p = target.join("SKILL.md");
                std::fs::write(&p, SKILL)?;
                println!("installed {}", p.display());
            }
            SkillCmd::Print => print!("{SKILL}"),
        },
    }
    Ok(())
}

/// Steers the running session, and prints what SpeculOS said about it.
async fn act(ctx: &Ctx, body: Value) -> Result<()> {
    let base = ctx.require_server().await?;
    let resp = ctx.http.post(format!("{base}/api/act")).json(&body).send().await?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().await.unwrap_or(json!({}));
    if !ok {
        bail!("{}", describe_error(&v));
    }
    let t: Value = ctx.http.get(format!("{base}/api/transcript?limit=1")).send().await?.json().await?;
    if let Some(last) = t.as_array().and_then(|a| a.last()).filter(|l| l["source"] == "speculos") {
        println!("{}", last["text"].as_str().unwrap_or(""));
    }
    Ok(())
}

async fn decide(ctx: &Ctx, id: u64, decision: &str) -> Result<()> {
    let base = ctx.require_server().await?;
    let resp = ctx.http.post(format!("{base}/api/suggestions/{id}/{decision}")).send().await?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().await?;
    if !ok {
        bail!("{}", describe_error(&v));
    }
    println!("suggestion #{id}: {decision}ed");
    Ok(())
}
