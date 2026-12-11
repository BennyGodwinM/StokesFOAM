---
title: "Settings"
---

# Settings {#sec:settings}

Settings are two modal pages, **Settings > OpenFOAM** and **Settings > General**. Open them with **File > Settings…**. Each page links to the other with the buttons **General settings…** and **OpenFOAM settings…**. Escape closes the page, Tab stays inside it, and focus moves into it when it opens. Settings are stored in `%APPDATA%\StokesFOAM\app-state.json`.

## Settings > OpenFOAM {#sec:settings-openfoam}

This page chooses the OpenFOAM installation that meshing, solver runs and convergence studies use. The choice is kept between sessions.

![Settings > OpenFOAM.](img/screens/settings-openfoam-dark.png){#fig:settings-openfoam width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Installations listed depend on your WSL2 distributions.*

### Detection

On start the app looks inside each WSL2 distribution under `/usr/lib/openfoam/openfoam*` and `/opt/openfoam*`. While it looks, the page shows `Looking for WSL2 distributions and OpenFOAM installations…`. Each installation is identified by `<distribution>:<version>`, for example `Ubuntu:v2406` or `Ubuntu:11`. Supported: OpenFOAM v2406 (solver `simpleFoam`) and OpenFOAM 11 (`foamRun -solver incompressibleFluid`).

### Procedure: choose an installation

1. Choose **File > Settings…**.
2. Select an installation from the list. Click **Refresh** to search again.
3. If yours is not listed, click **Browse…** and choose the folder that contains `etc/bashrc`. Use a path under `\\wsl.localhost\<distribution>\`.
4. Click **Save**.

**Expected result.** The choice is stored and used for the next mesh, run or study.

### Messages

| Message | What to do |
|---|---|
| `No WSL2 distribution was found. Install a WSL2 …` | Install WSL2 and a distribution (Chapter 2). |
| `That folder is not an OpenFOAM installation: it has no …` | Choose the folder that holds `etc/bashrc`. |
| `That folder is not inside a WSL2 distribution. Choose a folder under \\wsl.localhost\<distribution>\.` | Browse through the `\\wsl.localhost` path. |
| `The chosen OpenFOAM installation '<key>' at <path> is missing. Choose another installation.` | The installation was removed; pick another. |
| `No OpenFOAM installation is chosen.` / `No OpenFOAM installation was found in WSL2.` | Open **Settings > OpenFOAM** (the banner has **Open Settings**). |
| `StokesFOAM is still looking for OpenFOAM installations in WSL2.` | Wait, then try again. |

: Messages on Settings > OpenFOAM. {#tbl:msg-openfoam}

::: note
There is no first-run wizard. Detection runs at start and the banners above guide you to this page.
:::

## Settings > General

![About dialog.](img/screens/about-dark.png){#fig:about width=60%}

*Source: StokesFOAM 0.1.0, dark theme (Help > About StokesFOAM).*

| Setting | Values | Default | Effect |
|---|---|---|---|
| **Theme** | Dark, Light, Follow system | Follow system | Colour theme of the window. |
| **Default unit for new projects** | mm, m, in | mm | Length unit assigned to a new project. |
| **Autosave interval (seconds)** | Whole number 1 to 60 | 30 | How often the project is saved. |

: General settings. {#tbl:general-settings}

An invalid interval shows next to the field: `The autosave interval must be a whole number of seconds from 1 to 60. Enter a number from 1 to 60.` Click **Save** to keep changes and **Close** to leave.

The interval bounds the work a crash can lose: at most the interval's seconds of edits.
