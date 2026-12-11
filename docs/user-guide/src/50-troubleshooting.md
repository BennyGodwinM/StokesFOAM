---
title: "Troubleshooting"
---

# Troubleshooting {#sec:troubleshooting}

Each entry gives the symptom (the on-screen message where one exists), the cause and the fix. Messages in angle brackets vary. Logs are in the case folder `%TEMP%\stokesfoam-case` (Chapter 26).

## Installation and startup

### 1. `No OpenFOAM installation was found in WSL2.`

**Cause.** No distribution holds OpenFOAM under `/usr/lib/openfoam/openfoam*` or `/opt/openfoam*`.

**Fix.** Install OpenFOAM v2406 or OpenFOAM 11 in a WSL2 distribution (@sec:installation), then click **Refresh** in Settings > OpenFOAM.

### 2. `No OpenFOAM installation is chosen.`

**Cause.** Installations exist, but none is selected.

**Fix.** Open Settings > OpenFOAM, select one, click **Save**.

### 3. `The chosen OpenFOAM installation '<key>' at <path> is missing.`

**Cause.** The installation was uninstalled or moved.

**Fix.** Choose another installation.

### 4. `No WSL2 distribution was found.`

**Cause.** WSL2 is not installed or has no distribution.

**Fix.** Install WSL2 and a distribution, then **Refresh**.

### 5. `That folder is not an OpenFOAM installation: it has no …`

**Cause.** **Browse…** pointed at a folder without `etc/bashrc`.

**Fix.** Choose the folder that contains `etc/bashrc`.

### 6. `That folder is not inside a WSL2 distribution.`

**Cause.** The folder is on a Windows drive.

**Fix.** Browse under `\\wsl.localhost\<distribution>\`.

### 7. `Could not open this file: it is not a StokesFOAM project file.`

**Cause.** You chose a file that is not `*.stokesfoam.json`.

**Fix.** Choose the project file.

### 8. `Could not open project '<name>': its project file could not be read (<detail>).`

**Cause.** The file is locked, missing or unreadable.

**Fix.** Check the folder and lock file; use the recovery dialog if offered.

### 9. `Could not open project '<name>': the file is invalid — <problem>.`

**Cause.** The project JSON is damaged.

**Fix.** Use **Recover** in the `Recover Project?` dialog.

### 10. `Could not create the project file (<detail>). Choose a different name.`

**Cause.** The name is invalid or the folder cannot be written.

**Fix.** Use a different name; check Documents permissions.

### 11. Window opens but a failure banner shows no run is possible

**Cause.** No installation chosen.

**Fix.** Resolve the OpenFOAM messages above first.

## Geometry (S-01)

### 12. `Could not import this file: unsupported format. Choose an STL file.`

**Cause.** Only STL is read.

**Fix.** Export the model as STL (ASCII or binary).

### 13. `Could not import this file: the STL data is unreadable (<detail>).`

**Cause.** The STL is truncated or corrupt.

**Fix.** Re-export the model.

### 14. `Could not import this file: the import stopped unexpectedly.`

**Cause.** A crash during parsing.

**Fix.** Retry; try a smaller or re-exported file.

### 15. The model appears tiny or huge

**Cause.** The STL unit does not match the unit chosen.

**Fix.** Choose the right unit; chord and domain scale with the geometry.

### 16. Faces named in the wrong place

**Cause.** Box-select uses triangle centroids in the XY top view.

**Fix.** Clear the selection and box a region in the top view again.

### 17. Patch name refused

**Cause.** Names must be OpenFOAM words: letters, digits, underscores.

**Fix.** Rename without spaces or symbols.

### 18. Cannot rename or delete a patch

**Cause.** Not built (Chapter 54).

**Fix.** Start a new project, or reuse the name.

### 19. Cannot import a second STL

**Cause.** There is no re-import once populated.

**Fix.** Start a new project.

## Mesh (S-02)

### 20. `Cannot mesh: the material point is outside the domain.`

**Cause.** The material point (default 0,0,0) lies outside the domain, or inside the solid.

**Fix.** Put it in the fluid, inside the domain.

### 21. `Cannot mesh: the project has no core count.`

**Cause.** The core count field is empty.

**Fix.** Enter a core count of 1 or more.

### 22. `Cannot mesh: the refinement shells would make about …`

**Cause.** The refinement would exceed 50,000,000 cells.

**Fix.** Lower levels, or enlarge the base cell size.

### 23. `Could not start meshing: the case files could not be written.`

**Cause.** The case folder in `%TEMP%` is locked or full.

**Fix.** Close programs using it; free disk space.

### 24. `Could not start meshing: the run's resolution could not be recorded in the change history (<detail>).`

**Cause.** The history file cannot be written.

**Fix.** Fix the folder; retry.

### 25. `Cannot wrap: the geometry has no triangles. Import an STL file first.`

**Cause.** No geometry.

**Fix.** Import an STL.

### 26. `Cannot wrap: <detail>. Enter a coarser wrap resolution and confirm again.`

