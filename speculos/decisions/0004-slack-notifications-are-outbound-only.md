---
status: accepted
date: 2026-12-17
deciders:
- Speaker 1
elements:
- server
feature: 1
level: component
session: 1
participants:
- security
- domain-expert
- Speaker 1
- Speaker 2
---

# Slack notifications are outbound only

## Context and problem statement

Absent people are told about the discussion and decisions through Slack. The room considered also taking their replies back from Slack as comments, which would need an inbound endpoint and signature verification of every request.

## Decision

No inbound Slack replies. The server only posts to Slack. The Slack request verifier is not needed.

## Consequences

Simpler and safer: no public inbound endpoint, no signing secret to keep and verify. Absent people cannot answer from Slack and have to react in Speculos itself.

## Model changes

- Update server: description=Owns the live session: applies operations, keeps undo history, watches the model file, interprets the transcript and pushes updates to every client. Also tells stakeholders who are absent about the discussion and decisions through Slack (outbound only).

## Conversation

> **Speaker 1:** No, we're not gonna do inbound Slack replies.
