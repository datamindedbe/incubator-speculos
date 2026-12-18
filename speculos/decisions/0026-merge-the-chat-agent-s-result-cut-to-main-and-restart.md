---
status: implemented
date: 2026-12-18
deciders:
- Chat
elements:
- chat-agent
- chat-panel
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

# Merge the chat agent's result cut to main and restart

## Context and problem statement

The chat panel half is already on main. Decision 0022 says both halves ship together, so the cut must follow.

## Decision

Merge the chat agent change (tool results cut at 2,000 characters, secret environment values hidden) to main and restart the server. This completes decisions 0022 and 0023.

## Consequences

Once it is live, 0022 and 0023 are implemented.

## Conversation

> **Chat:** Merge the chat agent change (tool results cut at 2,000 characters, secret environment values hidden) to main and restart the server. This completes decisions 0022 and 0023.
