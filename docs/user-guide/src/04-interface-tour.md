---
title: Interface tour
---

# Interface tour {#sec:tour}

This chapter describes the parts of the StokesFOAM window that are the same on every screen: the title bar, the menus, the workflow bar, banners, dialogs, the docking panels on the Geometry screen, themes, units, undo and redo, and how the program tells you about saving.

![The main window on the Geometry tab, with the workflow bar at the top and the four docking panels below it.](img/screens/main-window-dark.png){#fig:main-window-tour width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

## Anatomy of the window

From top to bottom, a StokesFOAM window has these regions.

1. **Title bar.** It reads `StokesFOAM — <page heading>`, where the page heading follows the active tab (@tbl:tabs).
2. **Menu bar.** The native Windows menu bar: **File**, **Edit**, **View**, **Run**, **Window**, **Help**.
3. **Workflow bar.** The brand mark `StokesFOAM`, the six workflow tabs, and the version button `StokesFOAM v0.1.0`.
4. **Banner area.** Appears only when there is something to tell you: a failed save, a held save, a recovery notice. It sits above the page and stays visible on every tab until you dismiss it or fix the cause.
5. **Page.** The heading, then the content of the active screen.

The minimum window size is 1024 by 768 pixels. If you try to make the window smaller, it stops at that size. If the workflow bar does not fit on one line, the tabs and version button wrap onto a second line.

StokesFOAM remembers the window position and size, whether it was maximised, and the active tab. The next time it starts, it restores them and reopens the last project.

## The menu bar

| Menu | Item | Shortcut | What it does |
|---|---|---|---|
| **File** | **Open Project…** | Ctrl+O | Opens a project file (`*.stokesfoam.json`). |
| **File** | **Export Report…** | Ctrl+E | Switches to Post-Processing and writes a text report of the open run. With no converged run open, it shows the banner `Nothing to export yet: Post-Processing has no converged run open.` |
| **File** | **Settings…** | none | Opens **Settings > OpenFOAM**. |
| **File** | **Close** | none | Closes the window. |
| **File** | **Quit** | none | Quits the program. |
| **Edit** | **Undo**, **Redo**, **Cut**, **Copy**, **Paste**, **Select All** | see below | Standard operating-system edit items. |
| **View** | **Reset Layout** | none | Puts the Geometry screen's docking panels back in their default places. |
| **Run** | **Run** | F5 | Starts the solver for the case on **Run & Monitor**. |
| **Run** | **Stop** | Shift+F5 | Stops the running solver. |
| **Window** | **Minimize** | none | Minimises the window. |
| **Help** | **About StokesFOAM** | none | Opens the About dialog. |

: The menu bar. {#tbl:04-1-the-menu-bar}

::: note
**Undo and Redo through the keyboard.** Two shortcuts are wired inside the application itself: Ctrl+Z for undo and Ctrl+Shift+Z for redo. The **Edit > Undo** and **Edit > Redo** menu items are standard Windows items, and Windows may display a different key beside **Redo** (commonly Ctrl+Y). Use Ctrl+Shift+Z. The program's own messages also say "press Ctrl+Z" and "Ctrl+Shift+Z".
:::

::: note
The menu shortcuts and F5 and Shift+F5 are ignored while a dialog box is open. Close the dialog first.
:::

There is no command search box and no command palette in this version. Every action is reached through the menus, buttons and tabs described in this guide. There is also no keyboard shortcut for switching tabs, and no choice of layouts other than **Reset Layout**.

### The Edit menu

**Undo** and **Redo** act on the project (see "Undo and redo" below). **Cut**, **Copy**, **Paste** and **Select All** are the system items and work in text fields.

### The Run menu

**Run** (F5) switches to **Run & Monitor** and starts the solver, as the **Run** button there does. It does nothing while the **Run & Monitor** tab is still greyed out (**Solve** has not written the case yet) or while a run is already in progress. If no OpenFOAM installation is chosen, you get the same refusal banner as from the button. **Stop** (Shift+F5) stops the running solver and does nothing when no run is in progress.

## The workflow bar

The workflow bar holds six tabs.

| Position | Tab | Page heading | When it is available |
|---|---|---|---|
| 1 | **Geometry** | `Geometry Workspace` | Always |
| 2 | **Mesh** | `Mesh` | Always |
| 3 | **Case Setup** | `Case Setup` | After the mesh passes its quality gate, or after a recorded override. Never while a named patch has 0 faces in the mesh. |
| 4 | **Run & Monitor** | `Run & Monitor` | After **Solve** has written the case on Case Setup. |
| 5 | **Post-Processing** | `Post-Processing` | Always |
| 6 | **History & Trust** | `History & Trust` | Always |

: The workflow tabs and the title shown for each. {#tbl:tabs}

A tab that is not yet available is drawn greyed out and cannot be clicked or reached with the Tab key. Click it again after you have done the earlier step. The reason is always on the earlier screen: for **Case Setup**, the Mesh screen says `Case Setup is unlocked.` or `Case Setup stays locked until every named patch has faces in the mesh.`

If you re-mesh after finishing Case Setup, **Run & Monitor** is locked again until you click **Solve** a second time, because the mesh changed.

Entering some tabs refreshes them. **History & Trust** re-reads the history log every time you open it. **Run & Monitor** re-reads the Run History so that runs recorded by a headless script appear. **Post-Processing** checks the case folder for results.

### The version button

At the right end of the bar, the button `StokesFOAM v0.1.0` opens **About StokesFOAM**. The dialog shows the version, the active theme (`Theme: ...`) and the OpenFOAM licence notice. Press Escape or click **Close**.

## The Geometry screen's docking panels

Only the Geometry screen is built from docking panels. The other five screens are a single scrolling page.

The Geometry screen has four panels.

| Panel | Contents |
|---|---|
| **3D Viewport** | The import button, the project buttons (**New Project**, **Open Project…**), the preview and all the Geometry controls described in Chapter 20. |
| **Model Tree** | A text outline: the imported file with its triangle count, the watertight check, the patches and the refinement boxes. |
| **Properties** | Shows `No selection.` in this version. |
| **Log** | The application's own log lines, newest at the bottom. Shows `StokesFOAM log output appears here.` until a line exists. It keeps the last 500 lines. |

: The Geometry screen's docking panels. {#tbl:04-2-the-geometry-screen-s-docking-}

The default arrangement places the Model Tree at the left (22 % of the width), the Properties panel at the right (25 %) and the Log below the 3D Viewport (25 % of the height).

Drag a panel's tab to rearrange the panels, and drag the separators to resize them. The arrangement is saved in the application state file and restored at the next start. **View > Reset Layout** puts all four panels back in the default places.

::: note
In version 0.1.0 the **3D Viewport** panel on the Geometry screen shows a flat top view (X to the right, Y up) of the surface triangles. It is a selection aid, not a 3D view. The Mesh and Post-Processing screens have their own viewports.
:::

## Banners, strips and dialogs

StokesFOAM reports problems in a few consistent ways.

**Inline messages.** A field that is wrong shows its message directly beneath it, in the error colour. The message says what is wrong and what to do, for example `Inlet velocity is required. Enter a value in m/s.`

**Banners.** A banner has a problem line, a fix line and an action button. Typical buttons are **Retry**, **Dismiss** and **Open Settings**. Banners above the page (failed saves, recovery notices) apply to the whole project.

**Strips.** Two red strips can appear under the workflow bar:

- `Project saves are held (change history unwritable)` with the button **Save project anyway**. The change history could not be written, so StokesFOAM stops updating the project file to keep it from getting ahead of the history. Edits stay in memory and in recovery copies.
- `Change history is behind the saved project`, with **Hide for now**, **Show details** and **Discard the record…**. It lists edits that the project file has but the history does not, and which could not be recorded either. Chapter 26 explains both strips.

**Dialogs.** A dialog is modal. While one is open, everything behind it is disabled, including the tab bar and the keyboard shortcuts. Keyboard focus moves to the dialog's first control and Tab stays inside the dialog. Escape cancels a dialog where the dialog offers **Cancel**. When a dialog asks you to confirm something that cannot be undone, **Cancel** is the default button.

## Docking, scrolling and window size

Screens other than Geometry scroll vertically when the content is taller than the window. At the minimum window size, some tables and plots are narrower, and the page scrolls. Text size follows the Windows display scaling setting; Chapter 28 covers scaling.

## Themes

The **Theme** setting in **Settings > General** takes one of three values.

| Value | Effect |
|---|---|
| **Dark** | Always the dark colours. |
| **Light** | Always the light colours. |
| **Follow system** (default) | Uses whatever Windows is set to, and changes while the program runs when you change Windows' own setting. |

: Themes. {#tbl:04-3-themes}

The change applies at once; you do not need to restart. All colours come from one set of design tokens, so every screen follows the theme, including plots and dialogs. The screenshots in this guide use the dark theme.

Where Windows is set to reduce animation (the Windows setting that turns off animation effects), StokesFOAM detects it and switches to reduced motion. In this version that affects only the program's own motion.

## Units

A project has one length unit, chosen in the **New Project** dialog: `mm`, `m` or `in`. The default is set in **Settings > General > Default unit for new projects**, and starts as `mm`.

- Length fields on the Geometry, Mesh and Case Setup screens show the unit in their label, for example `Base cell size (mm)` or `Moment centre X (in)`.
- STL files carry no unit. The numbers in the file are read as if they were already in the project's unit. If the file was authored in a different unit, every length is wrong by that factor. The domain line on the Geometry screen has a hover text that says so.
- Flow quantities are always shown in SI units in their label: `Inlet velocity (m/s)`, `Kinematic viscosity (m^2/s)`, `Freestream density (kg/m^3)`.
- Everything written to the OpenFOAM case is converted to metres.
- There is no command that converts an existing project from one unit to another, and the unit cannot be changed after the project is created.

## Undo and redo

Ctrl+Z undoes and Ctrl+Shift+Z redoes. Undo works on the project as a whole, not on individual text boxes. It covers edits to:

- the geometry and patch naming,
- the mesh settings and the core count,
- Case Setup values.

Each undo restores the whole earlier project state, and the restored change is recorded in the change history like any other edit. A new edit after an undo discards the redo steps.

Undo is refused in these cases, and a banner says why:

- While meshing runs: `Cannot undo while meshing is running: this step depends on the case files, and the run is using them.`
- While the solver runs: the same message with `the solver is running`.
- When the earlier state would need a mesh that has since been replaced: `Cannot undo: the mesh on disk is from a different mesh run than the one this step shows, and undo cannot bring a mesh back.` The fix named in the banner is to change the settings on the Mesh Workspace and click **Re-mesh**.
- When the earlier state needs the case files rewritten, and one of them was changed outside StokesFOAM since it last wrote it, StokesFOAM does not overwrite your edit. The message tells you to leave the case as it is or to click **Solve** on Case Setup.

The same wording applies to redo, with `redo` and `Ctrl+Shift+Z`.

::: warning
Undo cannot bring back a previous mesh, a previous solver run or a deleted run record. The **Repair** confirmation also states that a repair "can't be undone". Treat it as permanent. (Wrapping a surface is different: its message says **Edit > Undo** restores the unwrapped surface and its patches.)
:::

## Saving and autosave: what you see

StokesFOAM has no Save command and no "unsaved changes" mark. Every edit is saved by a background writer. The program tells you only when something goes wrong.

- **Project file.** After every edit the project file is written in the background, history first and project second.
- **Autosave recovery segments.** At the interval in **Settings > General** (default 30 seconds, from 1 to 60) a recovery copy is also written. If the program crashes, the next start offers **Recover Project?** (Chapter 26).
- **When saving fails.** A banner appears with `The project could not be saved: <reason>.` or `The autosave could not be written: <reason>.` and the fix line `Check the project folder is writable and the disk is not full; your next edit will save again.` with a **Dismiss** button.

There is no status bar and no saving spinner. If a banner is not showing, the last edit was written.

## Opening and creating projects

Both actions are on the Geometry screen's **3D Viewport** panel (**New Project**, **Open Project…**), and **Open Project…** is also in the File menu (Ctrl+O). If the project's saves are held (the red strip described above), switching to another project first asks you to confirm with `Save anyway and switch?`. A project can be open in only one StokesFOAM window; a second attempt fails with `This project is open in another StokesFOAM window…`.

## Where the log goes

The application log (what it writes to standard error) appears in the **Log** panel. It is plain text with one line per event, beginning with the level (INFO, WARN, ERROR or DEBUG). The program is written to keep file paths out of it. The first line of every session is `StokesFOAM v0.1.0 starting`. When you ask for help with a problem, the last lines of the Log panel and the relevant `mesh-run.log` or run log are the most useful things to quote.
