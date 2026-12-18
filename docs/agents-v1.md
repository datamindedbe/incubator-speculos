# Agents for the one flow (v1)

Status: design, 18 Dec 2026. It goes with `mockups/flow/index.html` and `mockups/flow/plan.md`.
It builds on what already runs: agent definitions in `speculos/agents/*.md`, the agent loop in
`crates/speculos/src/agents.rs`, the room state in `state.rs`, voice through ElevenLabs Scribe
(`scribe.rs`) and the chat agent (Claude Agent SDK, `agent/src/server.ts`).

## Principles

1. **Agents go first.** On every floor the agents do a round before any human is asked. A human
   only gets a question that an agent could not settle.
2. **LLM agents return JSON; the server acts.** `runtime: llm` agents never call tools. They
   return `say` / `ops` / `do` / `decisions`, and the server checks and applies those, as it does
   today. That keeps them fast, cheap and safe in a live room. Only `runtime: claude` agents
   (implementer, prover) get real tools, in their own jj workspace.
3. **One context pack.** Every agent gets the same pack, built by the server (see below), so
   prompts stay short and agents agree on the facts.
4. **Specs go down, artifacts come up.** Agents write into `.speculoos/` (architecture) or
   `src/` (code), nowhere else.
5. **Humans can always override**, both a gate and the floor the moderator proposes to go back to.

## Roster

Floors: **Idea · Context · Container · Code**. *New* means the file doesn't exist yet;
*change* means the existing file is changed.

| Agent | File | Runtime · model | Runs on | Floors | Job | Writes |
|---|---|---|---|---|---|---|
| **Moderator** | `moderator.md` (change) | llm · Haiku 5.5 (speed) | every pause (`moderates`) | all | Agenda, answer or route, invite, keep the room moving, propose the floor on a send-back. Style from the slider. | `say`, `do`, `agenda`, `invite` |
| **Scout** (was Bellboy) | `bellboy.md` (change) | llm · Sonnet 5.5 | `level.entered` | all | Round 1: settles the obvious and lists what needs a human, **and who**. | decisions, `open`, `invite` |
| **Product** | `product.md` | llm · Sonnet 5.5 | conversation | Idea | Problem, who, outcome. | spec `idea.md` |
| **Architect** | `architect.md` | llm · Sonnet 5.5 | conversation | Context, Container | Contexts, containers, contracts, in line with the ADRs. | spec, model ops |
| **Rules guard** | `rules-guard.md` *new* | llm · Haiku 5.5 | `decision.accepted`, conversation | all | Checks the house rules (ADRs) live: ✓ / ✗ / applies. Suggests promoting a decision to an ADR. | `rules`, `promote` |
| **Cat** (proxy) | `cat.md` *new* + `speculos/people/<id>.md` | llm · Sonnet 5.5 | `person.invited` with cat | all | Speaks for an absent person, following their rules. Escalates to them on Slack (ADR 0002) when a rule says "needs me". | `say`, `escalate` |
| **Specifier** | `specifier.md` (change) | llm · Sonnet 5.5 | `level.delegated`, gate to Code | Container → Code | Turns rules and scenarios into Gherkin `.feature` files: specs are tests (Mathias is looking into this). | `specs/*.feature` |
| **Implementer** | `implementer.md` | claude · Opus 5.5 | `decision.implementing` | Code | Builds in its own jj workspace and opens a draft PR. | `src/`, PR |
| **Prover** | `prover.md` *new* (absorbs Tester and Tracer) | claude · Sonnet 5.5 | `decision.implemented` | Code → up | Runs the tests, takes a screenshot, makes the architecture diff and checks the deployment. Writes one artifact per proof. | `artifacts/*.md` |
| **Reviewer** | `reviewer.md` | llm · Sonnet 5.5 | `proof.ready` | every floor on the way up | Checks the artifacts against each floor's spec and the ADRs: pass, or send back with a reason. | review artifact |

Devil's advocate, Operations and Security stay as optional extras (off by default).

### Moderator style (the slider)

The setting `moderator.style` is one of `jessy | wim | kris | adrian`. It's added to the system
prompt as a short block:

| Stop | Directness | How it talks |
|---|---|---|
| Jessy | Flemish, very polite | Hedges, asks permission. "Maybe, if it's okay, we could look at…" |
| Wim | Friendly-direct | Says the point kindly. "Let's settle the HR rule first; Pieter?" |
| Kris | Dutch-direct | Short and clear. "HR rule. Pieter. Now." |
| Adrian | Off the chart | Blunt and funny, never personal or offensive. "Seven minutes on Slack versus mail. ADR-4 said Slack. Moving on." |

