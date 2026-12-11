---
title: "Recipes: Index"
---

# Recipes: Index

`PART IV · RECIPES AND WORKED EXAMPLES`

Part IV has two kinds of chapter. The **recipes** (chapter 31) are short: one task, one page at most, in four parts, Goal, Steps, Check and Why it works. The **worked examples** (chapters 32 to 37) are long: a complete study from problem statement to credibility record, with every hand calculation shown.

::: note
**How to read the tags.** `AVAILABLE` means the feature exists in the application as built. `PLANNED` means a requirement exists, the feature does not, and the recipe gives the workaround with its cost. `VERIFIED` marks a number from a repository verification document or test, `ARITHMETIC` a number computed in the text with the steps shown, and `ILLUSTRATIVE` a value chosen for the example. Units are SI, with US customary in parentheses for key quantities.
:::

## Recipes

| # | Task | Screen | Status |
|---|---|---|---|
| 1 | Import an STL and set its unit | Geometry | `AVAILABLE` (no scaling; `PLANNED` GEO-05) |
| 2 | Close open edges | Geometry | `AVAILABLE` |
| 3 | Name a patch | Geometry | `AVAILABLE` (by feature angle `PLANNED`, GEO-09) |
| 4 | Set the domain from chord multiples | Geometry | `AVAILABLE` |
| 5 | Add a refinement box, sphere or cylinder | Geometry, Mesh | `AVAILABLE` |
| 6 | Add distance shells around a surface | Mesh | `AVAILABLE` |
| 7 | Add boundary layers | Mesh | `AVAILABLE` |
| 8 | Change the base cell size and estimate the cells | Mesh | `AVAILABLE` (estimate by hand) |
| 9 | Plan the first layer from a target y-plus | Mesh | `AVAILABLE` |
| 10 | Read the mesh-quality table | Mesh | `AVAILABLE` |
| 11 | Fix a skewness failure | Mesh | `AVAILABLE` (suggested fix covers non-orthogonality only) |
| 12 | Override the quality gate with a justification | Mesh | `AVAILABLE` |
| 13 | Set the inlet from a Reynolds or Mach number | Case Setup | `AVAILABLE` |
| 14 | Set the turbulence at the inlet | Case Setup | `AVAILABLE` |
| 15 | Set an angle of attack | Geometry, Case Setup | workaround; `PLANNED` (PHY-16, PHY-24, PHY-26) |
| 16 | Add force and moment monitors | Case Setup, Run & Monitor | `AVAILABLE` |
| 17 | Run on N cores | Mesh, Run & Monitor | `AVAILABLE` |
| 18 | Stop a run gracefully and resume | Run & Monitor | `AVAILABLE` |
| 19 | Export a case and run it from a WSL terminal | files | workaround; no Export command |
| 20 | Run a headless sweep | command line | `AVAILABLE` (four parameters) |
| 21 | Sweep over angle of attack | command line | workaround; `PLANNED` |
| 22 | Suppress a change | History & Trust | `AVAILABLE` for Case Setup edits; other kinds `PLANNED` |
| 23 | Roll back to change #N and undo | History & Trust | `PLANNED` (epic czhzI0d) |
| 24 | Attach the credibility record to a report | History & Trust, Post-Processing | `AVAILABLE` |
| 25 | Recover after a crash | startup | `AVAILABLE` |

: Recipe index {#tbl:rec-index}

*Source: features checked against the screens' source and the requirements in `docs/requirements`.*

## Worked examples

| Chapter | Example | What it shows |
|---|---|---|
| 32 | Backward-facing step | Headless run of a tutorial case, convergence judgement, a three-mesh GCI by hand, credibility record |
| 33 | NACA 0012 wing | Domain in chords, y-plus planning, force coefficients, a polar built from per-angle cases |
| 34 | Finite circular cylinder | Bluff body, steady RANS limits, roadmap to a transient solve |
| 35 | Motorbike-style external flow | snappyHexMesh with zones and layers, parallel meshing and solving |
| 36 | Design iteration with history | Suppression, dependency dialogs, rollback, out-of-date mesh |
| 37 | Reproducible study run headless | Sweep file, exit codes, wrapper script, reproducibility |

: Worked examples {#tbl:rec-examples}

## What no recipe can do

Some tasks readers expect are not in the application. The recipes say so and give the nearest workaround rather than describing a feature that does not exist. The list of gaps these chapters rely on:

- no scale, rotate or mirror of an imported surface (GEO-05);
- no STEP import (the file filter lists it; import is refused with "Could not import this file: unsupported format. Choose an STL file.");
- no selection of patches by feature angle (GEO-09);
- no 2D or `empty` patches, no ground plane, no channel walls;
- steady incompressible RANS only (kEpsilon, kOmegaSST); no transient or laminar solver;
- no angle-of-attack or side-slip input: the flow is along +X;
- sweeps vary only `end_time`, `delta_t`, `write_interval` and `kinematic_viscosity`;
- no on-screen cell-count estimate before meshing;
- no Export Case command; the case folder is `%TEMP%\stokesfoam-case`;
- rollback and suppression of geometry, patch, domain and mesh edits are specified and not yet on the screen.
