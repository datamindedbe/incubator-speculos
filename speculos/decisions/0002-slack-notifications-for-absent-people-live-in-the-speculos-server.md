---
status: accepted
date: 2026-12-17
elements:
- server
- slack
feature: 1
level: container
session: 1
participants:
- security
- domain-expert
scope: architecture
---

# Slack notifications for absent people live in the speculos server

## Context and problem statement

Feature 0001: people who are not in the design meeting do not hear what was discussed or decided, so they should be notified through Slack. The server already owns the Session (who is present, the transcript) and the Decision log (what was decided). Notification therefore needs no new deployable. Security review: Slack replies come from outside our trust boundary, and presence must be checked when a message is sent.

## Decision

No new container. The speculos server gets a Slack integration, which is worked out as components on the next floor. Slack is added as an external system.

Outbound: the server posts to Slack over HTTPS with the Web API (chat.postMessage). It posts a meeting summary and each accepted decision to every stakeholder who is not in the session. Presence is checked at send time, so someone who has joined in person gets nothing.

Inbound: Slack calls the server over HTTPS with the Events API. The server verifies the Slack signature and timestamp before anything is written to the Session. Replies are stored as comments only. They never reach the LLM interpreter or the rule interpreter, so nobody in Slack can inject an Operation.

Secrets: the bot token and signing secret are server configuration, not part of the speculos/ model folder. The mapping from stakeholder to Slack user is also kept in server settings, not in the model folder.

Unchanged: the CLI, Web app, Voice service and Model folder do not change at this level. The Web app only gets the new data through the existing server API.

## Consequences

+ Reuses Session presence and the Decision log, with no new service to run or secure.
+ A single signed entry point from Slack keeps the trust boundary small and easy to review.
- The server now depends on an external, third-party API and needs a public HTTPS endpoint for Slack events. When Slack is down, sends need a retry or queue, which is decided at component level.
- Tokens and Slack user ids are personal data and must be kept out of git.
- Slack as a new external system needs confirmation at context level.
- The proxy agent credential discussed earlier is a separate concern and is not part of this decision.

## Model changes

- Update server: description=Owns the live session: applies operations, keeps undo history, watches the model file, interprets the transcript and pushes updates to every client. Also tells stakeholders who are absent about the discussion and decisions through Slack, and takes their signed replies back as comments.
