//! `speculos mcp`: a Model Context Protocol server on stdio.
//!
//! It gives an agent (the room's Claude Code agent, or any MCP client) typed
//! tools for the tracks of a running `speculos serve`: seat stakeholders,
//! pass gates, propose and decide stage decisions, promote one to an ADR,
//! write the spec, delegate, move between stages and link artifacts. Others
//! keep the room's paperwork: decisions, the model, who speaks. Each
//! tool is a request to the server's `/api`, so what the agent
//! does by voice is the same as what a person does by clicking.

// Rust guideline compliant 2026-07-18

use anyhow::Result;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const LEVEL: &str = "context, container, component or code; the track's current stage when left out";

/// One tool: its name, what it does, its own arguments, and which are required.
struct Tool {
    name: &'static str,
    about: &'static str,
    args: Value,
    required: &'static [&'static str],
}

fn tools() -> Vec<Tool> {
    let s = |d: &str| json!({"type": "string", "description": d});
    let n = |d: &str| json!({"type": "integer", "description": d});
    let level = json!({"type": "string", "enum": ["context", "container", "component", "code"], "description": LEVEL});
    let track = n("The track number");
    let ticket = json!({"type": "object", "properties": {"key": s("e.g. SPEC-12"), "title": s(""), "body": s(""), "url": s("")}, "required": ["key", "title"]});
    vec![
        Tool { name: "tracks_list", about: "List every track with its stage, gates, participants, decision records and artifacts.", args: json!({}), required: &[] },
        Tool {
            name: "track_get",
            about: "One track, and what the moderator recommends next.",
            args: json!({"track": track}),
            required: &["track"],
        },
        Tool {
            name: "track_start",
            about: "Start a track (the implementation of a feature) from its intake: a Jira epic and its stories.",
            args: json!({"title": s("The track's title"), "epic": ticket, "stories": {"type": "array", "items": ticket}, "feature": n("The feature it implements, by number")}),
            required: &["title"],
        },
        Tool {
            name: "track_join",
            about: "Seat a person or an agent proxy for a stakeholder at the table.",
            args: json!({"track": track, "id": s("An agent id, or the person's name in lowercase"), "name": s("Display name"), "kind": {"type": "string", "enum": ["person", "agent"]}, "role": s("Stakeholder role, e.g. Security")}),
            required: &["track", "id"],
        },
        Tool { name: "track_leave", about: "Remove someone from the table.", args: json!({"track": track, "id": s("Participant id")}), required: &["track", "id"] },
        Tool {
            name: "track_answer",
            about: "Record a stakeholder's answer to the moderator: takes part at the stage (in) or not (out), and why.",
            args: json!({"track": track, "id": s("Participant id"), "stance": {"type": "string", "enum": ["in", "out"]}, "why": s("Their reason"), "level": level}),
            required: &["track", "id", "stance"],
        },
        Tool {
            name: "track_pass",
            about: "Pass a gate of a stage. Gates pass in order: stakeholders, proposals, decisions, spec. Fails with the reason when the gate's work is not done.",
            args: json!({"track": track, "gate": {"type": "string", "enum": ["stakeholders", "proposals", "decisions", "spec"]}, "level": level}),
            required: &["track", "gate"],
        },
        Tool {
            name: "session_act",
            about: "Do something in the feature session, as the session's buttons do. The action is an object with \"do\": \
                    feature {title, why}; switch {feature}; spec {section, add|remove|replace, level?}; crew {role, who, level?} (who: a name, proxy:Name for their cat, or an agent id); \
                    invite {person, why, cat?}; participants {add?, remove?, level?}; gate {override_reason?} (pass the floor's gate and ride down; on the last floor it completes the feature); complete {override_reason?} (the feature is done); \
                    level {level}; up; down; skip {level?}; sendback {level, why}; promote {number, why?}; demote {number}; review {decision}; \
                    implement; check; ship {to: main|pr}; restart; architecture.merge; architecture.discard. Only ship or restart when people ask.",
            args: json!({"action": {"type": "object", "description": "For example {\"do\": \"crew\", \"role\": \"Owner\", \"who\": \"Sofie\"}"}}),
            required: &["action"],
        },
        Tool {
            name: "agenda_set",
            about: "Set the moderator's agenda for the open feature's floor: the open questions in order, each with who answers it; mark settled ones done. People see it in the session.",
            args: json!({"items": {"type": "array", "items": {"type": "object", "properties": {"item": {"type": "string"}, "who": {"type": "string"}, "done": {"type": "boolean"}}, "required": ["item"]}}, "level": {"type": "string", "enum": ["idea", "domain", "context", "container", "component", "code"], "description": "The floor; the current one when left out."}}),
            required: &["items"],
        },
        Tool {
            name: "focus_set",
            about: "Say what the open feature's floor is discussing now, with a short summary of what was said before, the recommendations on the table (from people, cats or agents), and the artifacts you propose for this floor (screenshots, videos or GIFs). People see this at the top of the session; keep it current after each exchange. Fields left out stay as they are.",
            args: json!({"topic": s("What the discussion is about now, as one line"), "summary": s("What was said and settled so far, in two to four sentences"), "recommendations": {"type": "array", "description": "Replaces the list; [] clears it", "items": {"type": "object", "properties": {"by": {"type": "string"}, "text": {"type": "string"}}, "required": ["by", "text"]}}, "artifacts": {"type": "array", "description": "The artifacts you propose for this floor, which would show its change to reviewers; replaces the list, so keep the ones already made (with their source)", "items": {"type": "object", "properties": {"kind": {"type": "string", "enum": ["screenshot", "video", "gif"]}, "title": {"type": "string"}, "node": {"type": "string", "description": "The element id it shows"}, "why": {"type": "string"}, "source": {"type": "string", "description": "A file or URL, once made"}}, "required": ["kind", "title"]}}, "level": {"type": "string", "enum": ["idea", "domain", "context", "container", "component", "code"], "description": "The floor; the current one when left out."}}),
            required: &[],
        },
        Tool {
            name: "track_consult",
            about: "Ask the agent proxies at the table, each its own agent: whether they take part (gate stakeholders), which decisions the stage needs (gate proposals, they propose them), or their view on the open decisions (gate decisions). Their answers arrive in the room.",
            args: json!({"track": track, "gate": {"type": "string", "enum": ["stakeholders", "proposals", "decisions"]}, "level": level}),
            required: &["track", "gate"],
        },
        Tool {
            name: "track_propose",
            about: "Propose a decision this stage has to make (after the stakeholders gate). Returns its DR number.",
            args: json!({"track": track, "title": s("The decision, as one sentence"), "by": s("Participant id that proposes it"), "level": level}),
            required: &["track", "title", "by"],
        },
        Tool {
            name: "track_decide",
            about: "Accept, reject or delegate (hand to agents) a stage decision record, e.g. when the room says 'accept DR-4'.",
            args: json!({"track": track, "record": n("The DR number"), "status": {"type": "string", "enum": ["accepted", "rejected", "delegated", "proposed"]}}),
            required: &["track", "record", "status"],
        },
        Tool {
            name: "track_promote",
            about: "Make an accepted stage decision an architecture decision record (an ADR in decisions/).",
            args: json!({"track": track, "record": n("The DR number")}),
            required: &["track", "record"],
        },
        Tool {
            name: "track_spec",
            about: "Write the spec of a stage (after its decisions gate): the input of the next stage.",
            args: json!({"track": track, "text": s("The spec, in Markdown"), "level": level}),
            required: &["track", "text"],
        },
        Tool {
            name: "track_delegate",
            about: "Too uncertain to decide: hand the next stages to agents, who build artifacts to decide on. Open decisions of the stage become delegated.",
            args: json!({"track": track, "level": level}),
            required: &["track"],
        },
        Tool { name: "track_advance", about: "Go to the next stage, once every gate of the current one is passed.", args: json!({"track": track}), required: &["track"] },
        Tool {
            name: "track_review",
            about: "Go back to an earlier stage to review its decisions.",
            args: json!({"track": track, "level": level}),
            required: &["track", "level"],
        },
        Tool {
            name: "track_show",
            about: "Choose what the room shows at a stage: a view key (e.g. containers:speculos) and the element ids that matter.",
            args: json!({"track": track, "view": s("View key"), "nodes": {"type": "array", "items": {"type": "string"}}, "steps": {"type": "array", "description": "A sequence: who calls whom, in order", "items": {"type": "object", "properties": {"from": s("Element id"), "to": s("Element id"), "label": s("")}, "required": ["from", "to"]}}, "uncertain": {"type": "array", "items": {"type": "string"}, "description": "Open questions of the stage"}, "level": level}),
            required: &["track", "view"],
        },
        Tool {
            name: "track_artifact",
            about: "Link an artifact (screenshot, video, ERD diff, code diff) to a node of the C4 model.",
            args: json!({"track": track, "node": s("Element id"), "kind": {"type": "string", "enum": ["screenshot", "video", "erd-diff", "code-diff", "other"]}, "title": s(""), "by": s("Participant id that made it"), "source": s("A file path or URL"), "before": s("What it looked like before, for a before/after diff: a file or URL"), "unblocks": n("The DR number it helps decide"), "level": level}),
            required: &["track", "node", "kind", "title", "by", "source"],
        },
        Tool {
            name: "decision_propose",
            about: "Propose a decision for the open feature, with the model changes that carry it out. It waits under Open decisions; returns its suggestion id, which decision_decide takes.",
            args: json!({"title": s("The choice made, as one sentence"), "decision": s("What was decided"), "context": s("Why it came up, the options"), "consequences": s("What follows from it"), "elements": {"type": "array", "items": {"type": "string"}, "description": "Ids of the elements it is about"}, "ops": {"type": "array", "items": {"type": "object"}, "description": OPS}, "supersedes": {"type": "array", "items": {"type": "integer"}, "description": "Numbers of the decisions it replaces"}, "speaker": s("Who decided or proposed it")}),
            required: &["title", "decision"],
        },
        Tool {
            name: "decision_decide",
            about: "Accept or reject a proposed decision, by suggestion id, when the room says so. Accepting records it and applies its model changes.",
            args: json!({"suggestion": n("The suggestion id from decision_propose"), "accept": {"type": "boolean"}}),
            required: &["suggestion", "accept"],
        },
        Tool {
            name: "decision_status",
            about: "Set the status of a recorded decision, by its number. To have decisions built, use session_act implement instead.",
            args: json!({"number": n("The decision's number"), "status": {"type": "string", "enum": ["proposed", "accepted", "rejected", "implemented", "superseded"]}}),
            required: &["number", "status"],
        },
        Tool {
            name: "model_read",
            about: "Read the model as this feature's room sees it, proposed changes included: the outline (every element with its id), one view, the list of views, the decisions (one line each; one in full with a number), or the proposals waiting for a yes or no.",
            args: json!({"what": {"type": "string", "enum": ["outline", "view", "views", "decisions", "proposals"]}, "view": s("For view: a key, e.g. containers:speculos"), "number": n("For decisions: the one to read in full")}),
            required: &["what"],
        },
        Tool {
            name: "model_apply",
            about: "Change the model now, without a decision. On a floor that designs architecture the changes are proposed for this feature.",
            args: json!({"ops": {"type": "array", "items": {"type": "object"}, "description": OPS}}),
            required: &["ops"],
        },
        Tool {
            name: "speaker_name",
            about: "Say whose voice a label is, e.g. Speaker 2 is Jan. Their turns get the name.",
            args: json!({"speaker": s("The label in the conversation, e.g. Speaker 2"), "name": s("Their name")}),
            required: &["speaker", "name"],
        },
    ]
}

