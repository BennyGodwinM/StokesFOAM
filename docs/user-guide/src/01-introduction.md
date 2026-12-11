---
title: Introduction
---

# Introduction

This guide describes StokesFOAM version 0.1.0. It documents what the program does today. Where a feature is planned but not built, the text says so and marks it **Planned**. Planned features never appear inside a step-by-step procedure.

## What StokesFOAM is

StokesFOAM is a Windows desktop application that lets you run an external-aerodynamics-style [OpenFOAM]{.idx} simulation without writing OpenFOAM dictionaries by hand. You import a surface, mesh it, describe the flow, run the solver, and inspect the result. Every step is a screen in the application, and the application writes the OpenFOAM case files for you.

StokesFOAM does not contain a solver. It drives an OpenFOAM installation that you install separately inside [WSL2]{.idx} (Windows Subsystem for Linux, version 2). Two OpenFOAM releases are supported:

- OpenFOAM v2406 (the ESI/OpenCFD release), driven through `simpleFoam`.
- OpenFOAM 11 (the OpenFOAM Foundation release), driven through `foamRun -solver incompressibleFluid`.

The application itself is a native Windows program. It runs the meshing and solver programs inside your WSL2 distribution and reads their output back. It does not send data over the network, and it has no telemetry. You can use it with the network disconnected once OpenFOAM is installed.

## Who it is for

This guide is written for engineers and students who understand the physical problem they want to simulate but do not want to learn the OpenFOAM file layout first. You should be comfortable with:

- the idea of a computational mesh, and of cell quality measures such as non-orthogonality and skewness;
- basic flow quantities: freestream velocity, kinematic viscosity, turbulence intensity, lift and drag coefficients;
- installing software on Windows and using a command prompt for a few one-line commands.

You do not need to know Linux, the OpenFOAM dictionary syntax, or `snappyHexMesh` settings.

## What it is not

Read this list before you invest time in a project. Version 0.1.0 is an early release with a deliberately narrow scope.

- **It is not a general-purpose CFD front end.** The only solver family is steady incompressible RANS (`simpleFoam`), with the `kEpsilon` and `kOmegaSST` turbulence models. There is no transient, compressible, LES, heat-transfer or multiphase mode. See @sec:limits.
- **It does not read CAD.** Only STL surface files import (ASCII and binary). STEP and other CAD formats do not.
- **The flow direction is fixed.** The free stream enters along the positive X axis. Orient the geometry so that its flow direction is +X before you import it.
- **It does not replace engineering judgement.** The mesh-quality gate, the convergence study and the credibility record help you document how far to trust a result. They do not prove that a result is right.
- **It is not code-signed or packaged as an installer yet.** Both are planned.

## How the pieces fit

Three layers cooperate.

1. **The StokesFOAM window.** A Windows program with a workflow bar of six screens. It holds your project, validates your input, and writes the OpenFOAM case.
2. **WSL2 and OpenFOAM.** `blockMesh`, `snappyHexMesh`, `checkMesh`, `decomposePar`, the solver and the reconstruct tools run in a WSL2 distribution (for example Ubuntu). StokesFOAM starts them through `wsl.exe` and follows their log output.
3. **Files on disk.** Your project is a JSON file with several companion files beside it (@sec:projects). The OpenFOAM case itself is a normal OpenFOAM case folder, so you can open it in any other OpenFOAM tool.

Because the case is a normal OpenFOAM case, nothing the application does is hidden from you. The application only automates the writing and the launching.

## The six screens

The workflow bar at the top of the window has six tabs. They are meant to be used from left to right, and the application enforces the order where later steps depend on earlier ones.

| Tab on the bar | Screen | What you do there |
|---|---|---|
| Geometry | S-01 | Import an STL surface, check it is watertight, name the patches, define the flow domain and refinement boxes. |
| Mesh | S-02 | Set mesh resolution and boundary layers, generate the mesh, read the quality check. |
| Case Setup | S-03 | Assign patch roles, set flow conditions and turbulence model, choose numerical schemes, click Solve to write the case. |
| Run & Monitor | S-04 | Start, stop, resume and re-run the solver; watch residuals and force coefficients; manage run history. |
| Post-Processing | S-05 | Inspect fields on cut planes, probe values, read force breakdowns, export a report. |
| History & Trust | S-06 | Review every recorded change, suppress case-setup edits, run a mesh-convergence study, view the credibility record. |

