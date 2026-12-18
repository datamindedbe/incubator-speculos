# Change templates (five floors, OpenSpec-compatible)

Copy this folder to `speculos/changes/<id>-<slug>/` to start a change.
Each floor fills its own part. The gate of a floor is computed from the checks
listed in that template (`<!-- gate: ... -->`).

| Floor | Fills | OpenSpec equivalent |
|---|---|---|
| 0 Intent & language | `proposal.md` | `proposal.md` |
| 1 Context | `design.md` § Context, `specs/<capability>/spec.md` | `design.md`, `specs/` deltas |
| 2 Containers | `design.md` § Containers, `model.delta.json` | `design.md` |
| 3 Components | `design.md` § Components | `design.md` |
| 4 Code (spec only) | `examples.md`, scenarios in `spec.md` made executable | `specs/` scenarios |
| Build (after floor 4) | `tasks.md` (derived), code, draft PR | `tasks.md` |

Rules for every floor:
- **Only the delta.** Describe what is added, changed or removed, not the whole system.
- **The same scenarios at every floor.** S1..Sn from floor 0 are drawn through the elements of each floor.
- **Clarify before confirming.** A failed check becomes a question, at most 5 per floor, each with a recommended answer.
- **Parked:** anything for a lower floor goes under "Parked" with who said it. **Bubbles up:** a change that touches a higher floor reopens that floor.
- **Untouched floor:** write `No changes.` and it passes by itself.

On merge, `specs/<capability>/spec.md` deltas are applied to
`speculos/specs/<capability>/spec.md` (like `openspec archive`) and the folder stays as the decision record.
