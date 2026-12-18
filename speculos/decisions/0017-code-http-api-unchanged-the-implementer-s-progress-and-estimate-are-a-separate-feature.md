---
status: implemented
date: 2026-12-17
elements:
- server-api
- server
- web
- implementation-agent
feature: 2
level: code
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
- Speaker 1
- Jody
- Jan
- Mathis
---

# Code: HTTP API unchanged; the Implementer's progress and estimate are a separate feature

## Context and problem statement

Follows 0008 (no code change in server.rs and its routes) and 0014 to 0016 (the changes are in chat.tsx, tokens.css and agent/src/server.ts). The room (Mathis) agreed that the Implementer's progress and time estimate go in a separate feature.

## Decision

No change at the code level of the HTTP API in this feature. crates/speculos/src/server.rs and state.rs keep all their routes and shapes. Showing the Implementer's progress and estimate in the UI would need a new endpoint in server-api, so it becomes its own feature and is not built here.

## Contract

Unchanged: Web app -> HTTP API over JSON/HTTP; Chat agent -> HTTP API for the model file path; Live hub -> Web app over WebSocket. No new endpoint.

## Consequences

Nothing is left to decide at the HTTP API code level, so the room can go down. The progress-and-estimate idea needs its own feature before anyone builds it.