: The six screens. {#tbl:01-1-the-six-screens}

The "S-nn" numbers come from the product's screen inventory and are used in some on-screen messages. They are not shown on the tabs themselves.

## One-page workflow map

![The main window with the workflow bar. The six tabs run left to right.](img/screens/main-window-dark.png){#fig:main-window width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

@fig:main-window shows the workflow bar. The numbered path below is the shortest route from nothing to a result. Chapter 3 walks through it click by click.

1. **Start a project.** On the Geometry tab, click **New Project**, give it a name and a unit (mm, m or in).
2. **Choose OpenFOAM.** Open **File > Settings…** and make sure an OpenFOAM installation is chosen (a single installation is chosen automatically).
3. **Import geometry.** Click **Import Geometry…** and choose a closed STL file. Fix open edges with **Repair** if the application reports loops.
4. **Name the surface.** Select faces and use **Name as patch…**. Every surface you want to treat as a wall, or to refine, needs a patch name.
5. **Define the domain.** Accept the default domain (10 chords upstream, 20 downstream) or change it. Check the **Material point** is in the air, not inside the body.
6. **Mesh.** On the Mesh tab, click **Mesh**. Read the Mesh Check table. If a check fails, use **Apply and Re-mesh** or **Override…** with a justification.
7. **Set up the case.** On Case Setup, walk through the four steps and click **Solve**. This writes the case files.
8. **Run.** On Run & Monitor, click **Run**. Watch the residual plot. When the run converges, Post-Processing opens.
9. **Inspect.** Add a cut plane, pick values, read the force breakdown, and click **Export Report…**.
10. **Record trust.** On History & Trust, review the change history. Optionally run a mesh-convergence study and attach the credibility record to the report.

## Conventions used in this guide

- Names of buttons, tabs, menu items and fields appear in **bold** exactly as they appear on screen, including the trailing ellipsis (**Import Geometry…**). Messages shown by the application are quoted in full in `code font`.
- Keyboard shortcuts are written as Ctrl+O, Shift+F5.
- `Code font` is used for file names, folder names, OpenFOAM keywords and command lines.
- Callout boxes:

::: note
A note adds a fact you may need.
:::

::: tip
A tip saves time or avoids a common mistake.
:::

::: warning
A warning marks an action that can lose data or produce a misleading result.
:::

- Figures are screenshots in the dark theme. The application also has a light theme (**Settings > General**). Screens look the same apart from colour.
- A feature labelled **Planned** is described in the project's plans but is not part of version 0.1.0.
- A feature labelled **New in this release (engine only)** exists in the program's underlying libraries but has no on-screen control yet. @sec:s06 explains the one case where this applies.

## How this guide is organised

Part 1, Getting started, covers installation, a 15-minute guided run and a tour of the window. Part 2, Workflow, has one chapter for each of the six screens, followed by chapters on projects and files, settings, and keyboard use and accessibility. Part 3, Reference, has troubleshooting entries built from the program's real messages, frequently asked questions, a full settings reference, file format descriptions, and a chapter on what version 0.1.0 does not do.

If you only have time for one chapter, read Chapter 3 and then keep Chapter 50 (Troubleshooting) open while you work.

## Licensing and trademarks

StokesFOAM is released under the MIT licence. OpenFOAM is licensed under the GNU General Public License, version 3 or later. StokesFOAM runs OpenFOAM as a separate program and does not link to it. This offering is not approved or endorsed by OpenCFD Ltd, the producer of the OpenFOAM software and owner of the OpenFOAM trademark, or by the OpenFOAM Foundation. OpenFOAM is a registered trademark of OpenCFD Ltd. The same notice appears in the **About StokesFOAM** dialog.
