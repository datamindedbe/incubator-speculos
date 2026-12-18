---
status: implemented
date: 2026-12-17
elements:
- web
- web-canvas
- web-layout
- chat-panel
- web-inspector
- web-voice
- web-language
- web-history
- web-decisions
- chat-agent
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
---

# Component: Chat panel renders reasoning and tool calls with CopilotKit UI; no component is added, removed or re-related in the Web app

## Context and problem statement

Follows 0006 (Web app adopts CopilotKit UI for the chat and Radix UI for the other panels) and 0009 (Canvas stays custom SVG on ELK with shared tokens, 0010 at code level). 0007 and 0008 left the server unchanged. This decision sets what that means for the components of the Web app.

## Decision

1) No component is added, removed or re-related in the Web app. 2) Chat panel (#chat-panel) is built from CopilotKit UI's ready-made chat components. The agent's thinking, reasoning and intermediate steps (tool calls) are shown through the library's own components from the AG-UI events it receives. No custom reasoning or tool-call rendering is written. 3) Canvas (#web-canvas) and Layout (#web-layout) stay custom SVG on ELK, as in 0009 and 0010. 4) The other panels (Inspector, Voice panel, Language panel, History panel, Decisions panel) follow 0006 and are built from Radix UI primitives with the shared design tokens. Which of them move in this feature is an open question for the room. 5) Elevator (#web-elevator) is a small custom widget on the diagram and is not part of this change.

## Contract

Unchanged: Chat panel -> Chat agent over AG-UI (SSE), carrying messages and app context. The Chat agent must stream its reasoning and tool-call events over AG-UI, because the Chat panel only shows what it receives. This stays inside the Chat agent container. Other panels -> HTTP API over JSON/HTTP; Live hub -> Voice panel and Canvas over WebSocket. Shared styling contract: the CSS custom properties in web/src/tokens.css.

## Consequences

The chat code shrinks and its looks and behaviour follow the library. The panels share one set of primitives and tokens. Chat quality for thinking and tool calls depends on the Chat agent forwarding those events. Component technologies in the model are updated to match.

## Model changes

- Update chat-panel: description=The agent chat, built on CopilotKit UI's ready-made chat components. Shows the agent's reasoning and tool calls as AG-UI events through the library's own components. Sends messages and what the user is looking at, and lets the agent open views and select elements., technology=React, CopilotKit UI