/// Model operations, as the tools that take them explain them.
const OPS: &str = "Model operations, e.g. {\"op\":\"add\",\"kind\":\"container\",\"name\":\"Orders\",\"in\":\"shop\",\"type\":\"service\",\"technology\":\"Go\",\"description\":\"...\"}; \
    {\"op\":\"update\",\"target\":\"<id>\",\"set\":{\"description\":\"...\"}}; {\"op\":\"relate\",\"from\":\"<id>\",\"to\":\"<id>\",\"label\":\"...\"}; {\"op\":\"unrelate\",\"from\":\"<id>\",\"to\":\"<id>\"}; \
    {\"op\":\"move\",\"target\":\"<id>\",\"in\":\"<id>\"}; {\"op\":\"remove\",\"target\":\"<id>\"}; {\"op\":\"define\",\"name\":\"Invoice\",\"context\":\"<id>\",\"definition\":\"...\",\"aliases\":[]}";

/// Runs the MCP server on stdin and stdout until stdin closes.
///
/// # Errors
///
/// Fails when stdout cannot be written.
pub async fn serve(server: &str) -> Result<()> {
    // Started for one feature's room: every call acts in that room.
    let mut headers = reqwest::header::HeaderMap::new();
    let feature = std::env::var("SPECULOS_FEATURE").unwrap_or_default();
    if let Ok(v) = reqwest::header::HeaderValue::from_str(feature.trim()).ok().filter(|_| !feature.trim().is_empty()).ok_or(()) {
        headers.insert("x-speculos-feature", v);
    }
    let http = reqwest::Client::builder().default_headers(headers).build()?;
    let base = format!("{}/api", server.trim_end_matches('/'));
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        // Notifications have no id and get no answer.
        let Some(id) = msg.get("id").cloned() else { continue };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let reply = match msg["method"].as_str().unwrap_or("") {
            "initialize" => json!({"result": {
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "speculos", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Tools for the running SpeculOS room: its session, decisions, model and tracks. They act in one feature's room. A track is one feature, implemented stage by stage (context, container, component, code); each stage passes the gates stakeholders, proposals, decisions and spec in order. Call track_get to see what the moderator recommends next.",
            }}),
            "ping" => json!({"result": {}}),
            "tools/list" => json!({"result": {"tools": tools().iter().map(|t| json!({
                "name": t.name,
                "description": t.about,
                "inputSchema": {"type": "object", "properties": t.args, "required": t.required},
            })).collect::<Vec<_>>()}}),
            "tools/call" => {
                let (text, failed) = match call(&http, &base, params["name"].as_str().unwrap_or(""), params["arguments"].clone()).await {
                    Ok(v) => (v, false),
                    Err(e) => (e.to_string(), true),
                };
                json!({"result": {"content": [{"type": "text", "text": text}], "isError": failed}})
            }
            m => json!({"error": {"code": -32601, "message": format!("unknown method {m}")}}),
        };
        let mut reply = reply;
        reply["jsonrpc"] = json!("2.0");
        reply["id"] = id;
        out.write_all(format!("{reply}\n").as_bytes()).await?;
        out.flush().await?;
    }
    Ok(())
}