Only the wording changes; the decisions it takes are the same at every stop.

## Context pack (built by the server for every run)

```
feature:   #81 Ping owners of stale assets · intent (1 line) · floor: Context · lap 2
spec above: idea.md (full)          spec here: context.md (draft, with section status)
decisions: accepted for this feature (numbered)  ·  open questions
house rules: accepted ADRs (scope: architecture), listed apart from this feature's DRs
people:    present / invited / cat (with their watch rules) / not needed
agenda:    moderator's agenda for this floor, with what is done
gate:      checklist for this floor and what is still open
transcript: summary so far + last ~20 turns (speaker, text)
artifacts: (going up) list with status
```

## Changes to the server

**Triggers** (`agents.rs::Trigger`), added next to the ones that exist:
- `person.invited`: starts the person's cat when they choose "Send your cat".
- `gate.ready`: all checklist items are green; the moderator asks the room to approve.
- `proof.ready`: the prover wrote its artifacts; the reviewer runs once per floor, going up.

**Actions** (`state.rs::Action`):
- `Invite { person, why, cat: bool }`
- `Artifact { kind, path, floor, status }`, where kind is one of pr, screenshot, test, arch-diff,
  ui-diff, deployment, review.
- `Promote { number, why, by }` / `Demote { number, by }`: a decision is a feature decision (DR,
  `scope: feature`, the default) or an ADR (`scope: architecture`, a house rule). Promoting sets the
  scope in the decision's front matter and logs who and why in the feature log. Agents (moderator,
  rules guard) only suggest it with `"promote": [{"decision": 8, "why": "..."}]`, which waits on the
  decision as `promoteSuggested`; a person promotes (`/api/act {"do":"promote","number":8}`,
  `speculos promote 8`).
- `SendBack { floor, reason, proposed_by }`
- `Gate { override: Option<reason> }`

**Settings**: `moderator.style`, `moderator.voice` (on/off, ElevenLabs voice id), and the floor
set (`idea, context, container, code`: the other floors are skipped automatically).

**People**: `speculos/people/<id>.md`, with front matter for the role, the Slack id (kept in
server settings, not in git, per ADR 0002) and the watch rules:

```yaml
---
name: Jan
role: architect
needs_me: [api-shape-change, new-container, adr-change]
cat: true            # may be represented by a cat
---
Prefers extending existing endpoints over new ones (ADR-7). Hates new infra for small features.
```

## Prompt sketches for the new agents

**Scout (round 1)**: add to `bellboy.md`:
> For each item in "open", name who must answer it: match it against the people's `needs_me`
> rules and the floor's roles. Answer `"invite": [{"person": "pieter", "why": "HR rule: owner
> left the company", "question": 1}]`. Invite nobody when the agents could settle everything:
> the floor then runs alone and the owner reviews afterwards.

**Moderator**: add to `moderator.md`:
> Keep an agenda for the floor: the open questions in order, each with who answers it. Return
> it in `"agenda"`. Speak in the style given under *Style*. When a human objects to an artifact
> on the way up, find the spec section it contradicts and propose that floor:
> `"do": [{"SendBack": {"floor": "context", "reason": "contradicts context.md rule 2"}}]`. A
> human confirms or picks another floor.

