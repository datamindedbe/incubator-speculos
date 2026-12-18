---
status: accepted
date: 2026-12-17
deciders:
- Speaker 1
elements:
- secret-store
feature: 1
level: container
session: 1
participants:
- security
- domain-expert
---

# AWS Secrets Manager for secrets

## Context and problem statement

The speculos server needs secrets such as the Slack bot token and signing secret. They must stay out of the model folder and the Git repository, so a secret store was proposed. The room had to pick which one to use.

## Decision

Use AWS Secrets Manager as the secret store. The speculos server reads its secrets from it.

## Consequences

Secrets are managed centrally and kept out of Git. The server needs AWS credentials and network access to AWS, and the project depends on AWS for running with Slack notifications.

## Model changes

- Update secret-store: description=Holds secrets such as the Slack bot token and signing secret in AWS Secrets Manager, so they stay out of the model folder and the Git repository., technology=AWS Secrets Manager

## Conversation

> **Speaker 1:** Let's go with AWS Secret Manager for the secrets.
