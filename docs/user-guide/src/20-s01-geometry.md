---
title: "S-01 Geometry"
---

# S-01 Geometry {#sec:s01}

The **Geometry** tab (page heading `Geometry Workspace`) is where a project begins. You create the project, import one STL surface, check that it is closed, give its faces names, and describe the box of air around it. Everything on this screen feeds the **Mesh** screen.

## Purpose

- Create or open a project.
- Import one triangulated surface from an STL file.
- Check the surface for open edges, and repair or wrap it if needed.
- Name groups of faces as **patches**. A named patch becomes a boundary in the OpenFOAM mesh, and it is the thing you assign a role to on Case Setup.
- Define the size of the computational domain in chords.
- Add refinement boxes.
- Set the material point, a point that is in the fluid.

## Before you start

- Orient the geometry so the flow direction is +X. StokesFOAM always sends the free stream along +X and always places the "downstream" end of the domain at +X.
- Know the unit of the coordinates in your STL file. An STL file has no unit field. StokesFOAM reads the numbers as if they were in the project's unit. If your file is in metres and the project is in millimetres, the model will be 1000 times too small.
- The surface should be a single closed shell. The checks below tell you whether it is.

## Anatomy

The Geometry tab is built from four docking panels (@fig:s01-populated). Almost all controls are in the **3D Viewport** panel.

