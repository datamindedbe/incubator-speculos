Feature: Sample

  Background:
    Given a thing

  @R1
  Scenario: Passes
    Then it works

  @R2
  Scenario: Fails
    Then it breaks
    And it works

  @R3
  Scenario: No code
    Given something nobody wrote

  @R4
  Scenario Outline: Counts
    Given <n> things
    Then it works

    Examples:
      | n |
      | 1 |
      | 2 |
