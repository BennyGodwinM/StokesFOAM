# StokesFOAM

A Windows-native OpenFOAM GUI: geometry import, meshing, case setup, run
control, live monitoring, post-processing, and numerical-trust tooling for
CFD workflows, built on a Rust/C++ core (`uom`, OpenCASCADE, VTK) with a
WSL2 bridge to OpenFOAM.

## Planning documents

- [`docs/requirements-specification.md`](docs/requirements-specification.md) — the full requirements specification
- [`docs/atomic-requirements-checklist.md`](docs/atomic-requirements-checklist.md) — atomic, testable requirement checklist
- [`docs/implementation-plan.md`](docs/implementation-plan.md) — phased build order, gates, and reference cases
- [`docs/traceability-table.md`](docs/traceability-table.md) — requirement ID → phase → test level → reference case

## Project board

Work is tracked on the [StokesFOAM project board](https://github.com/users/BennyGodwinM/projects/2),
organized by implementation phase (0 through 9, with 8a/8b) as milestones,
with one issue per requirement group/step from the implementation plan.

## Architecture

- `crates/` (Rust) — physics solvers, job orchestration, WSL2 bridge
- `cpp/` — narrow C++ interface over OpenCASCADE and VTK
- `app/` — GUI application (native window, GPU viewport)

See `docs/implementation-plan.md` §1 for build-order principles and
`docs/implementation-plan.md` §7.2 for the risk register.
