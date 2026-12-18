---
status: implemented
date: 2026-12-17
elements:
- server
- server-api
- server-hub
- server-session
feature: 2
level: component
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

# No change at the component level of the speculos server: the UI library replacement stays in the Web app

## Context and problem statement

Feature 0002 replaces custom UI code with maintained libraries, starting with the chat, so that it shows thinking and tool calls through ready-made components. Decision 0006 puts this in the Web app (CopilotKit UI for the chat, Radix UI for the other panels) and leaves the Chat agent and the landscape as they are. Decision 0005 is superseded and added nothing at this level. The chat talks to the Chat agent over AG-UI, and the server is not on that path.

## Decision

No server component is added, removed, changed or re-related. HTTP API, Live hub, Session, File watcher, LLM interpreter, Git adapter, Scribe relay, Decision log and Slack notifier stay as they are. The Slack notifier and the Secret store belong to other features and are not touched here.

## Contract

Unchanged: Web app -> HTTP API over JSON/HTTP; Live hub -> Web app over WebSocket; Chat agent -> HTTP API over JSON/HTTP to read the model file path. The new chat components only change how the Web app renders what the Chat agent already sends over AG-UI.

## Consequences

The server needs no work for this feature. Showing reasoning and tool calls in the chat is a matter for the Web app (Chat panel) and the Chat agent's AG-UI events, so those levels carry it. Decision 0006 can still be marked implemented once the look has been checked in light and dark.
