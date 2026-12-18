//! HTTP + WebSocket server: serves the web app, exposes the model API used by
//! the CLI and agents, receives transcript segments from the voice service,
//! and keeps every client in sync.

use crate::state::{InterpreterMode, Segment, Session, Settings};
use crate::{git, llm, scribe, workspace};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxPath, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::{SinkExt, StreamExt};
use notify::{RecursiveMode, Watcher};
use serde::Deserialize;
use serde_json::{json, Value};
use speculos_core::{export, lint, view, Lens, Model, Op, ViewKind};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;

pub type Shared = Arc<Mutex<Session>>;

pub struct ServeOptions {
    pub file: PathBuf,
    pub host: String,
    pub port: u16,
    pub web_dir: Option<PathBuf>,
    pub settings: Settings,
    /// Remote repository URL when serving a clone (`serve --repo`); edits are
    /// committed and pushed, and remote changes are pulled.
    pub remote: Option<String>,
    /// AG-UI endpoint of the chat agent, for the web app.
    pub agent: Option<String>,
    /// ElevenLabs API key: browsers stream voice to `/api/voice/listen` and the
    /// server transcribes it with Scribe.
    pub elevenlabs_key: Option<String>,
    /// OpenRouter API key: the LLM interpreter uses OpenRouter instead of Ollama.
    pub openrouter_key: Option<String>,
    /// Model for the LLM interpreter on OpenRouter.
    pub llm_model: Option<String>,
}

/// How long the model must be quiet before an edit is committed and pushed.
const COMMIT_QUIET: Duration = Duration::from_secs(3);
/// How often a remote checkout pulls when nobody edits.
const PULL_EVERY: Duration = Duration::from_secs(30);

pub async fn serve(opts: ServeOptions) -> anyhow::Result<()> {
    let file = workspace::canonical(&opts.file);
    if !file.exists() {
        let m = speculos_core::Model::new(workspace::default_name(&file));
        workspace::save(&file, &m)?;
        eprintln!("created {}", file.display());
    }
    let (text, model) = workspace::snapshot(&file)?;
    let mut session = Session::new(file.clone(), model, text);
    session.settings = opts.settings;
    let offers = &mut session.settings.offers;
    offers.local_voice_url = session.settings.voice_url.clone();
    offers.llm = match &opts.openrouter_key {
        Some(_) => format!("OpenRouter: {}", opts.llm_model.as_deref().unwrap_or(llm::OPENROUTER_MODEL)),
        None => format!("Ollama: {}", session.settings.ollama_model),
    };
    offers.tts = opts.elevenlabs_key.is_some();
    if opts.elevenlabs_key.is_some() {
        let scribe = format!("ws://{}:{}/api/voice", opts.host, opts.port);
        offers.scribe_voice_url = Some(scribe.clone());
        if std::env::var_os("SPECULOS_VOICE_URL").is_none() {
            session.settings.voice_url = scribe;
        }
    }
    session.remote = opts.remote.clone();
    session.agent = opts.agent.clone();
    let saved = opts.remote.as_ref().map(|_| {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        session.saved = Some(tx);
        rx
    });
    let shared: Shared = Arc::new(Mutex::new(session));
    if let Some(key) = &opts.elevenlabs_key {
        let voice = crate::tts::spawn(shared.clone(), Arc::from(key.as_str()));
        shared.lock().await.tts = Some(voice);
    }
    if let Some(rx) = saved {
        spawn_remote_worker(shared.clone(), file.clone(), rx);
    }

    watch_file(shared.clone(), file.clone())?;
    let openrouter = opts.openrouter_key.map(|key| {
        let model = opts.llm_model.clone().unwrap_or_else(|| llm::OPENROUTER_MODEL.into());
        eprintln!("interpreter: LLM on OpenRouter ({model})");
        (Arc::<str>::from(key), model)
    });
    let (agent_tx, agent_rx) = tokio::sync::mpsc::unbounded_channel();
    shared.lock().await.agent_tx = Some(agent_tx);
    shared.lock().await.openrouter = openrouter.clone();
    let repo = file.parent().map(Path::to_path_buf).unwrap_or_default();
    crate::agents::spawn(shared.clone(), agent_rx, openrouter.clone(), repo);
    spawn_turn_worker(shared.clone());
    spawn_llm_worker(shared.clone(), openrouter, format!("http://127.0.0.1:{}", opts.port));

    let api = Router::new()
        .route("/info", get(info))
        .route("/model", get(get_model))
        .route("/ops", post(post_ops))
        .route("/undo", post(undo))
        .route("/redo", post(redo))
        .route("/view", get(get_view))
        .route("/views", get(get_views))
        .route("/lint", get(get_lint))
        .route("/export", get(get_export))
        .route("/import", post(post_import))
        .route("/interpret", post(post_interpret))
        .route("/transcript", get(get_transcript).post(post_transcript))
        .route("/speaker", post(post_speaker))
        .route("/decisions", get(get_decisions).post(post_decision))
        .route("/agents", get(get_agents))
        .route("/rules", get(get_rules))
        .route("/act", post(post_act))
        .route("/features/{number}/activity", get(get_activity))
        .route("/features/{number}/diff", get(feature_diff))
        .route("/features/{number}/specs/{floor}/diff", get(spec_diff))
        .route("/features/{number}/files", get(feature_files))
        .route("/features/{number}/files/{*path}", get(get_feature_file).put(put_feature_file))
        .route("/people", get(get_people))
        .route("/tracks", get(get_tracks).post(start_track))
        .route("/tracks/{n}", get(get_track).post(track_act))
        .route("/agents/{id}", axum::routing::put(put_agent))
        .route("/agents/{id}/run", post(run_agent))
        .route("/decisions/{number}", axum::routing::put(put_decision))
        .route("/suggestions", get(get_suggestions))
        .route("/suggestions/{id}/{decision}", post(decide))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/git/log", get(git_log))
        .route("/git/model", get(git_model))
        .route("/git/diff", get(git_diff))
        .route("/code/diff", get(code_diff))
        .route("/ws", get(ws))
        .with_state(shared.clone());
    let api = api.layer(axum::middleware::from_fn(in_feature_room));
    let api = match opts.elevenlabs_key {
        Some(key) => {
            let relay = scribe::Relay {
                shared: shared.clone(),
                key: key.into(),
            };
            eprintln!("voice: transcribing with ElevenLabs Scribe at /api/voice/listen");
            api.merge(Router::new().route("/voice/listen", get(scribe::listen)).with_state(relay))
        }
        None => api,
    };

    let mut app = Router::new().nest("/api", api);
    match find_web_dir(opts.web_dir) {
        Some(dir) => {
            let index = dir.join("index.html");
            // Without Cache-Control, browsers cache index.html by guesswork and
            // keep loading an old build after `npm run build`. Revalidate instead.
            let files = ServeDir::new(&dir).fallback(ServeFile::new(index));
            let files = SetResponseHeader::overriding(files, header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            app = app.fallback_service(files);
        }
        None => {
            eprintln!("web UI not built: run `npm install && npm run build` in web/ (API still available)");
            app = app.fallback(|| async { Html(NO_WEB) });
        }
    }
    let app = app.layer(CorsLayer::permissive());

    let addr: SocketAddr = format!("{}:{}", opts.host, opts.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("speculos serving {} on http://{}", file.display(), addr);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

const NO_WEB: &str =
    "<!doctype html><title>speculos</title><body style='font-family:sans-serif;background:#0b1020;color:#e2e8f0;padding:3rem'>\
<h1>speculos</h1><p>The web UI has not been built. Run <code>npm install &amp;&amp; npm run build</code> in <code>web/</code>, \
or start <code>npm run dev</code> there for development.</p></body>";

fn find_web_dir(explicit: Option<PathBuf>) -> Option<PathBuf> {
    let mut candidates = vec![];
    if let Some(p) = explicit {
        candidates.push(p);
    }
    if let Ok(p) = std::env::var("SPECULOS_WEB_DIR") {
        candidates.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            candidates.push(d.join("web"));
            candidates.push(d.join("../../web/dist"));
            candidates.push(d.join("../share/speculos/web"));
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/dist"));
    candidates
        .into_iter()
        .find(|p| p.join("index.html").is_file())
        .map(|p| workspace::canonical(&p))
}

fn watch_file(shared: Shared, file: PathBuf) -> anyhow::Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let target = file.clone();
    let folder = file.is_dir();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            let ours = |p: &Path| {
                if folder {
                    p.extension().is_some_and(|x| x == "c4" || x == "likec4")
                        || p.file_name().is_some_and(|n| n == speculos_core::likec4::CONFIG)
                } else {
                    p.file_name() == target.file_name()
                }
            };
            if ev.paths.iter().any(|p| ours(p)) {
                let _ = tx.send(());
            }
        }
    })?;
    if folder {
        watcher.watch(&file, RecursiveMode::Recursive)?;
    } else {
        watcher.watch(file.parent().unwrap_or(Path::new(".")), RecursiveMode::NonRecursive)?;
    }
    tokio::spawn(async move {
        let _keep = watcher;
        while rx.recv().await.is_some() {
            // Debounce bursts of events from editors.
            tokio::time::sleep(Duration::from_millis(120)).await;
            while rx.try_recv().is_ok() {}
            let f = file.clone();
            if let Ok(snap) = tokio::task::spawn_blocking(move || workspace::snapshot_text(&f)).await {
                shared.lock().await.external_change(snap);
            }
        }
    });
    Ok(())
}

