Feature: 2.0 Meshing and the Quality Gate
    As a CFD engineer
    I want to generate a mesh and have it automatically checked for quality before I can solve
    So that I never discover a bad mesh only after wasting hours on a solve that was doomed from the start


# --------------------------------------------------------------------------------------------------
# Mesh Generation
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-02-yyvFKQN] The Mesh Workspace shall generate a mesh by running blockMesh then snappyHexMesh, with a live progress indicator
    Given a geometry with named patches and a defined domain
    When the user clicks "Mesh" on the Mesh Workspace (S-02)
    Then a progress indicator should be visible while blockMesh and snappyHexMesh run in sequence
    And on completion the Mesh Check table should be populated

Scenario: [TOR-02-eWkXWt8] The Mesh Workspace shall offer a cancel control once mesh generation exceeds 10 seconds
    Given a mesh generation run in progress for longer than 10 seconds
    When the user looks at the Mesh Workspace (S-02)
    Then a "Cancel" control should be visible
    And clicking it should stop the mesh generation within 3 seconds

Scenario: [TOR-02-8ZWRzWX] The Mesh Workspace shall report the failing stage when mesh generation fails, with a link to the log
    Given a geometry that causes snappyHexMesh to exit with an error
    When the user clicks "Mesh"
    Then the Mesh Workspace (S-02) should show "Mesh generation failed: snappyHexMesh exited with an error. See the log for the failing stage."
    And a "View log" button should open the log at the failing stage


# --------------------------------------------------------------------------------------------------
# Mesh Quality Gate
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-02-O3QQncJ] The Mesh Workspace shall show pass/fail per quality check with the exact measured value and limit
    Given a mesh with known non-orthogonality, skewness, and aspect-ratio values
    When the mesh check completes
    Then the Mesh Check table should list each check with its measured value and limit
    And a check whose value exceeds its limit should be marked failed

Scenario: [TOR-02-Yo3vqyT] The Mesh Workspace shall highlight exactly the cells that failed a selected check when the user clicks it
    Given a mesh with 3 failed checks
    When the user clicks the "Skewness" failed-check row
    Then the 3D viewport should highlight exactly the cells that failed the skewness check, and no others

Scenario: [TOR-02-tJ0k0k0] The Mesh Workspace shall offer a documented suggested fix for a known failure pattern
    Given a mesh failing non-orthogonality near a sharp feature, matching a documented failure pattern
    When the mesh check completes
    Then a "Suggested Fix" card should name the documented remedy
    And an "Apply and Re-mesh" button should apply it and trigger a new mesh run

Scenario: [TOR-02-hE7TqDN] The Mesh Workspace shall keep the Case Setup workflow-bar tab disabled until the mesh passes every check or an override is recorded
    Given a mesh with 1 failed check and no override recorded
    When the user looks at the workflow bar
    Then the "Case Setup" tab should be disabled
    And it should become enabled only once the mesh check passes or an override is recorded

Scenario: [TOR-02-U0wFzhR] The Mesh Workspace shall require a one-line justification to override a failed quality gate, and record the override in the change history
    Given a mesh with 1 failed check
    When the user clicks "Override…" and types a justification, then clicks "Override and Solve"
    Then the Case Setup tab should become enabled
    And the change history should contain a new entry recording the override and its justification


# --------------------------------------------------------------------------------------------------
# Pre-Mesh Checks and Boundary Layers
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-02-LHT4CV6] The Mesh Workspace shall block mesh generation when the material point lies inside the geometry or outside the domain, naming the problem and the fix
    Given a closed geometry and a domain box whose material point lies inside the geometry
    When the user clicks "Mesh" on the Mesh Workspace (S-02)
    Then the Mesh Workspace (S-02) should show "Cannot mesh: the material point is inside the geometry, so the wrong region would be meshed. Move the material point into the fluid region on the Geometry Workspace (S-01)."
    And no blockMesh or snappyHexMesh process should start
    Given a domain box whose material point lies outside the domain box
    When the user clicks "Mesh" on the Mesh Workspace (S-02)
    Then the Mesh Workspace (S-02) should show "Cannot mesh: the material point is outside the domain. Move the material point inside the domain box on the Geometry Workspace (S-01)."
    And no blockMesh or snappyHexMesh process should start

Scenario: [TOR-02-Ioz8qju] The Mesh Workspace shall calculate the first boundary-layer thickness for a target y-plus from the freestream speed, the reference length, and the fluid properties
    Given the y-plus calculator on the Mesh Workspace (S-02) with a freestream speed of 50 m/s, a reference length of 1 m, a density of 1.225 kg/m^3, a kinematic viscosity of 1.5e-5 m^2/s, and a target y-plus of 1
    When the user clicks "Calculate"
    Then the first-layer thickness field should show a value within 1 percent of 7.69e-6 m
    And the calculator should state that it uses the flat-plate skin-friction estimate Cf = 0.026 Re^(-1/7)

Scenario: [TOR-02-u3UOhXx] The Mesh Workspace shall report, for each wall patch, the achieved boundary-layer thickness as a percentage of the requested thickness, equal to the snappyHexMesh layer report
    Given a mesh generated with layer addition enabled on the wall patches "wing" and "fuselage"
    When mesh generation completes
    Then the Mesh Workspace (S-02) should show a Layer Coverage row for "wing" and for "fuselage" with the average number of layers and the achieved overall layer thickness as a percentage of the requested thickness
    And each value should equal the value for that patch in the snappyHexMesh layer-addition log


# --------------------------------------------------------------------------------------------------
# Parallel Meshing
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-02-beIdTso] The Mesh Workspace shall run snappyHexMesh in parallel on the project's core count and reconstruct the mesh before the quality check
    Given a geometry with named patches and a defined domain, and a project core count of 4
    When the user clicks "Mesh" on the Mesh Workspace (S-02)
    Then the case should be decomposed into 4 processor directories before snappyHexMesh starts
    And the snappyHexMesh log should report 4 processes
    And the reconstructed mesh should exist at the case root before the Mesh Check table is populated
