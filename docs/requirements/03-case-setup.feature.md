Feature: 3.0 Case Setup Wizard
    As a CFD engineer
    I want to configure the solver family, boundary conditions, and numerics through a validated wizard
    So that I never write or hand-edit an OpenFOAM dictionary, and never discover a setup mistake only after the solver has started


# --------------------------------------------------------------------------------------------------
# Wizard Flow and Validation
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-03-gpGbgWg] The Case Setup Wizard shall show an empty state offering a solver-family selector until one is chosen
    Given the Case Setup Wizard (S-03) has no solver family chosen
    When the user opens the wizard
    Then it should display "Choose a solver family to begin."
    And a solver-family selector should be visible

Scenario: [TOR-03-tJKl1WO] The Case Setup Wizard shall identify a required field left empty, naming the problem and the unit, and move focus to it
    Given the wizard is on the boundary-conditions step
    When the user leaves "Inlet velocity" empty and clicks "Next"
    Then the field should show "Inlet velocity is required. Enter a value in m/s."
    And focus should move to the Inlet velocity field

Scenario: [TOR-03-IKDRVS2] The Case Setup Wizard shall accept a default turbulence model and numerical schemes when the user does not override them
    Given the user has set only the inlet velocity and turbulence intensity
    When the user clicks "Solve" without changing the scheme defaults
    Then the written case should use the wizard's declared default schemes and turbulence model

Scenario: [TOR-03-sQ3UyPe] The Case Setup Wizard shall keep "Solve" disabled until every required field across every wizard step passes validation
    Given the wizard has one invalid field on an earlier step
    When the user navigates to the final step
    Then the "Solve" button should remain disabled
    And it should become enabled only once every required field validates


# --------------------------------------------------------------------------------------------------
# No Manual File Edits
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-03-2PuprqL] The Case Setup Wizard shall write a complete, valid OpenFOAM case from the wizard's entered values with no manual dictionary edit required
    Given a mesh that has passed the quality gate
    When the user completes the wizard for a steady incompressible RANS case and clicks "Solve"
    Then the generated case directory should contain valid controlDict, fvSchemes, fvSolution, and boundary-condition files
    And none of those files should require manual editing before the solver can run

Scenario: [TOR-03-uvQrkP0] The Case Setup Wizard shall block saving a case whose boundary-condition fields are incomplete, naming the missing patch and field
    Given a case with one boundary patch missing a required field
    When the user attempts to proceed past the boundary-conditions step
    Then the wizard should display the missing patch name and field name
    And no case file should be written until it is resolved


# --------------------------------------------------------------------------------------------------
# Force and Moment References
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-03-vR41Xtr] The Case Setup Wizard shall write the moment centre the user enters, in the project's length unit, into every forces and forceCoeffs function object as the centre of rotation in metres
    Given a millimetre project whose mesh has the Wall patch "wing", on the Boundary Conditions step of the Case Setup Wizard (S-03)
    When the user enters a moment centre of X 250, Y 0, Z 50 and completes the wizard with "Solve"
    Then the Review step should have shown the moment centre as (250, 0, 50) mm
    And in the written system/controlDict, the "wing" forces function object and the forceCoeffs function object should each have the centre of rotation CofR (0.25 0 0.05)

Scenario: [TOR-03-N4s1gMg] The Case Setup Wizard shall require a moment centre, a freestream density, and drag, lift, and pitch-axis directions whenever a patch is a Wall, with no prefilled value, naming the problem and the unit
    Given a millimetre project whose mesh has the Wall patch "wing"
    When the user opens the Boundary Conditions step of the Case Setup Wizard (S-03)
    Then the "Moment centre" X, Y, and Z fields, the "Freestream density" field, and the "Drag direction", "Lift direction", and "Pitch axis" fields should all be empty
    When the user fills every field except "Moment centre" Z and clicks "Next"
    Then the field should show "Moment centre Z is required. Enter a value in mm."
    And focus should move to the Moment centre Z field
    When the user enters Z 50, sets "Freestream density" to 0, and clicks "Next"
    Then the field should show "Freestream density must be greater than 0. Enter a value in kg/m^3."
    And no case file should be written while either error stands

Scenario: [TOR-03-CalFuzr] The Case Setup Wizard shall write the freestream density the user enters into every forces and forceCoeffs function object as rhoInf in kg/m^3
    Given a case whose mesh has the Wall patch "wing", on the Boundary Conditions step of the Case Setup Wizard (S-03)
    When the user enters a freestream density of 1.225 and completes the wizard with "Solve"
    Then the Review step should have shown the freestream density as 1.225 kg/m^3
    And in the written system/controlDict, the "wing" forces function object and the forceCoeffs function object should each have rhoInf 1.225

Scenario: [TOR-03-PgMEjaV] The Case Setup Wizard shall write the drag direction, lift direction, and pitch axis the user enters into the forceCoeffs function object, each scaled to unit length
    Given a case whose mesh has the Wall patch "wing", on the Boundary Conditions step of the Case Setup Wizard (S-03)
    When the user enters a drag direction of (2, 0, 0), a lift direction of (0, 0, 1), and a pitch axis of (0, -1, 0) and completes the wizard with "Solve"
    Then the Review step should have shown drag direction (1, 0, 0), lift direction (0, 0, 1), and pitch axis (0, -1, 0)
    And the written forceCoeffs function object should have drag direction (1 0 0), lift direction (0 0 1), and pitch axis (0 -1 0)

Scenario: [TOR-03-hwXMIep] The Case Setup Wizard shall refuse a zero-length direction, a lift direction not perpendicular to the drag direction, and a pitch axis not perpendicular to both, naming the problem and the fix
    Given a case whose mesh has the Wall patch "wing", on the Boundary Conditions step of the Case Setup Wizard (S-03), with a drag direction of (1, 0, 0) and a pitch axis of (0, -1, 0)
    When the user enters a lift direction of (0.5, 0, 1) and clicks "Next"
    Then the field should show "Lift direction must be perpendicular to the drag direction. Enter a direction at 90 degrees to it."
    And focus should move to the Lift direction field
    When the user enters a lift direction of (0, 0, 1) and a pitch axis of (0, 0, 0) and clicks "Next"
    Then the field should show "Pitch axis cannot be zero. Enter a direction perpendicular to the drag and lift directions."
    When the user enters a pitch axis of (0, -1, 0) and a lift direction of (0.0000005, 0, 1), whose unit vector's dot product with the drag direction is below 1e-6, and clicks "Next"
    Then the wizard should accept the directions and move to the Numerics step
