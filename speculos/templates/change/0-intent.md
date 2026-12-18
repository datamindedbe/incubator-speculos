---
id: <id>
title: <short title, verb first>
floor: 0-intent
status: draft        # draft | confirmed | reopened
owner: <person>
capabilities: [<capability>]   # which specs/<capability>/ this change touches
---

# Floor 0 · Intent & language: <title>

<!-- Floor 0 · Intent & language. Why, what success looks like, and the words we use.
gate:
  - outcome has a number and a date
  - at least one "Not doing"
  - every new or changed term has a definition; no word from "Words to avoid" is used anywhere in the change
  - at least one scenario, including one unhappy path
  - no open questions
-->

## Why
<!-- The problem, for whom, in 2–4 sentences. No solution yet. -->

## Outcome
<!-- Measurable: metric, from → to, by when. -->
- <metric>: <from> → <to> by <date>

## Appetite
<!-- How much it may cost: e.g. "2 days build, 1 session per floor". -->

## Constraints
<!-- Hard limits: ADRs that apply, privacy, budget, deadlines. -->
- Follows ADR-<n>: <title>

## Not doing
- <explicitly out of scope>

## Language
### New or changed terms
| Term | Meaning | Context |
|---|---|---|
| <Term> | <one-sentence definition> | <bounded context> |

### Words to avoid
| Avoid | Say instead | Why |
|---|---|---|
| <word> | <Term> | <ambiguous / means something else in context X> |

## Scenarios
<!-- One line each. Drawn again at every floor. -->
- **S1** <happy path, actor + outcome>
- **S2** <unhappy path>

## Open questions
<!-- Max 5, each with a recommended answer. Empty to pass the gate. -->
- [ ] <question> — *recommended:* <answer>

## Parked for lower floors
- <remark> — <who>, <floor it belongs to>
