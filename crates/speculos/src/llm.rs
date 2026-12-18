//! Optional LLM interpreter, backed by a local Ollama server or by OpenRouter.
//!
//! The rule-based interpreter handles explicit commands deterministically. For
//! free-form discussion ("we'll probably put a queue between checkout and
//! fulfilment so a slow warehouse doesn't block customers") a local model
//! reads the recent transcript and proposes operations. Its output is never
//! applied blindly: every operation is validated by `speculos-core` and lands
//! in the suggestion queue unless auto-apply is on.

use crate::state::Segment;
use anyhow::{anyhow, Result};
use serde_json::json;
use speculos_core::{export, ops, Model, Op};

const SYSTEM: &str = r#"You maintain a C4 software architecture model and its domain model (DDD) while people design together.
Read the new conversation and put what the people work out on the map:
- Features, components, systems, concepts and flows someone proposes or the room explores: add them with status "proposed", with a short description of the idea and how it connects to what exists.
- When people describe something the system should do, add the container or component that would do it (status "proposed"), placed where it belongs and related to the parts it uses.
- Facts about how things are today: record them with their real status.
- Words the room gives a meaning to: define them as terms.
- Every element you add belongs to a bounded context: set its "context" (a part gets its parent's context by default; for a new area, add the context first with a context op).
- When an element you add carries a concept people name (an entity, an event, a role, a command), define that term in the element's context with "implementedBy": ["<element id>"].
The room accepts or rejects every suggestion, so propose what was discussed even when it is not final. Skip chatter, jokes, remarks about this tool's screen, and ideas the room dropped.
The earlier conversation is context only: it was handled before, and its results are already in the model. Do not propose them again.
Pending suggestions are listed with their id: they are already in the model above, but the room has not decided on them. When people clearly accept or reject one, in any language ("yes, accept that", "nee, die relatie niet", "keep the first one"), answer with a decision for it. People agreeing with each other about an idea is not a decision on a suggestion. When it is unclear which suggestion they mean, or whether they decided, do not decide.
Never propose a change listed as rejected. Do not repeat what the model already contains.
Reference elements by their #id. Give every element you add an "id" (lowercase words joined by hyphens) and use that id in later operations.
People may speak Dutch or another language, and speech recognition makes mistakes: read for meaning. Write names and descriptions in English, like the model.

Metamodel:
- kinds: person, system (top level), container (inside a system), component (inside a container)
- container types: service, webapp, mobile, desktop, cli, database, cache, queue, topic, storage, function, gateway, batch, file, library
- component types: component, module, controller, repository, worker, ui, adapter, store
- status: existing, proposed, deprecated, removed ("we plan to", "we will" => proposed)
- relationship interaction: sync (request/response), async (events, queues), data (replication, batch)
- bounded contexts (type core | supporting | generic), related on a context map with patterns:
  partnership, shared-kernel, customer-supplier, conformist, anticorruption-layer, open-host-service, published-language, separate-ways
- the ubiquitous language: terms in a context, kind concept | entity | value-object | aggregate | domain-event | command | policy | service | read-model | role,
  with a definition, aliases, words to avoid, the aggregate they belong to, generalisation (isA), associations, and translations (mapsTo) to terms of other contexts.
  When people agree what a word means, or that a word should not be used, record it.

Respond with JSON: {"ops": [...]} where each op is one of
{"op":"add","id":"order-service","kind":"container","name":"Order Service","in":"<parent id>","context":"<context id>","type":"service","technology":"Go","description":"...","status":"proposed"}
{"op":"relate","from":"<id>","to":"<id>","label":"Places orders","technology":"HTTPS","interaction":"sync"}
{"op":"update","target":"<id>","set":{"technology":"...","description":"...","status":"deprecated","team":"..."}}
{"op":"remove","target":"<id>"}
{"op":"unrelate","from":"<id>","to":"<id>"}
{"op":"context","name":"Billing","type":"core","description":"..."}
{"op":"mapContexts","upstream":"<context id>","downstream":"<context id>","patterns":["open-host-service","conformist"]}
{"op":"define","name":"Invoice","context":"<context id>","kind":"aggregate","definition":"...","aliases":["Bill"],"avoid":["receipt"],"aggregate":"<term id>","isA":"<term id>","mapsTo":["<term id>"],"implementedBy":["<element id>"]}
{"op":"relateTerms","from":"<term id>","verb":"contains","to":"<term id>","cardinality":"1..*"}
{"op":"update","target":"<element id>","set":{"context":"<context id>"}}
When the room makes an architecture decision (picks an option, agrees on an approach, drops an alternative), also draft a decision record next to the ops that carry it out:
"decision": {"title": "OpenRouter for the chat agent", "context": "why this came up, the options and forces", "decision": "what was decided", "consequences": "what follows, good and bad", "contract": "only when it fixes something others build on: the endpoint, message, table or signature, exactly; else leave it out"}
When the people in the new conversation explicitly agree on it ("agreed", "decided", "akkoord", "afgesproken", "let's do that"), also set "accepted": true next to "decision": it is recorded at once, with its ops, and nobody has to accept it again.
Title it as the choice made, not as a question. Only one decision per answer, and only when people actually decided; ideas still being explored are plain ops.
Decisions on pending suggestions go next to the ops: {"ops": [...], "decide": [{"id": 12, "accept": true}]}

The room works on one feature at a time, top down through the C4 levels: context, container, component, code. The room state below says which feature, why, the level and the decisions so far. Keep proposals at the room's level: at the context level systems, people and their relations; at the container level the containers of the system in view; at the component level the components of the container in view. At the code level, propose no elements: draft a decision per component that specifies the code: the files or modules to add or change, the main types and functions with their signatures, and the tests that prove it, in "decision"; list the component id in "elements".
A decision may replace an earlier one: put their numbers in "supersedes" (the decision draft takes "elements": [...] and "supersedes": [...] too).
People steer the session out loud. When they ask for one of these, add it to "do" (any language):
{"do":"feature","title":"Decision notifications","why":"the problem and who has it","what":"what it does, if they said"}  (a new feature request)
{"do":"describe","what":"..."}  (people explain what the open feature should do, or sharpen its why or title: give the whole new text of each field that changed, merged with what the room state already says)
{"do":"down"}  or {"do":"down","into":"<element id>"}  ("let's go a level deeper", "open the notifier", "naar de componenten")
{"do":"up"}
{"do":"session","title":"..."}  ("let's start a new session", "nieuwe sessie"; ends the current one)
{"do":"review","decision":3}  ("let's look at decision 3 again")
{"do":"delegate","levels":["code"]}  ("let the agents do the code level", "agents mogen de componenten doen")
{"do":"takeback","levels":["code"]}
{"do":"ship","to":"pr"} or {"do":"ship","to":"main"}  (when people ask: "maak een PR" is pr; "merge it", "push it", "zet het op main" is main)
{"do":"restart"}  ("restart the server", "herstart speculos": rebuilds on the latest main and restarts)
{"do":"implement"}  ("build it", "laat het maar implementeren", "go to implementation": the Implementer builds from what is decided; it designs missing levels itself)
{"do":"skip","level":"component"}  ("let's skip the component level", "dat niveau slaan we over"; agents write its decisions. Level defaults to the current one)
{"do":"participants","level":"component","add":["security"],"remove":["Ana"]}  (people and agent ids; level defaults to the current one)
Only when someone asks: discussing a level is not asking to go there.
Use {"ops": []} when nothing should change."#;

/// What the language model made of the conversation.
pub struct Answer {
    pub ops: Vec<Op>,
    /// Pending suggestions the room accepted (`true`) or rejected, by id.
    pub decide: Vec<(u64, bool)>,
    /// A decision the room made, to be recorded as an ADR once accepted.
    pub decision: Option<speculos_core::decision::Draft>,
    /// What the room asked SpeculOS to do: start a feature, change level, review.
    pub actions: Vec<crate::state::Action>,
    /// The room agreed on the decision while making it.
    pub accepted: bool,
}

/// OpenRouter's OpenAI-compatible chat endpoint.
const OPENROUTER: &str = "https://openrouter.ai/api/v1/chat/completions";

/// Model used on OpenRouter unless `--llm-model` says otherwise.
pub const OPENROUTER_MODEL: &str = "anthropic/claude-haiku-5.5";

/// Where the interpreter's language model runs.
#[derive(Clone)]
pub enum Backend {
    /// A local Ollama server; URL and model come from the settings.
    Ollama { url: String, model: String },
    /// OpenRouter, with the server's API key.
    OpenRouter { key: std::sync::Arc<str>, model: String },
}

/// Asks the language model which operations the conversation implies.
///
/// # Errors
///
/// Fails when the backend cannot be reached or answers with something other
/// than a chat response. Operations that do not apply are dropped, not errors.
pub async fn interpret(
    backend: &Backend,
    model: &Model,
    room: &str,
    earlier: &[Segment],
    new: &[Segment],
    pending: &[(u64, Vec<String>)],
    rejected: &[String],
) -> Result<Answer> {
    let lines = |segs: &[Segment]| segs.iter().map(|s| format!("{}: {}\n", s.speaker, s.text)).collect::<String>();
    let mut user = format!("Current model:\n{}\n{room}\n", export::outline(model));
    if !rejected.is_empty() {
        user += &format!(
            "Rejected changes:\n{}\n",
            rejected.iter().map(|r| format!("- {r}\n")).collect::<String>()
        );
    }
    if !pending.is_empty() {
        let list: String = pending
            .iter()
            .map(|(id, summary)| format!("- {id}: {}\n", summary.join("; ")))
            .collect();
        user += &format!("Pending suggestions:\n{list}\n");
    }
    if !earlier.is_empty() {
        user += &format!("Earlier conversation (context only):\n{}\n", lines(earlier));
    }
    user += &format!("New conversation:\n{}", lines(new));
    let content = complete(backend, SYSTEM, &user, 12_000).await?;
    if std::env::var_os("SPECULOS_LLM_LOG").is_some() {
        eprintln!(
            "llm <<< {}\nllm >>> {content}",
            user.lines().rev().take(6).collect::<Vec<_>>().join(" | ")
        );
    }
    Ok(Answer {
        ops: validate(model, &content),
        decide: decisions(&content, pending),
        decision: draft(&content),
        actions: actions(&content),
        accepted: serde_json::from_str::<serde_json::Value>(&content)
            .is_ok_and(|v| v["accepted"] == true || v["decision"]["accepted"] == true),
    })
}

/// The steering actions in an answer; unknown ones are dropped.
fn actions(content: &str) -> Vec<crate::state::Action> {
    let v: serde_json::Value = serde_json::from_str(content).unwrap_or_default();
    v["do"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            serde_json::from_value(a.clone())
                .map_err(|e| eprintln!("llm: dropped action {a}: {e}"))
                .ok()
        })
        .collect()
}

