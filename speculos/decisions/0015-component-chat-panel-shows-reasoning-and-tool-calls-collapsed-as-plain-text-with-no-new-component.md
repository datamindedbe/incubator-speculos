---
status: implemented
date: 2026-12-17
elements:
- chat-panel
- web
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
- Speaker 1
- Mali
---

# Component: Chat panel shows reasoning and tool calls collapsed, as plain text, with no new component

## Context and problem statement

Feature 0002 wants the chat to show the agent's thinking and tool calls through the library's ready-made components (0011, 0012). Open questions from the room: collapsed or open by default, and how to show results with security present. No component is added, removed or re-related in the Web app; this fixes the behaviour of the existing Chat panel (#chat-panel) that decision 0012 left open.

## Decision

1) Chat panel (#chat-panel) uses CopilotKit UI's own reasoning and tool-call renderers with their collapsible mode. 2) Reasoning is collapsed by default once it has finished and shown open only while it streams. 3) Each tool call is a collapsed row with tool name and status (running, done, failed); arguments and result open on click. 4) Reasoning, arguments and results are rendered as plain text, never as HTML or markdown with raw HTML, so CLI output cannot inject markup. 5) The panel shows what it receives and does not cut anything itself; the length limit lives in the Chat agent (see the next decision). 6) Both defaults can be changed later by configuration without a new component.

## Contract

Consumes AG-UI events over SSE: text message events, thinking/reasoning events (THINKING_* or REASONING_*, per the AG-UI version in use), TOOL_CALL_START, TOOL_CALL_ARGS, TOOL_CALL_END and TOOL_CALL_RESULT, correlated by tool call id. Sends messages plus app context (open view, selection) as before. Styling only through the CSS custom properties of web/src/tokens.css. No new endpoint or relationship.

## Consequences

The chat is easy to scan and shows no walls of CLI output at first glance. Users must click to see tool details. Plain text rendering removes a markup injection path. Defaults are proposed for the room to confirm and the code spec (0014) can reference them.

## Model changes

- Update chat-panel: description=The agent chat, built from CopilotKit UI's ready-made chat components over AG-UI. Shows the agent's thinking and each tool call with its result through the library's renderers: reasoning and tool calls are collapsed by default, results are plain text. Sends messages and what the user is looking at; lets the agent open views and select elements.
- Update chat-agent: description=Answers questions and changes the model from the web chat. Speaks AG-UI to the browser, loads the speculos skill and edits through the CLI. Streams its thinking and each tool call with its result; results are cut at 2,000 characters before they leave the agent, and only CLI output is forwarded, never its environment or secrets.