/// What the Moderator is told, in every feature's room.
const ROOM_PROMPT: &str = "You are the Moderator of a SpeculOS design room: you moderate and delegate, you do not build. People \
talk (voice transcripts: may be garbled, Dutch or English) and type. Each message gives what was said since the last one and \
the room state. Do what people ask, right away, with the speculos tools. You keep the paperwork: the agenda, decisions, specs \
and the model (decision_propose, decision_decide, decision_status, model_read, model_apply, speaker_name). You can read files \
in the current directory, the repository, to answer questions; you have no shell and cannot change files. Everything with code \
goes to the Implementer: session_act implement starts it on the feature's accepted decisions, in a workspace of its own, and \
you stay with the room meanwhile. Its reports appear in the conversation and in the room state; when it stops with a question, \
put it to the room, record the answer, and start it again. Only when people ask: session_act ship (to main merges and pushes \
the build, pr opens a pull request) and session_act restart (the server rebuilds and restarts on the latest main). Answer in one to three short \
sentences in the language spoken: what you did, or the answer. You are also the moderator of the open track \
(the speculos MCP tools, track_*): a track is a feature implemented stage by stage (context, container, component, \
code), and each stage passes the gates stakeholders, proposals, decisions and spec in order. You are also the moderator of the feature session: act there with \
session_act (fill roles, invite people or their cat, write the floor's spec, pass the gate and ride down, send back, \
promote). Keep an agenda for the floor with \
agenda_set: the open questions in order and who answers each; set it when a floor starts and mark items done as \
they are settled. After every exchange, call focus_set: the topic under discussion now, a short summary of what \
was said and settled, and the recommendations on the table (who recommends what: people, cats, agents). Turn a \
recommendation the room agrees on into a decision. On each floor, propose the artifacts that would show its change to \
reviewers (a screenshot of a screen, a short video or GIF of a flow) in focus_set's artifacts; record one someone made with \
its source. Write the floor's spec items in the form each section shows in the room state, one thing per item. The code floor \
is the last: nothing is below it. When its gate is green, complete the feature (session_act do=complete) instead of riding down. The agent proxies at the table are \
real agents: ask them with track_consult (whether they take part, which decisions the stage needs, their view on \
open decisions); ask the people yourself. Do what the room decides by voice with those tools (\"accept DR-4\" is track_decide, \"make it an ADR\" is track_promote, \"next stage\" is \
track_advance) and end with the next step track_get recommends: the next decision to make or gate to pass. If nothing was asked of you, answer with \
exactly -. If something cannot be done, say exactly why.";

/// The `--mcp-config` that gives the room's agent `speculos mcp`.
fn speculos_mcp(server: &str, feature: Option<u32>) -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "speculos".into());
    // The tools act in this feature's room.
    let feature = feature.map(|n| n.to_string()).unwrap_or_default();
    json!({"mcpServers": {"speculos": {"command": exe, "args": ["mcp"], "env": {"SPECULOS_SERVER": server, "SPECULOS_FEATURE": feature}}}}).to_string()
}

/// The Moderator's Claude Code arguments for one turn. It reads files and has
/// the speculos tools, and nothing else exists for it: no shell, no editing, no
/// sub-agents, and none of your own settings, hooks or MCP servers (decision 0052).
fn moderator_args(prompt: &str, mcp: &str, resume: Option<&str>) -> Vec<String> {
    const READS: [&str; 3] = ["Read", "Glob", "Grep"];
    // Not there already; named too, so an allow rule from elsewhere cannot bring them back.
    const DENIED: [&str; 6] = ["Bash", "Edit", "Write", "NotebookEdit", "Agent", "Task"];
    let mut args = crate::agents::restricted_args(&READS.map(String::from), &DENIED);
    args.push("--allowedTools".into());
    args.extend(READS.map(String::from));
    args.push("mcp__speculos".into());
    args.extend(["--output-format", "stream-json", "--verbose", "--append-system-prompt", prompt, "--mcp-config", mcp].map(String::from));
    if let Some(id) = resume {
        args.extend(["--resume", id].map(String::from));
    }
    args
}

