---
status: implemented
date: 2026-12-17
deciders:
- Speaker 1
elements:
- web-tokens
- chat-panel
- web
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
- Jody
- Jan
- Mathis
- Speaker 1
- Speaker 2
---

# Merge the earlier design token work into main before the chat work

## Context and problem statement

web/src/tokens.css is missing on main, but the chat, the Radix UI panels and the Canvas are meant to read it. The options were to merge the earlier token work first, or to build only the tokens the chat needs. That would leave a second, partial tokens file to reconcile later.

## Decision

Merge the earlier token work into main first, so web/src/tokens.css exists in full (colour, surface, border, text, accent, focus, selection, spacing, radius and font under :root, plus a dark override). The chat work builds on that file and does not create a partial tokens file of its own.

## Contract

web/src/tokens.css defines the CSS custom properties under :root and a dark override. Canvas, the Radix UI panels and the CopilotKit chat read them, and no component hard-codes a colour value.

## Consequences

One tokens file themes the Canvas, the Radix UI panels and the CopilotKit chat, in light and dark. The chat change depends on the token merge landing first. The merge may bring in other earlier UI changes with it, which need a quick check. No interface changes.

## Conversation

> **Speaker 1:** Yeah, yeah, merge the earlier token work. I don't care.
