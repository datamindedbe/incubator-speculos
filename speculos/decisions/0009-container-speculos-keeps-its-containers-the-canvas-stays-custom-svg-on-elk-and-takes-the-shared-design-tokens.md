---
status: implemented
date: 2026-12-17
elements:
- speculos
- web
- chat-agent
- server
- web-canvas
feature: 2
level: container
session: 2
participants:
- specifier
- Eric
- Erik
- moderator
- Speaker 1
- Speaker 4
- Matt
- Tilly
- bellboy
- security
- implementer
---

# Container: Speculos keeps its containers; the Canvas stays custom SVG on ELK and takes the shared design tokens

## Context and problem statement

Feature 0002 wants a better-looking, maintainable UI by reusing maintained libraries instead of custom code, starting with the chat. Decision 0005 left the landscape unchanged, and decision 0006 moved the chat to CopilotKit UI and the other panels to Radix UI inside the Web app. This decision closes the open container-level question on the Canvas and covers the one system the feature touches, Speculos. Why the Canvas is not replaced: the Canvas is not generic chat or panel UI. It draws C4 archetype shapes, nested boundaries, orthogonal ELK routes, roll-up edges, as-is/to-be lenses and flow playback, and the views are deterministic (the same model gives the same picture). A generic diagram library would need most of that rebuilt on top of it, and the feature's aim is less custom code in the chat and panels. The Implementer's build already shows the bundle growing (+9 kB gzipped, to 1,395 kB), so adding a second large library for the Canvas is not justified now. The room named no concrete candidate library, and no one asked to replace the Canvas. The rest of the discussion (plugging into an existing Claude session, a headless local Claude Code) is a different feature: it changes how agents connect, not which UI library is used.

## Decision

1) No container is added, removed or re-related in Speculos. 2) Web app (#web): keeps React, TypeScript, ELK, CopilotKit UI and Radix UI as in 0006. The Canvas (#web-canvas) stays custom SVG on ELK (#web-layout, elkjs). It is restyled only: fills, strokes, text, spacing and focus/selection colours read the CSS custom properties in web/src/tokens.css, in light and dark, instead of hard-coded values. No diagram library is introduced in this feature. 3) Chat agent (#chat-agent): unchanged. It still speaks AG-UI over SSE to the CopilotKit chat, so the chat's reasoning and tool-call steps come from CopilotKit's own components. 4) speculos server (#server), speculos-core, Voice service, Model folder and the other containers: unchanged by this feature. The server only keeps serving the same JSON/HTTP and WebSocket interfaces. 5) Revisit the Canvas in a later feature if a concrete need appears that custom SVG cannot meet, such as drag-to-edit of nodes or a minimap, and compare real candidates then. 6) Before 0006 is marked implemented, someone looks at the whole UI, the restyled Canvas included, in light and dark and tries the live chat and tabs.

## Contract

No new or changed interfaces. Unchanged: Web app -> Chat agent over AG-UI (SSE); Chat agent -> Claude API over HTTPS; Chat agent -> speculos CLI over shell; Web app -> server HTTP API over JSON/HTTP; server hub -> Web app over WebSocket (model, transcript, suggestion and navigation events); Web app -> Voice service / Scribe relay over WebSocket (16 kHz audio). The only styling contract is internal to the Web app: web/src/tokens.css exposes CSS custom properties that Canvas, the Radix UI panels and the CopilotKit chat all consume.

## Consequences

The Canvas keeps its deterministic layout and its flow playback, roll-up and lens behaviour, and gets the same look as the rest of the UI. Custom code remains for the Canvas and Layout only, which is accepted as the core of the product. The bundle does not grow further for the Canvas. Light/dark checking stays a manual step until browser tests exist. Anything that sends session content out to an existing Claude session is out of scope here; if it is taken up later, the security reviewer's constraint applies: pass only the model outline, never transcript or secrets, and tie access to a dedicated account.

## Model changes

- Update web-canvas: description=Archetype shapes, boundaries, orthogonal edges, pan and zoom, flow playback. Stays custom SVG on ELK; colours, spacing and typography come from the shared design tokens (web/src/tokens.css), so it matches the Radix UI and CopilotKit panels in light and dark.
