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
- Speaker 1
---

# Component: Chat agent has no components; it forwards reasoning and tool calls (0013, 0016)

## Context and problem statement

The chat can only show what the Chat agent sends (feature 0002: the agent's thinking and intermediate steps). Decisions 0013 and 0016 set what the agent forwards. This container has no components in the model, so this decision restates them for the component level.

## Decision

No component is added to the Chat agent (#chat-agent). It keeps mapping Claude Agent SDK thinking blocks to AG-UI reasoning events, and tool-use and tool-result blocks to TOOL_CALL_* events with the same tool call id. Results are cut at 2,000 characters. Only CLI output is forwarded, never its environment or secrets (security).

## Contract

Chat agent -> Web app over AG-UI (SSE): text events, thinking/reasoning events, TOOL_CALL_START {toolCallId, toolCallName}, TOOL_CALL_ARGS {toolCallId, delta}, TOOL_CALL_END {toolCallId}, TOOL_CALL_RESULT {toolCallId, content <= 2,000 characters plus truncation marker}. Unchanged: Chat agent -> speculos CLI (shell), -> HTTP API (model file path), -> Claude API (HTTPS).

## Consequences

No model change for this container. The Implementer's own permissions (npm ci --ignore-scripts, npm test, tsc, jj; WebFetch to the npm registry only; no secrets in its environment) remain a pending code-level decision. The Implementation agent is a different container with no components.
