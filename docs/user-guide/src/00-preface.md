---
title: Preface
summary: What this guide covers, who it is for, and how to read it.
---

This guide documents **StokesFOAM**, a Windows-native graphical front end for OpenFOAM. It is
written for CFD engineers who today edit OpenFOAM dictionaries by hand and want a guided,
change-tracked path from geometry to a validated result: import and repair, meshing, case setup,
running with live monitoring, post-processing, and the numerical-trust records that show a result
can be relied on.

StokesFOAM drives OpenFOAM v2406 and OpenFOAM 11 running under WSL2 on the same machine. It never
links OpenFOAM's code: it writes plain OpenFOAM case files and runs the solvers as separate
programs, so every case it produces can also be opened, edited and run without it.

# Who this guide is for {#sec:audience}

* **New to OpenFOAM:** start with the [Quick start](quickstart.md) for a first result in about
  fifteen minutes. Then read the theory chapters in Part II as each topic comes up.
* **Experienced with OpenFOAM:** read the [Interface tour](interface-tour.md), then go straight to
  the screen chapters in Part III. Each one shows which dictionary entries a field writes, so you
  can check the generated case against what you would have written by hand.
* **Responsible for a result** (reviewing, signing off, or reproducing one): read
  [Numerical trust](numerical-trust.md) and the
  [S-06 History & Trust](s06-history-trust.md) chapter. Then work through the
  [reproducible headless study](example-reproducible-study-headless.md).

# How the guide is organised {#sec:organisation}

The guide has five Parts.

| Part | What it covers |
|---|---|
| I. Getting started | Installation, a first result in fifteen minutes, and the layout of the window. |
| II. Concepts and theory | The CFD, turbulence, meshing and numerics behind each setting, forces and coefficients, and how StokesFOAM estimates numerical uncertainty. |
| III. Screens | One chapter for each of the six workflow screens (S-01 to S-06), plus projects, settings, keyboard use and ParaView. |
| IV. Examples | Short recipes for single tasks, and six complete worked projects, from a 2D backward-facing step to a headless parameter study. |
| V. Reference | Troubleshooting, questions, every setting, file formats, known limitations, and the conventions this guide follows. |

Each screen chapter follows the same pattern: what the screen is for, a labelled screenshot, the
steps for the common task, then every control in detail. Help buttons in the application (the
**?** next to a field, or [F1]{.kbd}) open the matching section of this guide.

# Conventions {#sec:conventions}

Menu paths are written *File > Open*, keyboard shortcuts as [Ctrl]{.kbd}+[O]{.kbd}, file
and dictionary names as `controlDict`, and literal values as `0.05`. Warnings, tips and notes
appear in marked boxes. Screenshots come in a dark and a light variant. The web edition shows the
one that matches your theme, and the PDF always uses the light one. All screenshots were taken
from the real application by its headless capture mode, not drawn by hand.

Units are SI throughout, as in OpenFOAM: metres, seconds, kilograms, pascals and kelvin. Where a
field accepts other units, the screen chapter says so.

# Versions {#sec:versions}

This edition matches the StokesFOAM version shown on its title page. The web edition has a version
switcher for older releases. What has changed in each release is listed in the project's
`CHANGELOG.md`, and features that are planned but not yet built are listed in
[Limitations and roadmap](limitations-and-roadmap.md).

StokesFOAM is released under the MIT License. OpenFOAM is distributed under the GPL by its own
authors and is installed separately; the License appendix gives both notices.
