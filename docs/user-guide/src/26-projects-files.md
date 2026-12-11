---
title: "Projects, files and headless runs"
---

# Projects, files and headless runs {#sec:projects}

A StokesFOAM project is a set of files that share one name and live in one folder, normally in your Documents folder. This chapter lists the files, explains recovery and locks, and documents the command line.

## Project files

For a project named `wing`, the folder holds:

| File | Purpose |
|---|---|
| `wing.stokesfoam.json` | The project: geometry reference, patches, domain, mesh settings, Case Setup values. |
| `wing.stokesfoam.lock` | Marks the project as open in one instance. |
| `wing.stokesfoam.recovery-a.json`, `…recovery-b.json` | Two alternating recovery copies written by autosave. |
| `wing.history.jsonl` | The change history, one JSON object per line (Chapter 53). |
| `wing.history-behind.json` | Present when the history lags the project (see below). |
| `wing.runs.json` | The run records shown on Run & Monitor. |
| `wing.convergence.json` | Mesh-convergence study results. |
| `wing.credibility.json` | The credibility record. |
| `wing.snapshots/` | Snapshot store used by Undo (Chapter 53). |

: Files of a project. {#tbl:projects-files}

::: note
The exact file-name stems follow the project name. Chapter 53 gives the contents of each file.
:::

### The OpenFOAM case folder

The OpenFOAM case is not stored beside the project. It is written to `%TEMP%\stokesfoam-case`. The mesh log is `mesh-run.log` and each run writes `<run-id>.log` (for example `run-3-4120.log`). Windows can clear the temporary folder.

::: warning
Do not keep anything you need in `%TEMP%\stokesfoam-case`. A new Solve rewrites the case files, and a disk cleanup removes the mesh and results. Export what you need (**File > Export Report…**) before cleaning up. Chapter 54 lists this as a known limitation.
:::

## Creating, opening and closing

1. Choose **File > Open Project…** (Ctrl+O) and pick a `.stokesfoam.json` file, or start a new project from the Geometry screen (Chapter 20).
2. A new project is written to your Documents folder without a prompt.

**Expected result.** The window title becomes `StokesFOAM — <heading>` and the Geometry screen shows the project.

**File > Close** closes the window. **File > Quit** exits. There is no Save command and no "saved" indicator. The app saves after each edit and on the autosave interval (Chapter 27).

## Locks

While a project is open, the app holds a lock file. A second instance cannot open the same project. If the app ended abnormally the lock stays behind. Opening then shows a dialog, and you can confirm that no other instance has the project. Remove a stale lock only after checking Task Manager.

## Recovery

The app writes the two recovery copies alternately, so one is always intact. On open, if the project file is damaged and a recovery copy is newer, the dialog **Recover Project?** is shown. Escape selects Recover, the safe default. **Repair** rebuilds the project from the history and cannot be undone, as its dialog says.

### History held back

If the history file cannot be written, the app shows `Project saves are held (change history unwritable)` and holds saves, so the project and history cannot drift apart. Fix the folder permissions, or click **Save project anyway**. If the project holds edits the history lacks, `Change history is behind the saved project` appears, with **Hide for now** and **Discard the record…**.

## Export

**File > Export Report…** (Ctrl+E) writes a text report from the Post-Processing screen (Chapter 24). The default file name is `<project>-report.txt`. If there is nothing to export you see a banner starting `Nothing to export yet…`.

## Headless and command-line runs {#sec:headless}

`stokesfoam` also runs without a window to execute a sweep of cases. Print usage with `stokesfoam --help` and the version with `stokesfoam --version` (`stokesfoam v0.1.0`).

| Invocation | Meaning |
|---|---|
| `stokesfoam --headless <SCRIPT>` | Run the sweep in `SCRIPT` without a window. |
| `stokesfoam run-script <FILE> [--headless] [--openfoam D:V]` | Same, with the script as a positional argument. |
| `--openfoam <D:V>` | Choose the installation, for example `Ubuntu:11` (`<distribution>:<version>`). Needs `--headless`. |
| `--app-data <DIR>` | GUI only: use `DIR` instead of `%APPDATA%\StokesFOAM`. |

: Command-line options. {#tbl:cli-options}

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. |
| 1 | An operational failure, for example no OpenFOAM installation was found. |
| 2 | An invalid invocation or an invalid script. |

: Exit codes. {#tbl:exit-codes}

### Sweep script format

The script is TOML. Unknown keys are rejected.

```toml
project = "wing.stokesfoam.json"
base_case = "C:/Users/me/Documents/wing-case"
concurrency = 2
case_timeout_minutes = 120

[[combinations]]
end_time = 500
delta_t = 1
write_interval = 50
kinematic_viscosity = 1.5e-5
```

| Key | Required | Meaning |
|---|---|---|
| `project` | yes | The project to record runs in. |
| `base_case` | yes | The case to copy for each combination. |
| `concurrency` | yes | Cases run at once; at least 1. |
| `case_timeout_minutes` | no | Per-case time limit. |
| `[[combinations]]` | yes | One table per case. |

: Sweep script keys. {#tbl:sweep-keys}

Each combination may set only `end_time`, `delta_t`, `write_interval` and `kinematic_viscosity`.

Variants are written to `<sweep-stem>-variants/case-NNNN/` with `sweep_params.json`, `mesh.log` and `run.log`. Each run is recorded in `<project>.runs.json` with a source of `Headless(<script>)`. Standard output has one line per case, `<case>: completed` or `<case>: failed`. Progress goes to standard error.

Press Ctrl+C once to stop gracefully. A second Ctrl+C quits at once.

### Errors

| Message | Exit |
|---|---|
| `Error: unknown option '--bogus'.` and `Try 'stokesfoam --help' for usage.` | 2 |
| `Error: sweep file not found. Check the path and try again.` | 2 |
| `Error: sweep file is invalid: concurrency must be at least 1. Set concurrency to 1 or more and try again.` | 2 |
| `…combination 1 sets unknown parameter 'mach'. Use only end_time, delta_t, write_interval, kinematic_viscosity, then try again.` | 2 |
| `Error: missing required argument <FILE>.` | 2 |
| `Error: WSL is not installed on this computer, so no OpenFOAM installation can be found. Install WSL2 with OpenFOAM v2406 or OpenFOAM 11 in a distribution, then run again.` | 1 |

: Command-line errors. {#tbl:cli-errors}

::: note
Run from a Windows terminal, not from inside WSL. The application is a Windows program and starts OpenFOAM through WSL itself. The command `stokesfoam check <path>` that appears in some developer notes does not exist.
:::