/// The decision record the answer drafts, if it has a title.
pub fn draft(content: &str) -> Option<speculos_core::decision::Draft> {
    let v: serde_json::Value = serde_json::from_str(content).ok()?;
    let d: speculos_core::decision::Draft = serde_json::from_value(v.get("decision")?.clone()).ok()?;
    (!d.title.trim().is_empty()).then_some(d)
}

/// Decisions in the answer, on suggestions that are still pending.
fn decisions(content: &str, pending: &[(u64, Vec<String>)]) -> Vec<(u64, bool)> {
    serde_json::from_str::<serde_json::Value>(content)
        .ok()
        .and_then(|v| v.get("decide").and_then(|d| d.as_array()).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|d| Some((d.get("id")?.as_u64()?, d.get("accept")?.as_bool()?)))
        .filter(|(id, _)| pending.iter().any(|(p, _)| p == id))
        .collect()
}

/// Tokens one or more model calls used: what was read and what was written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Usage {
    pub prompt: u64,
    pub completion: u64,
}

impl Usage {
    pub fn total(self) -> u64 {
        self.prompt + self.completion
    }

    pub fn add(&mut self, other: Usage) {
        self.prompt += other.prompt;
        self.completion += other.completion;
    }

    /// From an OpenAI-style `usage` object (`prompt_tokens`, `completion_tokens`),
    /// Ollama's counts (`prompt_eval_count`, `eval_count`) or Claude Code's
    /// (`input_tokens`, `output_tokens`); zero when there is none.
    pub fn of(v: &serde_json::Value) -> Usage {
        let n = |keys: &[&str]| keys.iter().find_map(|k| v[*k].as_u64()).unwrap_or(0);
        Usage {
            prompt: n(&["prompt_tokens", "prompt_eval_count", "input_tokens"]),
            completion: n(&["completion_tokens", "eval_count", "output_tokens"]),
        }
    }
}

