# Floors: from idea to code, one floor at a time

Status: being built on the `feature/floors` branch. This page describes the
design and is updated as parts land. The clickable mockup is
`mockups/floors/index.html`; the options we chose from are in
`mockups/floors/choices.html`.

## The idea in one paragraph

Every feature is an elevator. It starts on the top floor as an idea and rides
down: Idea, Domain, Context, Container, Component, Code. On every floor a small
crew (people, their proxies, agents) refines it in a room, with a facilitator.
Leaving a floor produces that floor's spec, which the next floor starts from.
On the Code floor agents implement the target state on a branch and open a
draft pull request. Then the elevator rides back up: every floor checks the
code against its spec, with proof, before the feature merges. A merged feature
is a new version of the application.

## Floors

| Floor | Expert agent | Spec it hands down | Gate to leave |
|---|---|---|---|
| Idea | Product | Brief: problem, who, outcome, issues | outcome and problem filled |
| Domain | Domain expert | Rules, terms, scenarios, open questions | rules and scenarios filled |
| Context | Architect | Contexts touched, relationships, contracts | contexts touched filled |
| Container | Architect, Operations | Containers, APIs, data stores, qualities | containers filled |
| Component | Specifier | Responsibilities, interfaces, tests | tests filled |
| Code | Implementer, Tester, Reviewer | Tasks, changes, evidence | evidence filled |

On every floor the gate also needs:

- every must-have role filled (see Crew);
- the ADRs taken on this floor accepted by the owner.

The diagram on each floor: Idea shows the brief, Domain the context map,
Context the landscape, Container and Component the C4 views, Code the files
of a component.

## Crew and roles

Each floor has must-have roles: **Owner**, the floor's **expert**, and the
**Facilitator**. Container adds **Ops**; Code adds **Tester** and **Reviewer**.
A role is filled by a person, a person's proxy agent (which follows that
person's rules), or an agent. The role is what matters, not who fills it.

A floor where every role is an agent runs on its own and comes back to the
owner for review. This is how flows get automated.

## The room

- **Explore / Converge.** Explore collects ideas without judging; Converge
  turns them into decisions. The facilitator points out a decision taken while
  exploring.
- **Facilitator.** Runs an agenda per floor (Frame, Explore, Cluster,
  Converge, Check) with timeboxes, and has tools: a round (everyone speaks),
  summarise, park (to the parking lot), vote. It steps in when the talk drifts
  to another floor, a decision has no reason, someone stays silent, or time is
  up.
- **Chat and voice.** People and agents share one chat; voice turns land in it
  as text. With several people in one room, ElevenLabs Scribe separates the
  speakers, and the transcript goes to every agent present. A small, cheap
  model decides whether an agent should answer at all.
- **Notes.** The facilitator keeps a summary; anyone can pin from the chat;
  there is a parking lot and an action list. Saved as a meeting log.
- **Async work.** A spike (is it feasible?) or a comparison (A or B?) goes out
  of the room to an agent or a person; the answer lands back on the table.

## ADRs

The spec says *what*; an ADR says *why*. Every decision with real options is
an ADR. All ADRs live in one log, `speculos/decisions/`, with in their front
matter the floor and feature they were taken on, and whether they are
architecture ADRs (they bind every later feature) or feature ADRs.

Riding back up can mark ADRs below as "to recheck", and a new ADR can
supersede an old one.

**Guards.** An architecture ADR can carry machine-checkable rules, for example
"services are written in Python, the site in Astro". When the code a feature
produces breaks such a rule, the feature cannot travel up until the code is
changed or a new ADR supersedes the old one.

## Travelling up: proof

On the way up, every floor checks the code against its spec. Each check leaves
proof: a test report, a screenshot of the feature where it has a UI, and a
short note on what was tested or validated and by whom (person or agent).
Something that can only be measured after release (an outcome on the Idea
floor) is marked as such.

## Storage: everything in the repo

SpeculOS points at a repository and keeps everything there, versioned with the
code and reviewed in pull requests:

```
<repo>/
  speculos/
    model/*.c4                    C4 + DDD model
    glossary.md, rules.md         the domain
    decisions/                    every ADR, one log
    agents/                       room agents
    features/
      0007-ping-owners.md         the feature: issue, floor, crew, status
      0007-ping-owners/
        01-idea.md … 06-code.md   one spec per floor
        proof/                    proof per floor, on the way up
        meetings/                 meeting logs per session and floor
        log.jsonl                 every event, append-only
  .speculos/                      local runtime state, not committed
```

Architecture diffs are git diffs of `speculos/model/*.c4`, drawn as a diff on
the C4 diagram.

## GitHub

- **Issues are ideas.** A label per floor (`floor:idea` … `floor:code`) moves
  with the elevator, so the issue list shows where each feature is. Issues
  without a floor label have not been picked up yet. Everything SpeculOS
  creates while testing also gets the `speculos` label.
- **One branch and one draft pull request per feature**, opened when the
  feature leaves the Idea floor. Every floor commits its spec, ADRs and model
  changes to it; on the Code floor the code lands on the same branch.
- **Merging the pull request is the version.** People merge, not agents.

## Logs

Nothing is lost: every chat turn, voice turn, decision, spec change, crew
change and gate result goes to the feature's `log.jsonl` (and the room's
transcript in `.speculos/transcript.jsonl`). Meeting logs are written as
Markdown per session and floor.

## Your own Claude in the room

SpeculOS will be an MCP server. A local Claude Code session connects in your
name: it reads specs, joins a room (also through Claude Code channels, so room
messages flow into the session), speaks, proposes decisions and picks up
spikes. Planned tools: `list_features`, `read_spec`, `join_room`, `say`,
`propose_decision`, `take_spike`, `set_rules`.

## Templates

The six software floors are one template. Others planned: a data product
(use case, data contract, lineage, pipeline, code) and a data platform
(need, capabilities on the platform capability map, components, infra, code).

## Build order

1. Floors, specs per floor, crew and roles, the gate.
2. The room: chat, facilitator agenda, an expert per floor, notes, logs.
3. ADRs per floor, model diffs on the diagram, drill-down from component to
   code.
4. GitHub: branch, draft pull request and labels per feature; implementer
   agents in a worktree; proof and ADR guards on the way up.
5. Voice: multi-speaker transcript to the agents, "should an agent answer",
   sound effects.
6. MCP server and channels.

## Testing it

A frozen copy of the build serves a fresh clone of the Knowledge Hub:

- clone: `~/Workspace/DataMinded/2026/innodays/kh-speculos-test`
- build: `~/Workspace/DataMinded/2026/innodays/speculos-test-build`
- open http://127.0.0.1:4399

Pull requests created there are drafts and are not merged. Everything created
while testing carries the `speculos` label, so it can be cleaned up: close the
draft pull requests, delete the `speculos/feature-*` branches, remove the
labels.
