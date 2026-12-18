//! `speculos mcp`: a Model Context Protocol server on stdio.
//!
//! It gives an agent (the room's Claude Code agent, or any MCP client) typed
//! tools for the tracks of a running `speculos serve`: seat stakeholders,
//! pass gates, propose and decide stage decisions, promote one to an ADR,
//! write the spec, delegate, move between stages and link artifacts. Each
//! tool is one request to the server's `/api/tracks` API, so what the agent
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
                    feature {title, why}; switch {feature}; spec {capability?, title?, owner?, why?, requirement? (one sentence with \"must\"), id? (rewrite that requirement), scenario? {name, steps: [\"Given ...\", \"When ...\", \"Then ...\"]} (for id, or for the new requirement), remove? (a requirement id)}; crew {role, who, level?} (who: a name, proxy:Name for their cat, or an agent id); \
                    invite {person, why, cat?}; participants {add?, remove?, level?}; gate {override_reason?} (pass the floor's gate and ride down; on the last floor it completes the feature); complete {override_reason?} (the feature is done); \
                    level {level}; up; down; skip {level?}; sendback {level, why}; promote {number, why?}; demote {number}; review {decision}; \
                    implement; check; ship (opens a pull request); restart; architecture.merge; architecture.discard. Only ship or restart when people ask.",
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
    ]
}

/// Runs the MCP server on stdin and stdout until stdin closes.
///
/// # Errors
///
/// Fails when stdout cannot be written.
pub async fn serve(server: &str) -> Result<()> {
    // Started for one feature's room: every call acts in that room.
    let mut headers = reqwest::header::HeaderMap::new();
    let feature = std::env::var("SPECULOS_FEATURE").unwrap_or_default();
    if let Ok(v) = reqwest::header::HeaderValue::from_str(feature.trim())
        .ok()
        .filter(|_| !feature.trim().is_empty())
        .ok_or(())
    {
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
                "instructions": "Tools for the tracks of the running SpeculOS room. A track is one feature, implemented stage by stage (context, container, component, code); each stage passes the gates stakeholders, proposals, decisions and spec in order. Call track_get to see what the moderator recommends next.",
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
        _ => anyhow::bail!("unknown tool {name}"),
    };
    let resp = req.send().await.map_err(|e| anyhow::anyhow!("no speculos server at {base}: {e}"))?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !ok {
        anyhow::bail!("{}", v["error"].as_str().unwrap_or("the server refused it"));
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

#[cfg(test)]
mod tests {
    use super::*;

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
