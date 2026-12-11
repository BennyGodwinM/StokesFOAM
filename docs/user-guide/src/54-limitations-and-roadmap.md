---
title: "Limitations and roadmap"
---

# Limitations and roadmap {#sec:limits}

## Known limitations

| Area | Limitation |
|---|---|
| Geometry | STL only. The file dialog lists `step` and `stp`, but they are refused. No re-import once populated. Box and lasso selection need a pointer; the keyboard selects one face at a time (Enter at the centre of the view). |
| Patches | No rename or delete. |
| Case folder | Fixed at `%TEMP%\stokesfoam-case`. |
| Projects | A new project is written to Documents without asking. |
| Solver | One family (steady incompressible). Flow along +X. |
| History | Mesh runs and gate overrides cannot be suppressed (they are decisions). Project edits recorded before snapshots existed cannot be suppressed or rolled back to. **Undo rollback** is lost after the next edit. |
| Post-processing | Fixed z-normal cut plane for values; the viewer's **Slice** cuts the drawing only. ASCII, uncompressed, reconstructed results only. **Image…** always writes a PNG at twice the view size with an opaque background. |
| Delivery | No installer; code signing is planned. |
| Accessibility | Screen-reader support not tested. Contrast and reduced-motion behaviour are implemented and unit-tested on tokens and settings, not audited on a running window. Shortcuts cannot be reassigned. |
| Undo | One in-memory stack. Refused while a job runs, if the mesh on disk is from another run, and after outside edits. |
| Workspace | The UI zoom level is not displayed; Ctrl+0 returns to 100 %. F1 has no item in the Help menu. |

: Known limitations in 0.1.0. {#tbl:limits}

## Planned

Everything in this section is not built. Do not rely on it.

- First-run check and guided setup (requirements BAS-16 and VER-07).
- Code-signed installer.

## Roadmap

The implementation plan has phases 0 to 9, among them transient, compressible, LES, heat-transfer and multiphase solvers, advanced meshing, parametric studies, live field views, a signed installer and documentation. Dates are not committed.
