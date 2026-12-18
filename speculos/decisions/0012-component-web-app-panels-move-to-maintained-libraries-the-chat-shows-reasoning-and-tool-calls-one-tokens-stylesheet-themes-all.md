---
status: implemented
date: 2026-12-17
elements:
- web
- web-tokens
- chat-panel
- web-inspector
- web-voice
- web-language
- web-history
- web-decisions
- web-elevator
- web-canvas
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

# Component: Web app panels move to maintained libraries, the chat shows reasoning and tool calls, one tokens stylesheet themes all

## Context and problem statement

Feature 0002 (why: the UI is ugly and hard to maintain; what: reuse a maintained UI library, starting with the chat, which must show thinking, reasoning and tool calls through the library's own components). Follows 0006 (Web app adopts CopilotKit UI and Radix UI), 0009 (Canvas stays custom SVG on ELK and takes shared tokens) and 0010 (Canvas reads tokens.css). 0007 left the server components unchanged, so all component work is in the Web app. 0005 is superseded and not relied on.

## Decision

1) Chat panel (#chat-panel) is rebuilt on CopilotKit UI chat components. It renders the AG-UI event stream: assistant text, the agent's thinking/reasoning and each tool call with its arguments and result, all through the library's ready-made renderers; no custom message or tool-call components are written. Frontend actions stay: 'open view' and 'select elements', plus the app context (open view, selection) sent with each message. 2) Inspector, Voice panel, Language panel, History panel, Decisions panel and Elevator (#web-inspector, #web-voice, #web-language, #web-history, #web-decisions, #web-elevator) use Radix UI primitives (dialog, tabs, popover, tooltip, scroll area, toggle, etc.) in place of hand-built widgets. Their behaviour and the server calls they make are unchanged. 3) New component Design tokens (#web-tokens, web/src/tokens.css): CSS custom properties for colour, spacing, radius and typography, in light and dark. Every panel, the CopilotKit chat (by overriding its CSS variables) and the Canvas read them. 4) Canvas (#web-canvas) and Layout (#web-layout) stay custom SVG on ELK, as in 0009 and 0010: only styling changes. 5) Out of scope: any server component (0007), the HTTP API (0008), and the Voice panel's audio capture.

## Contract

Unchanged interfaces: Chat panel -> Chat agent over AG-UI (SSE) carrying messages and app context; panels -> HTTP API over JSON/HTTP; Live hub -> Canvas and Voice panel over WebSocket. The Chat panel now also consumes the AG-UI thinking/reasoning events (THINKING_* or REASONING_*, depending on the AG-UI version) and TOOL_CALL_START / TOOL_CALL_ARGS / TOOL_CALL_END / TOOL_CALL_RESULT events the Chat agent already may emit. New internal styling contract: web/src/tokens.css defines the CSS custom properties (colour, surface, border, text, accent, focus, selection, spacing, radius, font) under :root and a dark override; no component hard-codes a colour value. Relationships added: each Web app component -> Design tokens (CSS custom properties).

## Consequences

Less custom UI code to maintain, and the chat gets reasoning and tool-call display for free. Library upgrades must be watched: CopilotKit and AG-UI event names for reasoning changed between versions, so pin versions. Light and dark consistency now depends on tokens.css, so a check for hard-coded colours is useful (still open in the room: automated test or manual check). The Implementer for 0010 needs tokens.css from 0006, so 0006 must be merged first or its workspace used as base.

## Model changes

- Add module “Design tokens” in web [CSS custom properties (web/src/tokens.css)]
- Update chat-panel: description=The agent chat, built from CopilotKit UI's ready-made chat components over AG-UI. Shows the agent's thinking and each tool call with its result through the library's renderers; sends messages and what the user is looking at; lets the agent open views and select elements., technology=React, CopilotKit UI
- Update web-inspector: technology=React, Radix UI
- Update web-voice: technology=React, Radix UI, AudioWorklet
- Update web-language: technology=React, Radix UI
- Update web-history: technology=React, Radix UI
- Update web-decisions: technology=React, Radix UI
- Update web-elevator: technology=React, Radix UI
- web-canvas → web-tokens “Reads colours, spacing and typography from” [CSS custom properties]
- chat-panel → web-tokens “Is themed by” [CSS custom properties]
- web-inspector → web-tokens “Is themed by” [CSS custom properties]
- web-voice → web-tokens “Is themed by” [CSS custom properties]
- web-language → web-tokens “Is themed by” [CSS custom properties]
- web-history → web-tokens “Is themed by” [CSS custom properties]
- web-decisions → web-tokens “Is themed by” [CSS custom properties]
- web-elevator → web-tokens “Is themed by” [CSS custom properties]