/// Sends one tool call to the server; returns its answer as text.
async fn call(http: &reqwest::Client, base: &str, name: &str, args: Value) -> Result<String> {
    let mut args = if args.is_object() { args } else { json!({}) };
    let track = args.as_object_mut().and_then(|a| a.remove("track")).and_then(|t| t.as_u64());
    let req = match (name, track) {
        ("tracks_list", _) => http.get(format!("{base}/tracks")),
        ("session_act", _) => {
            let action = args.get("action").cloned().unwrap_or(Value::Null);
            if !action.is_object() || action.get("do").is_none() {
                anyhow::bail!("give an action object with \"do\"");
            }
            http.post(format!("{base}/act")).json(&action)
        }
        ("focus_set", _) => {
            args["do"] = json!("focus");
            http.post(format!("{base}/act")).json(&args)
        }
        ("agenda_set", _) => {
            args["do"] = json!("agenda");
            http.post(format!("{base}/act")).json(&args)
        }
        ("track_get", Some(n)) => http.get(format!("{base}/tracks/{n}")),
        ("track_start", _) => {
            args["do"] = json!("start");
            http.post(format!("{base}/tracks")).json(&args)
        }
        (_, Some(n)) if name.starts_with("track_") => {
            args["do"] = json!(&name["track_".len()..]);
            http.post(format!("{base}/tracks/{n}")).json(&args)
        }
        (_, None) if name.starts_with("track_") => anyhow::bail!("give the track number"),
        ("decision_propose", _) => http.post(format!("{base}/decisions")).json(&args),
        ("decision_decide", _) => {
            let (Some(id), Some(accept)) = (args["suggestion"].as_u64(), args["accept"].as_bool()) else {
                anyhow::bail!("give the suggestion id, and accept true or false");
            };
            http.post(format!("{base}/suggestions/{id}/{}", if accept { "accept" } else { "reject" }))
        }
        ("decision_status", _) => {
            let Some(n) = args["number"].as_u64() else { anyhow::bail!("give the decision's number") };
            // This would start a build behind the room's back.
            if args["status"] == "implementing" {
                anyhow::bail!("use session_act {{\"do\": \"implement\"}} to have decisions built");
            }
            http.put(format!("{base}/decisions/{n}")).json(&json!({"status": args["status"]}))
        }
        ("model_read", _) => match args["what"].as_str().unwrap_or("") {
            "outline" => http.get(format!("{base}/export")).query(&[("format", "outline")]),
            "view" => http
                .get(format!("{base}/view"))
                .query(&[("view", args["view"].as_str().unwrap_or("landscape"))]),
            "views" => http.get(format!("{base}/views")),
            "decisions" => http.get(format!("{base}/decisions")),
            "proposals" => http.get(format!("{base}/suggestions")),
            w => anyhow::bail!("cannot read `{w}`: use outline, view, views, decisions or proposals"),
        },
        ("model_apply", _) => http
            .post(format!("{base}/ops"))
            .json(&json!({"ops": args["ops"], "source": "moderator"})),
        ("speaker_name", _) => {
            let (label, who) = (args["speaker"].as_str().unwrap_or("").trim(), args["name"].as_str().unwrap_or("").trim());
            if label.is_empty() || who.is_empty() {
                anyhow::bail!("give the speaker's label and their name");
            }
            // The room knows the label; the server wants the voice behind it.
            let said: Vec<Value> = http.get(format!("{base}/transcript?limit=1000")).send().await?.json().await?;
            let voice = said.iter().rev().find(|x| x["speaker"] == label && x["speakerId"].is_string());
            let Some(voice) = voice else { anyhow::bail!("no voice is called `{label}`") };
            http.post(format!("{base}/speaker"))
                .json(&json!({"source": voice["source"], "speakerId": voice["speakerId"], "name": who}))
        }
        _ => anyhow::bail!("unknown tool {name}"),
    };
    let resp = req.send().await.map_err(|e| anyhow::anyhow!("no speculos server at {base}: {e}"))?;
    let ok = resp.status().is_success();
    let body = resp.text().await.unwrap_or_default();
    // The outline is plain text.
    let Ok(mut v) = serde_json::from_str::<Value>(&body) else {
        if !ok || body.is_empty() {
            anyhow::bail!("the server refused it: {body}");
        }
        return Ok(body);
    };
    if !ok {
        anyhow::bail!("{}", v["error"].as_str().unwrap_or("the server refused it"));
    }
    if name == "model_read" {
        v = short(v, &args);
    }
    // Lead with what SpeculOS said and recommends; the full track follows.
    let mut text = String::new();
    for k in ["said", "next"] {
        if let Some(s) = v[k].as_str().filter(|s| !s.is_empty() && *s != "-") {
            text += &format!("{s}\n");
        }
    }
    Ok(text + &serde_json::to_string(&v)?)
}

