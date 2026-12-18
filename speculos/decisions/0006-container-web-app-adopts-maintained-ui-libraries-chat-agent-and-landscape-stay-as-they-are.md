---
status: implemented
date: 2026-12-17
elements:
- web
- chat-agent
feature: 2
level: container
supersedes:
- 5
session: 2
participants:
- Speaker 1
- specifier
---

# Container: Web app adopts maintained UI libraries; Chat agent and landscape stay as they are

## Context and problem statement

Feature 0002 wants a better-looking, maintainable UI by replacing custom UI code with existing libraries, starting with the chat. Decision 0005 (context level) left the landscape unchanged and named the Web app and Chat agent as the containers to work out. It also set one rule: a hosted service would reopen the context level. Only the Speculos system is touched, so this is the single container decision.

## Decision

No container is added or removed. (1) Web app (#web) changes. Its technology becomes React, TypeScript, ELK, CopilotKit UI and Radix UI. The chat uses CopilotKit's ready-made React chat components, which speak AG-UI, in place of custom chat code. The other panels (Inspector, Language, History, Decisions, Voice) use Radix UI primitives with one shared set of design tokens, replacing hand-written widgets and ad-hoc styling. The Canvas and Layout stay custom (SVG on ELK), because no off-the-shelf library gives the archetype shapes, boundaries and flow playback that Visualization needs. (2) Chat agent (#chat-agent) is unchanged: it already runs the CopilotKit runtime and speaks AG-UI over SSE, and it keeps editing through the CLI and the skill. (3) The libraries run locally in the browser and in the Chat agent. No hosted service such as CopilotKit Cloud is used, so no new system or secret appears and decision 0005 stays valid. (4) Speculos CLI, server, core, Voice service, files, Secret store and the proposed agent containers are untouched. Chat and the other panels are switched one panel at a time, starting with the chat. Which components each panel uses is left to the component level.

## Contract

Unchanged: Web app -> Chat agent over AG-UI (SSE), carrying messages and app context; Chat agent -> Claude API over HTTPS; Chat agent -> Speculos CLI over shell; Web app -> server HTTP API over JSON/HTTP; server hub -> Web app over WebSocket. The Web app container's technology changes in the model, and no relationship is added.

## Consequences

The Web app gains two runtime dependencies (CopilotKit UI and Radix UI), so bundle size and upgrade cadence need watching. The custom chat and widget code can be deleted panel by panel. The Chat panel component keeps its relation to the Chat agent, so the component level for the Web app must decide the replacement per panel. Security: no new data flows, no new secrets, and no transcript text leaves Speculos beyond what already goes to the Claude API. If the chosen chat library requires a hosted backend, this decision and decision 0005 come back for review.

## Model changes

- Update web: description=Lays out and renders views, lets people inspect and edit, captures microphones and shows live captions and suggestions. Chat and panels are built from maintained UI libraries (CopilotKit UI for the chat, Radix UI primitives with shared design tokens for the other panels) instead of custom components; the Canvas stays custom SVG on ELK., technology=React, TypeScript, ELK, CopilotKit UI, Radix UI
