---
title: "FAQ"
---

# FAQ {#sec:faq}

Short answers, grouped by topic. Each points to the chapter that has the detail.

## About the program

**Which solvers does StokesFOAM run?**

One family: steady incompressible flow. OpenFOAM v2406 runs `simpleFoam`. OpenFOAM 11 runs `foamRun -solver incompressibleFluid`.

**Does it run without WSL2?**

No. OpenFOAM runs inside a WSL2 distribution. StokesFOAM itself is a Windows program (Chapter 2).

**Which OpenFOAM versions work?**

v2406 and OpenFOAM 11. Other versions are refused with `That folder holds <version>, which StokesFOAM does not drive.`

**Is there an installer?**

No. Code signing and an installer are planned (@sec:limits).

**Does it send data anywhere?**

The project states that the workflow completes with the network off and that it has no telemetry or update check. This guide did not audit network traffic.

**What version is this guide for?**

StokesFOAM 0.1.0. `stokesfoam --version` prints `stokesfoam v0.1.0`.

## Geometry and mesh

**Which geometry formats are read?**

STL, ASCII and binary. The file dialog also lists `step` and `stp`, but a STEP file is refused with `Could not import this file: unsupported format.`

**Can I import a second geometry into the same project?**

No. There is no re-import once the project holds geometry. Create a new project.

**Can I rename or delete a patch?**

No. Patch names are fixed once created. Names must be OpenFOAM words: letters, digits and underscores.

**Which direction does the flow go?**

Along +X in this release. The chord is the X extent of the bounding box.

**How big is the domain by default?**

From the geometry bounding box: 10 chords upstream and 20 chords downstream in X; the Y and Z margins are 10 chords on each side.

**What cell size does the Mesh screen choose?**

The base cell size is the largest geometry extent divided by 2. Levels are chosen so that cells at the surface are about the smallest extent divided by 10, with the minimum level equal to the maximum.

**Why does Mesh refuse to start?**

A precondition failed, for example the material point is outside the domain, or no core count is set. The banner names the problem; Chapter 21 lists them.

**Can I override a failed mesh-quality gate?**

Yes, with a written justification. The override is recorded in the change history as `mesh_quality_override`.

**How many cores should I use?**

Any number from 1 to 256. With 1 core the mesher runs serially. A higher count decomposes the mesh with `decomposePar`.

## Case Setup and runs

**Where are the OpenFOAM files?**

In `%TEMP%\stokesfoam-case`. They are rewritten at each Solve. Back up what you need.

**Can I edit the OpenFOAM dictionaries by hand?**

After Solve the screen offers no edit buttons. If you edit the case files outside the program, Undo is refused.

**What are the default numerical schemes?**

`bounded Gauss upwind` for convection, `Gauss linear` for gradients and `Gauss linear corrected` for Laplacians.

**When is a run `Converged`?**

When the solver exits with final residuals below 1e-4 for Ux, Uy and Uz and below 1e-3 for p, or when a monitored-quantity stop rule fires.

**What does the monitored-quantity rule do?**

It stops the run when the spread of a quantity over a window, divided by the larger of the absolute mean and 1e-6, times 100, falls below your tolerance in percent. It then writes a final time step (up to 120 s).

**How do I stop a run?**

Use Run > Stop (Shift+F5). The solver gets 30 s to stop. **Kill now** ends it at once.

**Why is Post-Processing empty after a run?**

The tab opens only for a `Converged` run, or for results on disk with no run record.

**Can I move the cut plane?**

No. The plane is fixed, normal to Z, at the middle of the mesh. The viewer's **Slice** shows the mesh cut anywhere but reads no values. For other slices with values, use **View > Open in ParaView** (Ctrl+Shift+O, Chapter 29).

## History, undo and trust

**How do I undo?**

Press Ctrl+Z or choose **Edit > Undo**. Redo is Ctrl+Y, Ctrl+Shift+Z or **Edit > Redo**. Undo is refused while meshing or the solver runs, if the mesh on disk is from a different run, and if the case files were edited outside the program.

**What can I suppress in History & Trust?**

Case Setup field edits and project edits (geometry, patches, domain, refinement boxes, material point, mesh settings, core count). Mesh runs, gate overrides and actions on the history cannot be. The **Status** column of each row says `Can be suppressed` or `Cannot be suppressed: <reason>` (Chapter 25).

**Can I roll the whole project back to an earlier change?**

Yes. Click **Roll back to here** on the row of the change. Later changes stay listed, marked `Rolled back`. **Undo rollback** reverses it until you make the next edit (Chapter 25).

**What is the GCI study?**

A three-mesh study that estimates discretisation error with the Grid Convergence Index of Celik et al. [@celik2008], with the safety factor 1.25.

**Which tolerance does the study use?**

Your choice, default 3 %, any value above 0 and up to 100.

## Files, settings and automation

**Is there a Save command?**

No. The program saves after edits and every autosave interval (default 30 s, 1 to 60 s).

**Where are the settings stored?**

In `%APPDATA%\StokesFOAM\app-state.json`, with ParaView's choice in `paraview-settings.json`, Expert mode in `help-prefs.json` and your presets in the `presets` folder beside them (Chapter 27).

**Can I run cases without the window?**

Yes. `stokesfoam --headless <script>` runs a sweep. Chapter 26 gives the format and the exit codes.

**What exit codes does the command line use?**

0 success, 1 operational failure, 2 invalid invocation.

**Which parameters can a sweep vary?**

`end_time`, `delta_t`, `write_interval` and `kinematic_viscosity`.

**Does the command `stokesfoam check <path>` exist?**

No. It appears in a developer note but is not built.

**Which shortcuts exist?**

Ctrl+O, Ctrl+E, Ctrl+Z, Ctrl+Y (or Ctrl+Shift+Z), Ctrl+K, Ctrl+Shift+O, F1, F5, Shift+F5, F11, and Ctrl+=, Ctrl+- and Ctrl+0 for the interface size, plus the 3D viewer's keys. Chapter 28 lists them all.

**Can I use the program with a screen reader?**

This guide did not test one. See Chapter 28.

