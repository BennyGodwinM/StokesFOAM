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
