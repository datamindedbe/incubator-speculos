---
status: implemented
date: 2026-12-17
elements:
- server-api
- server
- web
- chat-agent
feature: 2
level: code
session: 2
participants:
- specifier
- Eric
- Erik
- moderator
- Speaker 1
- Speaker 4
- Matt
- Tilly
- bellboy
- security
- implementer
---

# No change at the code level of the HTTP API: server.rs and its routes stay as they are

## Context and problem statement

Feature 0002 replaces custom UI code with maintained libraries in the Web app (decision 0006). Decision 0007 found no server component changes. The new chat components only change how the Web app renders what the Chat agent already sends over AG-UI, and the HTTP API is not on that path. Decision 0005 is superseded and added nothing here.

## Decision

No code change in the HTTP API. crates/speculos/src/server.rs keeps all its endpoints (model, ops, views, export, transcript, suggestions, settings, history, decisions). No route, request or response shape, or handler signature is added, removed or changed. crates/speculos/src/state.rs, crates/speculos-core/src/session.rs and crates/speculos-core/src/view.rs are not touched either. No new tests are needed on the server side: the existing Rust tests stay as the check.

## Contract

Unchanged: Web app -> HTTP API over JSON/HTTP (web/src/api.ts keeps calling the same endpoints with the same JSON); Chat agent -> HTTP API over JSON/HTTP to read the model file path (agent/src/server.ts); Live hub -> Web app over WebSocket.

## Consequences

The server needs no work for this feature. The remaining work sits in the Web app (web/src/chat.tsx, web/src/panels.tsx, web/src/decisions.tsx, web/src/history.tsx, web/src/language.tsx, web/src/styles.css) and in the Chat agent's AG-UI events (agent/src/server.ts). The light and dark check for decision 0006 and the open Canvas question are handled at the container level, not here.