**Cause.** The wrap resolution is too fine.

**Fix.** Enter a coarser value.

### 27. Mesh gate fails (`gate-failed`)

**Cause.** A quality limit is exceeded: non-orthogonality above 70, skewness above 4, aspect ratio above 1000, volume ratio below 0.01, or a non-positive volume.

**Fix.** Use Suggested Fix, or change levels and re-mesh; override only with a justification.

### 28. The mesh stops at a stage and shows Failed

**Cause.** One of blockMesh, decomposePar, snappyHexMesh, reconstructParMesh, checkMesh failed.

**Fix.** Open `mesh-run.log` in the case folder.

### 29. Meshing is slow

**Cause.** Many cells or one core.

**Fix.** Raise the core count; coarsen levels.

### 30. A cancelled mesh returns to Empty

**Cause.** By design.

**Fix.** Start the mesh again.

### 31. Mesh refusal banner after an invalid S-01 field

**Cause.** A geometry field is invalid; the app switches to Geometry with the field focused.

**Fix.** Correct the field, then press **OK** and mesh again.

## Case Setup (S-03)

### 32. Case Setup tab is not available

**Cause.** The mesh gate has not passed and has no override, or a named patch has 0 faces.

**Fix.** Pass or override the gate; give every named patch faces.

### 33. A role cannot be assigned

**Cause.** Roles start unassigned; each patch needs one.

**Fix.** Assign every patch a role in step 1.

### 34. Inlet velocity or intensity rejected

**Cause.** Both are required and have no default.

**Fix.** Enter values.

### 35. Case values missing after a re-mesh

**Cause.** A re-mesh reopens the wizard.

**Fix.** Review each step and solve again.

### 36. No edit buttons after Solve

**Cause.** The screen shows `Case written — no manual dictionary edit required.`

**Fix.** Undo (Ctrl+Z) or re-mesh to reopen the wizard.

## Run and Monitor (S-04)

### 37. `Could not start the solver: WSL2 distribution '<name>' was not found.`

**Cause.** The distribution was renamed or removed.

**Fix.** Pick another installation in Settings.

### 38. `Could not start the solver: the run settings have no core count.`

**Cause.** Core count is empty.

**Fix.** Set it on the Mesh screen.

### 39. `The solver process stopped unexpectedly: …`

**Cause.** The process ended during a stage change.

**Fix.** Open the run log.

### 40. Run is not Converged though residuals look small

**Cause.** Convergence is judged at exit: Ux, Uy, Uz below 1e-4 and p below 1e-3, final residual.

**Fix.** Run longer or tighten settings.

### 41. Stop takes long

**Cause.** Stop waits 30 s, then kills.

**Fix.** Use **Kill now** to end at once.

### 42. `Solver is gone` button

**Cause.** The marker file `.stokesfoam-unconfirmed-process` remains.

**Fix.** Click **Solver is gone** once you verify no solver runs.

### 43. `Could not open the solver log of <run-id> (<cause>).`

**Cause.** The log is missing or outside the case folder.

**Fix.** Open the log in the case folder yourself.

### 44. Plot is empty

**Cause.** `No force-coefficient data yet — …` before the first write.

**Fix.** Wait for the solver to write data.

## Post-Processing (S-05)

### 45. Post-Processing stays Empty

**Cause.** It loads only a Converged run, or results on disk when no run is recorded.

**Fix.** Run to convergence.

### 46. `Could not read the case: <file> is damaged / incomplete …`

**Cause.** The reader supports ASCII, uncompressed, reconstructed results only.

**Fix.** Re-run with ASCII output; reconstruct.

### 47. `Could not read the mesh: the case has no constant/polyMesh.`

**Cause.** The case folder was cleaned.

**Fix.** Mesh and run again.

### 48. `Could not use the result fields: <file> does not match the mesh`

**Cause.** Mesh and results are from different runs.

**Fix.** Run again on the current mesh.

### 49. `Could not export the report: the solver is unknown (<problem>).`

**Cause.** No run record names the solver.

**Fix.** Run first.

### 50. `Nothing to export yet…`

**Cause.** Ctrl+E with no results.

**Fix.** Open a converged run.

## History and Trust (S-06)

### 51. `Could not load the change history: …`

**Cause.** History file unreadable.

**Fix.** Check the lock; click **Retry**.

### 52. `Could not save the change history to disk (<detail>). Change #<id> was not <done>.`

**Cause.** History file cannot be written.

**Fix.** Fix the folder; repeat the action.

### 53. `Could not suppress change #N: the case cannot take the rebuilt values (<problem>).`

**Cause.** The rebuilt values would be invalid.

**Fix.** Resolve the dependent change first.

### 54. `Cannot start the convergence study: the project has no core count.`

**Cause.** No core count.

**Fix.** Set it on the Mesh screen.

### 55. `Could not build the credibility record: <detail>.`

**Cause.** Missing run or study data.

**Fix.** Run, then reopen.

