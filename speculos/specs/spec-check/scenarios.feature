Feature: Checking a spec and the code behind it

  @R1
  Scenario: Three mistakes in one file
    Given a good spec
    And the spec has no owner
    And the spec has a field "priority" that the schema does not know
    And requirement "R1" reads "Send a digest on Monday."
    When the spec is checked
    Then the check finds 3 errors
    And an error mentions "owner"
    And an error mentions "priority"
    And an error mentions "Send a digest on Monday."

  @R2
  Scenario: A requirement without a scenario
    Given a good spec
    And the spec also requires "The digest must fit on one page."
    When the spec is checked
    Then the check finds 1 error
    And an error mentions "R2 has no scenario"

  @R3
  Scenario: A scenario for a requirement that does not exist
    Given a good spec
    And a scenario "Long digest" for requirement "R7"
    When the spec is checked
    Then the check finds 1 error
    And an error mentions "@R7, which is not a requirement"

  @R3
  Scenario: Two scenarios with one name
    Given a good spec
    And a second scenario called "Monday morning" for requirement "R1"
    When the spec is checked
    Then the check finds 1 error
    And an error mentions "two scenarios are called"

  @R4
  Scenario Outline: A step that does not pass
    Given a good spec
    And a test run where the last step is "<status>"
    When the spec is checked
    Then the merge is blocked by "failed"

    Examples:
      | status    |
      | failed    |
      | undefined |
      | skipped   |

  @R5
  Scenario: The scenario is not in the results
    Given a good spec
    And a test run without its scenarios
    When the spec is checked
    Then the merge is blocked by "did not run"

  @R5
  Scenario: The scenario changed after the test run
    Given a good spec
    And a test run where the last step is "passed"
    And the step "the digest is sent" now reads "the digest is printed"
    When the spec is checked
    Then the merge is blocked by "did not run"

  @R4 @R5
  Scenario: The code follows the spec
    Given a good spec
    And a test run where the last step is "passed"
    When the spec is checked
    Then the check finds 0 errors
    And the merge is not blocked

  @R6
  Scenario Outline: What the spec page shows
    Given a good spec
    And a test run where the last step is "<status>"
    When the spec is checked
    Then requirement "R1" is shown as "<shown>"

    Examples:
      | status | shown  |
      | passed | passed |
      | failed | failed |

  @R6
  Scenario: No test run yet
    Given a good spec
    When the spec is checked
    Then requirement "R1" is shown as "not-run"
