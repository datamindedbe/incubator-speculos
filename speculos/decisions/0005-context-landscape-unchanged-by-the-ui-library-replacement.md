---
status: superseded
date: 2026-12-17
elements:
- speculos
- architect
- developer
- participant
- claude-api
feature: 2
level: context
session: 2
participants:
- Speaker 1
- specifier
---

# Context: landscape unchanged by the UI library replacement

## Context and problem statement

Feature 0002 wants a better-looking, maintainable UI by replacing custom UI code with an existing maintained library (AG-UI or similar), starting with the chat. The room delegated the context level to agents. No decision above this level exists. A UI library is code that ships inside the Web app. It is neither a system that runs on its own nor a person, so it has no place in the landscape.

## Decision

No systems or people are added, removed or re-related at the context level. The feature touches these existing elements: Speculos (the Web app, and for the chat the Chat agent, change inside it); Architect, Developer and Meeting participant (they use the UI and see the new look); Claude API (stays behind the chat agent, unchanged). AG-UI is a protocol that the Web app and Chat agent already use inside Speculos, so it stays below this level. If the chosen library comes with a hosted service (for example CopilotKit Cloud), that would be a new external system and must come back to this level. For now we assume the libraries run locally inside the Web app and Chat agent, so no hosted service is introduced. Elements for the next levels: the Web app container (Chat panel and the other panels) and the Chat agent container.

## Contract

No new interfaces at the context level. Existing ones stay as they are: Architect, Developer and Participant use the Speculos Web app over HTTPS and the browser microphone; the Chat agent calls the Claude API over HTTPS. The Web app talks to the Chat agent over AG-UI (SSE); this is internal to Speculos and not part of this decision.

## Consequences

The container level must decide which UI library or libraries replace custom code in the Web app, and whether the Chat panel and Chat agent change their AG-UI wiring. The Claude API and the people stay as they are. Reviewers can check one rule: if a hosted service or a new kind of user shows up, this decision is reopened.
