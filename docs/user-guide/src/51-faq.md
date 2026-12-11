---
title: "FAQ"
---

# FAQ {#sec:faq}

**Which solvers does StokesFOAM run?** One family: steady incompressible flow. OpenFOAM v2406 runs `simpleFoam`. OpenFOAM 11 runs `foamRun -solver incompressibleFluid`.

**Does it run on Windows without WSL2?** No. OpenFOAM runs inside WSL2 (Chapter 2).

**Which geometry formats are read?** STL, ASCII and binary. There is no STEP import.

**Which direction does the flow go?** Along +X in this release. The chord is the X extent.

**Where are my case files?** In `%TEMP%\stokesfoam-case`. The project files are in Documents (Chapter 26).

**Is there a Save command?** No. The app saves after edits and on the autosave interval (default 30 s, range 1 to 60 s).

**Can I edit the OpenFOAM dictionaries by hand?** After Solve the screen offers no edit buttons. Edits made outside the app stop Undo from working.

**Can I undo?** Yes: Ctrl+Z and Ctrl+Shift+Z. Undo is refused while meshing or the solver runs.

**Can I roll back geometry changes?** Not yet. Only Case Setup edits can be suppressed (@sec:s06). Rollback is engine-only.

**Why is Post-Processing empty after a run?** Only a Converged run opens it.

**Can I run several cases at once?** Yes, headless, with `concurrency` in a sweep script (@sec:headless).

**Is there an installer?** No. Code signing and an installer are planned (@sec:limits).

**Does the guide match my version?** It describes StokesFOAM 0.1.0.
