---
title: "S-06 History & Trust"
---

# S-06 History & Trust {#sec:s06}

The **History & Trust** tab (page heading `History & Trust`) is the audit trail of the project. It lists every recorded change, lets you suppress a Case Setup change and rebuild the case without it, runs a mesh-convergence study, and shows a credibility record for each run.

It has three regions, top to bottom: the change history, the **Mesh Convergence / GCI Study** and the **Credibility Record**.

::: note
**Rollback is engine-only in this release.** The libraries behind "Roll back to here" and "Undo rollback" exist (@sec:s06-rollback), but the screen has no such buttons. This chapter describes what you can do today. Rollback appears only in a section marked Planned and never in a procedure.
:::

## Purpose

- Show what changed, from what, to what and when.
- Remove the effect of an earlier Case Setup edit without undoing later ones.
- Quantify discretisation error with a three-mesh study.
- Record how far a run can be trusted, and attach that record to the report.

## The change history

The tab re-reads the history file every time you open it. The history is stored in `<project>.history.jsonl` (Chapter 53).

### States

| State | What you see |
|---|---|
| **Loading** | `Loading change history…`. It resolves within the same frame. |
| **Empty** | `No changes recorded yet for this case.` |
| **Error** | `Could not load the change history: the history log could not be read (<detail>).` / `Open the project folder to check for a lock file.` with **Retry**. |
| **Populated** | `N changes recorded` and the table. |

