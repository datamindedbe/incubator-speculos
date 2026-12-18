Feature: Leaving a floor

  @R1
  Scenario: Nobody owns the feature
    Given a settled "idea" floor
    And nobody has the "Owner" role
    When the room tries to pass the gate
    Then the gate stays closed because of "Owner is filled"

  @R2
  Scenario: A decision is still proposed
    Given a settled "domain" floor
    And 1 proposed decision
    When the room tries to pass the gate
    Then the gate stays closed because of "The decisions on this floor are accepted"

  @R3
  Scenario: An idea without a why
    Given a settled "idea" floor
    And the spec has no why
    When the room tries to pass the gate
    Then the gate stays closed because of "The spec has a title, an owner and a why"

  @R3
  Scenario: An idea without requirements
    Given a settled "idea" floor
    And the spec has no requirements
    When the room tries to pass the gate
    Then the gate opens

  @R4
  Scenario Outline: A spec without requirements further down
    Given a settled "<floor>" floor
    And the spec has no requirements
    When the room tries to pass the gate
    Then the gate stays closed because of "The spec is complete"

    Examples:
      | floor     |
      | domain    |
      | context   |
      | container |
      | component |
      | code      |

  @R4
  Scenario: A feature without a spec
    Given a settled "container" floor
    And the feature has no spec
    When the room tries to pass the gate
    Then the gate stays closed because of "The spec is complete"

  @R5
  Scenario: Somebody writes why
    Given a settled "idea" floor
    And nobody has the "Owner" role
    When the room tries to pass the gate because "Jan decides on Monday"
    Then the gate opens

  @R5
  Scenario: An empty reason is no reason
    Given a settled "idea" floor
    And nobody has the "Owner" role
    When the room tries to pass the gate because " "
    Then the gate stays closed because of "Owner is filled"

  @R6
  Scenario Outline: Everything is settled
    Given a settled "<floor>" floor
    When the room tries to pass the gate
    Then the gate opens

    Examples:
      | floor     |
      | idea      |
      | domain    |
      | container |
