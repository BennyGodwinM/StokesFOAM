# StokesFOAM — Architecture Document

> **Note:** Refreshed 2026-11-13 after Epic 5SBgt9C (Geometry Import & Preparation) completed, on
> top of Epic mVeMcNZ (Walking Skeleton). Sections that
> describe unbuilt epics are marked *(planned)* or *(to be completed during implementation)*.
> Run `/peak-workflow:refresh-docs` after completing further epics.

---

## 1. System Overview

StokesFOAM is a Windows-native GUI that takes a CFD engineer from geometry import through
meshing, case setup, run control, live monitoring, post-processing, and numerical-trust analysis
with no manual OpenFOAM dictionary editing. It is a single-machine desktop application that
drives OpenFOAM (v2406 and OpenFOAM 11) as an external process inside WSL2, with a stub backend
standing in for the real solver during fast tests.

The built system is the application shell, the CLI entry point, the backend interface with its
stub, the theme system, the native geometry crate, and the Geometry Workspace (S-01) screen. The
Geometry Workspace imports ASCII and binary STL files, runs a watertight check and open-loop
repair, names patches from selected faces, sizes a domain box, and adds refinement boxes. The New
Project dialog writes a validated project file. Solver integration, meshing, case setup, run
control, and post-processing are not yet built.

---

## 2. Tech Stack

| Layer | Technology | Status | Purpose |
| --- | --- | --- | --- |
| Application & job orchestration | Rust | Built (shell); `rayon` planned | GUI logic, project/case model, run queue, change history |
| WSL2 bridge | Rust (`crates/wsl2-bridge`) | Built (spawn only) | Spawns processes via `wsl.exe`; stub backend implements the same trait |
| Geometry core | Rust (`crates/geometry`, no FFI) | Built (STL only) | STL parsing (ASCII/binary, vertex welding), open-edge-loop watertight check, fan-triangulation repair, patch naming, box-select, domain/refinement boxes. STEP is not parsed |
| Geometry/visualization interop | C++ (narrow interface) | Planned | Wraps OpenCASCADE (STEP import, Phase 8a) and VTK (mesh/field data, rendering). No C++ in the tree yet; no `cpp/` directory exists |
| GPU viewport | `wgpu` (Vulkan/DX12) | Planned | Native GPU-rendered 3D view (≥30 FPS at 5M triangles). Not a direct dependency yet |
| UI toolkit | `egui` 0.28.1 + `eframe` 0.28.1, `egui_dock` 0.13.0, `muda` 0.13.5, `rfd` 0.14.1 | Built | Native Rust UI, docking, Windows menu bar, native file dialogs; theme tokens in `crates/app/src/theme.rs`; no web rendering layer |
| CLI | `clap` 4 | Built | `--version`, `--help`, `run-script` wiring |
| Logging | `tracing` 0.1 + `tracing-subscriber` 0.3 | Built | Level-first plain-text logs to stderr |
| CI | GitHub Actions | Built | `.github/workflows/ci.yml`: build, test, clippy, fmt on `windows-latest` for push to `develop`/`main` and every PR |
| Project storage | Plain-text OpenFOAM-compatible dictionaries + JSON/TOML change log | Planned | No database |
| External solver | OpenFOAM v2406 / OpenFOAM 11 under WSL2 | Planned | Real CFD computation |

---

## 3. Data Sources

Geometry input is STL (ASCII and binary), parsed by `crates/geometry/src/stl.rs` with bounded
allocation. The file dialog offers STL, STEP, and STP, but only STL is parsed: a `.step` or `.stp`
file is rejected with the named error "Could not import this file: unsupported format. Choose an
STL or STEP file." and a Retry action. Project files are written as `<name>.stokesfoam.json`
(`crates/app/src/project.rs`). OpenFOAM case dictionaries (read/written on disk), the project's
change-history log, and the reference-case catalogue (`docs/implementation-plan.md` §7.1) are
not yet read or written; those readers do not exist yet.

---

## 4. IPC Contracts

### Backend trait

The `wsl2_bridge::Backend` trait is the shared interface both the real WSL2 bridge
(`crates/wsl2-bridge`, type `Wsl2Bridge`) and the stub backend (`crates/stub-backend`, type
`StubBackend`) implement: `start(distribution, program, args)` spawns a process and returns a
`Result<(), BackendError>`. The real bridge runs `wsl.exe -d <distribution> <program> <args...>`;
the stub returns synthetically.

`BackendError` has two variants:

- `Unreachable { distribution }` — the WSL2 distribution could not be reached. The Geometry
  Workspace's WSL2-unreachable banner keys on this variant (`gui.rs` maps it to
  `ErrorBanner::wsl2_unreachable`).
- `ProcessError(String)` — the process could not be started.

Every argument is passed as a separate `.arg()`, never a shell string, per the Security Baseline.
Streaming output and richer process lifecycle (stop, poll, parse) are not yet defined; the trait
doc comment mentions a `poll_output` that does not exist. Those are added by the epics that
actually need them (Mesh Generation, Run Control).

### CLI contract

`stokesfoam` (crate `app`, binary `stokesfoam`):

