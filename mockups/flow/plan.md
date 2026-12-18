# SpeculOS · one flow · plan for a first version

After the brainstorm of 18 Dec 2026. Goal: one opinionated end-to-end flow, mocked up, testable around noon. No templates yet.

Running example: **Knowledge Hub · #81 Ping owners of stale assets**.

## Personas

| Persona | Wants | Touches |
|---|---|---|
| **Feature owner** (PO, product person) | Get a problem solved without filling forms; know where it stands | Starts features, decides on Idea and Context |
| **Architect** | Keep the system coherent; see architecture change like code changes | ADRs, gates on Context and Container, architecture diff |
| **Developer** | A clear enough spec; not be pulled into every round | Container and Code, proof (tests, PRs) |
| **Domain expert** (e.g. HR) | Answer only the questions that need them | Invited for one decision, then leaves |
| **Moderator** (agent) | Runs the process: who, what's open, what's next | Every session, every gate |
| **Floor agents** (expert, builder, proxy) | Do the work and say when a human is needed | Draft specs, build, test, stand in for people |

## Concepts (keep this list short)

- **Feature**: the unit of work. Rides the lift down and back up.
- **Floor**: Idea → Context → Container → Code. Each ends in a spec.
- **Spec**: a markdown file per floor with fixed sections. Goes down.
- **Proof**: tests, deployment, screenshot, review. Goes up.
- **Session**: one round on a floor, with people and agents. Leaves decisions and a log.
- **Gate**: what's missing before the next floor. Ends in an approved spec. Can be overridden with a reason.
- **Decision**: belongs to a feature. **ADR**: a system rule; a decision can be promoted to one.
- **Artifact**: what comes back up as proof and is reviewed as a first-class object: PR, UI design, screenshot, diagram, architecture diff, test results, deployment. Linked to the spec section and session it answers. The session's centre view shows the artifact that fits the topic.
- **Moderator**: the agent that runs it all. Rules come from ADRs. Its directness is a slider from Vlaming to Hollander: Jessy · Wim · Kris · Adrian (off the chart).
- **Send your cat** (*stuur uw kat*): send your proxy agent instead of going yourself; it follows your rules and calls you when they say so.

## Decided (18 Dec)

- Slice: Knowledge Hub #81. Floors: Idea · Context · Container · Code. Persona switch (owner / architect / developer).
- v1 proves: spec down / proof up, moderator and involvement, simple navigation, spec files on disk.
- Home is an overview that zooms (the card grows, the others move aside). Gate = checklist + spec diff, override with reason.
- On a send-back the moderator proposes the floor; a human confirms. A small time / laps / cost line per feature.
- Own screens: Home · Specs · Artifacts · Rules (the ADR repo).

Left out of v1: templates, data-product variant, voice, risk scoring, full C4 building.

## Jobs to be done

1. **Start**: "I have a problem; get it going without a form." (feature owner)
2. **Triage**: "Show me what needs *me* now and what is blocked." (everyone)
3. **Decide**: "Join a session, see the right context, decide, leave." (owner, expert)
4. **Pass a gate**: "What's missing? Approve the spec, go down." (owner, architect)
5. **Accept proof**: "Is what came back up good? Accept or send back." (architect, dev, owner)
6. **Keep the rules**: "Tell me when an ADR applies; let a decision become an ADR." (architect)
7. **Trace**: "Why is the code like this? Back to the decision and session." (everyone, v2)

## Screens

| # | Screen | Jobs | v1 |
|---|---|---|---|
| S1 | **Home**: features with floor lamps, "needs you" list | 2 | ✓ |
| S2 | **Start**: describe the problem → agent drafts the Idea spec | 1 | ✓ |
| S3 | **Session**: sessions left · context view middle · rail right (decisions, gate, spec, PR/ADR) · moderator | 3, 6 | ✓ |
| S4 | **Gate**: spec diff + checklist → approve / override | 4 | ✓ (overlay on S3) |
| S5 | **Proof**: proof card coming up → accept / send back | 5 | ✓ (overlay on S3) |
| S6 | **Rules**: ADR list, where each applied | 6 | v2 |
| S7 | **Trace**: feature history, floor by floor | 7 | v2 |

## How v1 is built

- One clickable HTML file, `mockups/flow/index.html`, same look as the other mockups (light/dark, Inter, soft cards).
- A **story stepper** walks the #81 flow end to end: start → Idea session → gate → Context session (Pieter invited for the HR rule, ADR-4 applies) → gate → Container and Code run by agents alone → proof comes up → accept → done. Every screen is also free to click.
- Defaults (to refine with the choices page, `flow/choices.html`):
  three panes · lamps + who · collaboration diagram with artefact tabs · checklist gate with spec diff and override · proof card (verifiable / reviewable) · agents first, then the moderator invites · moderator agenda panel · decisions with "promote to ADR" · `.speculoos/` folder · start by talking it in.
