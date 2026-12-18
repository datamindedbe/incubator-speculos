# Specs v2: five floors, one change folder, computed gates

> The spec format and the gates in this proposal were replaced on 18 December
> 2026 by the one in [floors.md](floors.md#specs): YAML and Gherkin, one spec per
> capability. This page stays as the record of the proposal.

Status: proposal, 18 Dec 2026. Builds on Mathias's spec mock-ups (A · Elevator
cockpit, B · Living spec document, D · Delta review) and on
[OpenSpec](https://github.com/Fission-AI/OpenSpec). Templates:
[`speculos/templates/change/`](../speculos/templates/change/).

## Our floors vs Mathias's floors

| | Ours (v1) | Mathias |
|---|---|---|
| 0 | Idea | **Intent & language**: why, what success looks like, *and the words we use* |
| 1 | Context | **Context**: actors and systems added or changed |
| 2 | Container | **Containers**: containers and relationships added or changed |
| 3 | (skipped) | **Components**: inside the containers this change touches |
| 4 | Code (the build) | **Code, spec only**: operations, term attributes, example tables |

**His floors are better:**
- **Language from the start.** Intent and the ubiquitous language are decided together on floor 0. That's where speculOS is strongest (DDD), and today we leave it out.
- **No hole between Container and Code.** Components come back, but a floor nobody touches passes by itself, so it costs nothing when it isn't needed.
- **Code becomes a floor of spec, not of building.** Operations and example tables are the executable spec ("specs should be tests"). The build is a step *after* the last floor is confirmed, on the same branch, so spec and code merge together.
- **Every floor is a C4 or DDD level,** so every floor has a diagram and a delta to review.

**Recommendation:** adopt the five floors. The build and the PR become the last step after floor 4, not a floor of their own.

## Three proposals

The three build on one another; they are not alternatives. P1 sets the format, P2 is how the room moves, and P3 is how it lands.

### P1 · The change folder is an OpenSpec change (format)

A feature is a *change*, stored as an OpenSpec-compatible folder:

```
speculos/changes/<id>-<slug>/
  0-intent.md            floor 0 · intent & language        (OpenSpec export: proposal.md)
  1-context.md           floor 1                             (1–3 joined: design.md)
  2-containers.md        floor 2 + decisions
  3-components.md        floor 3
  4-code.md              floor 4 · operations, term attributes, example tables
  specs/<capability>/spec.md   requirements (EARS) + scenarios, as ADDED/MODIFIED/REMOVED deltas
  tasks.md               derived from the delta, not written by hand
  model.delta.json       the architecture change set (the overlay we already have)
  review.md              per-floor approvals, pinned comments, at which commit
```

One file per floor (as the app does today) keeps per-floor diff and approval
simple; `proposal.md` and `design.md` are produced on export.

- On merge (`speculos archive <id>`, like `openspec archive`), the spec deltas go into `speculos/specs/<capability>/spec.md`. The model delta goes into the model. The change folder stays as the decision record.
- One source and several outputs: the same change exports as an OpenSpec change, a Spec Kit set (spec/plan/tasks), a Kiro set (requirements/design/tasks) or a PR text. Mathias's "Export the same change as".
- Agents get the **agent pack**: the delta, its neighbours, scenarios, constraints and decisions, about 1–2k tokens rather than the whole model.

### P2 · Computed gates and Clarify (how the room moves)

- **The gate is computed from the model and the spec,** not ticked off by hand. Each floor has a few checks (see the templates), for example "every new element has a name, type and description", "every new element appears in at least one scenario" and "language lint is clean".
- **The moderator's agenda is Clarify:** every failed check becomes a question. At most **5 questions per floor**, each with a **recommended answer** and what it will change ("Written to the model: Wallet owns Payment token"). Answering writes it back.
- **Parked for lower floors:** a remark that belongs further down is parked, with who said it and where (voice or chat), and pops up on its floor. **Bubbles up:** when a lower floor touches a higher one, it proposes to reopen it. This is our send-back, made precise.
- **Assumptions the agent made** are listed per floor: *Confirm* or *Make it a question*.
- **Scenario badges:** the same scenarios (S1, S2, …) are drawn at every floor, through the elements of that floor. A scenario that reaches no element is a gap.

### P3 · Delta review per floor (how it lands)

- **Review per floor:** before (main) and after (this change), side by side or as an overlay. Comments are pinned to an element.
- **Approval per floor, recorded at a commit.** Editing the floor clears its approval. The author cannot approve alone.
- **Floors without changes** collapse to "no changes" and pass by themselves.
- **Overlap:** when another open change touches the same elements, it's flagged, and the floor reopens after a rebase if its diff changes.
- **One branch:** when every touched floor is approved, the code is built on the same branch. The PR holds spec and code, and its text is generated from the change.
- **Reader lenses:** Product owner (floors 0–2, no tasks), Architect (everything), Agent (the pack).

### Where each mock-up goes in our UI

- **A · Cockpit** becomes the session's right pane: Where, plus the computed checks with Clarify, Parked and Assumptions.
- **B · Living document** becomes the Details page: the whole change as one readable document, with lenses and export.
- **D · Delta review** becomes the Diff and the gate: per-floor review and approval.

## Decided (18 Dec, from the choices page)

- Mathias's five floors; floor 0 is **Intent & language**; Code is spec only, the build comes after.
- One file per floor in an OpenSpec-shaped change folder; export to **OpenSpec** only.
- Requirements in **EARS** with Given/When/Then scenarios.
- Gate: **computed checks, then one human confirms**.
- Clarify: the **moderator asks in the room** (max 5, recommended answer, written back).
- A **Later / Reopen / Assumed** pane in the session.
- **S1 S2 badges** on diagram elements; uncovered elements flagged.
- **Approval per floor at a commit**; reviewers per floor as in the templates README.
- Diagram diff: a **toggle** between before/after and overlay.
- Living document: a **Details page with reader lenses** (Product owner / Architect / Agent).
- Language lint: **off** for now.
- Each floor's **artifacts are shown in the feature as that stage's output**.

## Order of work

1. Five floors and the templates below; floor experts write into them. (Floors setting, spec sections.)
2. Computed checks per floor feed the gate and the moderator's Clarify agenda (max 5, with recommendations); Parked, Bubbles up and Assumptions.
3. Change-folder layout = OpenSpec; `speculos archive`; export to OpenSpec, Spec Kit and Kiro; the agent pack for the Code build.
4. Per-floor review: approvals at a commit, pinned comments, overlap with other changes.

## The spec per floor, in short

| Floor | File | Must contain | Gate (computed) |
|---|---|---|---|
| 0 Intent & language | `proposal.md` | Why · Outcome (measurable) · Appetite · Constraints · Not doing · Language (new / changed terms, words to avoid) · Scenarios S1..n in one line each | Outcome has a number and a date · ≥1 "not doing" · every new term has a definition · ≥1 scenario incl. one unhappy path |
| 1 Context | `design.md#context` + `spec.md` | Actors and systems added or changed · Requirements (EARS) per actor · Scenarios as Given/When/Then through actors and systems | Every requirement has ≥1 scenario · every new actor or system is described and in a scenario · no ADR broken |
| 2 Containers | `design.md#containers` | Containers and relationships added, changed or removed (model delta) · Contracts per new relationship · Qualities with numbers (latency, privacy, cost) · Decisions (considered, rejected, consequence, check) | Every changed relationship has a contract · every quality is measurable · every decision has a check or a reason it has none |
| 3 Components | `design.md#components` | Components inside the touched containers · Responsibilities · Interfaces | Every new component has a responsibility and an interface · auto-pass if no container is touched |
| 4 Code (spec only) | `examples.md` + `specs/*.feature` | Operations (signature, pre and post) · Term attributes · Example tables per operation · Executable scenarios | Every scenario is executable · every operation has ≥1 example row incl. an error · then **build**: tasks, code, tests, draft PR |
