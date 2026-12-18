---
id: <id>
floor: 1-context
status: draft        # draft | confirmed | unchanged
---

# Floor 1 · Context: <title>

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
