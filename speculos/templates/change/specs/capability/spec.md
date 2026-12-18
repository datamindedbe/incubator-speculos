# Delta for <capability>

<!-- OpenSpec delta format. Rename the folder "capability" to the capability name.
Requirements are written in EARS and use SHALL / MUST. Every requirement has at least
one scenario. Scenario ids (S1..) match proposal.md.

EARS forms:
  ubiquitous:  THE <system> SHALL <response>
  event:       WHEN <trigger> THE <system> SHALL <response>
  unwanted:    IF <condition> THEN THE <system> SHALL <response>
  state:       WHILE <state> THE <system> SHALL <response>
  optional:    WHERE <feature is present> THE <system> SHALL <response>
Quality requirements carry a number: "... SHALL respond within 300 ms (p95)".
-->

## ADDED Requirements

### Requirement: <name>
WHEN <trigger> THE <system> SHALL <response>.

#### Scenario: S1 <happy path>
- **GIVEN** <state>
- **WHEN** <action>
- **THEN** <observable outcome>

#### Scenario: S2 <unhappy path>
- **GIVEN** <state>
- **WHEN** <action>
- **THEN** <observable outcome>

## MODIFIED Requirements

### Requirement: <existing name, exactly as in speculos/specs/<capability>/spec.md>
<the full new text of the requirement>

#### Scenario: <name>
- **WHEN** <action>
- **THEN** <outcome>

## REMOVED Requirements

### Requirement: <existing name>
**Reason:** <why>
**Migration:** <what replaces it>