/// Decisions as one line each, unless one is asked for by number; of the
/// suggestions only those that wait. Everything else as it is.
fn short(v: Value, args: &Value) -> Value {
    let Value::Array(all) = v else { return v };
    match args["what"].as_str() {
        Some("decisions") => match args["number"].as_u64() {
            Some(n) => all.into_iter().find(|d| d["number"] == n).unwrap_or(Value::Null),
            None => all
                .iter()
                .map(|d| json!({"number": d["number"], "title": d["title"], "status": d["status"], "feature": d["feature"], "level": d["level"]}))
                .collect(),
        },
        Some("proposals") => all.into_iter().filter(|x| x["status"] == "pending").collect(),
        _ => Value::Array(all),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_decision_model_and_speaker_tools_call_the_server() {
        use axum::{extract::Request, routing::get, Json, Router};
        // Answers what it was asked.
        async fn echo(req: Request) -> Json<Value> {
            let (method, uri) = (req.method().to_string(), req.uri().to_string());
            let body = axum::body::to_bytes(req.into_body(), 100_000).await.unwrap();
            Json(json!({"asked": format!("{method} {uri}"), "body": serde_json::from_slice::<Value>(&body).unwrap_or_default()}))
        }
        let said = || async { Json(json!([{"speaker": "Speaker 2", "source": "room", "speakerId": "speaker_1"}, {"speaker": "Jan"}])) };
        let decisions = || async { Json(json!([{"number": 4, "title": "Mail it", "body": "long"}])) };
        let app = Router::new()
            .route("/api/transcript", get(said))
            .route("/api/decisions", get(decisions).fallback(echo))
            .fallback(echo);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/api", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let http = reqwest::Client::new();
        let ops = json!([{"op": "remove", "target": "x"}]);
        for (tool, args, asked, body) in [
            ("decision_propose", json!({"title": "T", "decision": "D", "ops": ops}), "POST /api/decisions", json!({"title": "T", "decision": "D", "ops": ops})),
            ("decision_decide", json!({"suggestion": 7, "accept": true}), "POST /api/suggestions/7/accept", Value::Null),
            ("decision_decide", json!({"suggestion": 7, "accept": false}), "POST /api/suggestions/7/reject", Value::Null),
            ("decision_status", json!({"number": 4, "status": "superseded"}), "PUT /api/decisions/4", json!({"status": "superseded"})),
            ("model_read", json!({"what": "outline"}), "GET /api/export?format=outline", Value::Null),
            ("model_read", json!({"what": "view", "view": "containers:shop"}), "GET /api/view?view=containers%3Ashop", Value::Null),
            ("model_apply", json!({"ops": ops}), "POST /api/ops", json!({"ops": ops, "source": "moderator"})),
            ("speaker_name", json!({"speaker": "Speaker 2", "name": "Jan"}), "POST /api/speaker", json!({"source": "room", "speakerId": "speaker_1", "name": "Jan"})),
        ] {
            let got: Value = serde_json::from_str(&call(&http, &base, tool, args).await.unwrap()).unwrap();
            assert_eq!((got["asked"].as_str(), &got["body"]), (Some(asked), &body), "{tool}");
        }
        let list = call(&http, &base, "model_read", json!({"what": "decisions"})).await.unwrap();
        assert!(list.contains("Mail it") && !list.contains("long"), "{list}");
        assert!(call(&http, &base, "decision_status", json!({"number": 4, "status": "implementing"})).await.is_err());
        assert!(call(&http, &base, "speaker_name", json!({"speaker": "Speaker 9", "name": "Jan"})).await.is_err());
    }

    #[test]
    fn every_tool_maps_to_a_track_action() {
        for t in tools() {
            let action = t.name.trim_start_matches("track_");
            if t.name.starts_with("track_") && !matches!(action, "get") {
                // The server's action names; serde rejects anything else.
                assert!(
                    [
                        "start", "join", "leave", "answer", "consult", "pass", "propose", "decide", "promote", "spec", "delegate",
                        "advance", "review", "show", "artifact"
                    ]
                    .contains(&action),
                    "{}",
                    t.name
                );
            }
            for r in t.required {
                assert!(t.args.get(r).is_some(), "{} requires {r} but does not define it", t.name);
            }
        }
    }
}
