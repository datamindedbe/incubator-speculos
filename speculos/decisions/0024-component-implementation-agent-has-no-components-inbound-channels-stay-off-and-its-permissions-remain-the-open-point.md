---
status: implemented
date: 2026-12-17
elements:
- implementation-agent
- skill
feature: 2
level: component
session: 2
participants:
- specifier
- Eric
- Erik
- moderator
- Matt
- Tilly
- bellboy
- security
- implementer
- Mali
- Jody
- Jan
- Mathis
- Speaker 2
- Ronald
- Speaker 3
---

# Component: Implementation agent has no components; inbound channels stay off and its permissions remain the open point

## Context and problem statement

The Implementer builds this feature and reported that it could change nothing because Bash and WebFetch were denied. Security (this session) asks that channels pushing events into a running Implementer session stay off, because anyone writing to a channel would otherwise give it orders, the same room-becomes-command route as spoken text. 0017 already keeps the Implementer's progress display out of this feature.

## Decision

1) No component is added to the Implementation agent (#implementation-agent). 2) Inbound channels are off for the Implementer, also when managed settings allow them. 3) It starts only from an accepted decision picked up from the HTTP API. 4) The Slack link stays outbound only (Notify on decision). 5) The exact permission set (security's proposal: Bash for `npm ci --ignore-scripts`, `npm test`, `tsc` and `jj`, WebFetch to the npm registry only, no secrets in the workspace, or wider rights) stays on the bellboy's list for the code level; this decision does not settle it. 6) The Implementer's steps may later become part of the Agent skill (#skill); not decided here.

## Contract

Unchanged: Implementation agent -> HTTP API (picks up accepted decisions, JSON/HTTP); -> Git repository (pushes a branch per decision, jj); -> Claude API (HTTPS). No inbound interface is added; it receives nothing pushed into a session.

## Consequences

A spoken word or a channel message can never become a Bash command. Until the permission point is decided, the Implementer must be rerun with security's proposal or the job goes to someone with a normal shell.
