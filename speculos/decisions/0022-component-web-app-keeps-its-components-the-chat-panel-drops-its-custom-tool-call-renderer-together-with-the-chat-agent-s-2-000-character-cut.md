---
status: implemented
date: 2026-12-17
elements:
- web
- chat-panel
- chat-agent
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
- Speaker 2
- Ronald
- Speaker 3
---

# Component: Web app keeps its components; the Chat panel drops its custom tool-call renderer together with the Chat agent's 2,000-character cut

## Context and problem statement

Feature 0002 wants the chat to show reasoning and tool calls through the library's ready-made components. Decisions 0011, 0012, 0015 and 0018 already fix the Web app components. The Implementer's report adds one dependency: removing the custom ToolCall renderer in web/src/chat.tsx also removes the browser-side cut at 6,000 characters, so tool results would reach the page uncut unless the agent cuts them at 2,000 characters (0016, 0020).

## Decision

1) No component is added, removed or re-related in the Web app (#web). 2) Chat panel (#chat-panel) uses CopilotKit UI's built-in tool-call renderer; the custom ToolCall renderer in web/src/chat.tsx and its 6,000-character cut are removed. 3) This change and the 2,000-character cut in the Chat agent (agent/src/server.ts) ship in the same pull request, never one without the other. 4) All other Web app components stay as in 0018 and read web/src/tokens.css.

## Contract

Unchanged: Chat panel -> Chat agent over AG-UI (SSE), messages plus app context out; text, reasoning and TOOL_CALL_START / TOOL_CALL_ARGS / TOOL_CALL_END / TOOL_CALL_RESULT events in, correlated by toolCallId. Chat panel assumes TOOL_CALL_RESULT.content is at most 2,000 characters plus the truncation marker. Panels -> HTTP API over JSON/HTTP; Live hub -> Canvas and Voice panel over WebSocket.

## Consequences

The browser no longer protects itself against long results; the cut lives in one place, the Chat agent. A pull request that contains only one of the two parts must not be merged. The code level must name both files and a test for the cut.

## Model changes

- Update implementation-agent: description=Implements an accepted decision in its own jj workspace and opens a pull request. Least privilege: Bash limited to `npm ci --ignore-scripts`, `npm test`, `tsc` and `jj`; WebFetch to the npm registry only; no secrets or cloud credentials in the workspace; inbound channels (events pushed into a running session) stay off, even if managed settings allow them; acts only on accepted decisions, never directly on spoken text; pushes a branch, never to main., status=proposed
