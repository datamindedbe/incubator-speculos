---
status: implemented
date: 2026-12-17
elements:
- chat-panel
- chat-agent
- web-tokens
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
- Speaker 1
- Speaker 2
---

# Code: chat.tsx renders AG-UI events with CopilotKit UI, server.ts forwards thinking and tool calls, tokens.css themes the chat

## Context and problem statement

Feature 0002 wants the chat to show thinking, reasoning and tool calls through the library's own components. Follows 0011 and 0012 (Chat panel on CopilotKit UI, tokens.css as the shared styling contract) and 0013 (the Chat agent forwards thinking and TOOL_CALL_* events). 0008 left the HTTP API untouched. 0012 is later than 0011 and prevails where they differ: the Elevator moves to Radix UI as well.

## Decision

1) web/src/chat.tsx is rebuilt from CopilotKit UI chat components (provider plus the library's chat window). It contains no custom message, reasoning or tool-call renderers. The two frontend actions stay there: open view and select elements. The app context (open view, selection) is still sent with every message. 2) web/src/styles.css and web/src/main.tsx: the CopilotKit stylesheet is imported once, and its CSS variables are overridden from the custom properties in web/src/tokens.css. No colour value is hard-coded in chat styles. 3) agent/src/server.ts: thinking is enabled in the Claude Agent SDK options. SDK thinking blocks are mapped to AG-UI thinking/reasoning events. Tool-use blocks become TOOL_CALL_START, TOOL_CALL_ARGS and TOOL_CALL_END, and tool-result blocks become TOOL_CALL_RESULT, all with the same tool call id. Assistant text stays as text message events. The agent adds no display text of its own. 4) web/package.json and agent/package.json pin exact versions of CopilotKit and AG-UI, because the reasoning event names changed between versions. 5) web/src/api.ts, the HTTP API (0008) and Canvas.tsx (0010) are not touched.

## Contract

Chat agent -> Web app over AG-UI (SSE): text message events, thinking/reasoning events, and TOOL_CALL_START / TOOL_CALL_ARGS / TOOL_CALL_END / TOOL_CALL_RESULT, correlated by tool call id. Web app -> Chat agent: messages plus app context. Unchanged: Chat agent -> HTTP API (model file path), Chat agent -> speculos CLI (shell). Styling contract: custom property names in web/src/tokens.css.

## Consequences

The chat code shrinks and follows the library. If the event names differ between the pinned CopilotKit and the SDK mapping, thinking does not appear, so the mapping needs a test. Tests: agent/src/events.test.ts feeds SDK message sequences (thinking, tool use, tool result, text) to the mapper and asserts the AG-UI event order and the shared tool call id. A check script on web/src/*.tsx and web/src/styles.css fails on hard-coded colour values. A manual check opens the chat in light and dark and sees one reasoning block and one tool call with arguments and result.
