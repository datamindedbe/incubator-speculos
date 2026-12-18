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
---

# Component: Chat agent keeps no components; it forwards thinking and tool calls over AG-UI

## Context and problem statement

Feature 0002 wants the chat to show the agent's thinking and tool calls. 0006 keeps the Chat agent as it is; the Chat panel decision above needs those events on the wire. The Chat agent has no modelled components, and this feature adds none.

## Decision

No component is added or changed in the Chat agent (#chat-agent). Its CopilotKit runtime, which runs the Claude Agent SDK loop, must pass through the SDK's thinking blocks and tool-use / tool-result blocks as AG-UI thinking/reasoning and TOOL_CALL_* events, instead of only the final text. It still loads the speculos skill, edits through the CLI and calls Claude API over HTTPS. Thinking is enabled in the agent's SDK options; the chat shows what the agent sends and the agent does not add text for display. The CLI tool calls shown in the chat contain model operations only, never secrets: the Slack token lives in the Secret store and is not passed to the chat agent.

## Contract

Chat agent -> Web app over AG-UI (SSE): text message events, thinking/reasoning events, and TOOL_CALL_START, TOOL_CALL_ARGS, TOOL_CALL_END, TOOL_CALL_RESULT for each CLI call. No endpoint, route or relationship is added; Chat agent -> HTTP API (read the model file path) and Chat agent -> speculos CLI (shell) stay as they are.

## Consequences

The chat can show intermediate steps with the library's components. Tool arguments and results become visible to everyone with the chat open, which is acceptable for model operations; security should confirm that no transcript text or secret reaches tool results.