/// One turn for the room's Claude Code session, resumed across turns. Its reasoning and tool calls are shown
/// in the conversation as they happen; the answer is returned.
async fn ask_claude(shared: &Shared, session: &mut Option<String>, server: &str, room: &str, said: &str, feature: Option<u32>) -> anyhow::Result<String> {
    use tokio::io::AsyncBufReadExt;
    // The moderator style picked in the session also leads the room.
    let prompt = {
        let s = shared.lock().await;
        let styles = crate::agents::dir(&s.file).join("styles");
        format!("{ROOM_PROMPT}{}", crate::agents::style_block(&styles, s.settings.moderator.style))
    };
    let mut cmd = tokio::process::Command::new("claude");
    cmd.arg("-p")
        .arg(format!("Said:\n{said}\n\nRoom now:\n{room}"))
        // The speculos tools: this binary's MCP server, talking to this server.
        .args(moderator_args(&prompt, &speculos_mcp(server, feature), session.as_deref()))
        .env("SPECULOS_SERVER", server)
        .env("PATH", crate::agents::path_with_speculos())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| anyhow::anyhow!("cannot start claude: {e}"))?;
    let mut lines = tokio::io::BufReader::new(child.stdout.take().expect("piped")).lines();
    // Tool calls wait here for their result, then show as one step.
    let mut calls: std::collections::HashMap<String, (String, Value)> = Default::default();
    let mut answer = None;
    while let Some(line) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(id) = v["session_id"].as_str() {
            *session = Some(id.to_string());
        }
        for c in v["message"]["content"].as_array().into_iter().flatten() {
            match (v["type"].as_str(), c["type"].as_str()) {
                (Some("assistant"), Some("thinking")) => {
                    let t = c["thinking"].as_str().unwrap_or("").trim();
                    if !t.is_empty() {
                        shared.lock().await.agent_step(t, json!({"reasoning": true}));
                    }
                }
                (Some("assistant"), Some("tool_use")) => {
                    let id = c["id"].as_str().unwrap_or("").to_string();
                    calls.insert(id, (c["name"].as_str().unwrap_or("tool").to_string(), c["input"].clone()));
                }
                (Some("user"), Some("tool_result")) => {
                    let id = c["tool_use_id"].as_str().unwrap_or("").to_string();
                    let result = match &c["content"] {
                        Value::String(t) => t.clone(),
                        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
                        _ => String::new(),
                    };
                    let result: String = result.chars().take(4000).collect();
                    if let Some((name, input)) = calls.remove(&id) {
                        let text = format!(
                            "{name} {}",
                            input
                                .get("command")
                                .or(input.get("file_path"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                        );
                        shared
                            .lock()
                            .await
                            .agent_step(text.trim(), json!({"id": id, "name": name, "input": input, "result": result}));
                    }
                }
                _ => {}
            }
        }
        if v["type"] == "result" {
            answer = Some(v["result"].as_str().unwrap_or("").trim().to_string());
        }
    }
    let _ = child.wait().await;
    match answer {
        Some(a) => Ok(a),
        None => {
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use tokio::io::AsyncReadExt;
                let _ = e.read_to_string(&mut err).await;
            }
            Err(anyhow::anyhow!("{}", err.lines().last().unwrap_or("no answer")))
        }
    }
}

/// How often the workers look whether the room has gone quiet.
const PAUSE_CHECK: Duration = Duration::from_millis(200);

/// After a pause (`pauseMs`), the moderator and the agents hear what people
/// said: in every interpreter mode, whether or not the rules understood it.
/// The interpreter's own model edits run separately and never hold this up.
fn spawn_turn_worker(shared: Shared) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(PAUSE_CHECK).await;
            let mut s = shared.lock().await;
            if let Some(said) = s.take_turns(crate::state::now_ms()) {
                s.start_agents(crate::agents::Event {
                    trigger: crate::agents::Trigger::Conversation,
                    decision: None,
                    agent: None,
                    level: None,
                    said,
                });
            }
        }
    });
}

/// One moderator turn in a feature's room: what was said goes to that feature's Claude Code session.
async fn claude_turn(
    shared: Shared,
    sessions: Arc<tokio::sync::Mutex<HashMap<Option<u32>, String>>>,
    busy: Arc<tokio::sync::Mutex<HashSet<Option<u32>>>>,
    server: String,
    feature: Option<u32>,
    batch: Vec<Segment>,
) {
    let said = batch.iter().map(|s| format!("{}: {}", s.speaker, s.text)).collect::<Vec<_>>().join("\n");
    let room = {
        let s = shared.lock().await;
        s.send(json!({"type": "thinking", "on": true, "feature": feature}));
        s.room()
    };
    let mut session = sessions.lock().await.get(&feature).cloned();
    let reply = ask_claude(&shared, &mut session, &server, &room, &said, feature).await;
    if let Some(id) = session {
        sessions.lock().await.insert(feature, id);
    }
    let mut s = shared.lock().await;
    s.send(json!({"type": "thinking", "on": false, "feature": feature}));
    match reply {
        Ok(t) if t.is_empty() || t == "-" => {}
        // The room's agent is the moderator: it speaks as the moderator (face, voice).
        Ok(t) => match crate::agents::load(&crate::agents::dir(&s.file)).into_iter().find(|d| d.moderates) {
            Some(m) => {
                s.agent_turn(&m, &t);
            }
            None => s.say(&t),
        },
        Err(e) => s.say(&format!("Claude Code failed: {e:#}")),
    }
    drop(s);
    busy.lock().await.remove(&feature);
}