/// One chat completion that answers with a JSON object.
///
/// # Errors
///
/// Fails when the backend cannot be reached or does not answer with a message.
/// One answer of at most `max_tokens`: a cap keeps a runaway answer from taking minutes.
pub async fn complete(backend: &Backend, system: &str, user: &str, max_tokens: u32) -> Result<String> {
    Ok(complete_usage(backend, system, user, max_tokens).await?.0)
}

/// Like [`complete`], with the tokens the call used.
///
/// # Errors
///
/// As [`complete`].
pub async fn complete_usage(backend: &Backend, system: &str, user: &str, max_tokens: u32) -> Result<(String, Usage)> {
    match backend {
        Backend::Ollama { url, model } => ollama(url, model, system, user).await,
        Backend::OpenRouter { key, model } => openrouter(key, model, system, user, max_tokens).await,
    }
}

async fn openrouter(key: &str, model_name: &str, system: &str, user: &str, max_tokens: u32) -> Result<(String, Usage)> {
    let body = json!({
        "model": model_name,
        "temperature": 0,
        "max_tokens": max_tokens,
        "response_format": {"type": "json_object"},
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
    });
    // A short answer that takes long has gone wrong: give up soon, say so.
    let wait = if max_tokens <= 2_000 { 30 } else { 300 };
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(wait)).build()?;
    let resp = client
        .post(OPENROUTER)
        .bearer_auth(key)
        .json(&body)
        .send()
        .await
        .map_err(|e| anyhow!("cannot reach OpenRouter: {e}"))?;
    let status = resp.status();
    let resp: serde_json::Value = resp.json().await?;
    if !status.is_success() {
        return Err(anyhow!(
            "OpenRouter {status}: {}",
            resp["error"]["message"].as_str().unwrap_or("no details")
        ));
    }
    if resp["choices"][0]["finish_reason"] == "length" {
        return Err(anyhow!("the answer was cut off at the token limit"));
    }
    let content = resp["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| anyhow!("unexpected OpenRouter response"))?;
    // Some models wrap JSON in a code fence despite response_format.
    let text = content
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .to_string();
    Ok((text, Usage::of(&resp["usage"])))
}

