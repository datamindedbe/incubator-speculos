Feature: The panels use a maintained library

  @R1
  Scenario: Back to no context
    Given the Inspector shows an element in the context "Sales"
    When somebody picks no context
    Then the element has no context

  @R1
  Scenario: A new status for a decision
    Given the Decisions panel shows an accepted decision
    When somebody picks the status "implemented"
    Then the decision is implemented

  @R1
  Scenario: An older version of the model
    Given the History panel shows 2 commits
    When somebody picks the older commit
    Then the canvas shows the model of that commit

  @R1
  Scenario: Applying a suggestion
    Given the Session panel shows 1 suggestion
    When somebody applies it
    Then the suggestion is applied
