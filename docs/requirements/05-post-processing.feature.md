Feature: 5.0 Post-Processing
    As a CFD engineer
    I want to inspect a finished run's fields and export a short report
    So that I can read off the numbers I need without leaving the application or hand-parsing solver output


# --------------------------------------------------------------------------------------------------
# Field Reading and Export
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-05-jOrfkkV] Post-Processing shall open and read the results of a run the application did not start
    Given a completed OpenFOAM case run from a plain WSL terminal, not through the application
    When the user opens that case's project in Post-Processing (S-05)
    Then the final time directory's fields should be readable and displayed

Scenario: [TOR-05-z7SkUGs] Post-Processing shall add a cut plane and report the field value at a user-picked point
    Given a converged run open in Post-Processing (S-05)
    When the user clicks "Add Cut Plane" then clicks a point on it in the 3D viewport
    Then the point readout should display the field value at that exact point

Scenario: [TOR-05-7Bqk6Wh] Post-Processing shall export a report containing the case values and metadata
    Given a converged run with at least one cut plane
    When the user clicks "Export Report…"
    Then a report file should be produced containing the case name, mesh cell count, and the displayed field values

Scenario: [TOR-05-QgkX7gX] Post-Processing shall render an empty state linking back to Run & Monitoring before any converged run exists
    Given no run has converged yet
    When the user opens Post-Processing (S-05)
    Then it should display "No converged run to inspect yet."
    And a link to Run & Monitoring (S-04) should be visible

Scenario: [TOR-05-NdYX1ws] Post-Processing shall show a named error and a retry control when the result time directory is incomplete
    Given a run whose final time directory is still being written
    When the user opens Post-Processing (S-05) for that run
    Then it should display "Could not read the result fields: the time directory is incomplete. Wait for the run to finish writing, then retry."
    And a "Retry" button should be visible