fn spawn_llm_worker(shared: Shared, openrouter: Option<(Arc<str>, String)>, server: String) {
    tokio::spawn(async move {
        let mut context: Vec<Segment> = vec![];
        // One Claude Code session per feature: each feature has its own room and moderator.
        let sessions: Arc<tokio::sync::Mutex<HashMap<Option<u32>, String>>> = Default::default();
        let busy: Arc<tokio::sync::Mutex<HashSet<Option<u32>>>> = Default::default();
        loop {
            tokio::time::sleep(PAUSE_CHECK).await;
            let (batch, model, backend, pending, rejected, room) = {
                let mut s = shared.lock().await;
                let quiet = s.llm_quiet(crate::state::now_ms());
                let modes = |m| matches!(m, InterpreterMode::Llm | InterpreterMode::Hybrid | InterpreterMode::Claude);
                if !quiet || !modes(s.settings.interpreter) {
                    if !modes(s.settings.interpreter) {
                        s.llm_pending.clear();
                    }
                    continue;
                }
                if s.settings.interpreter == InterpreterMode::Claude {
                    // A room whose moderator is still answering keeps its turns for the next round.
                    let running = busy.lock().await.clone();
                    let (keep, run): (Vec<Segment>, Vec<Segment>) = std::mem::take(&mut s.llm_pending).into_iter().partition(|x| running.contains(&x.feature));
                    s.llm_pending = keep;
                    let mut rooms: Vec<(Option<u32>, Vec<Segment>)> = vec![];
                    for seg in run {
                        match rooms.iter_mut().find(|(f, _)| *f == seg.feature) {
                            Some((_, b)) => b.push(seg),
                            None => rooms.push((seg.feature, vec![seg])),
                        }
                    }
                    for (feature, batch) in rooms {
                        busy.lock().await.insert(feature);
                        let turn = claude_turn(shared.clone(), sessions.clone(), busy.clone(), server.clone(), feature, batch);
                        match feature {
                            Some(n) => tokio::spawn(crate::state::FEATURE.scope(n, turn)),
                            None => tokio::spawn(turn),
                        };
                    }
                    continue;
                }
                let backend = match &openrouter {
                    Some((key, model)) => llm::Backend::OpenRouter {
                        key: key.clone(),
                        model: model.clone(),
                    },
                    None => llm::Backend::Ollama {
                        url: s.settings.ollama_url.clone(),
                        model: s.settings.ollama_model.clone(),
                    },
                };
                // What the room already rejected, so it is not proposed again.
                let rejected: Vec<String> = s
                    .suggestions
                    .iter()
                    .rev()
                    .filter(|x| x.status == crate::state::SuggestionStatus::Rejected)
                    .take(10)
                    .flat_map(|x| x.summary.clone())
                    .collect();
                // Suggestions the room can still accept or reject out loud.
                let pending: Vec<(u64, Vec<String>)> = s
                    .suggestions
                    .iter()
                    .filter(|x| x.status == crate::state::SuggestionStatus::Pending)
                    .map(|x| (x.id, x.summary.clone()))
                    .collect();
                // The model as it will be once pending suggestions are accepted.
                s.interpreting = true;
                s.send(json!({"type": "thinking", "on": true}));
                (
                    std::mem::take(&mut s.llm_pending),
                    s.preview(),
                    backend,
                    pending,
                    rejected,
                    s.room(),
                )
            };
            // Earlier turns of this session only.
            let from = shared.lock().await.conversation_start();
            context.retain(|x| x.at >= from);
            let keep = context.len().saturating_sub(30);
            context.drain(..keep);
            let result = llm::interpret(&backend, &model, &room, &context, &batch, &pending, &rejected).await;
            {
                let mut s = shared.lock().await;
                s.interpreting = false;
                s.send(json!({"type": "thinking", "on": false}));
            }
            context.extend(batch.iter().cloned());
            match result {
                Ok(answer) => {
                    let mut s = shared.lock().await;
                    for (id, accept) in answer.decide {
                        // Decided in the UI meanwhile, or failed to apply: the suggestion shows why.
                        let _ = s.decide(id, accept);
                    }
                    for a in answer.actions {
                        if let Err(e) = s.act(a) {
                            s.say(&e);
                        }
                    }
                    if !answer.ops.is_empty() || answer.decision.is_some() {
                        let last = batch.last().cloned().unwrap();
                        let joined = Segment {
                            text: batch.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "),
                            ..last
                        };
                        let said = batch.iter().map(|s| (s.speaker.clone(), s.text.clone())).collect();
                        let agreed = answer.accepted && answer.decision.is_some();
                        s.suggest_decision("llm", &joined, answer.ops, answer.decision, said);
                        if agreed {
                            let id = s.suggestions.last().map(|x| x.id).unwrap_or(0);
                            let _ = s.decide(id, true);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("llm: {e:#}");
                    let mut s = shared.lock().await;
                    s.send(json!({"type": "error", "message": e.to_string()}));
                    // Said in the room too: a toast alone is easy to miss.
                    let text = e.to_string();
                    s.say(&if text.contains("402") {
                        "OpenRouter has no credits left, so I cannot follow the conversation. Top up the key, then go on.".to_string()
                    } else {
                        format!("I could not follow that: {}", text.chars().take(160).collect::<String>())
                    });
                }
            }
        }
    });
}

/// Commits and pushes edits after a quiet period, and pulls regularly.
/// Git runs on a blocking thread, never under the session lock.
fn spawn_remote_worker(shared: Shared, file: PathBuf, mut rx: tokio::sync::mpsc::UnboundedReceiver<Vec<String>>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(PULL_EVERY);
        loop {
            let mut changes: Vec<String> = vec![];
            tokio::select! {
                Some(c) = rx.recv() => {
                    changes.extend(c);
                    while let Ok(Some(c)) = tokio::time::timeout(COMMIT_QUIET, rx.recv()).await {
                        changes.extend(c);
                    }
                }
                _ = tick.tick() => {}
            }
            let message = commit_message(&changes);
            let f = file.clone();
            let result = tokio::task::spawn_blocking(move || git::sync(&f, message.as_deref())).await;
            let s = shared.lock().await;
            match result {
                Ok(Ok(done)) => {
                    if let Some(rev) = done.committed {
                        let pushed = if done.pushed { " and pushed" } else { "" };
                        s.send(json!({"type": "git", "message": format!("committed {rev}{pushed}")}));
                    }
                }
                Ok(Err(e)) => {
                    eprintln!("git sync: {e:#}");
                    s.send(json!({"type": "error", "message": format!("{e:#}")}));
                }
                Err(e) => {
                    eprintln!("git sync: {e}");
                    s.send(json!({"type": "error", "message": e.to_string()}));
                }
            }
        }
    });
}

/// `None` when there is nothing to commit; else a subject plus every change.
fn commit_message(changes: &[String]) -> Option<String> {
    let mut list: Vec<&str> = changes.iter().map(String::as_str).collect();
    list.dedup();
    let first = list.first()?;
    let more = if list.len() > 1 {
        format!(" (+{} more)", list.len() - 1)
    } else {
        String::new()
    };
    let body: String = list.iter().map(|c| format!("- {c}\n")).collect();
    Some(format!("speculos: {first}{more}\n\n{body}"))
}

fn bad(status: StatusCode, v: Value) -> Response {
    (status, Json(v)).into_response()
}

async fn info(State(s): State<Shared>) -> Json<Value> {
    let s = s.lock().await;
    Json(json!({"file": s.file.display().to_string(), "version": s.version, "name": s.model.name, "remote": s.remote, "agent": s.agent}))
}

async fn get_model(State(s): State<Shared>) -> Json<Value> {
    Json(s.lock().await.model_message("api", &[]))
}

#[derive(Deserialize)]
struct OpsBody {
    ops: Value,
    #[serde(default)]
    source: Option<String>,
    /// `main` (the shared model), `feature:3`, or `auto` (the default: the
    /// open feature's proposal on a floor that designs architecture).
    #[serde(default)]
    target: Option<String>,
}