async fn ollama(url: &str, model_name: &str, system: &str, user: &str) -> Result<(String, Usage)> {
    let body = json!({
        "model": model_name,
        "stream": false,
        "format": "json",
        "options": {"temperature": 0},
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
    });
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(300)).build()?;
    let resp: serde_json::Value = client
        .post(format!("{}/api/chat", url.trim_end_matches('/')))
        .json(&body)
        .send()
        .await
        .map_err(|e| anyhow!("cannot reach Ollama at {url}: {e}"))?
        .error_for_status()?
        .json()
        .await?;
    let content = resp["message"]["content"]
        .as_str()
        .ok_or_else(|| anyhow!("unexpected Ollama response"))?;
    Ok((content.to_string(), Usage::of(&resp)))
}

/// Parse the model's answer and keep only operations that apply cleanly, in order.
pub fn validate(model: &Model, content: &str) -> Vec<Op> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(content) else {
        return vec![];
    };
    let items = match v.get("ops") {
        Some(serde_json::Value::Array(a)) => a.clone(),
        _ => return vec![],
    };
    let mut scratch = model.clone();
    let mut kept = vec![];
    for mut item in items {
        // Models write "read model" for the kind "read-model".
        if let Some(k) = item.get("kind").and_then(|k| k.as_str()).map(|k| k.replace(' ', "-")) {
            item["kind"] = k.into();
        }
        let applied = serde_json::from_value::<Op>(item.clone())
            .map_err(|e| e.to_string())
            .and_then(|op| ops::apply_op(&mut scratch, &op).map(|_| op).map_err(|e| e.to_string()));
        match applied {
            Ok(op) => kept.push(op),
            Err(e) => eprintln!("llm: dropped {item}: {e}"),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_only_on_pending_suggestions() {
        let pending = [(12, vec![]), (13, vec![])];
        let got = decisions(
            r#"{"ops":[],"decide":[{"id":12,"accept":true},{"id":13,"accept":false},{"id":99,"accept":true},{"id":13}]}"#,
            &pending,
        );
        assert_eq!(got, [(12, true), (13, false)]);
        assert!(decisions("not json", &pending).is_empty());
        let d = draft(r#"{"ops":[],"decision":{"title":"Use jj","decision":"We use jj."}}"#).unwrap();
        assert_eq!((d.title.as_str(), d.consequences.as_str()), ("Use jj", ""));
        assert!(draft(r#"{"ops":[],"decision":{"title":" "}}"#).is_none());
    }

    #[test]
    fn keeps_only_valid_ops() {
        let m = Model::new("t");
        let out = validate(
            &m,
            r#"{"ops":[{"op":"add","kind":"system","name":"Shop"},{"op":"add","kind":"container","name":"X"},{"op":"bogus"},
                       {"op":"add","kind":"container","name":"Web","in":"shop"}]}"#,
        );
        assert_eq!(out.len(), 2);
        assert!(validate(&m, "not json").is_empty());
    }

    #[test]
    fn usage_reads_openrouter_ollama_and_claude_counts() {
        let u = Usage::of(&json!({"prompt_tokens": 1200, "completion_tokens": 80, "total_tokens": 1280}));
        assert_eq!((u.prompt, u.completion, u.total()), (1200, 80, 1280));
        let mut sum = Usage::of(&json!({"prompt_eval_count": 10, "eval_count": 5}));
        sum.add(Usage::of(&json!({"input_tokens": 1, "output_tokens": 2})));
        assert_eq!(sum, Usage { prompt: 11, completion: 7 });
        assert_eq!(Usage::of(&serde_json::Value::Null), Usage::default());
    }
}