| Invocation | Behavior | Exit |
| --- | --- | --- |
| `stokesfoam --version` | Prints `stokesfoam v<semver>` to stdout | 0 |
| `stokesfoam --help` | Prints usage to stdout | 0 |
| `stokesfoam` (no subcommand) | Launches the GUI | — |
| `stokesfoam run-script <file> [--headless]` | Wired only; prints a "not yet implemented" diagnostic to stderr | 1 |
| `stokesfoam self-check-logging` (hidden) | Emits one line per log level, used by tests | 0 |
| Invalid flag or argument | Usage hint to stderr | 2 |

Exit codes: 0 success, 1 operational failure, 2 invalid invocation. Full headless sweep execution
is built by Epic YptOlU9 (Run Control & Monitoring).

---

## 5. Backend Architecture

Four workspace crates (`Cargo.toml` members):

| Crate | Contents |
| --- | --- |
| `crates/app` (lib `app`, bin `stokesfoam`) | `cli.rs` (argument parsing, exit codes), `logging.rs` (startup version stamp, level-first formatter), `gui.rs` (app shell, workflow bar, native menu, import dialog with STL/STEP/STP filter, Model Tree, window-state persistence), `single_instance.rs` (second-launch focus), `project.rs` (`Units` with `to_meters`, `name_problem` validation, project file creation), `theme.rs` (tokens), `screens/geometry_workspace.rs` (S-01 state and rendering), `widgets/` (`error_banner.rs`, with a per-error action label), `test_support.rs` (debug-only fault and latency switches) |
| `crates/geometry` (lib, pure Rust) | `stl.rs` (`parse`, `parse_bytes`, `is_supported_extension`), `mesh.rs` (`TriangleMesh`, bounding box, centroid, signed volume), `watertight.rs` (O(E) ordered boundary walk for open-edge loops), `repair.rs` (fan-triangulation hole closing, `RepairReport`), `patch.rs` (`PatchSet`, `faces_in_box` spatial box-select), `domain.rs` (`DomainBox` in chord multiples, `RefinementBox`) |
| `crates/wsl2-bridge` | `Backend` trait, `BackendError`, `Wsl2Bridge` (spawns `wsl.exe`) |
| `crates/stub-backend` | `StubBackend` (succeeds by default; `forced_unreachable(distribution)` returns `Unreachable` for error-path tests) |

Geometry import runs on a background thread. `GeometryWorkspace::begin_import` starts the parse,
`poll_import` is called each frame by the shell, and `cancel_import` stops it (the Loading state
shows progress and a Cancel control). `import_from_path` is the blocking wrapper used by headless
code and tests.

Not built yet: the job runner, the run queue, the change-history store (`crates/change-history`,
Epic notBBDU), and any OpenFOAM case-file reader or writer.

---

## 6. Frontend Architecture

`crates/app/src/theme.rs` is the single token file: a `Tokens` struct (`paper`, `fill`, `line`,
`mid`, `ink`, `accent`) with `DARK`/`LIGHT` constants, a `Mode::follow_system()` OS-theme reader,
and `egui_visuals()` that builds an `egui::Visuals` from the tokens. Every screen composes its colors
from here, never from a hard-coded literal.

`crates/app/src/gui.rs` owns the app shell:

- **Workflow bar:** six destination tabs in order — Geometry, Mesh, Case Setup, Run & Monitor,
  Post-Processing, History & Trust. The current tab is visually marked. The bar uses
  `horizontal_wrapped` so it does not clip at the 1024x768 minimum window size.
- **Native menu:** File, Edit, View, Window, Help, built from `muda` predefined items with standard
  roles. Help holds the in-app About item.
- **Window state:** size, position, and maximized state are tracked from `egui`'s viewport each
  frame, persisted under the storage key `stokesfoam-window-state`, and clamped to a visible
  display on restore.
- **Single instance:** see `single_instance.rs` below.

Screens live under `crates/app/src/screens/`, one module per screen. Each is a plain state struct
kept separate from its `egui` rendering, so UX-contract logic (form validation, state transitions,
progress-visibility thresholds) stays unit-testable without a windowing system. The reference
pattern is `crates/app/src/screens/geometry_workspace.rs`. Its `render_*` methods are called by both
`gui.rs` and the integration tests.

The Geometry Workspace renders the mesh as a 2D top-down (XY) preview. Patches are named from a
clicked face (right-click context menu) or from a rectangle drag that selects faces by their
projected centroid (`geometry::patch::faces_in_box`). A 3D mesh viewport does not exist yet, so the
box-select preview moves to the viewport when mesh rendering is added there. The Model Tree
renders `GeometryWorkspace::geometry_tree_lines`: the thousands-separated triangle count, the
watertight result, the patches, and the refinement boxes. Lengths are interpreted in the project's
unit (`GeometryWorkspace::length_units`, `domain_dimensions_meters`), and no unit is assumed before
a project exists.

`crates/app/src/single_instance.rs` takes an OS-level single-instance lock (`single-instance`
crate). A second launch signals the first instance over a loopback TCP port and exits before
creating a window. The first instance's listener requests focus and un-minimizes the window.

`crates/app/src/widgets/error_banner.rs` is the shared named-problem-and-next-action error widget.

A command registry (UIX-32/33) is not yet built. The workflow bar is the only navigation surface.

---

## 7. Background Services

*(to be completed during implementation — autosave, the run queue, live log tailing)*

---

## 8. Packaging & Distribution

*(to be completed during implementation — Windows installer, code signing (VER-16), update
mechanism (VER-17/18))*

---

## 9. Security & Access

*(to be completed during implementation — no accounts; see CLAUDE.md Security Baseline for the
load-bearing reminders)*
