---
title: "S-05 Post-Processing"
---

# S-05 Post-Processing {#sec:s05}

The **Post-Processing** tab (page heading `Post-Processing`) loads the final result of a converged run and lets you colour the mesh by a field, cut it with a plane, read values at a point, read forces per patch, and export a text report.

## Purpose

- Colour the mesh by any raw or derived field.
- Slice the mesh with a cut plane and probe values on it.
- Read pressure, viscous and total forces and moments per wall patch.
- Export a plain-text report.

## When results load

The tab loads results in these cases only.

| Situation | Result |
|---|---|
| The latest run of this case is `Converged` | The case loads. Opens by itself when the run converges. |
| The latest run is `Running`, `Failed`, `Stopped` or `Finished (not converged)` | The Empty state. |
| There is no run record for this case, but the case folder holds result times (a run made outside StokesFOAM) | The case loads. The run line says `Run outside StokesFOAM (not in this project's Run History) · final time <t>`. |
| Otherwise | The Empty state. |

: When results load. {#tbl:24-1-when-results-load}

::: note
A run that ends `Finished (not converged)` is not shown here, even though its fields exist on disk. Use the monitored-quantity rule or more iterations to reach `Converged` (Chapter 23). This restriction was read from the program.
:::

Each time you enter the tab it checks again.

## Reading limits

StokesFOAM reads the result with its own reader, not with OpenFOAM. The reader needs:

- ASCII files (`writeFormat ascii`),
- uncompressed files (no `.gz`),
- results at the case root (a parallel run must have been reconstructed; StokesFOAM does this for its own runs),
- `constant/polyMesh` and a final time directory above 0.

The reader errors in "Messages" name the file and the fix.

## States

| State | What you see |
|---|---|
| **Empty** | `No converged run to inspect yet.` and the link `Go to Run & Monitor`. |
| **Loading** | `Loading fields…`, a spinner, and `Elapsed: N s`. **Cancel** appears after 10 seconds. |
| **Error** | A banner with the problem, the next action and **Retry**. |
| **Populated** | The controls and views described below. |

: Screen states. {#tbl:24-2-states}

![The Empty state.](img/screens/s05-post-empty-dark.png){#fig:s05-empty width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![The Populated state: the pressure p on the section, with its colour legend and the field summary.](img/screens/s05-post-populated-dark.png){#fig:s05-populated width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![The velocity magnitude |U| chosen under Colour by, zoomed in with the wheel.](img/screens/s05-post-field-dark.png){#fig:s05-field width=90% fig-alt="Post-Processing with Colour by set to |U|: the 2D section coloured from dark blue to yellow, faster flow in yellow above and below the body, and the legend |U| [m/s] from 0.9 to 59.4."}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

## Anatomy of the Populated state

From top to bottom:

1. The ParaView bar (**Open in ParaView** and **More…**, Chapter 29) and, when the mesh is out of date, the notice `Mesh out of date` (Chapter 25).
1. Buttons **Add Cut Plane**, **Export Report…** (hover text `Ctrl+E`), **Pick at Plane Centre**, **Reload Results**.
2. The run line, for example `Run 1 · Converged at iteration 312`, then any warning or report status.
3. The list **Colour by**.
4. The 3D viewer with the coloured mesh (@sec:tour-viewer), and below it the colour legend, the cut plane line `Cut plane: z = <value> m`, and the hint `Click a point in the viewport to read a field value there.`
5. The point readout, when a point is picked, with the sampling note.
6. `Fields at time <t> (final time directory)` with one summary line per field.
7. **Report Preview**.
8. The list **Field** for derived fields.
9. The collapsible section **Force Breakdown**.

## Procedure: colour, cut and probe

1. Open **Post-Processing** (it opens by itself after a run converges).
2. Choose a field in **Colour by**. The mesh recolours and the legend shows the range.
3. Click **Add Cut Plane**. A plane normal to Z is placed at the middle of the mesh bounds. The line `Cut plane: z = <value> m` gives its position in metres (1 m = 3.28 ft). There is one plane, and the screen has no controls to change its axis or offset.
4. Click a point in the viewport. The ray from your click is intersected with the plane, and the field value at that point is shown. If the ray misses the plane or leaves the mesh bounds, a message in the error colour says so.
5. For keyboard use, click **Pick at Plane Centre**. It picks the centre point of the plane.

**Expected result.** A readout line with the picked point and the value, followed by `Point values are reconstructed linearly at the point from the cell whose centre is nearest it: the cell value plus its gradient times the offset.`

Without a cut plane, **Pick at Plane Centre** says to add one first.

### The 3D viewer on this screen

The view is the 3D viewer of Chapter 4, with its toolbar and menus. The fields load in the background with the results and are listed by name in the viewer's **Colour** menu (`p [Pa]`, `|U| [m/s]` and so on; a vector field is shown as its magnitude). The field chosen there and the one in **Colour by** are the same: changing either changes the other. The default colour map is Viridis; the **Colour** menu also sets the **Map**, **Auto range** or your own **Min** and **Max**, **Log scale** and **Bands**. With your own range, the legend under the view reads `Colour: <field> from <min> (low) to <max> (high) <unit> (range set in the view)`, adding `log scale` or `<N> bands` when set. Choose **Solid colour** or **By patch** to see the plain surface. The viewer's own colour legend, scale bar, view cube and axis triad are under **Display**.

The viewer's **Slice** cuts through the mesh's cells, coloured by the chosen field, once the volume mesh has loaded (a moment after the fields). **Slice** and **Tools > CLIP** change the drawing only. They do not move the cut plane of **Add Cut Plane**, and a click reads values on the cut plane, not on the viewer's slice.

Enter or Space on the focused viewer picks at the centre of the view; on this screen that reads the value at the centre of the cut plane, as **Pick at Plane Centre** does.

### Procedure: save a picture of the view

1. Set up the view: field, orientation, zoom.
2. Click **Image…** in the viewer's toolbar. Choose the **Scale** (1×, 2× or 4×) and, if wanted, **Transparent background**, then click **Save PNG…**.
3. In the dialog **Export view image**, choose a folder and a name (default `view.png`) and click **Save**.

**Expected result.** The viewer's status reads `Saved <name>`. The PNG has the scale and background chosen in the popover (@sec:tour-viewer-image). For publication pictures with other sizes, use **Render images** in ParaView (Chapter 29).

## Derived fields

The list **Field** selects one derived field. The value at the picked point appears beneath it.

| Field | Unit | Meaning |
|---|---|---|
| **Total pressure** | m²/s² (kinematic) | Static pressure plus dynamic pressure, divided by density. |
| **Vorticity** | 1/s | Magnitude of the curl of the velocity. |
| **Q-criterion** | 1/s² | Second invariant of the velocity gradient; positive in vortex cores. |
| **Wall shear stress** | m²/s² (kinematic) | Shear at the wall patches. |
| **y+** | none | Dimensionless wall distance of the first cell. |

: Derived fields. {#tbl:24-3-derived-fields}

The pressure and stress fields are kinematic, as `simpleFoam` solves them: divide by nothing, and multiply by the density (for example 1.225 kg/m³, 0.0765 lb/ft³) to get pascals.

::: note
Check **y+** against the range the chosen wall function expects (about 30 to 300 for standard wall functions). The Mesh screen's y-plus calculator gives a first estimate of the first-layer thickness (Chapter 21).
:::

## Force Breakdown

Click **Force Breakdown** to expand it. The table has the columns **Patch**, **Quantity**, **Part**, **x-component**, **y-component**, **z-component**.

- **Quantity**: `Force (<unit>)` or `Moment (<unit>)`. A line above the table names the moment centre and the units.
- **Part**: `Pressure`, `Viscous` and `Total` for each patch.
- A row `Total` sums all wall patches.

Below it, **Along the case axes** shows, for each patch and the total, the drag (force along the drag direction), the lift (force along the lift direction) and the pitching moment (about the pitch axis, lift × drag). The directions come from Case Setup and are printed above the table.

| Text | Meaning | What to do |
|---|---|---|
| `Force and moment monitoring was off for this run. Turn it on in Case Setup and solve again.` | The run had no force function objects. | Turn on **Monitor forces and moments**, **Solve**, **Run**. |
| `No wall patches in this case: the Force Breakdown lists forces on wall patches only. Assign the Wall role to a patch in Case Setup, re-write and re-run the case, then click Reload Results.` | No patch has the Wall role. | Assign Wall, re-solve and re-run. |
| A message in the error colour with **Reload Results** | The force output could not be read yet. | Click **Reload Results**. |

: Force Breakdown messages. {#tbl:24-4-force-breakdown}

## Report

**Export Report…** (Ctrl+E from any tab) opens a Windows Save dialog with the suggested name `<project>-report.txt`. It writes a plain-text file with the case line, the solver, the cell count, the run line, the final time, the cut plane, the field summary, the point readout and, when attached, the credibility record (Chapter 25).

**Expected result.** `Report written to <name> in the folder you chose.`

The **Report Preview** shows the first lines exactly as written. It also shows `Residuals converged.` for a converged run.

| Message | Cause | What to do |
|---|---|---|
| `Could not export the report: the solver is unknown (<problem>).` / `Add an application entry to the case's system/controlDict, then click Export Report… again.` | The solver name cannot be read from `controlDict`. | Fix `controlDict`. |
| `Could not write the report (<error>).` / `Choose a folder you can write to, then click Export Report… again.` | The folder is not writable. | Choose another. |
| `Nothing to export yet: Post-Processing has no converged run open.` | Ctrl+E with nothing loaded. | Load a converged run. |

: Report export messages. {#tbl:24-5-report}

## The field summary

Under the viewport, `Fields at time <t> (final time directory)` lists one line per field in the final time directory. Each line gives the minimum, the maximum and the unweighted mean over all cells, with the unit of the field. Vector fields are summarised by magnitude. The form is:

`p: min 100.25 · max 101.35 · mean 100.8 Pa`

The mean is a plain average over cells, not a volume-weighted average. A coarse refinement region therefore pulls it toward the fine cells. Use the summary as a sanity check, not as a result.

| Check | What to look for |
|---|---|
| `U` maximum | Not far above the inlet speed times about 1.5 for external flow around a bluff body. A value many times the inlet speed points to a bad cell. |
| `p` range | Matches the dynamic pressure scale, $\tfrac{1}{2}U_\infty^2$ in kinematic units. |
| `nut` maximum | Not many orders above the molecular viscosity unless the flow is turbulent by design. |

: Quick checks on the field summary. {#tbl:s05-summary-checks}

*Source: engineering rules of thumb, not StokesFOAM limits. $U_\infty$ is the inlet speed in m/s (1 m/s = 2.24 mph).*

## Loading, cancel and reload

Entering the tab starts a load on a background thread, so the window stays responsive. The Loading state shows `Loading fields…`, a spinner and the elapsed time. After 10 seconds **Cancel** appears. Cancel stops the load and shows the Error state with a banner that says the load was cancelled and a **Retry** button. The case is not changed.

1. Click **Cancel** if a load runs longer than you expect.
2. Check the case folder size and the disk. Large fields on a slow disk load slowly.
3. Click **Reload Results** (or **Retry** after an error) to start again.

**Expected result.** The Populated state returns when the load finishes, or the Error banner names the file that failed.

::: note
**Reload Results** is the right action after you re-run the solver on the same project. The tab does not watch the folder for changes.
:::

## Keyboard operation

All controls are reachable with Tab and Shift+Tab, and Space or Enter presses a button. **Pick at Plane Centre**, or Enter on the focused viewer, is the keyboard alternative to clicking a point: it reads the field at the centre of the cut plane. The viewer keys of @tbl:viewer-keys turn and fit the view. Ctrl+E exports the report from any tab (Chapter 28).

## Worked example: checking a drag value

You can verify the Force Breakdown against the Cd plot of Run & Monitor with two numbers. Define the drag coefficient as

$$C_D = \frac{F_D}{\tfrac{1}{2}\,U_\infty^2\,A_\text{ref}}$$

where $F_D$ is the total drag in the table, $U_\infty$ the inlet speed, and $A_\text{ref}$ the reference area set in Case Setup. In the kinematic units of `simpleFoam`, the density cancels. The numbers below are illustrative, not output of a real run.

1. Read the total drag from the **Total** row of **Along the case axes**, for example $F_D = 5.0$ in the units printed in the column header.
2. Take $U_\infty = 20$ m/s (44.7 mph) and $A_\text{ref} = 0.1\ \text{m}^2$ (1.08 ft^2).
3. Compute $C_D = 5.0 / (0.5 \times 400 \times 0.1) = 0.25$.
4. Compare with the last value of the Cd plot (Chapter 23). The two agree to the digits shown when the case is converged.

*Source: definition of the drag coefficient; the reference area and inlet speed come from Case Setup. Assumes the force unit in the table column header is the kinematic unit with density 1. If the header shows another unit, scale accordingly.*

If they disagree, the usual causes are a different reference area, force monitoring that used another patch set, or results from a different run. Click **Reload Results** and read the run line first.

## Workflow recipes

| Goal | Steps |
|---|---|
| Check that the flow is plausible | **Colour by** `U`, then `p`. Look for stagnation at the nose and a wake behind. |
| Find the cell with the highest speed | Compare the `U` maximum in the field summary with the coloured mesh. |
| Read a value at a known place | **Add Cut Plane**, click near the point, read the readout. |
| Compare two designs | Export a report for each run (Chapter 26) and compare the files. |
| Judge wall treatment | Choose **y+** in **Field**, then compare against the wall-function range. |

: Common tasks. {#tbl:s05-recipes}

## Messages and what to do

| Message | Cause | What to do |
|---|---|---|
| `Could not read the result fields: the case has no result time directory (only the initial conditions in 0).` | No solver output. | Run the solver, then **Retry**. |
| `Could not read the result fields: the results are only in the processor* directories of a parallel run.` | The run was not reconstructed. | Run `reconstructPar` in the case, then **Retry**. |
| `Could not read the mesh: the case has no constant/polyMesh.` | No mesh. | Mesh the case, **Retry**. |
| `Could not read the case: <file> is incomplete: <detail>.` | A file is still being written. | Wait, **Retry**. |
| `Could not use the result fields: <file> does not match the mesh: <detail>.` | Results from another mesh. | Run again on the current mesh. |
| `Could not read the case: <file> could not be opened (<detail>).` | Permission or lock. | Close other programs, **Retry**. |
| `Could not read the result fields: the final time is still being reconstructed, or a reconstruct was stopped before it finished.` | A reconstruct is not finished. | Wait, or click **Resume** on Run & Monitor, **Retry**. |
| `Could not read the case: <file> is compressed (.gz), which StokesFOAM does not read.` | Compressed output. | Set `writeCompression off` in `controlDict` and re-run, or `gunzip`. |
| `Could not read the case: <file> holds a binary layout StokesFOAM does not read ...` | Binary output. | Set `writeFormat ascii` and re-run. |
| `Could not read the case: <file> is damaged: <detail>.` | Corrupt file. | Re-run the mesher or solver. |
| `Time <t> may be incomplete: a stopped reconstruct was writing it ... Re-run, or reconstruct it by hand, before trusting these results.` | Warning, not an error. | Re-run before trusting the numbers. |
| `Could not start loading the result fields: the system refused a new thread.` | System limit. | Close programs, **Retry**. |

: Load and read messages. {#tbl:24-6-messages-and-what-to-do}

**Reload Results** re-reads the case from disk, and so does **Retry**.

## Tips

- Use **Colour by** velocity or pressure first to confirm that the flow is plausible: stagnation at the nose, acceleration over the body, a wake behind.
- Compare the Total drag in **Force Breakdown** with the Cd plot of Run & Monitor.
- The cut plane cannot be moved. The viewer's **Slice** shows the mesh cut at any position, but reads no values. For slices with values, use **Open in ParaView** (Ctrl+Shift+O).
- The case folder is a normal OpenFOAM case. Open it in ParaView for anything this screen cannot do.

## Common mistakes

- Reading a pressure as pascals. The fields are kinematic.
- Expecting the tab to open after a run that ended `Finished (not converged)`.
- Trusting a value from a point near the mesh boundary without checking the readout note: the value is extrapolated linearly from the nearest cell centre.
