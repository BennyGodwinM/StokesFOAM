---
title: "S-02 Mesh"
---

# S-02 Mesh {#sec:s02}

The **Mesh** tab (page heading `Mesh`) turns the surface and domain from the Geometry screen into a volume mesh with OpenFOAM's `blockMesh` and `snappyHexMesh`, checks the result with `checkMesh`, and decides whether Case Setup may open.

## Purpose

- Choose how fine the mesh is: base cell size, surface refinement levels, optional refinement shells and zones.
- Choose how many cores to mesh on (the same count is used later by the solver).
- Choose the boundary-layer settings for wall patches.
- Run the mesher and see which stage is running.
- Read a quality report: the Mesh Check table, the Layer Coverage table, and a Suggested Fix when one applies.
- Pass the quality gate, or override it with a recorded justification, to unlock **Case Setup**.

## What happens when you click Mesh

StokesFOAM writes an OpenFOAM case from your geometry and settings, then runs five stages in your WSL2 distribution and reads the output.

| Stage | Program | What it does |
|---|---|---|
| 1 | `blockMesh` | Builds the background mesh over the domain from the base cell size. |
| 2 | `decomposePar` | Splits the case for parallel meshing (skipped when the core count is 1). |
| 3 | `snappyHexMesh` | Refines around the surface, removes cells inside the body, snaps to the surface, adds boundary layers. In parallel it runs through `mpirun`. |
| 4 | reconstruct | Merges the per-processor mesh back into one mesh: `reconstructParMesh -constant` on OpenFOAM v2406, `reconstructPar -constant` on OpenFOAM 11. Skipped for a core count of 1. |
| 5 | `checkMesh` | Measures the quality (`-allGeometry`). |

