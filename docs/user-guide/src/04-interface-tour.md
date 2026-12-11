---
title: Interface tour
---

# Interface tour {#sec:tour}

This chapter describes the parts of the StokesFOAM window that are the same on every screen: the menus, the workflow bar, the command palette, the workspace of docking panels and detachable windows, the 3D viewer, help and Expert mode, presets, banners and dialogs, themes, units, undo and redo, and saving.

![The main window on the Geometry tab, with the workflow bar at the top and the four docking panels below it.](img/screens/main-window-dark.png){#fig:main-window-tour width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

## Anatomy of the window

From top to bottom, a StokesFOAM window has these regions.

1. **Title bar.** It reads `StokesFOAM — <page heading>`, where the page heading follows the active tab (@tbl:tabs).
2. **Menu bar.** The native Windows menu bar: **File**, **Edit**, **View**, **Run**, **Window**, **Help**.
3. **Workflow bar.** The brand mark `StokesFOAM`, the six workflow tabs, the version button `StokesFOAM v0.1.0` and a search pill that shows `Ctrl+K` and opens the command palette.
4. **Banner area.** Appears only when there is something to tell you: a failed save, a held save, a recovery notice. It sits above the page and stays visible on every tab until you dismiss it or fix the cause.
5. **Page header.** A small label, the page heading and a one-line subtitle. At its right: **Help (F1)** and the **Expert** switch (@sec:tour-help).
6. **Page.** The active screen. On Geometry it is a set of docking panels; on the other tabs it is the screen, with any tools you have docked beside it (@sec:tour-workspace).
7. **Status bar.** `PROJECT` and the project name (or `No project open`); `OpenFOAM ready` or `OpenFOAM not set up`; `Run in progress` with a spinner, or `No run active`; `Saves held` when project saves are held; and at the right, `Ctrl+K  commands`.

The minimum window size is 1024 by 768 pixels. If you try to make the window smaller, it stops at that size. When the workflow bar does not fit, it drops the icons of the inactive tabs and tightens its spacing.

StokesFOAM remembers the window position and size, whether it was maximised or full screen, the UI zoom, the active tab and every panel's place. The next time it starts, it restores them and reopens the last project (@sec:tour-restore).

## The menu bar

| Menu | Item | Shortcut | What it does |
|---|---|---|---|
| **File** | **Open Project…** | Ctrl+O | Opens a project file (`*.stokesfoam.json`). |
| **File** | **Export Report…** | Ctrl+E | Switches to Post-Processing and writes a text report of the open run. With no converged run open, it shows the banner `Nothing to export yet: Post-Processing has no converged run open.` |
| **File** | **Settings…** | none | Opens **Settings > OpenFOAM** (Chapter 27). |
| **File** | **ParaView Settings…** | none | Opens **Settings > ParaView** (Chapter 29). |
| **File** | **Close** | none | Closes the window. |
| **File** | **Quit** | none | Quits the program. |
| **Edit** | **Undo** | Ctrl+Z | Undoes the last project edit (@sec:tour-undo). |
| **Edit** | **Redo** | Ctrl+Y | Redoes it. Ctrl+Shift+Z also redoes. |
| **Edit** | **Cut**, **Copy**, **Paste**, **Select All** | system | Standard Windows items; they act in text fields. |
| **View** | **Full Screen** | F11 | Fills the screen; F11 again restores the window. |
| **View** | **Zoom In**, **Zoom Out**, **Actual Size** | Ctrl+=, Ctrl+-, Ctrl+0 | Changes the UI zoom (@sec:tour-zoom). |
| **View** | **Workspace** > **Geometry**, **Mesh**, **Setup**, **Run**, **Results** | none | Applies a built-in workspace (@sec:tour-presets). |
| **View** | **Layouts…** | none | Opens **Workspace Layouts** (@sec:tour-layouts). |
| **View** | **Tools** > **3D Viewport**, **Model Tree**, **Properties**, **Log**, **Residuals**, **Mesh Quality**, **3D View 2** | none | Shows a tool (@sec:tour-tools). |
| **View** | **Dock All Windows** | none | Docks every detached window back. |
| **View** | **Reset Layout** | none | Returns every stage to its default layout and docks every detached window. |
| **View** | **Open in ParaView** | Ctrl+Shift+O | Opens the current view in ParaView (Chapter 29). |
| **Run** | **Run** | F5 | Starts the solver for the case on **Run & Monitor**. |
| **Run** | **Stop** | Shift+F5 | Stops the running solver. |
| **Window** | **Minimize** | none | Minimises the window. |
| **Help** | **Help Topics** | F1 | Opens the help panel at the topic of the screen on show. |
| **Help** | **About StokesFOAM** | none | Opens the About dialog. |

: The menu bar. {#tbl:04-1-the-menu-bar}

::: note
While a dialog is open, the menu items and shortcuts are ignored, except **Full Screen**, the three zoom items and **About StokesFOAM**. Close the dialog first.
:::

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

A tab that is not yet available is drawn greyed out and cannot be clicked or reached with the Tab key. The reason is always on the earlier screen: for **Case Setup**, the Mesh screen says `Case Setup is unlocked.` or `Case Setup stays locked until every named patch has faces in the mesh.`

If you re-mesh after finishing Case Setup, **Run & Monitor** is locked again until you click **Solve** a second time, because the mesh changed.

Entering some tabs refreshes them. **History & Trust** re-reads the history log every time you open it. **Run & Monitor** re-reads the Run History so that runs recorded by a headless script appear. **Post-Processing** checks the case folder for results.

The version button `StokesFOAM v0.1.0` opens **About StokesFOAM**. The dialog shows the version, the active theme (`Theme: ...`), the OpenFOAM notice and the ParaView notice. Press Escape or click **Close**.

## The command palette {#sec:tour-palette}

Press **Ctrl+K**, or click the search pill in the workflow bar, to open the command palette. It lists the app's commands with their shortcuts.

![The command palette with the query "lay" typed.](img/screens/command-palette-dark.png){#fig:command-palette width=70% fig-alt="The command palette over the Geometry screen: a search field with 'lay' typed, above the one matching command, Reset Layout."}

1. Type part of a command's name in the field (`Type a command`). Every word you type must appear in the name; case does not matter. `exp rep` finds **Export Report…**.
2. Move the selection with the Up and Down arrows.
3. Press Enter, or click a row, to run it.

Escape, or a click outside the palette, closes it. Focus then returns to the control that had it. When nothing matches, the palette says `No command matches. Clear the search to list them all.`

| Command | Shortcut | Available |
|---|---|---|
| **Go to Geometry** … **Go to History & Trust** (one per tab) | none | When the tab is available |
| **Open Project…** | Ctrl+O | Always |
| **Export Report…** | Ctrl+E | Always |
| **Run** | F5 | Always |
| **Stop** | Shift+F5 | While a run is in progress |
| **Undo** | Ctrl+Z | Always |
| **Redo** | Ctrl+Y | Always |
| **Settings…** | none | Always |
| **Open in ParaView** | Ctrl+Shift+O | On Mesh, Run & Monitor and Post-Processing |
| **ParaView Settings…** | none | Always |
| **Reset Layout** | none | Always |
| **Help Topics** | F1 | Always |
| **About StokesFOAM** | none | Always |

: Commands in the palette, in the order listed. {#tbl:palette}

A command that is not available is listed greyed out and does not run. The **Go to** commands are the only keyboard route to switch tabs.

## The workspace {#sec:tour-workspace}

Each workflow tab is a **stage** with its own dock of panels. The Geometry stage is built from four panels. The other stages start as their screen alone; you can dock tools beside the screen. Panels can be rearranged, resized, hidden, collapsed, floated inside the main window, or detached into windows of their own.

### Tools {#sec:tour-tools}

| Tool | Contents | Where it can dock |
|---|---|---|
| **3D Viewport** | On Geometry: the import and project buttons, the 3D view and every Geometry control (Chapter 20). | Geometry |
| **Model Tree** | A text outline: the imported file with its triangle count, the watertight check, the patches and the refinement boxes. | Geometry |
| **Properties** | `No selection.` in this version. | Geometry |
| **Log** | The application's own log lines, newest at the bottom. `StokesFOAM log output appears here.` until a line exists. It keeps the last 500 lines. | Every stage |
| **Residuals** | The residual plot of the current run. Empty: `No residuals yet. Start a run on the Run & Monitor screen (F5) to plot them here.` | Every stage |
| **Mesh Quality** | The mesh checks, with **Check**, **Value**, **Limit** and **Result**, headed `All N checks pass.` when they do. Empty: `No mesh checks yet. Generate a mesh on the Mesh screen to see its quality here.` | Every stage |
| **3D View 2** | A second 3D view of the current mesh with its own camera, for example on another monitor. | Every stage |

: Tools. {#tbl:04-2-the-geometry-screen-s-docking-}

**View > Tools** shows a tool in the current stage. A tool that cannot dock there opens in the Geometry stage. A tool that is already in a detached window stays there. The screens themselves (Mesh, Case Setup, Run & Monitor, Post-Processing, History & Trust) cannot be hidden or detached.

The default Geometry layout puts the Model Tree at the left (17 % of the width), the Properties panel at the right (13 %) and the Log below the 3D Viewport (15 % of the height).

### Arranging panels

- **Move.** Drag a panel's tab to another place in the dock.
- **Resize.** Drag the separator between two panels.
- **Tab menu.** Right-click a panel's tab for **Detach to New Window**, **Collapse to Rail** or **Expand** (side and bottom panels), **Open Tool** (a submenu of the tools), **Layouts…**, **Float in Main Window** and **Hide Panel**.
- **Hide.** **Hide Panel** removes a panel. **View > Tools** or **Reset Layout** brings it back.

### Detached windows

Drag a tab out of the main window, or choose **Detach to New Window** on its tab, to open the tool in a window of its own. The window is titled `StokesFOAM — <tool>`, for example `StokesFOAM — Residuals`. Move it to another monitor if you have one.

A window torn off by dragging opens where you dropped the tab. A window opened with **Detach to New Window** opens over the middle of the main window; each further one opens a little lower and to the right, so none hides another. A window is always kept on a visible display. A restored layout puts each detached window back where it was saved. The detached **Residuals** window draws the same plot as Run & Monitor: the same colour for each field and the same `1e-n` residual axis.

![A detached Residuals window, moved over the Run & Monitor screen.](img/screens/detached-window-dark.png){#fig:detached-window width=80% fig-alt="A window titled StokesFOAM — Residuals over the Run & Monitor screen, with a header holding a grip, an Always on top check box and a Dock Back button, above the residual plot."}

The window's header holds:

- a grip: drag it onto the main window to dock the tool there;
- **Always on top**: keeps the window above the main window;
- **Dock Back**: returns the tool to the stage it came from.

Closing the window also docks the tool back. A tool is never lost. **View > Dock All Windows** docks every detached window at once. The app's shortcuts, including F11, work in a detached window.

### Built-in workspaces {#sec:tour-presets}

**View > Workspace** applies a built-in arrangement to one stage and switches to that stage when it is available.

| Workspace | Stage | Arrangement |
|---|---|---|
| **Geometry** | Geometry | The 3D Viewport as large as possible: Model Tree at the left, Properties and Log tabbed together at the right. |
| **Mesh** | Mesh | Mesh Quality at the right, the Log below. |
| **Setup** | Case Setup | The Log below. |
| **Run** | Run & Monitor | Residuals at the right, the Log below. |
| **Results** | Post-Processing | 3D View 2 at the right, the Log below. |

: Built-in workspaces. {#tbl:workspaces}

The change of layout is animated, or instant with reduced motion (Chapter 28).

### Saved layouts {#sec:tour-layouts}

**View > Layouts…** opens the **Workspace Layouts** window. A saved layout records every stage's dock, the detached windows and the hidden panels.

![The Workspace Layouts window with two saved layouts.](img/screens/workspace-layouts-dark.png){#fig:workspace-layouts width=70% fig-alt="The Workspace Layouts window: five built-in workspace buttons, a list of saved layouts with Apply, Update, Rename and Delete buttons, a name field with Save, and a Reset Layout button."}

- **Built-in workspaces, one per workflow stage:** a button per built-in workspace.
- **Saved layouts (n of 20):** one row per layout with **Apply**, **Update** (saves the current layout under that name), **Rename** and **Delete…**. With none: `No saved layouts yet. Save the current one below.`
- **Save current layout as:** a name field and **Save**. Enter also saves.
- **Reset Layout**: every stage back to its default layout; detached panels dock back.

**Delete…** asks `Delete this layout?` with `The layout '<name>' is deleted. This cannot be undone.` **Cancel** has focus. Escape closes an open rename or confirmation first, then the window.

| Message | Fix |
|---|---|
| `Type a name for the layout.` | Enter a name. |
| `Use a name of at most 40 characters.` | Shorten it. |
| `A layout named '<name>' exists. Choose another name, or use Update on it.` | Pick another name, or click **Update** on that row. |
| `20 layouts are saved, the most there can be. Delete one first.` | Delete a layout. |

: Layout name messages. {#tbl:layout-messages}

### Small windows {#sec:tour-small}

At the 1024 by 768 minimum, every panel keeps a minimum size. A side panel that would be narrower than 110 points, or a bottom panel shorter than 64 points, is drawn as a **rail**: a thin strip with the tool's icon and name. Click the rail to expand the panel (its hover text is `Expand <tool>`). When the window grows again, your own panel sizes return. Screens other than Geometry scroll vertically instead of clipping.

### Full screen and UI zoom {#sec:tour-zoom}

**F11** (or **View > Full Screen**) fills the screen; press it again to return.

The UI zoom scales every control and text, independent of the Windows display scaling. **Ctrl+=** (or Ctrl++) zooms in, **Ctrl+-** zooms out, **Ctrl+0** returns to 100 %. The steps are 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250 and 300 %. The zoom works while a dialog is open. Each change shows the new percentage, such as `Zoom 125%`, at the top of the window for about a second and a half; it fades out, or disappears at once when reduced motion is on. While the zoom is not 100 %, the status bar also shows it.

### What is restored at the next start {#sec:tour-restore}

The application state file keeps every stage's dock, each detached window (its monitor, position, size, maximised state and **Always on top**), the hidden panels, the UI zoom, full screen and the saved layouts. A window whose monitor is gone is moved onto a visible display. A saved dock that cannot be used falls back to the default, and the Log says so.

## The 3D viewer {#sec:tour-viewer}

The same 3D viewer appears on Geometry, Mesh and Post-Processing, and in **3D View 2**. A bar of menus and buttons sits above the view.

![The 3D viewer's toolbar with the View menu open.](img/screens/viewer-menus-dark.png){#fig:viewer-menus width=80% fig-alt="The 3D viewer: a toolbar with Display, Colour, Select, Tools and View menus and Fit, Persp, 2D, Slice and Image buttons; the View menu lists the standard views, fit commands, rotation styles, projection, saved views and the shortcuts."}

| Control | What it does |
|---|---|
| **Fit** | Fits the whole model in the view (F). |
| **Persp** / **Ortho** | Toggles perspective and orthographic projection (P). Disabled in 2D. |
| **2D** | Orthographic view along the mesh's thin axis, rotation locked; for 2D and axisymmetric cases. A drag then pans. |
| **Slice** | Cuts the model with a plane. Drag the handle to move it. |
| **Image…** | Exports a PNG of the view, at 1×, 2× or 4× and with an optional transparent background (@sec:tour-viewer-image). |

: Toolbar buttons. {#tbl:viewer-buttons}

### Navigation

| Input | Action |
|---|---|
| Drag | Rotate |
| Shift+drag, middle drag, right drag | Pan |
| Ctrl+drag | Zoom |
| Wheel | Zoom towards the point under the pointer |
| Double-click | Rotate about the point clicked |
| Click a face of the view cube | Go to that standard view |
| F / Shift+F | Fit all / fit the selection |
| I | Isometric view |
| X, Y, Z (Shift for the opposite side) | Look along an axis |
| P | Perspective or orthographic |
| W / E / S | Wireframe / surface with edges / smooth or flat shading |
| Arrow keys | Rotate; with Shift, pan; with Alt, roll |
| + / - | Zoom in / out |
| Enter or Space | Pick at the centre of the view |
| Escape | Clear the selection, measurements and the query |

: Viewer navigation. {#tbl:viewer-navigation}

The keys act while the pointer is over the view or the view has keyboard focus. Ctrl combinations go to the app, not the view. The **View** menu lists the same keys under **SHORTCUTS**. Where a drag selects faces (Geometry, Chapter 20, or **Select > Box region** / **Lasso region**), a left drag selects: Ctrl+drag adds to the selection and Shift+drag removes from it. The right button then rotates and the middle button pans.

### Menus

- **Display.** **Surface**, **Surface with edges**, **Wireframe** or **Points**; **Feature edges**; **Smooth shading**; **Opacity**; **Edge width**; **Point size** (Points only); **X-ray highlighted cells**; **View cube**, **Axis triad**, **Scale bar** and **Colour legend**; **Show all patches** when a patch is hidden.
- **Colour.** **Solid colour**; **By patch** (or `By patch (no patches yet)`); **Result colours** where the screen supplies them (Post-Processing).
- **Select.** **PICK MODE**: **Face**, **Cell**, **Patch**, **Point**, **Edge**, **Box region** or **Lasso region**. Then **Clear selection (Esc)**, **Select all**, **Drag selects a box** and the count `N faces selected`.
- **Tools.** **Select**, **Probe (point and value)**, **Measure distance**, **Measure angle**, **Clear measurements**. **CLIP**: **Clip plane** (axis X, Y, Z or View, a position slider, **Flip side**) and **Clip box**. **SLICE**: **Slice** with axis, position and **Clip model at slice**.
- **View.** **STANDARD VIEWS** (+X, −X, +Y, −Y, +Z, −Z, Iso); **Fit all (F)**; **Fit selection (Shift+F)**; **Turntable rotation** or **Trackball rotation**; **Perspective** or **Orthographic**; **Save view** (saved as `View 1`, `View 2`…; click one to return to it, × deletes it); **SHORTCUTS**.

![The Colour menu on Post-Processing, with the result fields p and |U|.](img/screens/viewer-menu-colour-dark.png){#fig:viewer-menu-colour width=80% fig-alt="The Colour menu: Solid colour, By patch (no patches yet), the fields p and |U| with p chosen, the colour map Viridis, Auto range with the minimum and maximum, Log scale and Bands."}

*Source: StokesFOAM 0.1.0, dark theme.*

![The Select menu on Geometry.](img/screens/viewer-menu-select-dark.png){#fig:viewer-menu-select width=80% fig-alt="The Select menu: PICK MODE with Face chosen, then Cell, Patch, Point, Edge, Box region and Lasso region, followed by Clear selection (Esc), Select all and Drag selects a box."}

*Source: StokesFOAM 0.1.0, dark theme.*

Right-click the view for a context menu. Over the model: **Query here**, **Rotate about this point**, **Select patch “<name>”**, **Hide patch “<name>”**, **Isolate patch** and **Copy coordinates**. With a selection: **Fit selection** and **Clear selection**. Always: **Show all patches** (when one is hidden), **Fit all** and the **Standard view** submenu. A screen can add its own items at the top, such as **Name as patch…** on Geometry.

### Export an image {#sec:tour-viewer-image}

1. Set up the view.
2. Click **Image…**. A popover **EXPORT IMAGE** opens. Choose the **Scale**, **1×**, **2×** (the default) or **4×** the size of the view on screen; the pixel size is shown below it. Tick **Transparent background** for a PNG with no background.
![The EXPORT IMAGE popover, at 2× with the pixel size below the scale.](img/screens/viewer-image-export-dark.png){#fig:viewer-image-export width=80% fig-alt="The Image popover under the viewer toolbar: EXPORT IMAGE, Scale 1×, 2× (chosen) and 4×, the size 3120 × 997 px, Transparent background and Save PNG…."}

*Source: StokesFOAM 0.1.0, dark theme.*

3. Click **Save PNG…**. The Windows dialog **Export view image** opens with the filter **PNG image** and the name `view.png`.
4. Choose a folder and a name, then click **Save**.

**Expected result.** The view's status reads `Saved <name>`. The PNG has the chosen scale and background. If the file cannot be written: `Could not export the image: <reason>. Choose another folder and try again.`

Without a GPU renderer the view shows `3D view (no GPU renderer)` and **Save PNG…** reports `Image export needs the GPU renderer.`

## Help and Expert mode {#sec:tour-help}

### The help panel

Press **F1**, or click **Help (F1)** in the page header, to open the help panel at the right of the window. It opens on the topic for the current screen. Click the ⓘ beside a field to open that field's topic. The screen stays usable beside the panel.

![The help panel open beside the Mesh screen.](img/screens/help-panel-dark.png){#fig:help-panel width=90% fig-alt="The Mesh screen with the help panel on the right: a search field, the topic title, and the sections What this does, How to choose, Typical, Unit, Risk of a wrong value and OpenFOAM entry."}

A topic has these parts, where they apply: a summary, **What this does** with the **Effect**, **How to choose**, **Unit**, **Typical**, **Risk of a wrong value**, a table of typical values by **Case**, **Theory**, **OpenFOAM entry**, **Related** topics and **Learn more in the user guide**. **Learn more** opens this guide in your browser: the installed copy when there is one, otherwise the published site. Nothing is fetched until you click.

- **Search help** finds topics by option or term, for example `expansion`. With no match: `No topic matches '<query>'.`
- **Back** returns to the previous topic. **Close**, F1 again, or Escape (with focus in the panel) closes it. Focus returns to the control that had it.
- F1 from the keyboard puts focus in the search field.

### Expert mode and Show advanced

The **Expert** switch in the page header shows, on every screen, the advanced options, their OpenFOAM dictionary names and the dictionary preview. It is off by default and kept between sessions in `help-prefs.json`, in the same folder as the application state file.

With Expert off, a section with advanced options has a **Show advanced** button. It reveals that section only, under the heading `Advanced (fixed by StokesFOAM)` and the tag `ADVANCED`. These values are written as shown.

The **Dictionary preview** sits in the advanced section of Mesh, Case Setup and Run & Monitor. It shows the files StokesFOAM would write from the values on screen now. Click **Generate preview**, then choose a file and **Copy** it if needed. When you change a value afterwards, the preview says `Values changed since this preview. Refresh to see what will be written.`; click **Refresh preview**. The preview is read-only and uses the same writer as Mesh, Solve and Run.

## Presets {#sec:tour-presets-values}

A **preset** is a named set of values for one part of the setup. Each preset row shows the tag `Preset`, one chip per preset, and **Presets…**.

| Where | Kind | Built-in presets |
|---|---|---|
| Mesh | Mesh resolution and layers | **Coarse**, **Medium**, **Fine**, **Fine + layers** |
| Case Setup, Numerics step | Discretisation schemes | **Robust start**, **Standard**, **Accurate** |
| Case Setup, Boundary Conditions step | Inflow turbulence | **Low (1%)**, **Medium (5%)**, **High (10%)** |
| Run & Monitor | Convergence rule | **Quick look**, **Converged**, **Tight convergence** |

: Preset rows. {#tbl:presets}

Hover a chip for its description. The chip that matches the values on screen is highlighted. When none matches, a **Custom** chip is shown.

### Procedure: apply a preset

1. Click a preset's chip. The dialog **Apply preset '<name>'?** lists each field it changes, with **Field**, **Current** and **Preset**. If nothing changes it says `The values on screen already match this preset. Nothing changes.`
2. Click **Apply**, or **Cancel** (Escape).

**Expected result.** `Applied '<name>'. Undo (Ctrl+Z) reverts it.` (On Run & Monitor: `Applied '<name>' to the convergence settings.`)

### Your own presets

**Presets…** opens a menu. Rename, Duplicate, Delete and Export act on the preset last chosen, or on the matching one; its name is shown in the item.

| Item | What it does |
|---|---|
| **Save as my preset…** | Saves the values on screen under a **Preset name**. |
| **Rename…** | Renames one of your presets. |
| **Duplicate** | Copies a preset as `<name> copy`. Use this to change a built-in one. |
| **Delete…** | Deletes one of your presets after `Delete preset '<name>'?` (`The preset file is removed from your presets folder. This cannot be undone.`). |
| **Export…** | Writes the preset to a `.toml` file you choose. |
| **Import…** | Reads a preset from a `.toml` file. |

: The Presets… menu. {#tbl:presets-menu}

Built-in presets are read-only: Rename and Delete are disabled on them with `Built-in presets are read-only. Duplicate one to edit it.` To change a value in a preset, apply it, change the fields, then **Save as my preset…**; or export it, edit the TOML file and import it again. To return to the built-in values, apply the built-in preset.

Your presets are stored one TOML file each in `%APPDATA%\StokesFOAM\presets\`, beside the application state file. A file there that does not load is named under the row with its problem; the others still load.

| Message | Fix |
|---|---|
| `The preset name is empty. Enter a name.` | Enter a name. |
| `The preset name is longer than <n> characters. Enter a shorter name.` | Shorten it. |
| `The preset name has a control character. Use letters, digits and spaces.` | Remove it. |
| `'Custom' is reserved for values that match no preset. Choose another name.` | Choose another name. |
| `Presets need <what> first.` | Complete the step named, for example import a geometry. |

: Preset messages. {#tbl:preset-messages}

::: warning
A preset is a starting point, not a validated setting for your case. Check the mesh quality, y+ and convergence after applying one.
:::

## Banners, strips and dialogs

StokesFOAM reports problems in a few consistent ways.

**Inline messages.** A field that is wrong shows its message directly beneath it, in the error colour. The message says what is wrong and what to do, for example `Inlet velocity is required. Enter a value in m/s.`

**Banners.** A banner has a problem line, a fix line and an action button. Typical buttons are **Retry**, **Dismiss** and **Open Settings**. Banners above the page (failed saves, recovery notices) apply to the whole project.

**Strips.** Two red strips can appear under the workflow bar:

- `Project saves are held (change history unwritable)` with the button **Save project anyway**. The change history could not be written, so StokesFOAM stops updating the project file to keep it from getting ahead of the history. Edits stay in memory and in recovery copies. The status bar shows `Saves held`.
- `Change history is behind the saved project`, with **Hide for now**, **Show details** and **Discard the record…**. It lists edits that the project file has but the history does not, and which could not be recorded either. Chapter 26 explains both strips.

**Dialogs.** A dialog opens in the middle of the main window. A dialog is modal. While one is open, everything behind it is disabled, including the tab bar and the keyboard shortcuts. Keyboard focus moves to the dialog's first control and Tab stays inside the dialog. Escape cancels a dialog where the dialog offers **Cancel**. When a dialog asks you to confirm something that cannot be undone, **Cancel** is the default button.

## Themes

The **Theme** setting in **Settings > General** takes one of three values.

| Value | Effect |
|---|---|
| **Dark** | Always the dark colours. |
| **Light** | Always the light colours. |
| **Follow system** (default) | Uses whatever Windows is set to, and changes while the program runs when you change Windows' own setting. |

: Themes. {#tbl:04-3-themes}

The change applies at once; you do not need to restart. All colours come from one set of design tokens, so every screen follows the theme, including plots and dialogs. The screenshots in this guide use the dark theme.

Reduced motion (Chapter 28) turns every animation into an instant change. It follows the Windows animation setting, or **Reduce motion** in **Settings > General**.

## Units {#sec:tour-units}

A project has one length unit, chosen in the **New Project** dialog: `mm`, `m` or `in`. The default is set in **Settings > General > Default unit for new projects**, and starts as `mm`.

- Length fields on the Geometry, Mesh and Case Setup screens show the unit in their label, for example `Base cell size (mm)` or `Moment centre X (in)`.
- STL files carry no unit. The numbers in the file are read as if they were already in the project's unit. If the file was authored in a different unit, every length is wrong by that factor. The domain line on the Geometry screen has a hover text that says so.
- Flow quantities are always shown in SI units in their label: `Inlet velocity (m/s)`, `Kinematic viscosity (m^2/s)`, `Freestream density (kg/m^3)`.
- Everything written to the OpenFOAM case is converted to metres.
- There is no command that converts an existing project from one unit to another, and the unit cannot be changed after the project is created.

## Undo and redo {#sec:tour-undo}

Ctrl+Z (or **Edit > Undo**) undoes. Ctrl+Y or Ctrl+Shift+Z (or **Edit > Redo**) redoes. Undo works on the project as a whole, not on individual text boxes. It covers edits to:

- the geometry and patch naming,
- the mesh settings and the core count,
- Case Setup values, including an applied preset.

Each undo restores the whole earlier project state, and the restored change is recorded in the change history like any other edit. A new edit after an undo discards the redo steps.

Undo is refused in these cases, and a banner says why:

- While meshing runs: `Cannot undo while meshing is running: this step depends on the case files, and the run is using them.`
- While the solver runs: the same message with `the solver is running`.
- When the earlier state would need a mesh that has since been replaced: `Cannot undo: the mesh on disk is from a different mesh run than the one this step shows, and undo cannot bring a mesh back.` The fix named in the banner is to change the settings on the Mesh Workspace and click **Re-mesh**.
- When the earlier state needs the case files rewritten, and one of them was changed outside StokesFOAM since it last wrote it, StokesFOAM does not overwrite your edit. The message tells you to leave the case as it is or to click **Solve** on Case Setup.

The same wording applies to redo, with `redo` and `Ctrl+Y`.

::: warning
Undo cannot bring back a previous mesh, a previous solver run or a deleted run record. The **Repair** confirmation also states that a repair "can't be undone". Treat it as permanent. (Wrapping a surface is different: its message says **Edit > Undo** restores the unwrapped surface and its patches.) To return to an earlier recorded state across sessions, use **Roll back to here** on History & Trust (Chapter 25).
:::

## Saving and autosave: what you see

StokesFOAM has no Save command and no "unsaved changes" mark. Every edit is saved by a background writer. The program tells you only when something goes wrong.

- **Project file.** After every edit the project file is written in the background, history first and project second.
- **Autosave recovery segments.** At the interval in **Settings > General** (default 30 seconds, from 1 to 60) a recovery copy is also written. If the program crashes, the next start offers **Recover Project?** (Chapter 26).
- **When saving fails.** A banner appears with `The project could not be saved: <reason>.` or `The autosave could not be written: <reason>.` and the fix line `Check the project folder is writable and the disk is not full; your next edit will save again.` with a **Dismiss** button.

There is no saving spinner. If a banner is not showing and the status bar does not show `Saves held`, the last edit was written.

## Opening and creating projects

Both actions are on the Geometry screen's **3D Viewport** panel (**New Project**, **Open Project…**), and **Open Project…** is also in the File menu and the command palette (Ctrl+O). If the project's saves are held (the red strip described above), switching to another project first asks you to confirm with `Save anyway and switch?`. A project can be open in only one StokesFOAM window; a second attempt fails with `This project is open in another StokesFOAM window…`.

## Where the log goes

The application log (what it writes to standard error) appears in the **Log** panel. It is plain text with one line per event, beginning with the level (INFO, WARN, ERROR or DEBUG). The program is written to keep file paths out of it. The first line of every session is `StokesFOAM v0.1.0 starting`. When you ask for help with a problem, the last lines of the Log panel and the relevant `mesh-run.log` or run log are the most useful things to quote.
