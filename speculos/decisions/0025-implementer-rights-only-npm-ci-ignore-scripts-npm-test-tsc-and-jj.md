---
status: implemented
date: 2026-12-18
deciders:
- Chat
elements:
- implementation-agent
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
- Ronald
- Room
- Speaker 1
- Session
---

# Implementer rights: only npm ci --ignore-scripts, npm test, tsc and jj

## Context and problem statement

Decision 0024 left the Implementer's exact rights open. The choice was security's allowlist, or a person with a normal shell. The room chose security's allowlist.

## Decision

1) Bash for the Implementer is limited to npm ci --ignore-scripts, npm test, tsc and jj. 2) WebFetch goes to the npm registry only, so not to unpkg.com. 3) No secrets in its workspace or environment. 4) Incoming channels stay off.

## Consequences

The Implementer's runner has to enforce this list. Work that needs other commands, such as cargo, goes to a person or the room agent.

## Conversation

> **Chat:** 1) Bash for the Implementer is limited to npm ci --ignore-scripts, npm test, tsc and jj. 2) WebFetch goes to the npm registry only, so not to unpkg.com. 3) No secrets in its workspace or environment. 4) Incoming channels stay off.
