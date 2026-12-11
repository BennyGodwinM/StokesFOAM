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

## Documentation

- [Architecture](docs/architecture.md)
- [Design Notes](docs/design-notes.md)
- [Requirements](docs/requirements/) — TOR requirements baseline (built from the existing
  specification/traceability docs above)
- [Implementation Plan](docs/implementation-plan.md) — epic registry; run `/peak-workflow:status`
  for the dashboard once peak-workflow epics exist

## Development

See [CLAUDE.md](CLAUDE.md) for the project's development workflow conventions.

## License

StokesFOAM is released under the [MIT License](LICENSE). OpenFOAM is a separate program under
the GPL; StokesFOAM drives it as an external process and does not link it (see the About window
for its notice).

### Bill of materials (INT-01)

The core workflow uses only open-source tools. None of the external programs below is bundled
with or linked into StokesFOAM; each is installed by the user and started as a separate process.

| Tool | Licence | How StokesFOAM uses it |
| --- | --- | --- |
| OpenFOAM v2406 / OpenFOAM 11 | GPL-3.0-or-later | External program under WSL2 (meshing, solving, `foamToVTK` export) |
| ParaView 5.10+ (checked with 5.11.2) | BSD-3-Clause | Optional external program: Open in ParaView, CGNS export and image rendering through its own `pvpython`/`pvbatch` |
| Rust crates (egui, eframe, wgpu, muda, rfd, serde, tracing, …) | MIT / Apache-2.0 (per crate, see `Cargo.lock`) | Compiled into StokesFOAM |
