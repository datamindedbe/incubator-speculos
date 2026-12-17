---
status: accepted
date: 2026-12-17
deciders:
- Jan
elements:
- decision-records
- server-decisions
- web-decisions
- agent-definitions
- participant-agents
- implementation-agent
- trace-agents
---

# Agents and decisions in SpeculOS

## Context and problem statement

Agents write most of the code, so people steer through the architecture model rather than through code review. In the design sessions the room talks, SpeculOS proposes model changes, and the room accepts or rejects them. Two things are missing: a record of what was decided and why, and a way to get from a decision to working code that stays linked to the model.

## Decision

- **Decisions** are first-class. When the room decides something, the interpreter drafts a decision next to the model changes that carry it out. Accepting or rejecting it writes an ADR (MADR) to `speculos/decisions/`, with the changes, the elements they touch and the conversation it came from. Statuses: proposed, accepted, rejected, implementing, implemented, superseded.
- **One agent layer** for chat and voice: both create and decide through the same decision log.
- **After a decision** the room either goes one level down in the C4 model to work out the decided elements, or hands the lower levels to agents.
- **Participant agents** with a role (security, operations, domain expert, devil's advocate) follow the conversation and speak into it like people. They are defined in `speculos/agents/`.
- **An implementation agent** picks up a decision handed to agents and implements it in its own jj workspace, ending in a pull request.
- **Trace agents** link elements to code at each C4 level (containers to deployables, components to modules, code to files) and report drift.

We build decisions first, then the implementation agent and trace agents, then participant agents.

## Consequences

- The reasons behind the model are kept next to it, in files that review in pull requests.
- Accepted decisions leave elements in status proposed until their code exists, so the to-be view shows open work.
- Agents that implement on their own need their own workspace and a fixed list of tools; nobody approves their steps while they run.
