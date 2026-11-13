Feature: 4.0 Run Control and Live Monitoring
    As a CFD engineer and a simulation automation engineer
    I want to start, watch, and control a solver run — interactively or headless — and see every run in one history
    So that I always know what is running, why it stopped, and can trust a headless overnight run as much as one I watched myself


# --------------------------------------------------------------------------------------------------
# Starting and Watching a Run
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-04-alxx3vv] The Run & Monitoring screen shall start the solver and update the live residual plot on every solver iteration
    Given a validated case ready to solve
    When the user clicks "Run" on Run & Monitoring (S-04)
    Then the residual plot should add a new point within 1 second of each solver iteration

Scenario: [TOR-04-J9U9MFT] The Run & Monitoring screen shall stop a running solver and leave a restartable state when the user clicks Stop
    Given a solver running at iteration 500
    When the user clicks "Stop"
    Then the solver process should exit within 10 seconds
    And the run should be resumable from its last written time directory

Scenario: [TOR-04-TOXhzlQ] The Run & Monitoring screen shall mark a run Converged once its residuals drop below the configured convergence criterion
    Given a run whose residuals are decreasing toward the convergence criterion
    When the criterion is met
    Then Run & Monitoring (S-04) should mark the run "Converged"
    And Post-Processing (S-05) should open automatically

Scenario: [TOR-04-g5MAzhl] The Run & Monitoring screen shall show the named cause when the solver process stops unexpectedly
    Given the WSL2 distribution hosting the solver becomes unreachable mid-run
    When the solver process stops
    Then Run & Monitoring (S-04) should display "The solver process stopped unexpectedly: WSL2 distribution became unreachable. Open Settings > OpenFOAM to check the distribution."
    And a "Retry" button should be visible

Scenario: [TOR-04-62vW5Nx] The Run & Monitoring screen shall render an empty state offering a Run button before any run exists
    Given a case with no run started yet
    When the user opens Run & Monitoring (S-04)
    Then it should display "No run started yet."
    And a "Run" button should be visible


# --------------------------------------------------------------------------------------------------
# Run History
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-04-5XAwmFI] The Run & Monitoring screen shall list every run — interactive and headless — in a Run History table with its actual log available
    Given 2 headless runs and 1 interactive run have completed
    When the user opens the Run History table on Run & Monitoring (S-04)
    Then all 3 runs should be listed with their start time, status, and source (Interactive or Headless)
    And clicking a row should open that run's actual solver log


# --------------------------------------------------------------------------------------------------
# Headless Overnight Runs
# --------------------------------------------------------------------------------------------------

Scenario: [TOR-04-QSCqMYm] The tool shall validate a sweep script and generate one case variant per combination when invoked with run-script --headless
    Given a sweep script naming a base case and 20 parameter combinations
    When the Tool is Run with 'run-script sweep.toml --headless'
    Then 20 case variant directories should exist on disk, one per combination

Scenario: [TOR-04-UKZ58Gn] The tool shall respect the configured concurrency limit during a headless run, and shall not stop the remaining cases when one fails
    Given a sweep script with a concurrency limit of 2 and 20 queued cases, one of which will fail
    When the Tool is Run with 'run-script sweep.toml --headless'
    Then no more than 2 cases should run at once
    And the 19 non-failing cases should still complete

Scenario: [TOR-04-S1KOUGW] The tool shall exit 0 when every headless case ran to completion regardless of convergence, and exit non-zero only on an invocation or setup error
    Given a sweep script where all cases run to completion but 2 do not converge
    When the Tool is Run with 'run-script sweep.toml --headless'
    Then the exit code should be 0
    Given a sweep script whose file does not exist
    When the Tool is Run with 'run-script missing.toml --headless'
    Then the exit code should be non-zero
