Feature: 6.0 Change History and Rollback
    As a CFD engineer
    I want every edit recorded and any one of them removable without redoing unrelated work
    So that I can trust the exact provenance of a case and undo a specific mistake with confidence


# --------------------------------------------------------------------------------------------------
# Recording Changes
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-06-euXu5ZG] The History & Trust screen shall record every edit in order with its old value, new value, and timestamp
    Given 50 scripted edits have been made to a case
    When the user opens the Change History table on History & Trust (S-06)
    Then it should list all 50 edits in order
    And each row should show the field, old value, new value, and timestamp

Scenario: [TOR-06-4WlJ8AX] The History & Trust screen shall render an empty state when no changes have been recorded yet
    Given a case with zero recorded changes
    When the user opens History & Trust (S-06)
    Then it should display "No changes recorded yet for this case."


# --------------------------------------------------------------------------------------------------
# Suppression and Rollback with Replay
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-06-iTPXv3J] The History & Trust screen shall rebuild the case by replaying every change except the suppressed one, and show the resulting diff
    Given 50 recorded changes with no dependency on change #37
    When the user clicks "Suppress this change" on change #37
    Then the case should be rebuilt as if change #37 had never been made
    And the diff shown should list exactly the fields that changed as a result

Scenario: [TOR-06-XJQfbcf] The History & Trust screen shall detect and name a dependency before suppressing a change it is depended on
    Given change #41 references a patch created by change #37
    When the user clicks "Suppress this change" on change #37
    Then a dialog should name change #41 as depending on #37
    And suppression should not proceed until the user resolves it

Scenario: [TOR-06-yOALijI] The History & Trust screen shall apply a suppression once the user resolves a named dependency conflict
    Given the dependency-conflict dialog for change #37 is open
    When the user clicks "Resolve and Suppress"
    Then change #37 should be suppressed
    And change #41 should be updated consistently with the resolution

Scenario: [TOR-06-gIrS165] The History & Trust screen shall record the suppression itself as a new entry in the change history
    Given change #37 has just been suppressed
    When the user reopens the Change History table
    Then it should contain a new entry recording the suppression of change #37
