---
title: Quick start - from an STL file to a residual plot
---

# Quick start: from an STL file to a residual plot {#sec:quickstart}

This chapter walks through one complete run, click by click. At the end you will have meshed a simple box in a wind tunnel, solved the flow around it, and watched residuals and force coefficients plot while the solver ran.

Plan on about 15 minutes of your time, plus the time the mesher and solver take. The settings below are deliberately coarse so the whole run stays short. The result is a learning exercise, not an engineering answer.

::: note
StokesFOAM 0.1.0 includes no sample project or tutorial geometry. This chapter has you create a tiny STL file yourself. It is a box 1000 mm (39.4 in) long in the flow direction, 100 mm (3.9 in) high and 200 mm (7.9 in) wide. This is the same box the project's own validation runs use.
:::

## Before you start

You need:

- StokesFOAM running (Chapter 2).
- An OpenFOAM installation chosen in **File > Settings…** (Chapter 2, Step 4). If a banner later says `No OpenFOAM installation is chosen.`, go back and finish that step.
- Notepad, to create the STL file.

## Step 1: Create the test geometry

1. Open Notepad.
2. Paste the following text exactly. It lists 12 triangles, two per face of the box. The coordinates are in millimetres.

   ```
   solid wingbox
   facet normal -1 0 0
    outer loop
     vertex 0 0 0
     vertex 0 0 200
     vertex 0 100 200
    endloop
   endfacet
   facet normal -1 0 0
    outer loop
     vertex 0 0 0
     vertex 0 100 200
     vertex 0 100 0
    endloop
   endfacet
   facet normal 1 0 0
    outer loop
     vertex 1000 0 0
     vertex 1000 100 0
     vertex 1000 100 200
    endloop
   endfacet
   facet normal 1 0 0
    outer loop
     vertex 1000 0 0
     vertex 1000 100 200
     vertex 1000 0 200
    endloop
   endfacet
   facet normal 0 -1 0
    outer loop
     vertex 0 0 0
     vertex 1000 0 0
     vertex 1000 0 200
    endloop
   endfacet
   facet normal 0 -1 0
    outer loop
     vertex 0 0 0
     vertex 1000 0 200
     vertex 0 0 200
    endloop
   endfacet
   facet normal 0 1 0
    outer loop
     vertex 0 100 0
     vertex 1000 100 200
     vertex 1000 100 0
    endloop
   endfacet
   facet normal 0 1 0
    outer loop
     vertex 0 100 0
     vertex 0 100 200
     vertex 1000 100 200
    endloop
   endfacet
   facet normal 0 0 -1
    outer loop
     vertex 0 0 0
     vertex 0 100 0
     vertex 1000 100 0
    endloop
   endfacet
   facet normal 0 0 -1
    outer loop
     vertex 0 0 0
     vertex 1000 100 0
     vertex 1000 0 0
    endloop
   endfacet
   facet normal 0 0 1
    outer loop
     vertex 0 0 200
     vertex 1000 0 200
     vertex 1000 100 200
    endloop
   endfacet
   facet normal 0 0 1
    outer loop
     vertex 0 0 200
     vertex 1000 100 200
     vertex 0 100 200
    endloop
   endfacet
   endsolid wingbox
   ```

3. Choose **File > Save As**, set **Save as type** to **All files**, name the file `wing-box.stl` and save it in your Documents folder.

**How you know it worked.** The file is 12 `facet` blocks long and ends with `endsolid wingbox`.

## Step 2: Create a project

1. Start StokesFOAM. The window opens on the **Geometry** tab and shows `No geometry imported yet.`.
2. On the 3D Viewport panel, click **New Project**.
3. In the **New Project** dialog, type `Quickstart` in **Project name**.
4. Set **Units** to `mm`.
5. Click **Create**.

**Expected result.** The dialog closes and the window title reads `StokesFOAM — Geometry Workspace`. A file `Quickstart.stokesfoam.json` now exists in your Documents folder. StokesFOAM chooses the folder itself and does not ask.

If the dialog shows `Enter a project name.`, the name field was empty. If it shows `A project named 'Quickstart' already exists...`, you have run this chapter before: choose a different name or open the old project with **File > Open Project…**.

## Step 3: Import the geometry

1. Click **Import Geometry…**.
2. In the file dialog, pick `wing-box.stl`.

**Expected result.** A brief `Importing geometry…` message, then the Populated view with these lines:

- `wing-box.stl · 12 triangles`
- `Watertight check: 0 open-edge loops`

A **Repair** button appears only if the count is above zero. With the file above it is zero, so no repair is needed.

If you see `Could not import this file: unsupported format.` the file does not end in `.stl`. Rename it and import again.

## Step 4: Name the surface

The mesher refines and treats as a wall only a surface that has a patch name. Give the whole box one name.

1. In the 3D view, drag a rectangle that completely encloses the box. The text below the view reads `12 face(s) selected`.
2. Click **Name selection as patch…**.
3. In the **Name as patch** dialog, type `wing` in **Patch name** and click **Create**.

**Expected result.** The Model Tree shows `Patch wing — 12 faces`.

::: tip
If the selection count is not 12, repeat the drag, starting outside one corner of the outline and ending outside the opposite corner. Every face whose centre falls in the rectangle is selected, at all depths, including the faces on the far side. Press F to fit the model in the view first.
:::

## Step 5: Check the domain and the material point

The **Domain & Refinement** section already holds sensible defaults.

1. Leave **Upstream (chords)** at `10` and **Downstream (chords)** at `20`. The line below reads `Domain: 10000.00 mm upstream · 20000.00 mm downstream`. One chord is the box length along X, which is 1000 mm.
2. Under **Material point (checked before meshing)**, set **X** to `-5000`, **Y** to `50` and **Z** to `100`. These boxes are drag values: double-click one to type a number, then press Enter.

The material point tells the mesher which region is air. It must lie in the air, inside the domain and outside the box. The default of `0, 0, 0` is the box's own corner, so it is not in the air, and the mesher is likely to refuse it.

**Expected result.** No red text appears. If you leave the default, the next step shows `Cannot mesh: the material point is inside the geometry, so the wrong region would be meshed.`

## Step 6: Mesh

1. Click the **Mesh** tab. The screen shows `No mesh generated yet.`.
2. Under **Mesh resolution**, the **Base cell size (mm)** is `500` and is labelled `Derived from the geometry (default)`. Keep it.
3. Under **Surface refinement**, change **Min level (wing)** to `4` and **Max level (wing)** to `4`. The derived value is `6`, which is accurate but produces a much larger mesh than this exercise needs.
4. Leave **Parallel core count** at its default.
5. Click **Mesh**.

**Expected result.** `Generating mesh…` appears with a spinner, and the current program is named in `Running <program>`: first `blockMesh`, then `decomposePar`, `snappyHexMesh`, the reconstruct step, and `checkMesh`. After a minute or two the screen shows the viewport and the **Mesh Check** table.

If it fails: `Mesh generation failed: <program> exited with an error.` appears with **View log**. Click it to open `mesh-run.log` in Notepad and read the end of the file. Chapter 21 and Chapter 50 explain the common causes.

### Read the Mesh Check table

The table lists each check with its value, its limit and a status. For this box you should see **Named patches** pass, meaning `wing` has faces in the mesh. The rows for Non-orthogonality, Skewness, Aspect ratio and Volume ratio should pass as well.

The **Other checkMesh checks** row can fail on a mesh made by snappyHexMesh. If any row fails, you have two choices:

- Click **Apply and Re-mesh** in the **Suggested Fix** card, if one is shown.
- Click **Override…**, type a short sentence in **Justification** (for example `Quickstart exercise, accuracy not needed`) and click **Override and Solve**. The override is recorded in the change history.

**Expected result.** The text `Case Setup is unlocked.` appears. The **Case Setup** tab is no longer grey.

::: warning
Do not override a quality check on a mesh you intend to publish or rely on. The override exists so you can proceed knowingly. It does not make the mesh better. No override is offered when a named patch has no faces; fix the resolution instead.
:::

## Step 7: Set up the case

1. Click the **Case Setup** tab. Choose **Steady incompressible RANS (simpleFoam)** in the **Solver family** list if it is not already selected.
2. **Step 1 of 4: Patch Roles.** Set `domain` to **Freestream** and `wing` to **Wall**. Click **Next**.
3. **Step 2 of 4: Boundary Conditions.** Fill in:
   - **Inlet velocity (m/s)**: `20` (44.7 mph)
   - **Turbulence intensity (%)**: `1`
   - **Turbulence length scale (m)**: leave the default, `Default: 0.07 × chord (0.07 m)`
   - **Kinematic viscosity (m^2/s)**: leave the default, `Default: air at 20 °C`
   - Tick **Monitor forces and moments** and fill in the fields that appear:

     | Field | Value |
     |---|---|
     | Moment centre X (mm) | `500` |
     | Moment centre Y (mm) | `50` |
     | Moment centre Z (mm) | `100` |
     | Freestream density (kg/m^3) | `1.225` |
     | Reference length (mm) | `1000` |
     | Reference area (mm^2) | `20000` |
     | Drag direction (x, y, z) | `1 0 0` |
     | Lift direction (x, y, z) | `0 0 1` |

   - Leave **Turbulence model** as `kEpsilon`. Click **Next**.
