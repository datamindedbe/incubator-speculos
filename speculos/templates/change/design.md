---
id: <id>
floors:
  context: draft       # draft | confirmed | unchanged
  containers: draft
  components: draft
---

# Design: <title>

<!-- Floors 1–3. Only the delta against main. The model change itself lives in
model.delta.json; this file explains it. Write "No changes." under a floor to let it pass. -->

## Floor 1 · Context
<!-- Actors and systems that are added or changed.
gate:
  - every new or changed actor/system has name, type and description
  - every new actor/system appears in at least one scenario
  - every requirement in specs/ has at least one scenario
  - no house rule (ADR) is broken
-->

| Change | Element | Type | Description | Scenarios |
|---|---|---|---|---|
| added | <name> | person / system / external system | <one line> | S1 S2 |
| changed | <name> | system | <what changes> | S1 |

**Scenarios through this floor:** S1: <actor> → <system> → …; S2: …

## Floor 2 · Containers
<!-- Containers and relationships that are added or changed.
gate:
  - every new or changed container has name, technology and description
  - every new or changed relationship has a contract (what goes over it, sync/async)
  - every quality has a number (p95 latency, cost, retention)
  - every decision has a check, or says why it has none
  - every new element appears in at least one scenario
-->

| Change | Element | Technology | Description | Scenarios |
|---|---|---|---|---|
| added | <container> | <tech> | <one line> | S1 |

| Change | From → To | Label | Contract | Sync/async |
|---|---|---|---|---|
| added | <a> → <b> | <verb phrase, e.g. "charges saved token"> | <payload, auth> | sync |

### Qualities
- <quality>: <measure> (e.g. WHEN … THE <container> SHALL respond within 300 ms p95)

## Floor 3 · Components
<!-- Components inside the containers this change touches. Auto-passes when no container is touched.
gate:
  - every new component has one responsibility and an interface
  - every new element appears in at least one scenario
-->

| Change | Component | In container | Responsibility | Interface | Scenarios |
|---|---|---|---|---|---|
| added | <name> | <container> | <one line> | <operations it offers> | S1 S2 |

## Decisions
<!-- One per decision. scope: feature (DR) or architecture (ADR, becomes a house rule). -->
### D1: <decision>
- **Scope:** feature | architecture
- **Considered:** <option A>, <option B>
- **Rejected because:** <reason>
- **Consequence:** <what we accept>
- **Check:** <architecture test that keeps this true, or "none: <why>">

## Risks and rabbit holes
- <risk> — <how we avoid it>

## Assumptions the agent made
- [ ] <assumption> — confirm, or turn into a question

## Parked for lower floors
- <remark> — <who>, <floor>
