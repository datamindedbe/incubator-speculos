---
id: <id>
floor: 2-containers
status: draft        # draft | confirmed | unchanged
---

# Floor 2 · Containers: <title>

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

## Risks and rabbit holes
- <risk> — <how we avoid it>

## Decisions

<!-- One per decision. scope: feature (DR) or architecture (ADR, becomes a house rule). -->
### D1: <decision>
- **Scope:** feature | architecture
- **Considered:** <option A>, <option B>
- **Rejected because:** <reason>
- **Consequence:** <what we accept>
- **Check:** <architecture test that keeps this true, or "none: <why>">

## Assumptions the agent made
- [ ] <assumption> — confirm, or turn into a question

## Parked for lower floors
- <remark> — <who>, <floor>