4. **Step 3 of 4: Numerics.** Leave the defaults and click **Next**.
5. **Step 4 of 4: Review.** Read the summary. Click **Solve**.

**Expected result.** The text `Case written — no manual dictionary edit required.` appears, and the **Run & Monitor** tab becomes available.

If **Solve** is greyed out, the screen lists the fields to fix under `Solve is unavailable until every step is valid. Go Back and fix:`. If a vector is rejected, type three numbers separated by spaces, for example `1 0 0`.

## Step 8: Run and watch the residuals

1. Click the **Run & Monitor** tab. It shows `No run started yet.`.
2. Under **Run settings**, tick **Stop on monitored quantity**. Set **Quantity** to `Cd`, **Tolerance (%)** to `1` and **Window (iterations)** to `50`. Click **Apply**.

   This makes the run stop and count as converged when Cd stays within 1 % over 50 iterations. Without it, the run goes to the 1000-iteration limit the case file sets.
3. Click **Run**.

**Expected result.** `Starting solver…` appears, then `Iteration N · Status: Running`. The **Residual vs Iteration** plot fills with one curve per solved field, and the **Force coefficients** plot starts to show Cl, Cd and Cm. Both update as the solver writes data.

You can click **Stop** at any time. The run then reads `Status: Stopped (resumable)`, and **Resume** continues from the last written time.

**How you know it finished.** The status line reads `Status: Converged`. StokesFOAM then opens the **Post-Processing** tab by itself. If it ends with `Status: Finished (not converged)` the run reached the iteration limit without meeting the criterion. The plots are still valid, and you can click **Run** again.

::: note
**Post-Processing stays Empty unless the run converges.** The tab loads results only when the latest run is `Converged`. After `Finished (not converged)`, `Failed` or `Stopped` it shows `No converged run to inspect yet.` and the link `Go to Run & Monitor`. Run longer, or set a monitored-quantity stop rule, until the status reads `Converged` (Chapter 23).
:::

## Step 9: Look at the result

1. On **Post-Processing**, read the line `Run 1 · Converged at iteration N`.
2. Click **Add Cut Plane**. A coloured field appears. Use **Colour by** to change the field.
3. Click in the viewport to read a value at that point. **Pick at Plane Centre** reads the value at the middle of the plane.
4. Open **Force Breakdown** to see the pressure, viscous and total force on `wing`.
5. Click **Export Report…**, choose a folder, and open the `.txt` file it writes.

**Expected result.** `Report written to <name> in the folder you chose.`

## Step 10: See what was recorded

Click **History & Trust**. The table lists every change you made on **Case Setup**, with old value, new value and UTC time. The mesh run and any override are recorded too. This is the audit trail of your run. Chapter 25 explains it.

## What you did and where it is

| What | Where |
|---|---|
| The project | `Documents\Quickstart.stokesfoam.json` and its companion files |
| The OpenFOAM case | `%TEMP%\stokesfoam-case`, in the Windows temporary folder (see below) |
| Run logs | In the case folder, one `<run-id>.log` per run, and `mesh-run.log` for meshing |
| The exported report | The folder you chose in the dialog |

: What you did and where it is. {#tbl:03-1-what-you-did-and-where-it-is}

::: warning
In version 0.1.0 the OpenFOAM case folder is always `%TEMP%\stokesfoam-case`, not a folder beside your project. Windows disk-cleanup tools may delete the temporary folder, and starting a different project reuses the same folder. Copy the case folder elsewhere if you need to keep it, and finish one project before starting another. The project file, history and run records are kept in your Documents folder.
:::

## Where to go next

- Chapter 20 to 25 describe each screen in full.
- Chapter 26 shows how to repeat runs with different parameters from a script, with no window.
- If something went wrong, search Chapter 50 for the exact message text.
