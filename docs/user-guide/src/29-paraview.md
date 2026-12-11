---
title: "ParaView"
---

# ParaView {#sec:paraview}

ParaView is the open-source visualisation application most OpenFOAM users already know. StokesFOAM works with the ParaView you install yourself: it finds it, writes the files ParaView needs, and starts it on your case with the view you were looking at. Use ParaView when you need more than the Post-Processing screen offers: several cut planes, iso-surfaces, streamlines, animations through every written time, or publication images.

ParaView is licensed under the BSD 3-Clause licence. It is a separate program: StokesFOAM does not include it, link to it or download it. With no ParaView installed, every ParaView command is disabled and says why; nothing else in StokesFOAM changes. **Help > About StokesFOAM** carries the notice: `Open in ParaView starts your own ParaView installation as a separate program; ParaView is licensed under the BSD 3-Clause License and is not part of StokesFOAM.` and `StokesFOAM is not approved or endorsed by Kitware, Inc. ParaView is a trademark of Kitware, Inc.`

## What you need {#sec:paraview-setup}

* **ParaView 5.10 or later.** The default download from <https://www.paraview.org/download/> includes ParaView's Python (`pvpython`, `pvbatch`), which image rendering and CGNS export need. StokesFOAM was checked with ParaView 5.11.2.
* Either on **Windows** (the usual installer, under `C:\Program Files\ParaView <version>\`) or **inside a WSL2 distribution** (for example `sudo apt install paraview python3-paraview` on Ubuntu; its window appears through WSLg on Windows 11).

StokesFOAM looks for ParaView on a background thread, not at startup. The search starts the first time the Mesh, Run & Monitor or Post-Processing screen is shown, a ParaView command runs, or Settings > ParaView opens. Until it finishes the status chip reads `ParaView: looking…`. It looks in these places:

| Where | How |
|---|---|
| Program Files | Every `ParaView*` folder under `Program Files` and `Program Files (x86)`, `bin\paraview.exe` in it. |
| Registry | `App Paths\paraview.exe` and the Uninstall entries whose icon is `paraview.exe`. |
| `PATH` | `paraview.exe` in any folder on the `PATH`. |
| WSL2 | `paraview`, `pvpython`, `pvbatch` and OpenFOAM's `paraFoam` in every distribution, with the chosen OpenFOAM environment loaded (so a ThirdParty ParaView is found too). |
| Browse… | Any `paraview.exe`, its `bin` folder, or a `paraview` program under `\\wsl.localhost\<distribution>\`. |

: Where StokesFOAM looks for ParaView. {#tbl:paraview-discovery}

The version is read from `pvpython --version` (the folder name is used when there is no `pvpython`).

## Settings > ParaView {#sec:paraview-settings}

Open it with **File > ParaView Settings…**, the command palette (Ctrl+K, **ParaView Settings…**), or by clicking the ParaView status chip next to any **Open in ParaView** button. Like the other settings pages it is a modal dialog: Escape closes it, Tab stays inside it, and focus returns to the control that opened it.

![Settings > ParaView with a Windows and a WSL2 ParaView found.](img/screens/paraview-settings-dark.png){#fig:paraview-settings width=90%}

*Source: StokesFOAM 0.1.0, dark theme. The installations listed depend on your computer.*

| State | What you see |
|---|---|
| **Loading** | `Looking for ParaView on this computer and in the WSL2 distributions…` |
| **Empty** | `ParaView was not found on this computer or in any WSL2 distribution. Install ParaView to use this. …` with the download address as text and the link **Open the ParaView download page**. The page opens only when you click the link. |
| **Populated** | Each installation with its version, where it is and how it was found. The one in use is marked `(chosen)` or `(used by default)`. Hover a row to see whether it has `pvpython`, `pvbatch` and `paraFoam`, and what it can do. |
| **Checking** | `Checking what you picked…` or `Verifying ParaView…` while Browse… or Verify runs. |

: States of Settings > ParaView. {#tbl:paraview-settings-states}

| Button | What it does |
|---|---|
| **Browse…** | Adds a ParaView that was not found (native file dialog). |
| **Refresh** | Looks for installations again. |
| **Verify** | Runs the selected ParaView's version check and lists what it can do, or names what is missing. |
| **Save** | Uses the selected ParaView from now on. |
| **Close** | Closes the page without changing the choice (Escape). |

: Buttons of Settings > ParaView. {#tbl:paraview-settings-buttons}

With nothing chosen, StokesFOAM uses the newest Windows ParaView, else the newest one in WSL2. The choice is kept in `%APPDATA%\StokesFOAM\paraview-settings.json` (with a `.bak` copy), written the same crash-safe way as `app-state.json`.

## Open in ParaView {#sec:paraview-open}

The ParaView bar sits at the top of the Mesh, Run & Monitor and Post-Processing screens. It has three parts:

* **Open in ParaView**: opens the current view (**Open current view** below).
* **More…** (hover `More ParaView commands and options`): the other commands of the screen, then the options.
* The status chip: the ParaView in use, for example `ParaView 5.11.2 (Windows)` or `ParaView 5.11.2 (WSL2 Ubuntu)`; `ParaView: looking…` while the search runs; `ParaView: not installed` when none was found. Hover: `The ParaView StokesFOAM starts. Click to open Settings > ParaView.`

The same command is **View > Open in ParaView** (**Ctrl+Shift+O**) and the palette entry **Open in ParaView**, which act on the open tab. On any other tab they stay on that tab and show a banner with `There is nothing to open in ParaView on this screen.` / `Open the Mesh, Run & Monitor or Post-Processing tab, then choose View > Open in ParaView again.` Every command is reachable with the keyboard, and a disabled command says why in its tooltip.

While a ParaView job runs (export, images, opening), a row under the bar shows its progress, **Cancel** (hover `Stop this ParaView job. Files already written are kept.`) and **View log** / **Hide log**.

![The Open in ParaView split button and its More… menu on Post-Processing.](img/screens/paraview-split-button-dark.png){#fig:paraview-split width=80% fig-alt="Open in ParaView and More… above the Post-Processing viewport. The More… menu lists Open current view, Open mesh, Export VTK…, Export CGNS…, Save ParaView state…, ParaView Python script… and Render images, then the colour map, the filter check boxes, the image size and the export options."}

*Source: StokesFOAM 0.1.0, dark theme.*

| Command | Screen | What ParaView opens |
|---|---|---|
| **Open current view** | Post-Processing | The case at the time shown, coloured by the same field with the same range, the same camera, and the cut plane as a Slice. The animation steps through every written time. |
| | Mesh | The mesh: every boundary patch, cell edges on. |
| | Run & Monitor | The latest results with **live reload**: ParaView reloads the case each time the solver writes a new time step and moves to it. |
| **Open mesh** | all three | The mesh alone (patches, cell edges). |
| **Open failed cells** | Mesh | The mesh with the cells of the selected failed quality check (else the first failed check) drawn in the highlight colour, named `Failed cells: <check>` in the Pipeline Browser. |
| **Export VTK…** | all three | See [Export](#sec:paraview-export). |
| **Export CGNS…** | Post-Processing | See [Export](#sec:paraview-export). |
| **Save ParaView state…** | Mesh, Post-Processing | Saves the view as a `.pvsm` state file (File > Load State in ParaView). |
| **ParaView Python script…** | Mesh, Post-Processing | Saves a Python script that rebuilds the view (run it with `pvpython`, or from ParaView's Python Shell). |
| **Render images** | Post-Processing | See [Images](#sec:paraview-images). |
| **Connect ParaView (Catalyst live)** | Run & Monitor | See [Catalyst](#sec:paraview-catalyst). |

: Commands of the Open in ParaView button. {#tbl:paraview-commands}

Options in the **More…** menu:

| Option | Screens | What it does |
|---|---|---|
| **Colour map** | all three | `Viridis (matches the app)` (the default), `StokesFOAM blue (sequential)`, `StokesFOAM blue–amber (diverging)` (for a field that changes sign) or `Cool to Warm (diverging)`. The background and text follow the app's theme. |
| **Add contours (iso-surfaces)** | Post-Processing | Three iso-surfaces of the coloured scalar, at 25, 50 and 75 % of its range. |
| **Add streamlines** | Post-Processing | Streamlines of the coloured vector field, seeded across the inlet side. |
| **Add vector arrows** | Post-Processing | Arrows of the coloured vector field, scaled by its magnitude. |
| **Clip at the cut plane** | Post-Processing | Also cuts the case away on one side of the cut plane. |
| **Image size** | Post-Processing | `1280 × 720`, `1920 × 1080 (Full HD)`, `2560 × 1440` or `3840 × 2160 (4K)` for **Render images**. |
| **Transparent background** | Post-Processing | Renders images with a transparent background (PNG alpha). |
| **Export every time step** | Run & Monitor, Post-Processing | VTK and CGNS exports write every time the run wrote, not only the latest. |
| **Legacy VTK format** | all three | Writes legacy `.vtk` files instead of XML. Shown as `Legacy VTK format (not available)` with OpenFOAM 11, with the reason on hover. |

: Options in the More… menu. {#tbl:paraview-options}

What StokesFOAM writes, all inside the case folder:

| File | Purpose |
|---|---|
| `<case>/<case>.foam` | The empty marker file ParaView's OpenFOAM reader opens (an existing `*.foam` file is reused). |
| `<case>/stokesfoam-paraview/view.pvsm` | The state file ParaView is started with (`paraview --state=…`). |
| `<case>/stokesfoam-paraview/live.py` | The live-reload starter (`paraview --script=…`). |
| `<case>/stokesfoam-paraview/failed-cells.vtk` | The failed cells' faces (legacy VTK). |

: Files written for ParaView. {#tbl:paraview-files}

A decomposed case (only `processor*` folders have results) is opened as decomposed; a reconstructed case as reconstructed. A ParaView inside WSL2 gets Linux paths (`/mnt/c/…`); a Windows ParaView opening a case inside WSL2 gets `\\wsl.localhost\…` paths. A ParaView in a different WSL2 distribution from the case cannot open it, and the command says so.

## Export {#sec:paraview-export}

**Export VTK…** runs OpenFOAM's `foamToVTK` on the case through the chosen OpenFOAM installation, as a background job with progress (`Writing time <t> (n of N)`) and **Cancel**. From the Mesh screen it writes the mesh alone; from Run & Monitor and Post-Processing the latest time, or every time with **Export every time step**. The files go to the case's `VTK` folder, which every VTK-capable viewer opens. The cell count is the case's own (MSH-35, PST-13).

* OpenFOAM v2406 writes XML (`.vtu`, `.vtp`, `.vtm`) by default, or legacy `.vtk` with **Legacy VTK format**.
* OpenFOAM 11's `foamToVTK` always writes legacy `.vtk`; the format option is disabled and says so.

**Export CGNS…** writes the results as CGNS (`<case>/stokesfoam-paraview/cgns/<case>_<time>.cgns`) through ParaView's own CGNS writer, run with `pvpython`. Neither OpenFOAM v2406 nor OpenFOAM 11 has `foamToCGNS`, so this command needs ParaView 5.10 or later with Python; without it the command is disabled and says what to install.

**Save ParaView state…** and **ParaView Python script…** contain no paths but the case's own (its `.foam` marker and, for failed cells, the highlight file).

## Images {#sec:paraview-images}

**Render images** (Post-Processing) renders the current view, and each filter on its own, to PNG with `pvbatch`, in the background with progress and **Cancel**. The images go to `<case>/stokesfoam-paraview/images/` and are listed in the Post-Processing report (Report Preview and the exported report).

## Live results and Catalyst {#sec:paraview-catalyst}

There are two ways to watch a run in ParaView:

* **Live reload** (any OpenFOAM, any ParaView 5.10+ with Python): **Open current view** on Run & Monitor starts ParaView with a live-reload script. ParaView checks the case for new time folders and reloads when the solver writes one. You see each *written* time step.
* **Catalyst** (OpenFOAM v2406 only): the check box **Stream to ParaView while solving (Catalyst)**, in a row under the ParaView bar on Run & Monitor, adds OpenFOAM's `catalyst` function object to the case (`system/stokesfoam-catalyst`, `system/stokesfoam-catalyst.py`, and one `#include` line in `controlDict`'s `functions`). Then **Connect ParaView (Catalyst live)** starts ParaView listening on port 22222, and the solver sends every time step as it is computed. Turning the box off removes exactly that line.

Catalyst needs OpenFOAM v2406 built with its Catalyst adaptor (`libcatalystFoam`, from `$WM_PROJECT_DIR/modules/catalyst`) and ParaView 5.10 or later with Catalyst. Choose **Check** to look for the adaptor (`Checking for the Catalyst adaptor…` while it runs). OpenFOAM 11 has no Catalyst function object; the box is disabled and says so. While a run is in progress the box cannot be changed: it shows its state as text (`…: on` or `…: off`), with the hover `Stop the run to change this; the solver reads it when it starts.` For a Windows ParaView, the solver in WSL2 connects to Windows through WSL's mirrored networking, or the Windows host address under NAT networking; allow `paraview.exe` through the Windows firewall if asked.

Once ParaView is listening, the line under the ParaView bar says what is happening and what to do next. It follows the run:

| Run | Catalyst box | Line |
|-----|--------------|------|
| No run | on | `Connecting ParaView: ParaView is waiting for the solver's Catalyst stream on port 22222. Start the run (F5) to stream each time step to it.` |
| No run | off | `Connecting ParaView: ParaView is waiting for the solver's Catalyst stream on port 22222. Turn on "Stream to ParaView while solving (Catalyst)", then start the run (F5).` |
| Running | off | `Connecting ParaView: ParaView is waiting on port 22222, but this run was started without Catalyst, so nothing is streamed. Stop the run, turn on "Stream to ParaView while solving (Catalyst)", then start it again (F5).` |
| Running | on | `Catalyst live: ParaView is receiving each time step from the running solver on port 22222. Watch the run in ParaView's window; stop the run to end the stream.` |

: The Catalyst line under the ParaView bar. {#tbl:paraview-catalyst-line}

![Run & Monitor with Catalyst on: ParaView receives the run on port 22222 while it is in progress.](img/screens/paraview-catalyst-dark.png){#fig:paraview-catalyst width=90% fig-alt="Run & Monitor during a run. Under the ParaView bar: Stream to ParaView while solving (Catalyst): on, and the line Catalyst live: ParaView is receiving each time step from the running solver on port 22222. Watch the run in ParaView's window; stop the run to end the stream. Below, the running solver at iteration 160 and the residual plot."}

*Source: StokesFOAM 0.1.0, dark theme.*

## Troubleshooting {#sec:paraview-troubleshooting}

| Message | What to do |
|---|---|
| `ParaView is not installed. Install ParaView to use this. …` | Install ParaView from <https://www.paraview.org/download/>, then choose **Refresh** in Settings > ParaView. |
| `The chosen ParaView (…) was not found.` | It was uninstalled or moved: choose another in Settings > ParaView, or reinstall it. |
| `… needs ParaView 5.10.0 or later; this is ParaView <v>.` | Install a newer ParaView, then choose **Refresh**. |
| `… needs ParaView's Python (pvpython and pvbatch), which this ParaView does not have.` | Install the ParaView build with Python (the default download), or `python3-paraview` in WSL2. |
| `The case is inside WSL distribution '<a>', but the chosen ParaView runs in '<b>' …` | Choose a Windows ParaView, or one in the case's distribution. |
| `There is no OpenFOAM case to open yet (no system/controlDict).` | Mesh the geometry first. |
| `No quality check failed, so there are no failed cells to show.` | Nothing to highlight; run Mesh if the mesh has not been checked. |
| `foamToVTK stopped with an error: …` | Choose **View log** for foamToVTK's full output, fix the case, export again. |
| `OpenFOAM 11 (the OpenFOAM Foundation release) has no ParaView Catalyst function object …` | Use live reload instead, or choose an OpenFOAM v2406 installation. |
| `OpenFOAM v2406 is installed without its Catalyst adaptor …` | Build `modules/catalyst` in WSL2, then choose **Check** again. |
| ParaView in WSL2 opens no window | WSLg needs Windows 11 (or an X server on Windows 10). A Windows ParaView avoids this. |

: ParaView messages and what to do. {#tbl:paraview-troubleshooting}

## Version matrix {#sec:paraview-versions}

| Feature | ParaView 5.10–5.11 | ParaView 5.12+ | OpenFOAM v2406 | OpenFOAM 11 |
|---|---|---|---|---|
| Open in ParaView (state file) | yes (checked on 5.11.2) | yes | yes | yes |
| Live reload | yes, with Python | yes, with Python | yes | yes |
| VTK export (foamToVTK) | — | — | XML or legacy | legacy |
| CGNS export | yes, with Python | yes, with Python | yes | yes |
| Image rendering (pvbatch) | yes, with Python | yes, with Python | yes | yes |
| Catalyst live | yes, with Catalyst 2 | yes, with Catalyst 2 | with libcatalystFoam | not available |

: What works with which version. {#tbl:paraview-versions}

ParaView older than 5.10 is listed but its commands are disabled with the reason. Versions other than 5.11.2 are expected to work from ParaView's documented command line and state format; check them with **Verify**.
