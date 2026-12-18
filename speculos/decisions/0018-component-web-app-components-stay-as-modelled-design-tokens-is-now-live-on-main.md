---
status: implemented
date: 2026-12-17
elements:
- web
- web-tokens
- chat-panel
- web-canvas
- web-layout
- web-inspector
- web-voice
- web-language
- web-history
- web-decisions
- web-elevator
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

# Component: Web app components stay as modelled; Design tokens is now live on main

## Context and problem statement

Feature 0002 wants the UI built on maintained libraries instead of custom code (why), starting with a chat that shows reasoning and tool calls (what). Decisions 0011, 0012 and 0015 fixed the Web app components. Decisions 0010 and 0012 are implemented and were merged to main, which includes web/src/tokens.css. That settles the open point on whether the Implementer's workspace lacks tokens.css: the earlier token work is already on main, so the Implementer starts from main and nothing is rebuilt.

## Decision

1) No component is added, removed or re-related in the Web app. 2) Chat panel (#chat-panel) is built from CopilotKit UI chat components and renders the AG-UI events: text, reasoning and tool calls, collapsed by default and shown as plain text (0015). 3) Inspector, Voice panel, Language panel, History panel, Decisions panel and Elevator stay on Radix UI primitives. Canvas and Layout stay custom SVG on ELK (0009). 4) Design tokens (#web-tokens) is no longer proposed: it is implemented and merged, so its status becomes existing. 5) Every Web app component keeps its relation to Design tokens (CSS custom properties), as added in 0012. 6) Any further Implementer work on the chat builds on the tokens already on main; it does not build a second, chat-only set of tokens.

## Contract

Unchanged. Chat panel -> Chat agent over AG-UI (SSE): messages plus app context out; text, reasoning/thinking and TOOL_CALL_START / TOOL_CALL_ARGS / TOOL_CALL_END / TOOL_CALL_RESULT events in, correlated by tool call id. Panels -> HTTP API over JSON/HTTP. Live hub -> Canvas and Voice panel over WebSocket. Styling contract: the CSS custom properties in web/src/tokens.css.

## Consequences

The second open point (workspace lacks tokens.css) can be closed: work starts from main. A reviewer sees Design tokens as existing in the model. The Implementer's permissions stay open as a code-level point.

## Model changes

- Update web-tokens: status=existing
