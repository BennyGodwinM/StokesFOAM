---
title: "Projects, files and headless runs"
---

# Projects, files and headless runs {#sec:projects}

A StokesFOAM project is a set of files that share one name and live in one folder, normally in your Documents folder. This chapter lists the files, explains recovery and locks, and documents the command line.

## Project files

For a project named `wing`, the project folder holds the files in @tbl:projects-files. Every file name starts with the project name.

| File | Purpose |
|---|---|
| `wing.stokesfoam.json` | The project file. Created with the project and later overwritten by each save with the full project state. |
| `wing.stokesfoam.json.lock` | The lock. Present while the project is open. |
| `wing.recovery-a.json`, `wing.recovery-b.json` | Two autosave copies, written alternately. |
| `wing.history.jsonl` | The change history, one JSON object per line (Chapter 53). |
| `wing.history-behind.json` | A marker, present only when the history lacks edits the project holds. |
| `wing.runs.json` | The Run History table of Run & Monitor. |
| `wing.convergence.json` | Mesh-convergence study results. |
| `wing.credibility.json` | The credibility bases chosen per run. |
| `wing.snapshots/` | A snapshot of the case after each recorded change, for roll-back and suppression (Chapter 53). |
| `wing.rollback-journal.json` | Present only during a roll-back or suppression that has not finished. |

: Files of a project. {#tbl:projects-files}

The exact contents of each file are in Chapter 53.

### The OpenFOAM case folder

The OpenFOAM case is not stored beside the project. Meshing, Case Setup and runs use the folder `stokesfoam-case` inside the Windows temporary folder (`%TEMP%\stokesfoam-case`). The mesh log is `mesh-run.log` and each run writes `<run-id>.log` (for example `run-3-4120.log`). Convergence studies write `convergence-study-<id>` folders beside it.

::: warning
Do not keep anything you need in `%TEMP%\stokesfoam-case`. Solve rewrites the case files, and a disk cleanup removes the mesh and results. Export what you need (**File > Export Report…**) before cleaning up. Chapter 54 lists this as a known limitation. The project itself rebuilds the case from its saved state.
:::

## Creating, opening and closing

### Procedure: create a project

1. On the Geometry screen, click **New Project**.
2. In the dialog, enter a **Project name** and choose **Units** (mm, m or in; the default comes from Settings > General).
3. Click **Create**.

**Expected result.** The project file `<name>.stokesfoam.json` is written to your Documents folder. The dialog does not ask for a folder.

A name may not contain `\ / : * ? " < > |` and may not end with a period. An empty name gives `Enter a project name.` A name already used in the folder is refused and the existing file is left untouched. If files of an earlier project of that name remain, Create stops, lists them, and the button **Clear leftovers…** removes them. A lock held by a live window is never removed.

### Procedure: open a project

1. Choose **File > Open Project…** (Ctrl+O).
2. Pick a `.stokesfoam.json` file.

**Expected result.** The project loads and the window shows it. A file that is not a project gives `Could not open this file: it is not a StokesFOAM project file.` An invalid project gives `Could not open project '<name>': the file is invalid — <problem>.` An unreadable one gives `Could not open project '<name>': its project file could not be read (<detail>).`

**File > Close** closes the window. **File > Quit** exits. There is no Save command and no "saved" indicator. The app saves after each edit and on the autosave interval (Chapter 27). On the next start the app reopens the last project.

## Locks and single instances

While a project is open, the app holds an operating-system lock on `<name>.stokesfoam.json.lock`. The lock is released when the process ends, however it ends. A lock file that nobody holds is therefore a sign that the last session did not exit cleanly.

| Situation | What you see |
|---|---|
| Another window has the project | `Could not open project '<name>': it is open in another StokesFOAM window …` / `Close it in that window, or open a different project. Nothing was …` |
| Opened while another window holds it | `This project is open in another StokesFOAM window: <detail>. Changes made in both windows would overwrite each other.` / `Close the project in one of the windows.` |
| The lock file cannot be written | `Crash protection is off for this project: its lock file could not be written (<detail>).` / `Check the project folder is writable, then reopen the project.` |

: Lock messages. {#tbl:projects-locks}

A second launch of the application focuses the existing window instead of opening a second one.

## Recovery

The app writes two recovery copies alternately, so one is intact if a crash interrupts a write. If the last session ended without a clean exit, the next start shows the dialog **Recover Project?** with the buttons **Recover** and **Discard**. Escape selects the safe default (Recover).

| Choice | Result |
|---|---|
| **Recover** | The newest readable copy among the two recovery files and the project file is applied. A banner names what could not be recovered, and says `Review the recovered project and redo any changes made after that time.` |
| **Discard** | The recovery copies are ignored and the stale lock is cleared. |

: Recovery. {#tbl:26-1-recovery}

If nothing can be read, the banner says `Nothing could be recovered.` (or `Nothing could be recovered: the newest save was rejected — <problem>.`) and offers **File > Open Project…** or a new project.

### History held back

The history and the project are saved together. If the history file cannot be written, the app shows `Project saves are held (change history unwritable)` and holds saves, so the two cannot drift apart. Fix the folder permissions or free disk space, or click **Save project anyway**. If the project holds edits the history lacks, `Change history is behind the saved project` appears, with **Hide for now** and **Discard the record…**. The second asks `Discard this record?` and confirms with **Discard the record**.

Switching projects while the history cannot be written asks `Save anyway and switch?` with the button **Save anyway and switch**.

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
| `Error: missing required argument --headless <SCRIPT>.` (for `--openfoam` alone; exit code checked by running the program) | 2 |
| `Error: WSL is not installed on this computer, so no OpenFOAM installation can be found. Install WSL2 with OpenFOAM v2406 or OpenFOAM 11 in a distribution, then run again.` | 1 |

: Command-line errors. {#tbl:cli-errors}

::: note
Run from a Windows terminal, not from inside WSL. The application is a Windows program and starts OpenFOAM through WSL itself. The command `stokesfoam check <path>` that appears in some developer notes does not exist.
:::
