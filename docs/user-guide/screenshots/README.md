# User Guide screenshots

Every picture in `docs/user-guide/src/img/screens/` is a capture of the real StokesFOAM window,
taken headlessly by the application itself. Nothing is drawn by hand or mocked up: the same egui
code that runs on a desktop renders each picture.

## Regenerate

```bash
scripts/capture-screens.sh
```

That builds the app, then writes every screen in the dark and the light theme at the guide size
(1600 x 1000) and at 2x for print (3200 x 2000, in `img/screens/2x/`). It takes about ten minutes.

Useful options:

```bash
scripts/capture-screens.sh --only about,s02-mesh-populated   # a few screens
scripts/capture-screens.sh --themes dark --scales 1          # a quicker pass
scripts/capture-screens.sh --out /tmp/shots --no-build       # elsewhere, without rebuilding
```

Needs (Linux): `xvfb-run` (`apt-get install xvfb`) and a software Vulkan driver, lavapipe
(`apt-get install mesa-vulkan-drivers libvulkan1`). `oxipng` is used to shrink the PNGs when it is
installed; the output is valid without it. The script prints `MISSING <name>: <why>` for a screen
the current build cannot show, and exits 1 if a capture failed.

## How it works

The capture mode is a hidden, **debug-build-only** flag of the app, so a release build has no
capture code at all:

```
stokesfoam --capture-screens DIR [--capture-theme dark|light] [--capture-scale 1|2] [--capture-only a,b|list]
```

For each screen (`crates/app/src/gui/capture/shots.rs`) the app drives itself like a user would
through a second, off-screen egui context: it imports the demo wing, clicks Mesh, picks the solver
family, edits Case Setup values, presses Solve, and so on, by finding the on-screen text and
clicking it. The visible window then draws the resulting state once and asks for a screenshot
(`ViewportCommand::Screenshot`), and the PNG is saved. Because the visible window only draws, no
hover or focus highlight is left in a picture.

- The demo project is called `wing-demo`: a NACA 0012 wing (`demo.rs` generates a closed STL).
  Its folder is a scratch folder that is wiped before every screen. Paths in pictures read
  `C:\sf-demo\wing-demo\case`; no user name or home folder is ever shown.
- No OpenFOAM and no WSL2 are needed. Meshing and the solver run on the **stub backend**. The
  checkMesh numbers are real logs from OpenFOAM v2406 runs (the gate-failed picture uses the real
  sheared-mesh log); the mesh shown in Post-Processing is a generated O-grid and its fields are a
  potential-flow solution, and the residual curves are a synthetic converging (or diverging) log.
- The window is 1600 x 1000 points, undecorated. Scale 2 doubles the pixels (zoom factor 2).
- Capture never reads or writes the user's settings or project files, and uses no network.

## The pictures

| Name | What it shows |
| --- | --- |
| `main-window` | Geometry workspace with the wing loaded |
| `first-run-check` | First launch: two OpenFOAM installations found, none chosen yet |
| `about` | Help > About |
| `settings-openfoam` | Settings > OpenFOAM |
| `s01-geometry-{empty,loading,populated,error}` | Geometry workspace |
| `s02-mesh-{empty,loading,populated,error,gate-failed}` | Mesh |
| `s03-case-setup-empty`, `-step1` to `-step4` | Case Setup: solver family, then the four steps |
| `s04-run-{idle,running,converged,failed}` | Run & Monitor |
| `s05-post-{empty,populated}` | Post-Processing |
| `s06-history-{empty,populated,rollback-dialog,dependency-dialog}` | History & Trust |
| `command-palette` (to capture) | The command palette (Ctrl+K) with a query typed |
| `detached-window` (to capture) | A tool (Residuals) in a detached window beside the main window |
| `workspace-layouts` (to capture) | View > Layouts…: the Workspace Layouts window with saved layouts |
| `viewer-menus` (to capture) | The 3D viewer's toolbar with its View menu open |
| `help-panel` (to capture) | The help panel (F1) open beside the Mesh screen |
| `paraview-settings` (to capture) | Settings > ParaView with a Windows and a WSL2 ParaView found |
| `paraview-split-button` (to capture) | Post-Processing: the ParaView bar with the More… menu open |
| `paraview-catalyst` (to capture) | Run & Monitor with the Catalyst check box on and ParaView connected |

Each exists as `<name>-dark.png` and `<name>-light.png`. Close-ups, also in both themes:

| Name | Cropped from |
| --- | --- |
| `main-window-crop-workflow-bar` | `main-window` |
| `s01-geometry-crop-patch-list` | `s01-geometry-populated` |
| `s02-mesh-crop-quality-table` | `s02-mesh-populated` |
| `s02-mesh-crop-viewport` | `s02-mesh-populated` |
| `s03-case-setup-crop-solver-family` | `s03-case-setup-empty` |
| `s03-case-setup-crop-patch-roles` | `s03-case-setup-step1` |
| `s04-run-crop-residual-plot` | `s04-run-running` |
| `s06-history-crop-history-table` | `s06-history-populated` |

To add a screen or a close-up, add an entry to `ALL` in `shots.rs` (a close-up is a rectangle in
points of the 1600 x 1000 window); a unit test checks names and that crops fit.

## Known limits

- **Window chrome.** The captured window has no title bar, and on Linux the native (Win32) menu
  bar is not attached, so File / Edit / View / Help are not in the pictures. Show them from a real
  Windows session if the guide needs them.
- **`s06-history-rollback-dialog` (to capture).** The "Roll back to here" action (epic czhzI0d)
  is now in the History & Trust table, but the picture has not been captured yet. Chapter 25
  references it; rerun the script to produce it. `s06-history-dependency-dialog` exists.
- **Viewport depth.** The wgpu viewport has no depth buffer (issue #121), so triangles overwrite
  in drawing order and hidden faces can show through. The demo wing's triangles are pre-sorted
  far-to-near for the default camera so the picture is shaded correctly either way; it will not
  look right from a rotated camera. Pictures of the viewport are meant to be retaken after #121.
- **Glyphs.** The default font has no `->` arrow, so the Old/New column header and values in
  History & Trust show a box. That is an app issue, not a capture one.
