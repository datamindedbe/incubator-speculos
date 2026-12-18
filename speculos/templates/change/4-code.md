---
id: <id>
floor: 4-code
status: draft
---

# Floor 4 · Code (spec only): <title>

<!-- Floor 4 · Code, spec only. Operations, term attributes and example tables.
Nothing is built here; this is what the build must make pass.
gate:
  - every operation has a signature, a precondition and a postcondition
  - every operation has at least one example row, including one error row
  - every term from 0-intent.md › Language that is stored has its attributes
  - every scenario in specs/ is executable (maps to example rows or a .feature file)
-->

## Terms and attributes
<!-- One block per stored term from 0-intent.md › Language, with its DDD kind. -->
### <Term> · Aggregate | Entity | Value object
| Attribute | Type | Rule |
|---|---|---|
| <attribute> | <type or other Term> | <required, unique, range, ...> |

## Operations

### `<operation>(<param>: <Term>) → <Success> | <ErrorA> | <ErrorB>`
<!-- Results are named outcomes, not booleans: every error is a case in the examples. -->
- **In:** <component>
- **Pre:** <what must hold before>
- **Post:** <what holds after>
- **Errors:** <error> when <condition>

| Given | Input | Expect | Scenario |
|---|---|---|---|
| <state, e.g. method valid to 03/2027> | <input> | <Success> | S1 |
| <state that fails> | <input> | <ErrorA> | S2 |

## Executable scenarios
<!-- Optional: Gherkin files next to this one (specs/<capability>/*.feature)
when the example tables are not enough. -->
