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


# --------------------------------------------------------------------------------------------------
# Derived Quantities and Force Breakdown
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-05-qfryvEN] Post-Processing shall compute total pressure, vorticity, Q-criterion, wall shear stress, and y-plus as fields the user can display
    Given a converged 10-cell reference case with a known analytic velocity and pressure field, open in Post-Processing (S-05)
    When the user opens the field selector
    Then "Total pressure", "Vorticity", "Q-criterion", "Wall shear stress", and "y+" should be listed
    And each of those fields, when displayed, should equal the analytic value in every cell (or wall face) within 0.1 percent

Scenario: [TOR-05-2qbyXRx] Post-Processing shall report force and moment totals for each named patch and for the whole model, split into pressure and viscous parts
    Given a converged run with the wall patches "wing" and "fuselage", open in Post-Processing (S-05)
    When the user opens the Force Breakdown table
    Then the table should list "wing", "fuselage", and "Total", each with pressure, viscous, and total force components and moments about the project moment centre
    And each value should equal the matching value in the case's forces output within 0.01 percent


# --------------------------------------------------------------------------------------------------
# Moments and Coefficients About the User's Moment Centre and Axes
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-05-V23A6L9] Post-Processing shall report each patch's moments about the moment centre set in Case Setup, equal to the moments about the origin transferred by M' = M - r x F
    Given two converged runs of the same metre-project case on the same mesh with the Wall patch "wing", identical except that the Case Setup moment centre is (0, 0, 0) m in the first and (0.25, 0, 0.05) m in the second
    When the user opens the Force Breakdown table on Post-Processing (S-05) for each run
    Then the second run's table should name its moment centre as (0.25, 0, 0.05) m
    And each "wing" and "Total" force in the second run should equal the first run's within 1e-9 relative
    And each "wing" and "Total" moment in the second run should equal M - r x F from the first run's M and F, with r = (0.25, 0, 0.05) m, within 1e-9 relative
    And the second run's last Cm in its forceCoeffs output should equal the transferred total moment's pitch-axis component divided by (0.5 rhoInf magUInf^2 Aref lRef), within 1e-9 relative

Scenario: [TOR-05-iCIHWPF] Post-Processing shall report each patch's drag, lift, and pitching moment along the drag direction, lift direction, and pitch axis set in Case Setup
    Given a converged metre-project run with the Wall patch "wing" whose Case Setup drag direction is (1, 0, 0), lift direction (0, 0, 1), and pitch axis (0, -1, 0)
    When the user opens the Force Breakdown table on Post-Processing (S-05)
    Then the "wing" and "Total" rows should each show a Drag, a Lift, and a Pitching moment column
    And each row's Drag should equal its force dotted with (1, 0, 0), its Lift its force dotted with (0, 0, 1), and its Pitching moment its moment about the moment centre dotted with (0, -1, 0), each within 1e-9 relative