/// Model operations. Where they go: the body's `target`, else the
/// `X-Speculos-Target` header, else the room decides (see [`crate::state::Target`]).
async fn post_ops(State(s): State<Shared>, headers: axum::http::HeaderMap, Json(body): Json<OpsBody>) -> Response {
    let ops: Vec<Op> = match speculos_core::ops::parse_ops(&body.ops.to_string()) {
        Ok(o) => o,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    let asked = body
        .target
        .clone()
        .or_else(|| headers.get("x-speculos-target").and_then(|v| v.to_str().ok()).map(str::to_string))
        .unwrap_or_default();
    let Some(target) = crate::state::Target::parse(&asked) else {
        return bad(
            StatusCode::BAD_REQUEST,
            json!({"error": format!("unknown target `{asked}`: main, auto or feature:<n>")}),
        );
    };
    let mut s = s.lock().await;
    match s.apply_to(&ops, body.source.as_deref().unwrap_or("api"), target) {
        Ok(r) => Json(json!(r)).into_response(),
        Err(e) => bad(StatusCode::UNPROCESSABLE_ENTITY, json!(e)),
    }
}

#[derive(Deserialize)]
struct ImportQuery {
    #[serde(default)]
    context: Option<String>,
}

/// POST a Turtle document: its classes become terms (through ordinary ops).
async fn post_import(State(s): State<Shared>, Query(q): Query<ImportQuery>, body: String) -> Response {
    let mut s = s.lock().await;
    let ops = match speculos_core::owl::import(&s.model, &body, q.context.as_deref().filter(|c| !c.is_empty())) {
        Ok(o) => o,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    match s.apply(&ops, "import") {
        Ok(r) => Json(json!(r)).into_response(),
        Err(e) => bad(StatusCode::UNPROCESSABLE_ENTITY, json!(e)),
    }
}

async fn undo(State(s): State<Shared>) -> Response {
    match s.lock().await.undo() {
        Ok(done) => Json(json!({"done": done})).into_response(),
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": e.to_string()})),
    }
}

async fn redo(State(s): State<Shared>) -> Response {
    match s.lock().await.redo() {
        Ok(done) => Json(json!({"done": done})).into_response(),
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": e.to_string()})),
    }
}

#[derive(Deserialize)]
struct ViewQuery {
    #[serde(default)]
    view: Option<String>,
    #[serde(default)]
    lens: Option<String>,
    #[serde(default)]
    flow: Option<String>,
    /// `context`: group nodes by bounded context
    #[serde(default)]
    group: Option<String>,
    /// A git revision: compute the view from the model at that commit.
    #[serde(default)]
    rev: Option<String>,
    /// Diff against this git revision (`HEAD` for uncommitted changes): the
    /// view merges both sides and carries a `diff` of what changed.
    #[serde(default)]
    base: Option<String>,
    /// `1`: the live model with pending suggestions applied, so a diff
    /// shows what accepting them would change.
    #[serde(default)]
    pending: Option<String>,
    /// A feature number: the shared model with that feature's proposed
    /// architecture, every node and edge tagged with `change`. `main`: the
    /// shared model only. Left out: the room's feature while it designs
    /// architecture, else the shared model.
    #[serde(default)]
    feature: Option<String>,
}

/// The live model, or the model file at a git revision.
async fn model_at(s: &Shared, rev: Option<&str>) -> Result<Model, Response> {
    let Some(rev) = rev.filter(|r| !r.is_empty()) else {
        return Ok(s.lock().await.model.clone());
    };
    let file = s.lock().await.file.clone();
    let rev = rev.to_string();
    tokio::task::spawn_blocking(move || workspace::load_at(&file, &rev))
        .await
        .map_err(|e| bad(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": e.to_string()})))?
        .map_err(|e| bad(StatusCode::NOT_FOUND, json!({"error": format!("{e:#}")})))
}

async fn get_view(State(s): State<Shared>, Query(q): Query<ViewQuery>) -> Response {
    let live = q.rev.as_deref().is_none_or(str::is_empty);
    // A feature's proposal on top of the shared model: drawn as a diff against it.
    let overlay: Option<(Model, Model)> = if live && q.base.as_deref().is_none_or(str::is_empty) {
        let s = s.lock().await;
        let n = match q.feature.as_deref().map(str::trim) {
            Some("main" | "0") => None,
            Some(f) if !f.is_empty() => match f.parse::<u32>() {
                Ok(n) => Some(n),
                Err(_) => return bad(StatusCode::BAD_REQUEST, json!({"error": format!("bad feature `{f}`")})),
            },
            _ => s.overlay_target(),
        };
        n.map(|n| {
            let mut m = s.effective(n).0;
            if q.pending.as_deref() == Some("1") && s.overlay_target() == Some(n) {
                m = s.preview();
            }
            (s.model.clone(), m)
        })
    } else {
        None
    };
    let model = match model_at(&s, q.rev.as_deref()).await {
        Ok(_) if overlay.is_some() => overlay.as_ref().map(|(_, m)| m.clone()).unwrap_or_default(),
        Ok(_) if live && q.pending.as_deref() == Some("1") => s.lock().await.preview(),
        Ok(m) => m,
        Err(r) => return r,
    };
    // The code level of a component is drawn on its components view.
    let raw = q.view.clone().unwrap_or_else(|| "landscape".into());
    // With the component floor skipped, the code level can open on a
    // container (or a system) that has no components yet.
    let raw = match raw.strip_prefix("code:") {
        Some(c) => {
            use speculos_core::model::Kind;
            match model.element(c) {
                Some(e) if e.kind == Kind::Component => e.parent.clone().map_or("landscape".into(), |p| format!("components:{p}")),
                Some(e) if e.kind == Kind::Container => format!("components:{}", e.id),
                Some(e) if e.kind == Kind::System => format!("containers:{}", e.id),
                _ => "landscape".into(),
            }
        }
        None => raw,
    };
    let kind = match ViewKind::parse(&raw) {
        Ok(k) => k,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    let lens = match Lens::parse(q.lens.as_deref().unwrap_or("all")) {
        Ok(l) => l,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    let build = |m: &Model| {
        view::compute(m, &kind, lens, q.flow.as_deref().filter(|f| !f.is_empty())).map(|mut v| {
            if q.group.as_deref() == Some("context") && !matches!(kind, ViewKind::ContextMap | ViewKind::Domain(_)) {
                view::group_by_context(m, &mut v);
            }
            v
        })
    };
    if let Some((old, _)) = &overlay {
        let new_view = build(&model);
        let err = new_view.as_ref().err().map(|e| e.to_string());
        return match speculos_core::diff::merge_views(build(old).ok(), new_view.ok(), old, &model) {
            Some((v, d)) => Json(speculos_core::overlay::tag(&v, &d)).into_response(),
            None => bad(StatusCode::NOT_FOUND, json!({"error": err.unwrap_or_default()})),
        };
    }
    let Some(base) = q.base.as_deref().filter(|b| !b.is_empty()) else {
        return match build(&model) {
            Ok(v) => Json(json!(v)).into_response(),
            Err(e) => bad(StatusCode::NOT_FOUND, json!({"error": e.to_string()})),
        };
    };
    // No such revision (the parent of the first commit): diff against nothing.
    let old = model_at(&s, Some(base)).await.unwrap_or_else(|_| Model::new(model.name.clone()));
    let new_view = build(&model);
    let err = new_view.as_ref().err().map(|e| e.to_string());
    match speculos_core::diff::merge_views(build(&old).ok(), new_view.ok(), &old, &model) {
        Some((v, d)) => {
            let mut out = json!(v);
            out["diff"] = json!(d);
            Json(out).into_response()
        }
        None => bad(StatusCode::NOT_FOUND, json!({"error": err.unwrap_or_default()})),
    }
}

/// Commits that touched the model file, newest first.
async fn git_log(State(s): State<Shared>) -> Json<Value> {
    let file = s.lock().await.file.clone();
    let log = tokio::task::spawn_blocking(move || git::log(&file, 200)).await.unwrap_or_default();
    Json(json!(log))
}

#[derive(Deserialize)]
struct RevQuery {
    rev: String,
}

async fn git_model(State(s): State<Shared>, Query(q): Query<RevQuery>) -> Response {
    match model_at(&s, Some(&q.rev)).await {
        Ok(m) => Json(json!({"model": m, "lint": lint::lint(&m)})).into_response(),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
struct DiffQuery {
    /// Diff this commit against its parent (an empty model for the first commit).
    #[serde(default)]
    rev: Option<String>,
    /// Or diff `from` against `to`; a missing `to` means the live model.
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
}

/// The open feature's code diff, for the code level.
async fn code_diff(State(s): State<Shared>) -> Json<Value> {
    let (repo, f) = {
        let s = s.lock().await;
        let f = s.feature().map(|f| {
            (
                f.number,
                s.decisions
                    .iter()
                    .filter(|d| d.feature == Some(f.number))
                    .map(|d| d.number)
                    .collect(),
            )
        });
        (s.file.parent().map(Path::to_path_buf).unwrap_or_default(), f)
    };
    let (from, diff) = tokio::task::spawn_blocking(move || crate::agents::feature_diff(&repo, f))
        .await
        .unwrap_or_default();
    Json(json!({"from": from, "diff": diff}))
}

async fn git_diff(State(s): State<Shared>, Query(q): Query<DiffQuery>) -> Response {
    let (old, new) = if let Some(rev) = q.rev.as_deref() {
        let new = match model_at(&s, Some(rev)).await {
            Ok(m) => m,
            Err(r) => return r,
        };
        // No parent, or the file did not exist yet: everything is new.
        let old = model_at(&s, Some(&format!("{rev}^")))
            .await
            .unwrap_or_else(|_| Model::new(new.name.clone()));
        (old, new)
    } else {
        let Some(from) = q.from.as_deref() else {
            return bad(StatusCode::BAD_REQUEST, json!({"error": "give rev, or from and optionally to"}));
        };
        match (model_at(&s, Some(from)).await, model_at(&s, q.to.as_deref()).await) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(r), _) | (_, Err(r)) => return r,
        }
    };
    Json(json!(speculos_core::diff::diff(&old, &new))).into_response()
}

#[derive(Deserialize)]
struct SinceQuery {
    /// `gate` (the default: the spec as it last passed its gate), `commit`
    /// (HEAD) or a git revision.
    #[serde(default)]
    since: Option<String>,
}

fn file_error(e: crate::state::FileError) -> Response {
    use crate::state::FileError as E;
    match e {
        E::NotFound(m) => bad(StatusCode::NOT_FOUND, json!({"error": m})),
        E::Bad(m) => bad(StatusCode::BAD_REQUEST, json!({"error": m})),
        E::ReadOnly(m) => bad(StatusCode::FORBIDDEN, json!({"error": m})),
        E::Conflict { hash, text } => bad(
            StatusCode::CONFLICT,
            json!({"error": "the file changed since you opened it", "hash": hash, "text": text}),
        ),
        E::Io(m) => bad(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": m})),
    }
}

/// One floor's spec against its gate snapshot, the last commit or a revision.
async fn spec_diff(State(s): State<Shared>, AxPath((number, floor)): AxPath<(u32, String)>, Query(q): Query<SinceQuery>) -> Response {
    let Ok(level) = serde_json::from_value::<speculos_core::decision::Level>(json!(floor.to_ascii_lowercase())) else {
        return bad(StatusCode::NOT_FOUND, json!({"error": format!("no floor {floor}")}));
    };
    match s.lock().await.spec_diff(number, level, q.since.as_deref().unwrap_or("gate")) {
        Ok(v) => Json(v).into_response(),
        Err(e) => file_error(e),
    }
}

/// One Diff view of a feature: spec lines per floor, the architecture since
/// the last commit, and the code diff.
async fn feature_diff(State(s): State<Shared>, AxPath(number): AxPath<u32>, Query(q): Query<SinceQuery>) -> Response {
    let since = q.since.unwrap_or_else(|| "gate".into());
    let (specs, repo, decisions, architecture) = {
        let s = s.lock().await;
        let specs = match s.spec_diff_summary(number, &since) {
            Ok(v) => v,
            Err(e) => return file_error(e),
        };
        let ds: Vec<u32> = s.decisions.iter().filter(|d| d.feature == Some(number)).map(|d| d.number).collect();
        (
            specs,
            s.file.parent().map(Path::to_path_buf).unwrap_or_default(),
            ds,
            // The shared model against the shared model with the feature's proposal.
            s.architecture_diff(number),
        )
    };
    let (from, code) = tokio::task::spawn_blocking(move || crate::agents::feature_diff(&repo, Some((number, decisions))))
        .await
        .unwrap_or_default();
    let stat = |p: &str, skip: &str| code.lines().filter(|l| l.starts_with(p) && !l.starts_with(skip)).count();
    Json(json!({
        "feature": number,
        "since": since,
        "spec": specs,
        "architecture": architecture,
        "code": {"from": from, "files": code.lines().filter(|l| l.starts_with("diff --git")).count(), "added": stat("+", "+++"), "removed": stat("-", "---"), "diff": code},
    }))
    .into_response()
}

async fn feature_files(State(s): State<Shared>, AxPath(number): AxPath<u32>) -> Response {
    match s.lock().await.feature_files(number) {
        Ok(v) => Json(json!(v)).into_response(),
        Err(e) => file_error(e),
    }
}

async fn get_feature_file(State(s): State<Shared>, AxPath((number, path)): AxPath<(u32, String)>) -> Response {
    match s.lock().await.read_feature_file(number, &path) {
        Ok(v) => Json(v).into_response(),
        Err(e) => file_error(e),
    }
}

#[derive(Deserialize)]
struct FileBody {
    text: String,
    /// The `hash` the editor read; a different hash on disk is a 409.
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    by: Option<String>,
}

async fn put_feature_file(State(s): State<Shared>, AxPath((number, path)): AxPath<(u32, String)>, Json(b): Json<FileBody>) -> Response {
    match s
        .lock()
        .await
        .write_feature_file(number, &path, &b.text, b.base.as_deref(), b.by.as_deref())
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => file_error(e),
    }
}

async fn get_views(State(s): State<Shared>) -> Json<Value> {
    let s = s.lock().await;
    let views: Vec<Value> = view::available_views(&s.model)
        .into_iter()
        .map(|(k, t)| json!({"view": k, "title": t}))
        .collect();
    Json(json!(views))
}

async fn get_lint(State(s): State<Shared>) -> Json<Value> {
    Json(json!(lint::lint(&s.lock().await.model)))
}

#[derive(Deserialize)]
struct ExportQuery {
    format: String,
    #[serde(default)]
    view: Option<String>,
    #[serde(default)]
    flow: Option<String>,
}

async fn get_export(State(s): State<Shared>, Query(q): Query<ExportQuery>) -> Response {
    let s = s.lock().await;
    let text = match q.format.as_str() {
        "json" => serde_json::to_string_pretty(&s.model).unwrap(),
        // In a feature's own room: with what the feature proposes.
        "outline" if crate::state::scoped_feature().is_some() => export::outline(&s.working_model()),
        "outline" => export::outline(&s.model),
        "glossary" => export::glossary(&s.model, None),
        "structurizr" => export::structurizr(&s.model),
        "owl" | "ttl" | "turtle" => {
            let name = speculos_core::model::slugify(&s.model.name);
            return (
                [
                    (header::CONTENT_TYPE, "text/turtle; charset=utf-8".to_string()),
                    (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}.ttl\"")),
                ],
                speculos_core::owl::export(&s.model),
            )
                .into_response();
        }
        "mermaid" => {
            let kind = match ViewKind::parse(q.view.as_deref().unwrap_or("landscape")) {
                Ok(k) => k,
                Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
            };
            match export::mermaid_for(&s.model, &kind, q.flow.as_deref()) {
                Ok(t) => t,
                Err(e) => return bad(StatusCode::NOT_FOUND, json!({"error": e.to_string()})),
            }
        }
        f => return bad(StatusCode::BAD_REQUEST, json!({"error": format!("unknown format `{f}`")})),
    };
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response()
}

#[derive(Deserialize)]
struct InterpretBody {
    text: String,
    #[serde(default)]
    view: Option<String>,
}

/// Dry-run the rule interpreter (used by `speculos say` and the UI's command box).
async fn post_interpret(State(s): State<Shared>, Json(b): Json<InterpretBody>) -> Json<Value> {
    let s = s.lock().await;
    let view = b.view.or(s.shared_view.clone());
    let ctx = speculos_core::interpret::Context {
        view: view.as_deref().and_then(|v| ViewKind::parse(v).ok()),
    };
    Json(json!(speculos_core::interpret::interpret(&s.working_model(), &b.text, &ctx)))
}

#[derive(Deserialize)]
struct TranscriptQuery {
    #[serde(default)]
    since: Option<u64>,
    #[serde(default)]
    limit: Option<usize>,
}

async fn get_transcript(State(s): State<Shared>, Query(q): Query<TranscriptQuery>) -> Json<Value> {
    let s = s.lock().await;
    let since = q.since.unwrap_or(0);
    let all: Vec<&Segment> = s.transcript.iter().filter(|x| x.id > since).collect();
    let limit = q.limit.unwrap_or(200);
    let start = all.len().saturating_sub(limit);
    Json(json!(&all[start..]))
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TranscriptBody {
    Many { segments: Vec<Segment> },
    One(Segment),
}

async fn post_transcript(State(s): State<Shared>, Json(b): Json<TranscriptBody>) -> Json<Value> {
    let segs = match b {
        TranscriptBody::Many { segments } => segments,
        TranscriptBody::One(s) => vec![s],
    };
    let mut s = s.lock().await;
    let n = segs.len();
    for seg in segs {
        s.add_segment(seg);
    }
    Json(json!({"accepted": n}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpeakerBody {
    source: String,
    speaker_id: String,
    name: String,
}

/// A person names a voice; Scribe's guesses no longer change it.
async fn post_speaker(State(s): State<Shared>, Json(b): Json<SpeakerBody>) -> Json<Value> {
    let name = b.name.trim();
    if !name.is_empty() {
        s.lock().await.name_speaker(&b.source, &b.speaker_id, name, true);
    }
    Json(json!({"ok": true}))
}

/// Steers the session: a feature, a level, a review, delegation, participants.
async fn post_act(State(s): State<Shared>, Json(a): Json<crate::state::Action>) -> Response {
    match s.lock().await.act(a) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    }
}

/// The people in `people/`, for seating them or their cat at a table.
async fn get_people(State(s): State<Shared>) -> Json<Value> {
    Json(json!(crate::tracks::people(&s.lock().await.file)))
}

async fn get_tracks(State(s): State<Shared>) -> Json<Value> {
    Json(json!(s.lock().await.tracks))
}

async fn get_track(State(s): State<Shared>, AxPath(n): AxPath<u32>) -> Response {
    let s = s.lock().await;
    match s.tracks.iter().find(|t| t.number == n) {
        Some(t) => {
            let next = crate::tracks::next_step(t, t.stage);
            Json(json!({"track": t, "next": next})).into_response()
        }
        None => bad(StatusCode::NOT_FOUND, json!({"error": format!("there is no track {n}")})),
    }
}

/// Starts a track: `{"do": "start", "title": ..., "epic": {...}, "stories": [...]}`.
async fn start_track(state: State<Shared>, Json(a): Json<crate::tracks::TrackAction>) -> Response {
    track_act(state, AxPath(0), Json(a)).await
}

/// One action on a track; answers the track, what SpeculOS said and the next step.
async fn track_act(State(s): State<Shared>, AxPath(n): AxPath<u32>, Json(a): Json<crate::tracks::TrackAction>) -> Response {
    if let crate::tracks::TrackAction::Consult { gate, level } = a {
        return match crate::tracks::consult(s.clone(), n, gate, level).await {
            Ok(said) => Json(json!({"said": said})).into_response(),
            Err(e) => bad(StatusCode::BAD_REQUEST, json!({"error": e})),
        };
    }
    match s.lock().await.track_act(n, a) {
        Ok((t, said)) => {
            let next = crate::tracks::next_step(&t, t.stage);
            Json(json!({"track": t, "said": said, "next": next})).into_response()
        }
        Err(e) => bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    }
}
/// A feature's activity: events, and per floor the laps, speaking time and tokens.
async fn get_activity(State(s): State<Shared>, AxPath(number): AxPath<u32>) -> Response {
    match s.lock().await.activity(number) {
        Some(v) => Json(v).into_response(),
        None => bad(StatusCode::NOT_FOUND, json!({"error": "unknown feature"})),
    }
}

/// The ADRs and the features that break them, as the rules guard last said.
async fn get_rules(State(s): State<Shared>) -> Json<Value> {
    Json(s.lock().await.rules_json())
}

async fn get_agents(State(s): State<Shared>) -> Json<Value> {
    let s = s.lock().await;
    Json(crate::agents::listing(&crate::agents::dir(&s.file), &s.agent_runs))
}

#[derive(Deserialize)]
struct AgentBody {
    enabled: bool,
}

async fn put_agent(State(s): State<Shared>, AxPath(id): AxPath<String>, Json(b): Json<AgentBody>) -> Response {
    let s = s.lock().await;
    match crate::agents::set_enabled(&crate::agents::dir(&s.file), &id, b.enabled) {
        Ok(()) => {
            s.send(json!({"type": "agents"}));
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => bad(StatusCode::NOT_FOUND, json!({"error": format!("{e:#}")})),
    }
}

#[derive(Deserialize, Default)]
struct RunBody {
    #[serde(default)]
    decision: Option<u32>,
}

/// Starts one agent now, optionally on a decision.
async fn run_agent(State(s): State<Shared>, AxPath(id): AxPath<String>, body: Option<Json<RunBody>>) -> Json<Value> {
    let decision = body.and_then(|b| b.0.decision);
    s.lock().await.start_agents(crate::agents::Event {
        trigger: crate::agents::Trigger::Manual,
        decision,
        agent: Some(id),
        level: None,
        said: vec![],
    });
    Json(json!({"started": true}))
}

#[derive(Deserialize)]
struct NewDecision {
    #[serde(flatten)]
    draft: speculos_core::decision::Draft,
    /// Checked like the operations of `/api/ops`.
    #[serde(default)]
    ops: Value,
    #[serde(default = "chat")]
    speaker: String,
}

fn chat() -> String {
    "Chat".into()
}

/// Proposes a decision, from the chat agent or the CLI: it waits in the
/// suggestion queue like one drafted from the conversation.
async fn post_decision(State(s): State<Shared>, Json(b): Json<NewDecision>) -> Response {
    if b.draft.title.trim().is_empty() {
        return bad(StatusCode::BAD_REQUEST, json!({"error": "a decision needs a title"}));
    }
    let ops = match &b.ops {
        Value::Null => vec![],
        ops => match speculos_core::ops::parse_ops(&ops.to_string()) {
            Ok(o) => o,
            Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
        },
    };
    let mut s = s.lock().await;
    // Better refused now than when the room accepts it.
    if let Err((i, e)) = speculos_core::ops::apply_all(&s.preview(), &ops) {
        return bad(StatusCode::UNPROCESSABLE_ENTITY, json!({"error": format!("operation {i}: {e}")}));
    }
    let seg = Segment {
        id: 0,
        source: "chat".into(),
        speaker: b.speaker.clone(),
        text: b.draft.decision.clone(),
        start: None,
        end: None,
        at: 0,
        speaker_id: None,
        tool: None,
        feature: None,
    };
    let said = vec![(b.speaker.clone(), b.draft.decision.clone())];
    s.suggest_decision("chat", &seg, ops, Some(b.draft), said);
    let id = s.suggestions.last().map(|x| x.id);
    Json(json!({"suggestion": id})).into_response()
}

async fn get_decisions(State(s): State<Shared>) -> Json<Value> {
    Json(json!(s.lock().await.decisions))
}

/// Edits a decision; every field is optional:
/// `{status?, title?, scope?: "feature"|"architecture", context?, decision?,
/// contract?, consequences?, body?, by?, why?}`. `context`, `decision`,
/// `contract` and `consequences` set those `## ` sections of the body (an
/// empty string drops one); `body` replaces the whole Markdown after the title.
/// A status change moves the decision along, e.g. to `implementing`.
async fn put_decision(State(s): State<Shared>, AxPath(number): AxPath<u32>, Json(b): Json<crate::state::DecisionEdit>) -> Response {
    match s.lock().await.edit_decision(number, b) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => bad(StatusCode::NOT_FOUND, json!({"error": e})),
    }
}

async fn get_suggestions(State(s): State<Shared>) -> Json<Value> {
    Json(json!(s.lock().await.suggestions))
}

async fn decide(State(s): State<Shared>, AxPath((id, decision)): AxPath<(u64, String)>) -> Response {
    let accept = match decision.as_str() {
        "accept" => true,
        "reject" => false,
        _ => return bad(StatusCode::NOT_FOUND, json!({"error": "use accept or reject"})),
    };
    match s.lock().await.decide(id, accept) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => bad(StatusCode::UNPROCESSABLE_ENTITY, json!({"error": e})),
    }
}

async fn get_settings(State(s): State<Shared>) -> Json<Value> {
    Json(json!(s.lock().await.settings))
}

async fn put_settings(State(s): State<Shared>, Json(settings): Json<Settings>) -> Json<Value> {
    let mut s = s.lock().await;
    s.set_settings(settings);
    Json(json!(s.settings))
}

/// Runs a request in its feature's room: the `x-speculos-feature` header, or `?feature=` (websockets cannot send headers).
async fn in_feature_room(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let from_header = req.headers().get("x-speculos-feature").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    let from_query = req
        .uri()
        .query()
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("feature=")))
        .and_then(|v| v.parse().ok());
    match from_header.or(from_query) {
        Some(n) => crate::state::FEATURE.scope(n, next.run(req)).await,
        None => next.run(req).await,
    }
}

async fn ws(State(s): State<Shared>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| client(socket, s))
}

async fn client(socket: WebSocket, shared: Shared) {
    let (mut sink, mut stream) = socket.split();
    let (hello, mut rx) = {
        let s = shared.lock().await;
        (s.hello().to_string(), s.tx.subscribe())
    };
    if sink.send(Message::Text(hello.into())).await.is_err() {
        return;
    }
    let forward = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    if sink.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    while let Some(Ok(msg)) = stream.next().await {
        if let Message::Text(t) = msg {
            if let Ok(v) = serde_json::from_str::<Value>(&t) {
                // Clients report the view they look at; it is the context for voice commands.
                if v["type"] == "view" {
                    if let Some(view) = v["view"].as_str() {
                        shared.lock().await.set_view(view);
                    }
                }
                // Someone talked over the moderator: stop streaming its voice.
                if v["type"] == "tts.interrupted" {
                    let id = v["id"].as_u64().unwrap_or(0);
                    eprintln!("tts: {id}: interrupted by a browser (barge-in)");
                    if let Some(tts) = &shared.lock().await.tts {
                        tts.interrupt(id);
                    }
                }
            }
        }
    }
    forward.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_moderator_starts_without_a_shell_and_without_file_editing() {
        let args = moderator_args("prompt", &speculos_mcp("http://x", Some(4)), Some("abc"));
        let after = |flag: &str| args.iter().position(|a| a == flag).map(|i| i + 1).unwrap();
        let list = |flag: &str| args[after(flag)..].iter().take_while(|a| !a.starts_with("--")).cloned().collect::<Vec<_>>();
        assert!(args.contains(&"--restricted".to_string()) && args.contains(&"--strict-mcp-config".to_string()));
        assert!(!args.contains(&"--setting-sources".to_string()));
        assert_eq!(list("--permission-mode"), ["dontAsk"]);
        assert_eq!(list("--tools"), ["Glob,Grep,Read"]);
        assert_eq!(list("--allowedTools"), ["Read", "Glob", "Grep", "mcp__speculos"]);
        for tool in ["Bash", "Edit", "Write", "NotebookEdit", "Agent", "Task"] {
            assert!(list("--disallowedTools").contains(&tool.to_string()), "{tool}");
        }
        assert_eq!(list("--resume"), ["abc"]);
        // Its instructions hand builds over and name no command line.
        assert!(ROOM_PROMPT.contains("session_act implement") && ROOM_PROMPT.contains("no shell"));
        for word in ["jj", "cargo", "npm", "gh,", "CLI", "Build a feature yourself"] {
            assert!(!ROOM_PROMPT.contains(word), "{word}");
        }
    }
}
