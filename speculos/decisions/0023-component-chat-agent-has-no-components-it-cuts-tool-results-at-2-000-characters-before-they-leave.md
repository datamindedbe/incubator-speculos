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
- Mali
- Jody
- Jan
- Mathis
- Speaker 2
- Ronald
- Speaker 3
---

# Component: Chat agent has no components; it cuts tool results at 2,000 characters before they leave

## Context and problem statement

Follows 0013, 0016 and 0020 and the ship-together rule of the Web app decision above. The cut is now the only protection against long or sensitive tool output reaching the browser.

## Decision

1) No component is added to the Chat agent (#chat-agent). 2) It maps thinking blocks to AG-UI reasoning events and tool-use / tool-result blocks to TOOL_CALL_* events with the same toolCallId. 3) A tool result longer than 2,000 characters is cut and ends with a truncation marker. 4) Only CLI output is forwarded, never its environment or secrets.

## Contract

Chat agent -> Web app over AG-UI (SSE): TOOL_CALL_START {toolCallId, toolCallName}, TOOL_CALL_ARGS {toolCallId, delta}, TOOL_CALL_END {toolCallId}, TOOL_CALL_RESULT {toolCallId, content: string, at most 2,000 characters plus marker}. Unchanged: Chat agent -> speculos CLI (shell), -> HTTP API (model file path), -> Claude API (HTTPS).

## Consequences

Ships with the Chat panel change. The Chat agent has to be tested for the cut and for leaving environment values out.