**Rules guard** (`rules-guard.md`):
> You guard the house rules: the accepted architecture ADRs. After each decision or pause, return
> for every ADR that touches this floor `{"adr": 4, "status": "ok|broken|applies", "why": "..."}`.
> Say something only when a rule is broken ("This mails owners; ADR-4 says notifications go
> through Slack. Follow it, or challenge ADR-4?"). When a feature decision binds more than this
> feature, return `"promote": [{"decision": 3, "title": "...", "why": "..."}]`.

**Cat** (`cat.md`, run with the person's file added):
> You are {name}'s cat: their proxy in a room they did not join. Answer as they would, from their
> rules and earlier decisions, and say that you are the cat ("🐈 For Jan: extend the existing
> endpoint, per ADR-7."). When something matches their `needs_me`, don't decide. Return
> `"escalate": {"why": "...", "question": "..."}`: the server pings them on Slack and the item
> waits for them.

**Prover** (`prover.md`, claude runtime, tools `Bash(cargo test*)`, `Bash(npm test*)`,
`Bash(npx playwright*)`, `Bash(speculos *)`, `Read`, `Write(.speculoos/**)`):
> In the feature's workspace: run the tests and the Gherkin specs, take a screenshot of each UI
> change, run `speculos diff` for the architecture diff, and check the dev deployment. Write one
> artifact per proof to `.speculoos/features/<f>/artifacts/<kind>-<n>.md`, with front matter
> `kind, floor, produced_by, status: in-review, answers: <spec>#<section>`. Never mark your own
> artifacts accepted.

## Skills (for the claude-runtime agents and the chat agent)

- `speculos` (exists): the model and room CLI.
- `speculos-specs` *new*: the spec format and the gate checklists (see [floors.md](floors.md#specs)).
- `gherkin-specs` *new*: how to write `.feature` files from rules and scenarios, and where they
  live.
- `adr` *new*: the MADR format, promoting a decision to an ADR, superseding, guard rules.
- `proof` *new*: which artifact each floor needs going up, and their file format.

## Live conversations: the wiring

```
 browser mic ──PCM──▶ /api/voice/listen ──▶ ElevenLabs Scribe (realtime, diarized)
                                                 │ speaker turns
 typed chat ─────────────────────────────────────┤
                                                 ▼
                                   server: transcript + room state ──WS /ws──▶ every browser
                                                 │ pause (~1.2 s)
                                                 ▼
                                   Moderator (Haiku, ~0.7 s) ── say ──▶ TTS (ElevenLabs stream) ──▶ browsers
                                      │ route / do / invite
                       ┌──────────────┼───────────────┬──────────────┐
                       ▼              ▼               ▼              ▼
                 floor expert    Rules guard        Cat ──▶ Slack   Scout (on level.entered)
                  (ops, spec)    (rules bar)     (escalate)
                       └──── JSON ──▶ server checks + applies ──▶ .speculoos/ + WS
 code floor:  Implementer / Prover (claude runtime, jj workspace) ──▶ PR + artifacts ──▶ proof.ready ──▶ Reviewer
 heavy asks:  chat agent (Claude Agent SDK, agent/server.ts) drives the speculos CLI
```

Latency budget for one spoken exchange: Scribe ~0.3 s + pause 1.2 s + moderator 0.7 s + TTS
first audio 0.3 s ≈ **2.5 s**. Experts answer after that and are not on the critical path.
Barge-in: the browser stops TTS playback as soon as its voice activity detection hears someone
speak.

## Order of work to get a live room running fast

1. **Run what exists end to end**: server, web, Scribe, Moderator and Bellboy on one feature.
   Measure the latency. *(Half an hour; it tells us what's broken.)*
2. **Four floors**: skip Domain and Component automatically (setting); set Product and Architect
   to the four floors.
3. **Moderator v2**: style slider setting, agenda output, `Invite` action. Show the agenda in the
   web app.
4. **Scout with invites** and `speculos/people/*.md` for Sofie, Jan, An and Pieter.
5. **Moderator voice**: ElevenLabs TTS streamed over the WS, with barge-in.
6. **Rules guard** and the house rules bar; `Promote`.
7. **Cat** with Slack escalation (builds on feature 0001 / ADR 0002).
8. **Going up**: Specifier writes Gherkin, Prover writes artifacts, Reviewer runs on
   `proof.ready`, `SendBack` with the moderator's proposed floor.

Steps 1–5 give a live, voiced room with agents first and targeted invites. Steps 6–8 add the rules
and the way back up.

## From floor to PR

The Code floor ends in a draft pull request on the real code repository, built
by the Claude Agent SDK (the agent service, `agent/`), not by the `claude` CLI.

1. Start with a code repository: `scripts/demo.sh` starts the agent service and
   passes `--agent` and `--code-repo` (default: the Knowledge Hub clone,
   `CODE_REPO=...` for another one). `DRY_RUN=1` is the default.
2. Ride the feature down to Code. "Build it" (the Implement action) makes the
   server fetch the remote and add a git worktree on `speculos/<n>-<slug>` from
   the default branch, in `<repo>/../.speculos-worktrees/`. The clone's own
   working copy is never touched.
3. The server sends every floor's spec, the feature's DRs, the ADRs and the
   `.feature` scenarios to `POST /api/jobs/implement`. The agent edits, runs
   the repository's checks and commits; it cannot push, call `gh` or reach the
   network. Its steps show in the Implementer's run, its task list as short
   lines in the room, and its time and tokens in the feature's activity.
4. Dry run: the server writes the PR body to the feature's `pr-body.md`, keeps
   `prPreview` (branch, the `gh pr create --draft` command, body) in
   `code.json`, and stops. With `DRY_RUN=0` (`--code-dry-run false`) it pushes
   the branch, opens the draft PR with your `gh` login, stores its URL as the
   feature's `pr` and adds an artifact `{kind: pr, url, status: in-review}`.

People merge the pull request, never agents. Remove a test run with
`git worktree remove <worktree>` and `git branch -D speculos/<n>-<slug>`.
