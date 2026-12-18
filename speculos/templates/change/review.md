# Review: <title>

<!-- Per-floor approval, recorded at a commit. Editing a floor clears its approval.
The author cannot approve alone. A floor with "No changes." passes by itself.
When every touched floor is approved, the build starts on the same branch. -->

| Floor | Changed | Reviewers | Approved by | At commit |
|---|---|---|---|---|
| 0 Intent & language | yes | product owner | | |
| 1 Context | yes | architect | | |
| 2 Containers | yes | architect, developer | | |
| 3 Components | no | — | auto | |
| 4 Code | yes | developer, tester | | |

## Comments
<!-- Pinned to an element: `<floor> / <element>`. -->
- **2 / <container>** <who>: <comment>

## Overlap with other changes
- <change id> also touches <element> — rebase reopens floor <n> if its diff changes