![The Geometry screen with an imported and named surface.](img/screens/s01-geometry-populated-dark.png){#fig:s01-populated width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

| Region | What it holds |
|---|---|
| **3D Viewport** panel | In the empty state: `No geometry imported yet.` and **Import Geometry…**. In the populated state: the summary lines, **Repair** (only when needed), the **Wrap Surface** panel, the 3D view of the surface, the face list (under the label `Patches`), **Name selection as patch…**, the patch list, **Domain & Refinement**, and **Material point (checked before meshing)**. At the bottom of the panel: **New Project** and **Open Project…**. |
| **Model Tree** panel | A text outline of the geometry: file name and triangle count, the watertight check, one line per patch, one line per refinement box. |
| **Properties** panel | `No selection.` In this version it holds nothing else. |
| **Log** panel | The application log, newest line last. |

: Anatomy. {#tbl:20-1-anatomy}

The panels can be rearranged, resized and detached into their own windows. **View > Workspace > Geometry** and **View > Reset Layout** restore the default arrangement (@sec:tour-workspace).

## The four states

The 3D Viewport panel shows one of four states.

| State | What you see | How you get there |
|---|---|---|
| **Empty** | `No geometry imported yet.` and the button **Import Geometry…**. | A new project, or a project with no surface. |
| **Loading** | `Importing geometry…`. A spinner appears after one second and a **Cancel** button after ten seconds. | After you pick a file. |
| **Error** | A banner with a problem line, a fix line and the button **Retry**. **Retry** reopens the file dialog. | A failed import or repair. |
| **Populated** | The summary and all the controls described below. | A successful import. |

: The four states. {#tbl:20-2-the-four-states}

![The Empty state of a new project, with Import Geometry, New Project and Open Project.](img/screens/s01-geometry-empty-dark.png){#fig:s01-empty width=90% fig-alt="The Geometry screen before any import: the 3D Viewport panel says No geometry imported yet, with the Import Geometry button and, below it, New Project and Open Project."}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![The Loading state of a long import, with its progress bar and the Cancel button.](img/screens/s01-geometry-loading-dark.png){#fig:s01-loading width=90% fig-alt="The 3D Viewport panel during an import: the line Importing geometry, a progress bar and a Cancel button."}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

![The Error state after a failed import, with the problem, the fix and Retry.](img/screens/s01-geometry-error-dark.png){#fig:s01-error width=90% fig-alt="A red banner in the 3D Viewport panel: Could not import this file, the STL data is unreadable, then Choose a valid STL file and the Retry button. The Log panel shows the same error."}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

::: warning
**Import Geometry…** appears only in the Empty state. Once a surface is imported, there is no button to import a different one into the same project. To work on another surface, create a new project with **New Project** (it switches to the new project), or open a different project.
:::

## Procedure: create a project

1. Click **New Project**.
2. In the **New Project** dialog, type a **Project name**.
3. Choose **Units**: `mm`, `m` or `in`. The default comes from **Settings > General**.
4. Click **Create**.

**Expected result.** The dialog closes and the project exists. StokesFOAM writes `<name>.stokesfoam.json` into your Documents folder (the Windows Documents folder of your account; if that cannot be found, the Windows temporary folder). The program does not ask you for a folder, and it does not offer a way to choose one in this version.

If a project was already open, StokesFOAM switches to the new one the same way it does when you open a project: the old one is flushed and released first.

### Project name rules

| You see | Cause | Fix |
|---|---|---|
| `Enter a project name.` | The name is empty or only blanks. | Type a name. |
| `Project names cannot contain \ / : * ? " < > \| or end with a period. Remove those characters.` | The name will become a file name, and Windows rejects those characters. | Remove them. |
| `A project named '<n>' already exists. Choose a different name, or open it with Open Project….` | A project file of that name exists in the folder. Nothing is overwritten. | Choose another name or open the existing project. |
| `Could not create the project file (<error>). Choose a different name.` | Windows refused to create the file (for example a read-only Documents folder). | Check the folder is writable. |
| The dialog also shows a **Clear leftovers…** button | Companion files of an earlier project with the same name remain (recovery copies, histories, studies, credibility record). | Click it only if you want to delete them. See the warning below. |

: Project name rules. {#tbl:20-3-project-name-rules}

::: warning
**Clear leftovers…** opens a **Clear leftover files?** dialog that lists the files. Confirming with **Clear leftovers** deletes them for good: recovery copies, change history, run history, convergence studies and the credibility record belonging to that name. **Cancel** is the default button. If you might want any of those files, choose another project name instead.
:::

## Procedure: import a surface

1. Click **Import Geometry…**. A Windows file dialog opens with the filter **Geometry**.
2. Choose an `.stl` file.

**Expected result.** After the Loading state, the 3D Viewport panel shows:

- `<file name> · N triangles`
- `Watertight check: N open-edge loops`

The same lines appear in the **Model Tree** panel.

Both ASCII and binary STL files import. The importer welds vertices that have the same position, so that shared edges can be found by the watertight check.

### What the file dialog offers

The dialog's filter lists `stl`, `step` and `stp`. Only STL imports. If you pick a STEP file, the import fails at once with:

`Could not import this file: unsupported format.` `Choose an STL file.`

STEP support is not built (see Chapter 54).

### Import messages

| Message | Cause | What to do |
|---|---|---|
| `Could not import this file: unsupported format.` / `Choose an STL file.` | The extension is not `.stl` (case does not matter). | Convert the file to STL in your CAD or mesh tool. |
| `Could not import this file: the STL data is unreadable (<detail>).` / `Choose a valid STL file.` | The file is truncated, corrupt, or not STL inside. The detail is for example `I/O error: ...` or `malformed STL: ...`. | Re-export the file; open it in another viewer to check it. |
| `Could not import this file: the import stopped unexpectedly.` / `Try the import again.` | The background import ended without a result. | Click **Retry**. If it repeats, check available memory. |
| Loading state lasts a long time | A very large file. | Click **Cancel** (shown after 10 seconds). |

: Import messages. {#tbl:20-4-import-messages}

## The watertight check and Repair

`Watertight check: N open-edge loops` counts the closed loops of edges that belong to only one triangle. A closed surface has `0 open-edge loops`. Each loop is a hole in the surface.

If N is 0, nothing more is needed. If N is greater than 0, a **Repair** button appears.

### Procedure: repair open edges

1. Click **Repair**.
2. In the **Repair this mesh?** dialog, read the text: `Repair closes every open-edge loop by filling it with new triangles. This changes the mesh in place and can't be undone — re-import the file to get the original geometry back.`
3. Click **Repair** to continue, or **Cancel** (the default; Escape also cancels).

**Expected result.** `Repairing geometry…` appears (with a spinner), then the line `Repaired: N loops closed · volume change X%` and an updated watertight line, normally `0 open-edge loops`.

Read the volume change. Filling a hole in a thin shell changes the volume very little. A large change means the hole was large, and the filling may not be what you intended.

::: warning
Repair edits the surface in memory. The dialog states that it cannot be undone. Because the Import button disappears once a surface is imported, the only way to get the original back is to start a project again with the original file. Keep your original STL file.
:::

If the repair thread dies, the screen shows `Could not repair this mesh: the repair stopped unexpectedly.` with `Re-import the file and try repairing again.` and **Retry**.

::: note
StokesFOAM does not block meshing when the watertight check reports open-edge loops. A surface with holes can make snappyHexMesh produce a mesh that leaks into the body, or fail. Repair or wrap the surface first.
:::

## Wrap Surface

**Wrap Surface** replaces the imported surface with a new, watertight surface that follows it at a resolution you choose. It is for surfaces with many small gaps, overlapping parts or internal clutter that **Repair** cannot sort out.

### Procedure: wrap the surface

1. Click **Wrap Surface**. A field labelled **Wrap resolution (mm)** appears.
2. Type a size in millimetres. The field is always in millimetres, whatever the project unit is.
3. Click **Confirm** (or **Cancel** to leave).

**Expected result.** `Wrapping surface… N%` with a spinner, and a **Cancel wrap** button. When it finishes, two report lines appear:

- `Wrapped surface: 0 open-edge loops · largest deviation of the wrapped surface from the original X mm`
- `Largest deviation of the original surface from the wrapped surface: X mm`, followed by a hint that this second number is reported, not bounded by the wrap resolution.

### Wrap messages

| Message | Cause | What to do |
|---|---|---|
| `Enter a wrap resolution greater than 0 mm.` | The field is empty, zero, negative or not a number. | Enter a positive number. |
| `Cannot wrap: <reason>. Enter a coarser wrap resolution and confirm again.` | The resolution is so fine that the wrap would be too large. | Use a larger number. |
| `Cannot wrap: the geometry has no triangles. Import an STL file first.` | Nothing is imported. | Import first. |
| `Cannot wrap: the project has no length unit yet, so a resolution in mm cannot be applied to the geometry. Create a project (File > New Project) first.` | No project exists. | Click **New Project**. |
| `Wrap cancelled — the geometry is unchanged. Click Wrap Surface to try again.` | You clicked **Cancel wrap**. | Nothing. |
| `Wrapping replaced the surface, so its patch names were cleared. Name the patches again before meshing (Edit > Undo restores the unwrapped surface and its patches).` | The wrapped surface has new triangles, so old patch names no longer apply. | Name the patches again, or press Ctrl+Z to restore the old surface and its patches. |

: Wrap messages. {#tbl:20-5-wrap-messages}

::: warning
A wrap deletes your patch names on that surface. Wrap first, name patches afterwards.
:::

## Naming patches

A patch is a named set of triangles. You name patches by selecting faces and clicking **Name selection as patch…**.

### Selecting faces

The 3D view of the surface is the 3D viewer described in Chapter 4 (@sec:tour-viewer). Patches are coloured; faces in no patch stay neutral. Above the view the hint reads `Drag to box-select faces (Ctrl+drag adds, Shift+drag removes), click to pick one (Ctrl+click adds or removes it); right-click to name them. Right-drag orbits, middle-drag pans, the wheel zooms.`

On this screen a left drag selects instead of rotating:

| Input | Action |
|---|---|
| Drag a rectangle | Selects every face whose centre falls inside the rectangle, at all depths, including faces on the far side. Faces of hidden patches and faces cut away by a clip are left out. |
| Click a face | Selects that face alone. With **Select > PICK MODE > Patch**, selects the whole patch. |
| Ctrl-click | Adds the face to the selection, or removes it if it is already selected. |
| Drag with **Lasso region** | Selects every face whose centre falls inside the drawn outline. |
| Ctrl+drag a rectangle | Adds the faces inside it to the selection. |
| Shift+drag a rectangle | Removes the faces inside it from the selection. |
| Right drag | Rotates. |
| Middle drag | Pans. |
| Enter or Space with the view focused | Picks the face at the centre of the view. Turn the view with the arrow keys first. This is the keyboard route. |
| Escape | Clears the selection. |

: Face selection on Geometry. {#tbl:s01-selection}

Clear **Select > Drag selects a box** to make a left drag rotate, as on the other screens. **Select > Select all** selects every face.

The face list under the view has one row per triangle (`face 0`, `face 1`, and so on). Click a row to select that face alone; Ctrl-click a row to add it. The view and the list show the same selection.

The line `N face(s) selected` under the view shows the count.

### Procedure: name a patch

1. Select faces.
2. Click **Name selection as patch…** (greyed out until something is selected), or right-click the view or a face row and choose **Name as patch…** (the first item of the view's context menu).
3. In the **Name as patch** dialog, type a **Patch name**. The dialog repeats the face count.
4. Click **Create** (or **Cancel**; Escape also cancels).

**Expected result.** The selection clears, the patch appears in the list as `<name> — N face(s)`, and the Model Tree shows `Patch <name> — N faces`.

Notes on names:

- Leave the name field blank and **Create** does nothing.
- A patch name becomes an OpenFOAM patch name, so use letters, digits and underscores, and begin with a letter.
- Triangles you never name are meshed too, as one region called the unnamed region. Naming every triangle you care about is the safest route; the walls of the body should carry a name so that Case Setup can give them the Wall role.
- The quickstart box uses a single patch called `wing`.

::: tip
For a simple external-flow body, name the whole body as one patch. There is no rename or delete command for patches in this version. If you name the wrong faces, press Ctrl+Z.
:::

## Domain and refinement

The section **Domain & Refinement** defines the box of air around the body.

### The domain

| Field | Default | Meaning |
|---|---|---|
| **Upstream (chords)** | 10 | How far the domain extends in front of the body, and on all other sides: below, above, and to both lateral sides. |
| **Downstream (chords)** | 20 | How far the domain extends behind the body (in +X). |

: The domain. {#tbl:20-6-the-domain}

The chord is the X extent of the surface's bounding box. The line below the fields gives the result in the project unit, for example `Domain: 10000.00 mm upstream · 20000.00 mm downstream`. Hover the line for a reminder that STL has no unit.

The domain box therefore runs, in X, from the body's minimum X minus the upstream distance to its maximum X plus the downstream distance, and in Y and Z from the body's bounds minus and plus the upstream distance. Both fields must be numbers of 0 or more; otherwise you see:

`Upstream (chords) must be a number of 0 or more. Enter 0 or a positive number of chords.` (or the same for Downstream).

The two fields are drag values: click and type, or drag sideways to change them.

### Refinement boxes

**Add Refinement Box** adds a box that covers the body plus a margin of 0.5 chord upstream and on each side, and 1.5 chords downstream for the wake. The box is clipped to the domain, so it always contains air. The note under the button says this, and that downstream is always +X.

Each box has editable **Box N centre X/Y/Z** and **Box N half-size X/Y/Z** fields (drag values) and a line `From (x, y, z) to (x, y, z) mm` showing its corners to four significant figures.

| Message | Cause | Fix |
|---|---|---|
| `No box was added. <problem>` | A domain value is invalid. | Fix the domain fields. |
| `No box was added: the domain leaves no room around the body. Increase Upstream or Downstream (chords), then try again.` | The clipped box would be empty. | Increase the domain. |
| `Box N extends outside the domain; the part outside refines nothing. Move it or shrink its half-size to keep it inside.` | A yellow warning: you moved the box partly out of the domain. | Adjust centre or half-size. |
| A half-size that is zero or negative, or a non-finite value | The box would be empty or inverted. | Enter a positive half-size. Values are not clamped. |

: Refinement boxes. {#tbl:20-7-refinement-boxes}

The refinement level of each box is set on the Mesh screen (**Refinement zones**, row `Geometry box N (Box)`), where its default is 2. There is no way to delete a refinement box in this version.

### The material point

**Material point (checked before meshing)** holds three drag values, **X**, **Y** and **Z**, in the project unit. The default is `0, 0, 0`. The mesher keeps the region that contains this point and discards the rest.

Rules the Mesh screen enforces before starting any program:

| Message on the Mesh screen | Cause | Fix |
|---|---|---|
| `Cannot mesh: the material point is inside the geometry, so the wrong region would be meshed.` / `Move the material point into the fluid region on the Geometry Workspace (S-01).` | The point is in the solid body. | Move it into the air. |
| `Cannot mesh: the material point is outside the domain.` / `Move the material point inside the domain box on the Geometry Workspace (S-01).` | The point is beyond the domain. | Move it inside. |

: The material point. {#tbl:20-8-the-material-point}

A good choice is a point upstream of the body, on the mid-height line, well inside the domain: for a body spanning 0 to 1000 mm in X, a point at X = -5000 mm works for the default domain.

## Messages and what to do

| Where | Message | Action |
|---|---|---|
| Import | See "Import messages" above. | |
| Wrap | See "Wrap messages" above. | |
| Mesh screen | `Cannot mesh: <field problem>` / `Correct it under Domain & Refinement on the Geometry Workspace (S-01); the field is selected there. Then click Mesh.` | Fix the highlighted field, then mesh. The banner clears itself once every Geometry value is valid again. |
| Mesh screen | `Cannot mesh: patch '<p>' lies on or outside the domain boundary...` | The domain does not enclose the patch. Enlarge **Upstream** or **Downstream** (chords). |
| Mesh screen | `Cannot mesh: the project has no folder...` or `...no length unit...` | Create or open a project. |

: Messages and what to do. {#tbl:20-9-messages-and-what-to-do}

## Tips

- Work in the unit your model was authored in, to avoid scale mistakes. Check the first line `<file> · N triangles` and the domain line `Domain: ... mm` against what you expect.
- Choose the flow direction before importing. If your body is oriented along another axis, rotate it in your CAD tool.
- Keep the chord realistic. The domain scales with the X extent. A long thin body along Y has a very small chord and a very small domain.
- Check the first and last lines of the Log panel after an import: they report any problem in plain text.

## Common mistakes

- **Leaving the material point at 0, 0, 0** when the body is at the origin.
- **Forgetting to name the surface.** An unnamed body meshes, but it has no named patch, so the Named patches check does not protect you and the wall may not get the right role.
- **Importing a file in the wrong unit.** The domain line gives it away.
- **Wrapping after naming patches.** The names are lost.
- **Expecting a second import.** There is no re-import; start a new project.
- **Expecting STEP to work.** The dialog lists it, the importer rejects it.

## What is saved and what is recorded

Every edit on this screen is saved to the project file at once. Changes to the geometry, patches, domain, refinement boxes, material point and mesh settings are recorded in the change history as project edits (Chapter 25). They can be suppressed or rolled back there; either marks the mesh out of date. Undo and redo (Ctrl+Z, Ctrl+Y) cover this screen.

## Reference: all fields on this screen

| Control | Type | Default | Range | Effect |
|---|---|---|---|---|
| Project name | text | none | not empty; no `\ / : * ? " < > \|`; no trailing period | Names the project file |
| Units | mm / m / in | from Settings > General (`mm`) | three choices | Length unit for the whole project |
| Wrap resolution (mm) | number | blank | greater than 0 | Size of the wrap |
| Patch name | text | blank | not empty | Names the selected faces |
| Upstream (chords) | number | 10 | 0 or more | Domain extent in front, below, above and beside the body |
| Downstream (chords) | number | 20 | 0 or more | Domain extent behind the body |
| Box N centre X/Y/Z | number | from the body | any finite | Centre of the box |
| Box N half-size X/Y/Z | number | from the body | greater than 0 | Half-width on each axis |
| Material point X/Y/Z | number | 0, 0, 0 | inside the domain, outside the body | The fluid region to keep |

: Reference: all fields on this screen. {#tbl:20-10-reference-all-fields-on-this-s}
