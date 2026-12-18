Feature: The chat shows what the agent does

  @R1
  Scenario: A result of 2,500 characters
    Given a tool result of 2500 characters
    When the chat agent sends it
    Then the first 2000 characters arrive
    And the text ends with "… [truncated, 500 more characters]"

  @R1
  Scenario: A result that was cut before
    Given a tool result of 2500 characters
    When the chat agent sends it twice
    Then the second text is the same as the first

  @R2
  Scenario: A key in a tool result
    Given the environment variable "TEST_API_KEY" is "sk-very-secret-value"
    And a tool result "key=sk-very-secret-value"
    When the chat agent sends it
    Then the text is "key=[hidden]"

  @R2
  Scenario: A key across the cut
    Given the environment variable "TEST_API_KEY" is "sk-very-secret-value"
    And a tool result with the key at character 1990
    When the chat agent sends it
    Then the text does not contain "sk-very"

  @R3
  Scenario: The result of one call
    Given a tool result for tool call "c"
    When the chat agent sends it
    Then it arrives for tool call "c"

  @R4
  Scenario: An answer after one tool call
    Given an answer with reasoning and one tool call
    When the answer is finished
    Then the reasoning is collapsed
    And the tool call is collapsed

  @R5
  Scenario: A result with HTML in it
    Given a tool result "<b>bold</b>"
    When somebody opens the tool call
    Then the chat shows the text "<b>bold</b>"
