# Change templates (five floors, OpenSpec-compatible)

Copy this folder to `speculos/changes/<id>-<slug>/` to start a change.
One file per floor; each floor's gate is computed from the checks in its
template (`<!-- gate: ... -->`), then one person confirms.

```
<id>-<slug>/
  0-intent.md              floor 0 · Intent & language
  1-context.md             floor 1 · Context
  2-containers.md          floor 2 · Containers
  3-components.md          floor 3 · Components ("No changes." when no container is touched)
  4-code.md                floor 4 · Code, spec only: terms, operations, example tables
  specs/<capability>/spec.md   requirements (EARS) + scenarios, as OpenSpec deltas
  model.delta.json         the architecture change set (diagram diff per floor)
  tasks.md                 derived after floor 4, for the build
  review.md                approvals per floor at a commit
```

## What each floor produces (shown in the feature as that stage's output)

| Floor | Artifacts | Reviewers (author can't approve alone) |
|---|---|---|
| 0 Intent & language | intent, outcome, not doing, glossary delta, scenarios S1..n | product owner |
| 1 Context | context diagram delta, requirements + scenarios in `specs/` | product owner, architect |
| 2 Containers | container diagram delta, contracts, qualities, decisions (DR/ADR) | architect, developer |
| 3 Components | component diagram delta, responsibilities, interfaces | developer |
| 4 Code | operations, term attributes, example tables, executable scenarios | developer, quality engineer |
| Build | tasks, code, test results, draft PR (spec and code on one branch) | developer |

## Rules for every floor
- **Only the delta.** What is added, changed or removed, not the whole system.
- **The same scenarios at every floor.** S1..Sn from floor 0, drawn through each floor's elements (badges in the diagram; uncovered elements are flagged).
- **Clarify before confirming.** A failed check becomes a question the moderator asks in the room: at most 5 per floor, each with a recommended answer; answers are written back.
- **Later / Reopen / Assumed.** Remarks for a lower floor are parked with who said them; a change that touches a higher floor proposes to reopen it; the agent's assumptions wait to be confirmed.
- **Approval per floor at a commit.** Editing the floor's file clears it. An untouched floor passes by itself.

## OpenSpec export
`0-intent.md` → `proposal.md`; `1`–`3` joined → `design.md`; `specs/` as is;
`tasks.md` as is. On merge the spec deltas are applied to
`speculos/specs/<capability>/spec.md` (like `openspec archive`) and the folder stays as the decision record.