: What happens when you click Mesh. {#tbl:21-1-what-happens-when-you-click-me}

A core count of 1 meshes serially: `blockMesh`, `snappyHexMesh`, `checkMesh`.

::: warning
Meshing deletes the previous mesh first: `constant/polyMesh` and the `processor<N>` folders of the case folder are removed before `blockMesh` runs. Any hand edit of those is lost. The Case Setup files (`controlDict`, `fvSchemes`, `fvSolution` and the fields) are replaced by the meshing versions, which is why Case Setup, and then Run & Monitor, lock again after a re-mesh until you click **Solve** a second time.
:::

::: note
In version 0.1.0 the case is written to the fixed folder `%TEMP%\stokesfoam-case`, not beside the project file. See Chapter 26.
:::

## Anatomy

![The Mesh screen in the populated state: the summary strip (cells, quality, gate, Re-mesh) above the viewport. The Mesh Check table and the settings are further down the screen.](img/screens/s02-mesh-populated-dark.png){#fig:s02-populated width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

From top to bottom, the screen contains:

1. A banner, when something stops you from meshing (see "Messages").
2. In the **Populated** state only: the 3D viewport and the hint `Click a failed check below to highlight its cells above.`
3. The state-dependent area: the **Mesh** button (Empty), progress (Loading), a banner with **View log** and **Re-mesh** (Error), or the Mesh Check table, Layer Coverage, Suggested Fix and the gate controls (Populated).
4. **Parallel core count**.
5. **Mesh resolution**: base cell size, surface refinement, refinement shells, refinement zones.
6. **Boundary layers (every wall patch)**.
7. The **y-plus calculator**.

The settings in items 4 to 7 stay visible and editable in every state except Loading.

## The four states (and the gate state)

| State | What you see | Next step |
|---|---|---|
| **Empty** | `No mesh generated yet.` and **Mesh**. | Check the settings, click **Mesh**. |
| **Loading** | `Generating mesh…` with a spinner and `Running <program>`. After 10 seconds a **Cancel** button appears. | Wait, or cancel. |
| **Error** | A banner such as `Mesh generation failed: snappyHexMesh exited with an error.` / `See the log for the failing stage.` with **View log**, plus a **Re-mesh** button. | Read the log, fix the cause, click **Re-mesh**. |
| **Populated** | The viewport, the Mesh Check table, Layer Coverage and the gate. A **Re-mesh** button sits above the settings. | Read the table. Pass, override or re-mesh. |

: The four states (and the gate state). {#tbl:21-2-the-four-states-and-the-gate-s}

![Mesh generation is running.](img/screens/s02-mesh-loading-dark.png){#fig:s02-loading width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![A failed mesh run with the View log and Re-mesh actions.](img/screens/s02-mesh-error-dark.png){#fig:s02-error width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

The screenshot @fig:s02-empty shows the Empty state, and @fig:s02-gate shows the Populated state when a check fails.

![The Empty state, before the first mesh.](img/screens/s02-mesh-empty-dark.png){#fig:s02-empty width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![A mesh that failed the quality gate and offers Override….](img/screens/s02-mesh-gate-failed-dark.png){#fig:s02-gate width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

Scroll down to read the Mesh Check table (@fig:s02-checks).

![The same mesh scrolled to its Mesh Check table: two failed checks, the advisory rows, and Override… beside the locked gate.](img/screens/s02-mesh-quality-checks-dark.png){#fig:s02-checks width=90% fig-alt="The Mesh checks table with columns Check, Value, Limit and Status: Non-orthogonality and Skewness fail, the other checks pass, Cell determinant shows Advisory, not a failure. Below it the advisory note, the line Case Setup is locked: a check failed, the Override… button and the Layer Coverage table."}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

## Procedure: generate a mesh

1. Make sure the Geometry screen has an imported surface, at least one named patch, a valid domain and a material point in the air (Chapter 20).
2. Make sure an OpenFOAM installation is chosen (Chapter 2).
3. Open the **Mesh** tab and read the settings. Change what you need (see the field reference below). Every value shown with `Derived from the geometry (default)` was computed from your geometry; it is used as shown.
4. Click **Mesh** (or **Re-mesh**).

**Expected result.** The screen switches to Loading and shows the stages as they run: `Running blockMesh`, `Running decomposePar`, `Running snappyHexMesh`, then the reconstruct stage, then `Running checkMesh`. When checkMesh ends the screen switches to Populated (or Error if a stage failed). The viewport shows the mesh. The tab list now tells you whether Case Setup is unlocked.

**How you know it worked.** The Mesh Check table is filled in, **Named patches** passes, and the text `Case Setup is unlocked.` appears below the Suggested Fix area.

### Cancelling

After ten seconds a **Cancel** button appears. Clicking it asks the mesher to stop; the screen shows `Stopping the mesher…` with a spinner and a **Kill now** button that ends the mesher and everything it started at once. A cancelled run returns to the Empty state and records no mesh.

## Why Mesh refuses to start

Before any program starts, StokesFOAM checks the input. Each refusal is shown as a banner in the screen's Error state, with an **OK** or **Open Settings** button. Nothing has been started or deleted. Clicking **OK** returns to the Empty state; a refusal about OpenFOAM clears itself once a usable installation is chosen.

| Message | Cause | Fix |
|---|---|---|
| `No OpenFOAM installation is chosen.` / `Open Settings > OpenFOAM to choose one.` | No installation chosen. | **Open Settings**. |
| `No OpenFOAM installation was found in WSL2.` / `Open Settings > OpenFOAM to add one.` | None found. | Install OpenFOAM or use **Browse…**. |
| The chosen installation is missing | The chosen folder was deleted. | Choose another. |
| `StokesFOAM is still looking for OpenFOAM installations in WSL2.` | The startup search has not finished. | Wait a moment and click **Mesh** again. |
| `Cannot mesh: the material point is inside the geometry, so the wrong region would be meshed.` | See Chapter 20. | Move the material point. |
| `Cannot mesh: the material point is outside the domain.` | See Chapter 20. | Move the material point. |
| `Cannot mesh: <field problem>` / `Correct it under Domain & Refinement on the Geometry Workspace (S-01); the field is selected there. Then click Mesh.` | A domain or refinement-box value is invalid. StokesFOAM switches to the Geometry tab and selects the field. | Fix it there. The banner on the Mesh screen clears itself once every Geometry value is valid. |
| `Cannot mesh: patch '<p>' lies on or outside the domain boundary, so the mesh would ...` | The domain does not enclose the patch. | Enlarge **Upstream** or **Downstream (chords)**. |
| `Cannot mesh: the project has no folder, so the run could not be recorded in its ...` | No project is open. | Create or open a project. |
| `Cannot mesh: the project has no length unit...` | No project is open. | Create or open a project. |
| `Cannot mesh: the project has no core count.` | The core count field is empty or invalid. | Enter a core count. |
| `Cannot mesh: the refinement shells would make about N cells, above this case's limit of 50000000 cells. Use fewer or thinner shells, or a coarser base cell size.` | The shell settings would generate too many cells. | Reduce shells or enlarge the base cell. |
| A field message under a setting (see the tables below) | A value is invalid. | Correct it. |

: Why Mesh refuses to start. {#tbl:21-3-why-mesh-refuses-to-start}

## The Mesh Check table

After checkMesh, the table lists one row per check with four columns: **Check**, **Value**, **Limit**, **Status**. The value is shown exactly as checkMesh printed it.

| Check | Limit | Meaning |
|---|---|---|
| **Non-orthogonality** | max 70 | Maximum angle in degrees between the line joining two cell centres and the face normal. High values hurt the accuracy of diffusion terms. |
| **Skewness** | max 4 | How far the line between cell centres misses the face centre. |
| **Aspect ratio** | max 1000 | Ratio of the longest to the shortest cell dimension. |
| **Volume ratio** | min 0.01 | Smallest ratio of neighbouring cell volumes. |
| **Min volume** | > 0 | Smallest cell volume. Zero or negative means a broken cell. |
| **Other checkMesh checks** | 0 failed | The count of the other `checkMesh` failures (for example topological problems). |
| **Named patches** | every named patch has faces | StokesFOAM's own check: each patch you named on the Geometry screen has at least one face in the mesh. |

: The Mesh Check table. {#tbl:21-4-the-mesh-check-table}

Four more rows appear when `checkMesh -allGeometry` reports them. They are advisory:

| Advisory row | Threshold | Status text |
|---|---|---|
| **Face tets** | none | `Advisory, not a failure` or `Pass (advisory)` |
| **Cell determinant** | min 0.001 | same |
| **Concave cells** | none | same |
| **Interpolation weight** | min 0.05 | same |

: The Mesh Check table. {#tbl:21-5-the-mesh-check-table}

A note under the table explains: `Advisory rows (Face tets, Cell determinant, Concave cells, Interpolation weight) come from checkMesh -allGeometry checks that plain checkMesh does not run. They never fail the mesh; snappyHexMesh's refinement transitions always show concave cells. A low cell determinant or bad face tets can still slow or destabilise the solver.`

The quality gate passes when every non-advisory row passes. Advisory rows never block it.

### Highlighting failed cells

Click a row in the table to highlight its failed cells in the viewport above. The line `Highlighting N failed cells in the viewport.` confirms it. Click the row again to remove the highlight. If the cells cannot be located, a message under the table says why.

### A named patch with no faces

If the mesh does not resolve a surface you named, the **Named patches** row fails with the message `Patch '<p>' has 0 faces: the mesh does not resolve this surface. Reduce the base cell size or raise the refinement level for '<p>' on the Mesh Workspace (S-02), then mesh again.`

For this failure there is no override. The screen says `Case Setup stays locked until every named patch has faces in the mesh.` Lower **Base cell size** or raise the **Max level** of the patch, and click **Re-mesh**.

## Layer Coverage

Below the checks, **Layer Coverage** shows what `snappyHexMesh` reported for the boundary layers, one row per wall patch.

| Column | Meaning |
|---|---|
| **Patch** | The wall patch. |
| **Faces** | Number of boundary faces on that patch. |
| **Average layers** | The average number of layers actually added. |
| **Layer thickness (% of requested)** | The share of the requested layer thickness that was achieved, exactly as the log prints it. |

: Layer Coverage. {#tbl:21-6-layer-coverage}

If the log has no layer summary, the section reads `No layer-addition summary in the snappyHexMesh log — no boundary layers were reported.` A line `snappyHexMesh log: nProcs N` shows how many processes the run used.

Average layers below your request (for example 2.64 for a request of 3) are normal, especially near sharp edges. The percentage tells you how much of the requested thickness survived.

## Suggested Fix

One documented pattern produces a **Suggested Fix** card: the **Non-orthogonality** row failed, and at least half of the failing cells lie within one cell size of a sharp feature edge (an edge between triangles whose normals differ by more than 30 degrees, or an open edge). The card reads `Non-orthogonal cells are at a sharp feature: add a refinement level at sharp features (level N → N+1).`

Click **Apply and Re-mesh**. It raises the Max level of every surface region still below the new level by one, marks those levels as user values, and starts a new mesh run. If the card is not shown, the failure does not match the pattern, and you need to change the settings yourself. If the card shows only a message, it says why no fix could be offered.

## Gate, override, and Case Setup

Case Setup unlocks when:

- the latest run passes the gate, or
- you have recorded an override, and
- no named patch has 0 faces.

When the gate fails and an override is allowed, the button **Override…** appears.

### Procedure: override the gate

1. Click **Override…**.
2. In the dialog **Override mesh-quality gate?** read: `Solving on a mesh that failed checks may give an unreliable result. This override is recorded in the change history.`
3. Type a one-line reason in **Justification**.
4. Click **Override and Solve**, or **Cancel** (the default button; Escape also cancels).

**Expected result.** The dialog closes and the screen reads `Case Setup is unlocked.` The reason is recorded in the change history (Chapter 25) as the entry `Mesh quality gate overridden`, with your text as its justification.

| Message | Cause | Fix |
|---|---|---|
| `Enter a one-line justification before overriding.` | The field is empty. | Type a reason. |
| `Could not record the override in the change history: <reason>.` / `Check the project folder is writable, then click Override and Solve again.` | The history file could not be written. | Fix the folder, then try again. |
| `A named patch has 0 faces, so this mesh cannot be overridden. Re-mesh with a finer resolution.` | An override was attempted on an unresolved patch. | Re-mesh at a finer resolution. |

: Procedure: override the gate. {#tbl:21-7-procedure-override-the-gate}

::: warning
An override does not improve the mesh. It records that you chose to continue. Results on a mesh that failed non-orthogonality, skewness or volume checks can be wrong or the solver can diverge.
:::

## Parallel core count

| Field | Default | Range |
|---|---|---|
| **Parallel core count** | your machine's physical cores minus one (at least 1) | whole numbers from 1 to 256 |

: Parallel core count. {#tbl:21-8-parallel-core-count}

The count is shared by meshing and by the solver (it is the project's core count). If the machine's core count cannot be detected, the field is empty and shows `Could not detect this computer's physical core count (<error>). Enter a core count from 1 to 256.` A typed value that is not a whole number from 1 to 256 shows `Enter a whole number of cores from 1 to 256.` Mesh and Run are refused until the field holds a valid count.

## Mesh resolution

### Base cell size

| Field | Default | Range | Effect |
|---|---|---|---|
| **Base cell size (<unit>)** | the largest extent of the geometry's bounding box divided by 2 | greater than 0 | The edge of a background cell. Smaller means more cells everywhere. |

: Base cell size. {#tbl:21-9-base-cell-size}

The line `Achieved background cell size: X <unit> along X, Y <unit> along Y, Z <unit> along Z` shows the actual cell size. The number of background cells on each axis is the domain length divided by the base size, rounded up, so the achieved size is a little different on each axis. A base cell size so small that one axis needs more than 5000 cells is refused.

| Message | Cause | Fix |
|---|---|---|
| `Base cell size must be greater than 0. Enter a positive size.` | Empty, zero, negative or not a number. | Enter a positive size. |

: Base cell size. {#tbl:21-10-base-cell-size}

### Surface refinement

One row per surface region (each named patch with faces, plus the unnamed region if some faces were never named), with two fields, **Min level (<patch>)** and **Max level (<patch>)**. Each level halves the cell size on the surface (cell size = base ÷ 2^level).

The defaults aim for surface cells of about one tenth of the smallest extent of the region. The derived Max level is the smallest level at which base cell size ÷ 2^level is no larger than that target. **Min** is set equal to **Max**, because `snappyHexMesh` uses the Max level only at sharp features: a lower Min would leave flat faces coarser than the target. For the 1000 by 100 by 200 mm box in the quickstart, the defaults are a 500 mm base cell and levels 6 and 6, so surface cells are 7.8 mm.

| Message | Cause | Fix |
|---|---|---|
| `Refinement level for '<patch>' must be from 0 to 10. Enter a level from 0 to 10.` | The level is out of range. | Use 0 to 10. |
| `Min level for '<patch>' is above its Max level. Set a Min level of at most <max>.` | Min is greater than Max. | Lower Min or raise Max. |

: Surface refinement. {#tbl:21-11-surface-refinement}

Each level multiplies the number of surface cells by four and the volume cells near the surface by up to eight, so raise levels in steps.

The line **Near-surface refinement (added automatically so the surface levels are reached)** lists extra distance refinement that StokesFOAM adds so that the surface levels are actually reached, for example `level 5 within 15.625 mm`. It is shown, not hidden, and it is recorded in the change history.

### Refinement shells

Shells are optional layers of graded refinement around the surface.

| Field | Default | Range | Effect |
|---|---|---|---|
| **Use refinement shells** | off | on/off | Turns shells on. The text `Refinement shells: off` shows when they are off. |
| **Shell inner distance (<unit>)** | none | greater than 0 | Distance from the surface to the first shell. |
| **Growth ratio** | none | greater than 1 | Ratio between successive shell distances. |
| **Shell count** | none | 1 to 5 | Number of shells. Each shell is one refinement level lower than the one inside it. |

: Refinement shells. {#tbl:21-12-refinement-shells}

A line per shell reads like `Shell 1: within 100 mm (0.1 chord), level 4`. The chord shown is the geometry's X extent.

| Message | Cause |
|---|---|
| `Shell inner distance is empty. Enter a distance greater than 0.` | The field is empty. |
| `Shell inner distance must be greater than 0. Enter a positive distance.` | Zero, negative or not a number. |
| `Growth ratio is empty. Enter a ratio above 1.` and `Growth ratio must be greater than 1. Enter a ratio above 1.` | Missing, or 1 or less. |
| `Shell count is empty. Enter a count from 1 to 5.` and `Shell count must be from 1 to 5. Enter a count from 1 to 5.` | Missing, or out of range. |
| `Shell count N needs '<patch>' at a Max level of at least N, because each shell is one level lower. ...` | Not enough surface levels for that many shells. Lower the count or raise the Max level. |
| `Cannot mesh: the refinement shells would make about N cells, above this case's limit of 50000000 cells...` | Too many cells (limit 50,000,000). |

: Refinement shells. {#tbl:21-13-refinement-shells}

### Refinement zones

The list **Refinement zones** holds two kinds of rows.

- **Geometry box N (Box)** rows come from the Geometry screen's refinement boxes. Each shows its bounds and a **Level** field with default 2 (`Default: 2`).
- Zones you add. Click **Add Zone** and choose **Box**, **Sphere**, **Cylinder** or **Closed surface**. Each zone has rows of coordinates (**Min corner** and **Max corner** for a box, **Centre** for a sphere, **Axis start** and **Axis end** for a cylinder), each with **X**, **Y** and **Z** fields; the project unit is shown in a column to the right of the fields. Each zone also has a **Level** field and a **Remove** button. Spheres and cylinders also have a **Radius**. A closed surface has a **Browse…** button that opens a file dialog titled `Choose a closed surface for the refinement zone` (STL only) and shows the chosen file name or `No file chosen`.

**Remove** asks for confirmation inline: `Remove <name>? Its settings will be discarded.` with **Cancel** (the default) and **Remove zone**.

The empty list shows `No refinement zones. Click Add Zone to refine a box, sphere, cylinder, or closed surface.`

| Message | Cause |
|---|---|
| `Refinement level for zone '<name>' must be from 0 to 10. Enter a level from 0 to 10.` | Level out of range. |
| `Coordinates of zone '<name>' must be numbers. Enter each coordinate as a number.` | A coordinate is not a number. |
| `Sphere radius must be greater than 0. Enter a positive radius.` and the same for the cylinder | Bad radius. |
| `Could not read the refinement zone surface: <error>. Choose a readable STL file.` | The closed-surface file is not readable. |

: Refinement zones. {#tbl:21-14-refinement-zones}

## Boundary layers

The section **Boundary layers (every wall patch)** applies to every wall patch.

| Field | Default | Range | Effect |
|---|---|---|---|
| **Layers per wall patch** | 3 | 1 to 50 | Number of prism layers requested. |
| **Expansion ratio** | 1.2 | 1 to 3 | Growth of each layer relative to the one below. |
| **Final layer thickness (relative to cell)** | 0.3 | 0.01 to 1 | Thickness of the outermost layer as a fraction of the adjacent cell. |
| **Minimum thickness (relative to cell)** | 0.1 | 0.001 up to the final thickness | The smallest layer snappyHexMesh may keep. |

: Boundary layers. {#tbl:21-15-boundary-layers}

The note under the fields says `Default: 3 layers, expansion 1.2, final layer 0.3, minimum 0.1 (OpenFOAM motorBike tutorial values).` The fields are drag values and limit their range as you type.

The layer settings are relative to the cell size. They do not set a first-layer height. To size the first layer for a target y-plus, use the calculator below.

## y-plus calculator

The **y-plus calculator** estimates the first-layer thickness for a target y-plus. It never changes any setting; you read its result and enter the cell size yourself.

| Field | Unit |
|---|---|
| **Freestream speed (m/s)** | m/s |
| **Reference length (m)** | m |
| **Density (kg/m^3)** | kg/m^3 |
| **Kinematic viscosity (m^2/s)** | m^2/s |
| **Target y-plus** | dimensionless |

: y-plus calculator. {#tbl:21-16-y-plus-calculator}

Click **Calculate**. The result is `First-layer thickness: X m`. The statement under the button gives the method: `Uses the flat-plate skin-friction estimate Cf = 0.026 Re^(-1/7).` For example, 50 m/s, 1 m, density 1.225, viscosity 1.5e-5 and a target of 1 give 7.693e-6 m. An invalid field shows an error next to it, naming the field and unit, and takes focus.

This is a flat-plate estimate. On bodies with strong pressure gradients or separated flow the real y-plus differs. Check y-plus after the run, using the derived field **y+** on the Post-Processing screen.

## What is recorded

A mesh run records the resolution it used (base cell size, levels, near-surface refinement and shells) in the change history with a note on whether each value is a user value or a geometry-derived default. An override is recorded with its justification. Changes to the mesh settings and the core count are recorded as project edits.

## Tips

- Mesh coarse first. A mesh at levels 3 or 4 meshes in a minute or two and shows whether the geometry, patches and material point are right. Refine afterwards.
- Watch the stage label. If `Running snappyHexMesh` lasts a long time, the case is large; the cell count grows quickly with each level.
- Click **View log** on any failure before changing anything. The log shows the failing stage.
- Keep **Min level** equal to **Max level** unless you know why you want them different.
- Use the **Named patches** row as the first sign of a resolution problem. A body thinner than the base cell can disappear.

## Common mistakes

- Treating **Override…** as a fix. It only records a decision.
- Raising levels to 8 or 9 on a large body. The mesh needs tens of millions of cells; the limit on shells is 50,000,000 cells.
- Forgetting that re-meshing locks Case Setup. After re-meshing you must click **Solve** again.
- Leaving the default material point inside or on the body.
- Expecting the y-plus calculator to apply its result. It does not.
