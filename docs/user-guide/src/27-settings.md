---
title: "Settings"
---

# Settings {#sec:settings}

Settings are two modal pages, **Settings > OpenFOAM** and **Settings > General**. A third page, **Settings > ParaView**, is opened with **File > ParaView Settings…** and is described in Chapter 29 (@sec:paraview-settings). Open them with **File > Settings…**, or with the **Open Settings** action on a banner. Each page links to the other with the buttons **General settings…** and **OpenFOAM settings…**. Escape closes the page, Tab stays inside it, and focus returns to the control that opened it. Settings are stored in `%APPDATA%\StokesFOAM\app-state.json`, together with a backup copy `app-state.json.bak` (Chapter 53).

The application also provides **Help > About StokesFOAM**, described at the end of this chapter.

## Settings > OpenFOAM {#sec:settings-openfoam}

This page chooses the OpenFOAM installation that meshing, solver runs, convergence studies and headless runs use. The choice is kept between sessions.

![Settings > OpenFOAM.](img/screens/settings-openfoam-dark.png){#fig:settings-openfoam width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Installations listed depend on your WSL2 distributions.*

### States

| State | What you see |
|---|---|
| **Loading** | `Looking for WSL2 distributions and OpenFOAM installations…` |
| **Empty (no distribution)** | `No WSL2 distribution was found. Install a WSL2 distribution such as Ubuntu and OpenFOAM in it, then choose Refresh.` |
| **Empty (no installation)** | `No OpenFOAM installation was found in WSL2 distribution '<name>'. Install OpenFOAM v2406 or OpenFOAM 11 in it, then choose Refresh.` |
| **Populated** | Each distribution with its installations, and the chosen one marked. |
| **Folder check** | `Checking the folder…` while **Browse…** is verified. |

: States of Settings > OpenFOAM. {#tbl:settings-of-states}

### Detection

On start the app looks inside each WSL2 distribution under `/usr/lib/openfoam/openfoam*` and `/opt/openfoam*`. For each `etc/bashrc` it reads the OpenFOAM version. Each installation is identified by `<distribution>:<version>`, for example `Ubuntu:v2406` or `Ubuntu:11`. Supported versions: OpenFOAM v2406, which runs `simpleFoam`, and OpenFOAM 11, which runs `foamRun -solver incompressibleFluid`.

### Procedure: choose an installation

1. Choose **File > Settings…**. The page **Settings > OpenFOAM** opens.
2. Select an installation from the list. Click **Refresh** to search again.
3. Click **Save**.

**Expected result.** The choice is stored. The next mesh, run or study uses it.

### Procedure: add an installation in a non-standard folder

1. Click **Browse…** and choose the folder that contains `etc/bashrc`. Use a path under `\\wsl.localhost\<distribution>\`.
2. Wait for `Checking the folder…` to finish.
3. Click **Save**.

**Expected result.** The installation appears in the list and is chosen. It is kept in the list of added installations.

### Messages

| Message | What to do |
|---|---|
| `That folder is not an OpenFOAM installation: it has no etc/bashrc. Choose the folder that contains etc/bashrc.` | Choose the folder that holds `etc/bashrc`. |
| `That folder is not inside a WSL2 distribution. Choose a folder under \\wsl.localhost\<distribution>\.` | Browse through the `\\wsl.localhost` path. |
| `That folder holds <version>, which StokesFOAM does not drive. Choose an OpenFOAM v2406 or OpenFOAM 11 installation.` | Pick a supported version. |
| `That folder could not be checked in WSL2 distribution '<name>' (<detail>). Make sure the distribution starts with 'wsl -d <name>', then choose Browse… again.` | Start the distribution from a terminal and retry. |
| `The chosen OpenFOAM installation '<key>' at <path> is missing. Choose another installation.` | The installation was removed; pick another. |
| `No OpenFOAM installation is chosen.` / `No OpenFOAM installation was found in WSL2.` | Open **Settings > OpenFOAM** from the banner action **Open Settings**. |
| `StokesFOAM is still looking for OpenFOAM installations in WSL2.` | Wait, then try again. |

: Messages on Settings > OpenFOAM. {#tbl:msg-openfoam}

::: note
There is no first-run wizard. Detection runs at start. Banners that need an installation carry an **Open Settings** action that opens this page.
:::

## Settings > General

This page holds three application-wide settings. Changes take effect when you click **Save**. **Close** (or Escape) discards unsaved edits.

| Setting | Values | Default | Effect |
|---|---|---|---|
| **Theme** | Dark, Light, Follow system | Follow system | Colour theme of the window. |
| **Default unit for new projects** | mm, m, in | mm | Length unit offered when you create a project. Existing projects keep their unit. |
| **Reduce motion** | On, off | Off | Makes every animation instant (@sec:keys-motion). Reduced motion is also on when Windows animations are off. |
| **Autosave interval (seconds)** | Whole number from 1 to 60 | 30 | How often the project is autosaved. |

: General settings. {#tbl:general-settings}

### Procedure: change the theme

1. Open **File > Settings…**, then **General settings…**.
2. Under **Theme**, choose Dark, Light or Follow system.
3. Click **Save**.

**Expected result.** The window switches theme at once. **Follow system** takes the Windows app-mode setting. The theme is stored and restored at the next start.

### Procedure: change the autosave interval

1. Open **Settings > General**.
2. Enter a whole number of seconds from 1 to 60 in **Autosave interval (seconds)**.
3. Click **Save**.

**Expected result.** The new interval applies to later autosaves. An invalid value shows `The autosave interval must be a whole number of seconds from 1 to 60. Enter a number from 1 to 60.` next to the field and focus moves to the field.

The interval bounds the work a crash can lose. A crash costs at most that many seconds of edits, plus the time since the last edit.

### Messages

| Message | Cause | What to do |
|---|---|---|
| `The autosave interval must be a whole number of seconds from 1 to 60. Enter a number from 1 to 60.` | The field is empty, not a whole number, or out of range. | Enter 1 to 60. |
| `The autosave could not be written` | The recovery file cannot be written. | Make the project folder writable and free disk space. |
| `The project could not be saved` | The project file cannot be written. | Same. |

: Messages on Settings > General. {#tbl:msg-general}

## About

**Help > About StokesFOAM** opens a small dialog. It shows `StokesFOAM v0.1.0`, the current theme, the OpenFOAM notice and the ParaView notice. The notice states that OpenFOAM is licensed under GPL-3.0-or-later, that it runs as a separate program and is not linked into StokesFOAM, that StokesFOAM is not approved or endorsed by OpenCFD Ltd or the OpenFOAM Foundation, and that OpenFOAM is a registered trademark of OpenCFD Ltd. The ParaView notice reads: `Open in ParaView starts your own ParaView installation as a separate program; ParaView is licensed under the BSD 3-Clause License and is not part of StokesFOAM.` and `StokesFOAM is not approved or endorsed by Kitware, Inc. ParaView is a trademark of Kitware, Inc.` Click **Close** or press Escape.

![The About dialog.](img/screens/about-dark.png){#fig:about width=60%}

*Source: StokesFOAM 0.1.0, dark theme.*

## What is stored where

All files are in `%APPDATA%\StokesFOAM\`.

| Item | Stored in |
|---|---|
| Theme, default unit, reduce motion, autosave interval | `app-state.json`, key `general` |
| OpenFOAM choice and added installations | `app-state.json`, key `openfoam` |
| Window position, size, maximised state | `app-state.json`, key `window` |
| Dock layout of the Geometry stage | `app-state.json`, key `layout` |
| Dock layouts of the other stages, detached windows, hidden panels, UI zoom, full screen, saved layouts | `app-state.json`, key `workspace` |
| Last tab shown | `app-state.json`, key `active_tab` |
| Edits that could not be written to a project's history | `app-state.json`, key `unrecorded_history` |
| ParaView choice and added installations | `paraview-settings.json` (and `.bak`), Chapter 29 |
| Expert mode on or off | `help-prefs.json` |
| Your own presets | the folder `presets\` (Chapter 4, @sec:tour-presets-values) |
| Last project | `app-state.json`, keys `last_project_dir` and `last_project_name` |

: Application state. {#tbl:app-state}

To start from defaults, close the application and rename `app-state.json` and `app-state.json.bak`. The next start uses defaults.

::: warning
Renaming the state file also forgets the OpenFOAM choice and the last project. The projects themselves are not touched.
:::
