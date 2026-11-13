Feature: 8.0 Reliability: Autosave, Crash Recovery, and Project Integrity
    As a CFD engineer
    I want to create, save, edit, undo, crash, and recover with no meaningful loss
    So that a power cut or a bad edit never costs me more than a minute of work


# --------------------------------------------------------------------------------------------------
# Autosave and Crash Recovery
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-08-EV9wIAO] The application shall autosave the project silently roughly every 30 seconds with no interruption to the user
    Given the user is actively editing a case
    When 30 seconds elapse
    Then an autosave should be written to disk
    And no modal, dialog, or UI freeze should occur as a result

Scenario: [TOR-08-9pSr1Ek] The application shall detect an unclean shutdown and show a Recover Project? prompt within 3 seconds of relaunch
    Given the application was force-stopped mid-edit
    When the application is relaunched
    Then a "Recover Project?" prompt should be visible within 3 seconds

Scenario: [TOR-08-jXiRL4l] The application shall recover a project to within 60 seconds of its state before a crash
    Given 100 random edits were made and the process was then force-stopped
    When the user clicks "Recover"
    Then the recovered project should lose no more than the last 60 seconds of edits

Scenario: [TOR-08-LkkHBWw] The application shall name on a banner what, if anything, could not be recovered
    Given a recovery where the final autosave segment was itself corrupted
    When recovery completes
    Then a banner should name what could not be recovered


# --------------------------------------------------------------------------------------------------
# Project Integrity
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-08-YN7t1Kz] The application shall save and reopen a project with zero differences in state
    Given a project with a non-trivial case, change history, and run history
    When the user saves it, closes the application, and reopens the project
    Then a state comparison between before and after should find zero differences

Scenario: [TOR-08-DCa18VD] The application shall return to the exact matching state after undoing and redoing a sequence of edits
    Given 100 scripted edits have been made
    When the user undoes all 100 and then redoes all 100
    Then the state should match the state recorded at each corresponding step

Scenario: [TOR-08-4IgNFBl] The application shall leave no half-written project file after a simulated power cut during a save
    Given 1,000 simulated power cuts are triggered during a save, one per trial
    When each trial is inspected afterward
    Then no trial should leave a half-written project file

Scenario: [TOR-08-HqCeiax] The application shall refuse to re-run or delete a locked run
    Given a run that has been locked
    When the user attempts to re-run or delete it
    Then the action should be refused
    And the reason "this run is locked" should be shown