![The Empty state.](img/screens/s06-history-empty-dark.png){#fig:s06-empty width=90%}

![The Populated state with the change table.](img/screens/s06-history-populated-dark.png){#fig:s06-populated width=90%}

### The table

| Column | Content |
|---|---|
| **#** | The ordinal of the entry, from 1. Suppression and restoration entries take ordinals too. |
| **Field** | What changed, for example `Inlet velocity (m/s)` or `Patch role (wing)`. |
| **Old → New** | The value before and after. A missing value shows a dash. |
| **Time (UTC)** | When it was recorded. Hover shows the full timestamp. |
| **Actions** | **Suppress this change** or **Restore this change**; the label `Suppressed`; `—` or `Not suppressible yet`. |

The history records these kinds of event:

| Source | Example |
|---|---|
| Case Setup field edits | `Inlet velocity (m/s)`, `Patch role (wing)`, `Turbulence model` (Chapter 22). |
| Project edits | Geometry, patch, domain, refinement box, material point, mesh setting and core-count edits. |
| Mesh runs | The resolution the run used (Chapter 21). |
| Gate overrides | `Mesh quality gate overridden`, with your justification. |
| Suppression and restoration records | Created by the actions below. |

Entries are never rewritten or deleted. A suppression adds a new entry.

### What can be suppressed

Only Case Setup field edits can be suppressed in this release. Other rows show `—` (mesh runs, overrides, and records) or `Not suppressible yet` (geometry, patch, domain, refinement-box, material-point, mesh-setting and core-count edits). A line under the table says: `Entries marked "—" or "Not suppressible yet" cannot be suppressed: only Case Setup values can be, because the case is rebuilt from them. Rolling back geometry and mesh-setting edits is not available yet.`

### Procedure: suppress a change

1. Open **History & Trust**.
2. In the row of the change, click **Suppress this change**.
3. In the dialog **Suppress change #N?** read: `This rebuilds the case as if change #N (<field: old → new>) had never been made. The suppression is recorded as a new change-history entry; "Restore this change" on its row brings it back.`
4. Click **Suppress**. **Cancel** is the default button, and Escape cancels.

**Expected result.** A report appears above the table, titled `Change #N suppressed — case rebuilt`. It lists `Fields changed as a result:` in a two-column table (**Field**, **Before → After**), or `No field changed as a result.` The row now shows `Suppressed` and the button **Restore this change**. A new row records the suppression.

The report then says what happened to the case:

| Text | Meaning |
|---|---|
| `Case Setup now holds the rebuilt values.` | The wizard values changed. The case files were not yet written, or Solve is still needed. |
| `The case dictionaries were rewritten with the rebuilt values.` | The case had been solved, and its files were rewritten. |
| `The rebuilt case is not valid yet: <problem>` / `Open Case Setup to fix it, then click Solve to write the case.` | The values no longer validate, for example because a role is now missing. |
| `Could not suppress change #N: the case cannot take the rebuilt values (<problem>).` | The suppression was not applied. |

### Dependencies

A value change can depend on an earlier change. An inlet-velocity edit depends on the change that gave a patch the Inlet or Freestream role. If you try to suppress the role change, the dialog is titled `Change #X depends on change #N` and says that change #X applies to patch "<p>", whose role was set by change #N. Click **Resolve and Suppress** to clear the dependency and suppress change #N, or **Cancel**. Each dependent change is named in the dialog and in the result.

### Procedure: restore a change

1. In the row marked `Suppressed`, click **Restore this change**.

**Expected result.** The case is rebuilt with the change in place, a restoration entry is added, and the report reads `Change #N restored — case rebuilt`.

::: warning
A suppression rewrites Case Setup values and, if the case had been solved, the case dictionaries. Results of runs already made do not change, and they no longer match the case. Run again after a suppression.
:::

## Mesh Convergence / GCI Study

This region answers: how much does the result change when the mesh gets finer? It meshes and solves the case on three meshes, computes the Grid Convergence Index (GCI), and gives a pass or fail against a tolerance you set.

### Method

With three meshes of cell counts $N_1 > N_2 > N_3$, the representative cell sizes are $h_i = N_i^{-1/3}$ and the refinement ratios $r_{21} = h_2/h_1$ and $r_{32} = h_3/h_2$. The apparent order $p$ is found by fixed-point iteration, the extrapolated value $\phi_\text{ext}$ from the two finest meshes, and

$$\mathrm{GCI}_{21} = \frac{F_s\, e_{a,21}}{r_{21}^{\,p} - 1},\qquad F_s = 1.25,\qquad e_{a,21} = \left|\frac{\phi_1 - \phi_2}{\phi_1}\right|.$$

This follows Celik, Ghia, Roache et al. [@celik2008]. $\phi_i$ is the output quantity (Cd, Cl or Cm) on mesh $i$. The asymptotic-range check evaluates $\mathrm{GCI}_{32}/(r_{21}^{\,p}\,\mathrm{GCI}_{21})$, which passes when it lies within 0.10 of 1. The verdict passes when $\mathrm{GCI}_{21}$ is at most the tolerance.

### States

Before a study: `No convergence study yet for this case.` and the button **New Convergence Study…**.

### Procedure: run a study

1. Click **New Convergence Study…**.
2. In the form **New Convergence Study** set:

   | Field | Default | Range | Meaning |
   |---|---|---|---|
   | **Refinement ratio** | `√2 (1.41)` | `√2 (1.41)` or `2.0` | Ratio between successive meshes. |
   | **Output quantities** | Cd on | Cd, Cl, Cm | The quantities the study evaluates. |
   | **GCI tolerance (%)** | 3 | greater than 0 and at most 100 | The pass threshold. |

3. Click **Start study** (or **Cancel**).

**Expected result.** `Preparing meshes — copying the case for the three-mesh study…`, then `Running convergence study — mesh N of 3: <stage>`. A table lists each mesh with **Mesh**, **Cells** and **Status**: `Queued`, `Meshing`, `Solving`, `Done` or `Failed — <why>`. **Cancel study** stops it. The study uses the installation chosen in Settings and the core count of the Mesh screen. It works on copies of the case, in a folder named `convergence-study-<id>` (Chapter 53).

When it ends, each quantity gets a line:

`GCI = X% · p = Y · Asymptotic range: Pass/Fail (ratio R, band ±10%) · Verdict: Pass/Fail (tolerance T%)`

A study refuses to compute and says why when two meshes give the same value, a value is zero, or the order iteration does not converge.

::: warning
A study meshes and solves three times. On a fine base mesh it can take hours and large disk space. Start from the coarsest mesh that is still meaningful.
:::

## Credibility Record

The card **Credibility Record** summarises how far a run can be trusted. Click **View Credibility Record** (and **Hide Credibility Record**) to show or hide it. With no run, it says `No runs yet — run the solver to create a credibility record.`

The list **Run** picks the run. The record has four items.

| Item | Done when |
|---|---|
| **Mesh convergence (GCI)** | A completed convergence study exists for this case. |
| **Iterative convergence** | The run ended `Converged`. |
| **Code verification basis** | The case matches a reference in the library below. |
| **Validation basis** | Measured data is attached. In this release nothing can be attached, so it is `Not Done`. |

An item that is missing reads `Not Done — <reason>`, for example `Not Done — no completed convergence study for this case`.

The reference library lists benchmark cases with their data source and tolerance: `roache-gci`, `flat-plate-forces`, `flat-plate-yplus`, `pipe-wedge` and `flat-plate-mach6`.

**Attach to Report** adds the record to the Post-Processing report (toast: `Credibility record attached to the report.`). The record is stored in `<project>.credibility.json`.

::: note
A completed record states what was done. It does not certify that the solution is correct.
:::

## Planned: rollback and snapshots {#sec:s06-rollback}

**New in this release (engine only).** Epic czhzI0d added the engine for rolling the whole project back to any recorded change. Its pieces are present in the libraries:

- a snapshot of the project state after every recorded change, kept in `<project>.snapshots/` with large files stored once by content hash;
- a rollback that appends a `rollback` entry (intended text `Rolled back to change #N`) and a `rollback_undo` entry to undo it, without rewriting older entries;
- per-row text `Can be suppressed` or `Cannot be suppressed: <reason>`, and dependencies between changes of every kind;
- a rule that a suppression or rollback is refused while a mesh or solver job runs, with `<job> is running. Stop it on Run & Monitoring (S-04) — or wait for it to finish — then try again.`

**Not available.** The History & Trust screen of this release does not call this engine. There are no buttons **Roll back to here** or **Undo rollback**, no `Rolled back` label and no snapshot counter, and the application takes no snapshots. Do not look for them. Chapter 53 documents the file layout, and Chapter 54 the status.

## Messages

| Message | Cause | What to do |
|---|---|---|
| `Could not load the change history: the history log could not be read (<detail>).` | A damaged line or a locked file. | Check the project folder for a lock file; click **Retry**. |
| `Project saves are held (change history unwritable)` | The history file cannot be written. | Fix the folder, or click **Save project anyway** (Chapter 26). |
| `Change history is behind the saved project` | Edits exist in the project that the history lacks. | Review, then **Hide for now** or **Discard the record…**. |
| `Could not record the override in the change history: <reason>.` | History not writable at override time. | Fix the folder, retry. |

## Tips

- Suppress to ask "what if this edit had not been made", then run again to see the effect.
- Use the mesh-convergence study on the final configuration, not on a first guess.
- Attach the credibility record to every report you share.

## Common mistakes

- Expecting a suppression to change an earlier run.
- Reading a Pass verdict as proof. It states the discretisation error estimate only.
- Running a study with a mesh so coarse that the three meshes are not in the asymptotic range.
