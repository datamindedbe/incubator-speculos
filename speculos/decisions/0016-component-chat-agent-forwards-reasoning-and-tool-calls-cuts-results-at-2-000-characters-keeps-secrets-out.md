---
status: implemented
date: 2026-12-17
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
- Speaker 1
- Mali
---

# Component: Chat agent forwards reasoning and tool calls, cuts results at 2,000 characters, keeps secrets out

## Context and problem statement

Decision 0013 has the Chat agent (#chat-agent) pass thinking and tool calls over AG-UI. Security is in the room and asked how much of a tool result may reach the browser. The agent is the right place for the limit, because what leaves the agent cannot be undone in the browser. No component is added; this sets the rule inside the container.

## Decision

1) The Chat agent maps the Claude Agent SDK thinking blocks to AG-UI thinking/reasoning events, and tool-use and tool-result blocks to TOOL_CALL_* events, in order and with the same tool call id. 2) A tool result longer than 2,000 characters is cut and ends with a marker such as "… [truncated, N more characters]". 3) Only the output of the speculos CLI and the arguments of the call are forwarded; the agent's environment, API keys and the model file path read from the server are never put in an event. 4) If a tool call fails, TOOL_CALL_RESULT carries the error text, cut by the same rule, so the Chat panel can show it as failed. 5) The 2,000 character limit is a named constant in agent/src/server.ts, so it can be changed in one place.

## Contract

Chat agent -> Web app over AG-UI (SSE): text message events, thinking/reasoning events, TOOL_CALL_START {toolCallId, toolCallName}, TOOL_CALL_ARGS {toolCallId, delta}, TOOL_CALL_END {toolCallId}, TOOL_CALL_RESULT {toolCallId, content: string of at most 2,000 characters plus the truncation marker}. Unchanged: Chat agent -> HTTP API (model file path), Chat agent -> speculos CLI (shell), Chat agent -> Claude API (HTTPS).

## Consequences

Large outputs such as a full outline cannot flood the chat or leak more than needed. The user cannot read a full long result in the chat; they can run the CLI or open the model. The code spec for agent/src/server.ts (0014) needs a test for the limit and one that no environment value appears in any event.
