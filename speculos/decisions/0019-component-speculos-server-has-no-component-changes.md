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
- Matt
- Tilly
- bellboy
- security
- implementer
- Mali
- Jody
- Jan
- Mathis
- Speaker 1
---

# Component: speculos server has no component changes

## Context and problem statement

The feature replaces UI code in the Web app (why and what of feature 0002). Decision 0007 already found that no server component changes, and 0008 and 0017 confirmed it at code level. Showing the Implementer's progress would need a new endpoint, but that is a separate feature (0017).

## Decision

No component of the speculos server (HTTP API, Live hub, Session, File watcher, LLM interpreter, Git adapter, Scribe relay, Decision log, Slack notifier) is added, removed, changed or re-related. The Slack notifier and Secret store belong to other features and are not touched.

## Contract

Unchanged: Web app -> HTTP API over JSON/HTTP (same endpoints, same JSON); Chat agent -> HTTP API for the model file path; Live hub -> Web app over WebSocket.

## Consequences

The code level of HTTP API stays a no-change spec (0008, 0017). No server tests change.
