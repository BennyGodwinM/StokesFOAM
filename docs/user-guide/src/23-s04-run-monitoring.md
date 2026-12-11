---
title: "S-04 Run & Monitor"
---

# S-04 Run & Monitor {#sec:s04}

The **Run & Monitor** tab (page heading `Run & Monitor`) starts the OpenFOAM solver on the case that Case Setup wrote, shows the residuals and force coefficients as the solver produces them, stops and resumes it, and keeps a list of every run.

## Purpose

- Start the solver, on one core or several.
- Watch the residual of every solved field and, when force monitoring is on, the lift, drag and moment coefficients.
- Decide when a run counts as converged, by residuals or by a monitored quantity.
- Stop a run cleanly, resume it later, or end it at once.
- Lock, re-run and delete entries of the Run History.

## When the tab is available

The tab is greyed out until you click **Solve** on Case Setup. After a re-mesh it is greyed out again until the next **Solve**.

If no OpenFOAM installation is chosen, **Run** is refused with a banner that has an **Open Settings** button (Chapter 21 lists the four banners). Choosing an installation clears the banner.

## Anatomy

![The Run & Monitor screen with a running solver.](img/screens/s04-run-running-dark.png){#fig:s04-running width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

| Region | Content |
|---|---|
| Banners | A refusal or failure banner (with **Retry**, **Open Settings** or **Dismiss**); the unconfirmed-process warning with **Solver is gone**; notes about the residuals or an archived decomposition. |
| Status line | `Iteration N · Status: Running`, or the other statuses below. A spinner appears during parallel decompose, reconstruct and stop stages. |
| Run controls | **Run** (or **Stop** and **Kill now** while running, or **Resume** after a stop). |
| **Residual** plot | One curve per solved field, residual against iteration. |
| **Force coefficients** plot | Cl, Cd and Cm against iteration. |
| **Run settings** (Empty and Error states) | **Core count**, **Stop on monitored quantity** and its fields. |
| **Run History** | The table of all runs of this project. |

: Anatomy. {#tbl:23-1-anatomy}

## The four states

| State | What you see | How you get there |
|---|---|---|
| **Empty** | `No run started yet.` and **Run**; **Run settings**; **Run History**. | The first visit, before any run in this session. |
| **Loading** | `Starting solver…` with a spinner. After 10 seconds a **Cancel** button appears. | Right after **Run**, until the first residual sample arrives. |
| **Populated** | Status line, controls, the two plots, the Run History. | While a run is going, and after it ends. |
| **Error** | A banner describing the failure, with **Retry** or **Open Settings**; then Run settings and Run History. | A run that cannot start or ends abnormally. |

: The four states. {#tbl:23-2-the-four-states}

![A run that has converged.](img/screens/s04-run-converged-dark.png){#fig:s04-converged width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![A run that failed.](img/screens/s04-run-failed-dark.png){#fig:s04-failed width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![The Empty state with Run settings and an empty history.](img/screens/s04-run-idle-dark.png){#fig:s04-idle width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

## Procedure: start a run

1. Open **Run & Monitor**.
2. In **Run settings**, check **Core count**. It is the same number as **Parallel core count** on the Mesh screen; changing one changes the other. The default is your physical cores minus one.
3. Optionally set a stopping rule (next section).
4. Click **Run** (or press F5).

**Expected result.** `Starting solver…`, then `Iteration N · Status: Running` and the plots start to fill. The tab you are on does not matter: StokesFOAM polls the run on every frame, so you may go to another tab and come back.

**How you know it worked.** The iteration number rises and the **Residual** plot grows. Every solver-start failure shows one of the banners in "Messages" below.

### What runs

| Core count | Programs |
|---|---|
| 1 | The solver alone: `simpleFoam` (v2406) or `foamRun -solver incompressibleFluid` (OpenFOAM 11). |
| 2 to 256 | `decomposePar`, then `mpirun` with the solver in parallel, then the reconstruct step for the final time. The status line names the stage: `Decomposing the case`, `Reconstructing the final time`. |

: What runs. {#tbl:23-3-what-runs}

For a parallel run, StokesFOAM writes `system/decomposeParDict` for you. If the case folder already has `processor<N>` folders from an earlier run or from meshing, they are moved to a folder `.stokesfoam-decompositions` inside the case, and the screen shows `Earlier parallel results kept in .stokesfoam-decompositions/<id>; reconstruct them from there if needed. Archives are never deleted automatically and take disk space: remove old ones yourself when they are no longer needed.`

::: note
The case always starts from the latest time directory it finds (`startFrom latestTime`). The first run starts at time 0. Clicking **Run** again after a run has ended continues from its last written time. If that run already reached the end time of 1000 iterations, there is nothing left to compute. To restart from scratch, re-mesh (which rewrites the case) and click **Solve** again. This behaviour was read from the program, not exercised on a real second run.
:::

## Status lines

| Text | Meaning |
|---|---|
| `Starting solver…` | The solver process has been launched; no residual yet. |
| `Iteration N · Status: Running` | Iterating. |
| `Iteration N · Status: Decomposing the case…` and similar | A parallel stage is running. |
| `Status: <quantity> converged — writing the final time step` | A monitored quantity met its criterion; the solver was asked to write once more and stop. |
| `Iteration N · Status: Stopping the solver…` | You pressed **Stop**; the solver is ending. |
| `Status: Converged` | The run met the residual criteria at the end. |
| `Status: Converged — Cd` | The monitored quantity (Cd, Cl or Cm) met its criterion. |
| `Status: Finished (not converged)` | The solver ended normally but did not meet the criteria. |
| `Iteration N · Status: Stopped (resumable)` | You stopped it; the written times are kept. |
| `Status: Failed` | The solver or a stage ended abnormally. |

: Status lines. {#tbl:23-4-status-lines}

## Convergence: two rules

**Residual convergence.** When the solver ends normally (exit code 0), the run is `Converged` if the last residual sample met these limits: the final residuals of `Ux`, `Uy` and `Uz` are each below 1e-4 and that of `p` is below 1e-3. Otherwise it is `Finished (not converged)`. The written case also tells OpenFOAM to stop on its own at tighter limits (`p` 1e-4, `U` 1e-5, `k` and `epsilon` or `omega` 1e-5, in `residualControl`), or at 1000 iterations, whichever comes first. If the residuals cannot be read from the solver's output, convergence on residuals cannot be detected, and the screen says so: `Residuals could not be read from this solver's output (unrecognised time format '<value>'), so convergence on residuals cannot be detected.`

**Monitored quantity.** This rule can end a run early. Tick **Stop on monitored quantity** and fill in:

| Field | Default | Range | Meaning |
|---|---|---|---|
| **Quantity** | `Cl` | `Cl`, `Cd`, `Cm` | The coefficient to watch. Force monitoring must be on in Case Setup. |
| **Tolerance (%)** | 0.1 | greater than 0 | The allowed spread. |
| **Window (iterations)** | 100 | whole number greater than 0 | How many of the latest samples to look at. |
| **Apply** | | | Validates and stores the rule. |

: Convergence: two rules. {#tbl:23-5-convergence-two-rules}

The run counts as converged when, over the last `Window` samples,

$$\frac{\max - \min}{\max(|\text{mean}|,\; 10^{-6})} \times 100 < \text{Tolerance}.$$

The floor of $10^{-6}$ on the denominator lets a quantity that oscillates around zero (typical for Cm) be judged on its absolute spread. When the rule fires, StokesFOAM asks the solver to write once more (`stopAt writeNow`), waits up to 120 seconds for it to finish, then marks the run `Converged — <quantity>`. If the final write cannot be requested or times out, the solver is stopped instead, a note says so (for example `The solver did not finish its final write within 120 s, so it was stopped; it resumes from its last written time directory.`), and the run still ends as converged.

| Message next to Apply | Cause |
|---|---|
| `Enter a valid tolerance percentage (a number such as 0.1).` | Not a number. |
| `Enter a tolerance percentage greater than 0.` | Zero or negative. |
| `Enter a valid iteration window (a whole number such as 100).` | Not a whole number. |
| `Enter an iteration window greater than 0.` | Zero. |

: Convergence: two rules. {#tbl:23-6-convergence-two-rules}

When any run converges, StokesFOAM switches to the **Post-Processing** tab by itself and loads the fields.

## Stopping, killing and resuming

### Stop

Click **Stop** (or press Shift+F5). The status line shows `Status: Stopping the solver…` and **Stop** is greyed out so it cannot be pressed twice. The solver is asked to stop and gets 30 seconds to end its current step and, for a parallel run, for `mpirun` to end its ranks. After that it is killed. When the process has really ended, the status becomes `Stopped (resumable)`, and **Resume** appears. The times already written are kept; an incomplete, half-written reconstructed time is removed.

If the stop was not clean, a banner explains, for example `The run was stopped, but not cleanly: <note>` with `Click Resume to continue from the last written time.` or `The run is stopping, but <problem>` with `Fix that, then click Resume.`

### Kill now

While the run is stopping, the button **Kill now** ends the solver and every process it started at once, without waiting out the 30 seconds.

### Resume

**Resume** starts the solver again from the latest written time (`startFrom latestTime`). Parallel runs restart on the same core count.

### When the process cannot be confirmed gone

If a stopped or killed process cannot be confirmed ended, StokesFOAM writes a marker file `.stokesfoam-unconfirmed-process` into the case folder and refuses every run, resume and mesh in it. A warning is shown on both the Mesh and Run screens:

`A solver or mesher that was stopped in this case could not be confirmed ended, so running, resuming and meshing are off. End it with 'wsl --shutdown' in a terminal first: clicking 'Solver is gone' while it is still alive can corrupt the case.`

The button **Solver is gone** removes the marker. Use it only after you have ended the process, for example with `wsl --shutdown` in a Windows terminal. The marker survives a restart of StokesFOAM, because it is a file.

::: warning
Clicking **Solver is gone** while a solver is still writing to the case can corrupt the case. `wsl --shutdown` ends every WSL2 distribution, including other things you may be running in them.
:::

## The plots

The **Residual** plot shows the final residual that the solver prints for each solved field (`Ux`, `Uy`, `Uz`, `p`, `k`, and `epsilon` or `omega`) against iteration, with one line per field. The plots are interactive: drag to pan and scroll to zoom. They update as new samples arrive.

The **Force coefficients** plot shows Cl, Cd and Cm as the solver writes them. Before there are samples it reads `No force-coefficient data yet — Cl, Cd and Cm are plotted as the solver writes them.` If you left **Monitor forces and moments** off in Case Setup, there is nothing to plot, and the Monitored quantity rule cannot work.

## Messages and what to do

| Message | Cause | What to do |
|---|---|---|
| `Could not start the solver: WSL2 distribution '<d>' was not found.` / `Open Settings > OpenFOAM to choose a distribution, then click Retry.` | The chosen distribution no longer exists or was renamed. | Choose another in Settings, then **Retry**. |
| `Could not start the solver: <message>` / `Click Retry once that is fixed.` | The process could not be created. | Read the message; **Retry**. |
| `Could not start the solver: the run settings have no core count.` / `Enter a core count from 1 to 256 in "Core count", then click Retry.` | The core-count field is empty or invalid. | Enter a whole number from 1 to 256. |
| `Could not start the solver: the chosen OpenFOAM installation is missing from WSL2 distribution '<d>' (no <bashrc>).` | The installation was removed. | Choose another in Settings. |
| `Could not start the solver: <program> was not found in the OpenFOAM installation in WSL2 distribution '<d>'.` | An incomplete installation. | Reinstall it, or choose another. |
| `The solver process stopped unexpectedly: WSL2 distribution became unreachable.` / `Open Settings > OpenFOAM to check the distribution.` | WSL was shut down or crashed. | Check WSL, then **Retry**. |
| `The solver process stopped unexpectedly: <program> exited with code <n>.` / `Click this run's row in Run History to open its solver log and see why, then click Retry.` | The solver crashed or diverged, or a dictionary was wrong. | Open the log (below), find the first `FOAM FATAL` message, fix the cause. |
| `The solver process stopped unexpectedly: the next stage could not start (<message>)` / `Click Retry to run the case again.` | A later stage of a parallel run could not start. | Read the message; **Retry**. |
| `A run is already in progress.` / `Stop the current run, then click Re-run.` | You clicked **Re-run** on a history row while a run was going. | Stop it first. |
| `The solver log could not be written (<error>).` | The case folder is not writable. | Fix the folder. |
| `The run history could not be saved: <error>.` | The `<name>.runs.json` file is not writable. | Check the project folder. |
| `The Run History could not be read: <problem>.` | The file is damaged. | Close other programs using the project folder, open the tab again. |

: Messages and what to do. {#tbl:23-7-messages-and-what-to-do}

Clicking **Retry** clears the banner and starts the case again. On refusals that offer **Open Settings** nothing starts.

## Run History

At the bottom of the screen the **Run History** table lists every run of the project, from interactive runs and from headless sweeps.

| Column | Content |
|---|---|
| **Run ID** | A name such as `run-1-12345`. Click it to open that run's solver log in the Windows text viewer. |
| **Started** | UTC start time. |
| **Status** | `Running`, `Converged`, `Finished (not converged)`, `Failed` or `Stopped`. |
| **Source** | `Interactive`, or `Headless` (hover shows `Sweep: <script name>`). |
| (button) | **Lock** or **Unlock**. |
| (button) | **Re-run**. |
| (button) | **Delete**. |

: Run History. {#tbl:23-8-run-history}

With no runs the table reads `No runs recorded yet.`

- **Lock** protects a run. A locked run refuses **Re-run** and **Delete** with `this run is locked` and `Click Unlock on <id>'s row to re-run it.` (or `delete`). **Unlock** removes the protection.
- **Re-run** starts a new run of the case that is in the case folder now. It does not restore the settings of the old row. It is refused while a run is in progress.
- **Delete** opens **Delete run?** with `Delete <id> from the Run History? This cannot be undone.` and **Cancel** (the default) and **Delete run**. It removes the row from the history. It does not delete the case files or the log.

The run records are stored in `<project>.runs.json` in the project folder. Runs started from a headless script (Chapter 26) appear after you reopen the tab.

## Tips

- Turn on **Monitor forces and moments** when you want the run to stop by itself. Without force data the monitored-quantity rule cannot work.
- Use a window of 50 to 100 iterations for a first guess, and a tolerance of 0.1 to 1 percent.
- A rising residual is not always failure. Look at the whole curve and at the force plot.
- If the residual plot stays empty while the status says `Running`, read the notice above it. It states when the solver's output could not be read.
- Parallel runs: more cores help only above a few tens of thousands of cells per core.
- Click a Run ID to read the log. It is the first thing to read after a failure.

## Common mistakes

- Pressing **Run** twice. The second press does nothing while a run is going.
- Expecting **Re-run** to repeat an old configuration.
- Clicking **Solver is gone** without checking.
- Deleting a run and expecting its case files to disappear.
