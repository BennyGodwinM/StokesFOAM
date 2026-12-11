---
title: "Limitations and roadmap"
---

# Limitations and roadmap {#sec:limits}

## Known limitations

| Area | Limitation |
|---|---|
| Geometry | STL only; no STEP. No re-import once populated. Flat top-view viewport. |
| Patches | No rename or delete. |
| Case folder | Fixed at `%TEMP%\stokesfoam-case`. |
| Projects | A new project is written to Documents without asking. |
| Solver | One family (steady incompressible). Flow along +X. |
| History | Only Case Setup edits are suppressible. Rollback is engine-only (see below). |
| Post-processing | Fixed z-normal cut plane; ASCII, uncompressed, reconstructed results only. |
| Delivery | No installer; code signing is planned. |
| Accessibility | Limited by the toolkit; not audited. |

: Known limitations in 0.1.0. {#tbl:limits}

## Planned

Everything in this section is not built. Do not rely on it.

- Rollback and Undo-rollback controls on History & Trust. The engine (change-history rollback, project snapshot store, request handling) exists. Epic czhzI0d is marked Not Started on this branch.
- First-run check and guided setup (requirements BAS-16 and VER-07).
- Code-signed installer.

## Roadmap

The implementation plan has phases 0 to 9, among them transient, compressible, LES, heat-transfer and multiphase solvers, advanced meshing, parametric studies, live field views, a signed installer and documentation. Dates are not committed.
