# StokesFOAM — Architecture Document

> **Note:** Refreshed 2026-11-18 after Epic KbcEj8T (Numerical Trust) completed, on top of Epic
> cWg5k62 (Geometry, Mesh & Run Depth), Epic QS1WSmb (Post-Processing Fields & Forces), Epic
> jNF7Dy7 (Post-Processing), Epic notBBDU (Change History & Rollback), Epic YptOlU9 (Run Control &
> Monitoring), Epic OD4mavv (Case Setup Wizard), Epic l44GpCB (Reliability), Epic REIorbV (Mesh
> Generation & Quality Gate), Epic 5SBgt9C (Geometry Import & Preparation), and Epic mVeMcNZ
> (Walking Skeleton). Sections that describe unbuilt epics are marked *(planned)* or *(to be
> completed during implementation)*. Run `/peak-workflow:refresh-docs` after completing further
> epics.

---

## 1. System Overview

StokesFOAM is a Windows-native GUI that takes a CFD engineer from geometry import through
meshing, case setup, run control, live monitoring, post-processing, and numerical-trust analysis
with no manual OpenFOAM dictionary editing. It is a single-machine desktop application that
drives OpenFOAM (v2406 and OpenFOAM 11) as an external process inside WSL2, with a stub backend
standing in for the real solver during fast tests.

The built system is the application shell, the CLI entry point, the backend interface, the theme
system, the native geometry/meshing/case-writer/run-control/post-processing crates, a minimal
real 3D viewport, and the Geometry Workspace (S-01), Mesh Workspace (S-02), Case Setup Wizard
(S-03), Run & Monitoring (S-04), and Post-Processing (S-05) screens. The Geometry Workspace
imports ASCII and binary STL files, runs a
watertight check and open-loop repair, names patches from selected faces, sizes a domain box, and
adds refinement boxes. The Mesh Workspace writes a minimal OpenFOAM case, runs `blockMesh` then
`snappyHexMesh` then `checkMesh` with progress and cancel, shows a mesh-quality check table that
highlights failed cells in the 3D viewport, offers a documented suggested fix, and gates the Case
Setup workflow-bar tab behind every check passing or a justified override recorded in a
change-history log. The Case Setup Wizard assigns a boundary-condition role to every imported
patch, collects inlet velocity/turbulence values with inline validation, applies documented
scheme defaults unless overridden, and writes a complete, solver-ready case (`fvSchemes`,
`fvSolution`, `turbulenceProperties`, and the `0/{U,p,k,epsilon}` field files) with no manual
dictionary edit required. The Run & Monitoring screen starts and stops `simpleFoam` over the
existing WSL2 `Backend` trait, plots live per-field residuals, marks a run Converged once its
residuals cross the written `fvSolution` criteria (auto-switching to Post-Processing), names the
cause when the solver stops unexpectedly, and keeps one Run History shared by interactive and
headless runs; `run-script --headless` validates a sweep script, generates one case variant per
combination, and runs them under a concurrency limit without letting one failure stop the rest.
Post-Processing reads a converged run's final time directory straight from the real
`constant/polyMesh` and field files on disk — never from any in-app run metadata, so a case
solved from a plain WSL terminal reads identically to one solved through the GUI — lets the user
add a cut plane and read a field value at a picked point, and exports a short text report of the
case name, cell count, and displayed values. A project now saves and reopens exactly (atomic
writes, a 30-second autosave with crash recovery, real undo/redo) — Epic l44GpCB.

Later epics extended the same screens rather than adding new ones. The Geometry Workspace gained
a voxel-grid surface wrap for surfaces that repair cannot close, plus a material-point editor. The
Mesh Workspace gained a y-plus first-layer calculator, a per-patch layer-coverage check, and a
core-count setting that runs decomposition and reconstruction around a parallel `snappyHexMesh`
(Epic cWg5k62). Run & Monitoring gained a live Cl/Cd/Cm plot and a monitored-quantity convergence
criterion. Post-Processing gained derived fields (total pressure, vorticity, Q-criterion, wall
shear stress, y+) and a per-patch Force Breakdown (Epic QS1WSmb). The History & Trust screen gained
a mesh-convergence (Grid Convergence Index) study and a four-item simulation credibility record,
which can be attached to the exported report (Epic KbcEj8T).

---

## 2. Tech Stack

| Layer | Technology | Status | Purpose |
| --- | --- | --- | --- |
| Application & job orchestration | Rust | Built (mesh runner, project reliability); `rayon` planned | GUI logic, project/case model, run queue, change history |
| Project reliability | Rust (`crates/project-store`, no FFI) | Built | Crash-atomic writes, 30s autosave with rotating recovery segments, unclean-shutdown lock-file detection, a snapshot undo/redo stack, a minimal run-locking primitive. Generic over the caller's own state type — depends on nothing app-specific |
| WSL2 bridge | Rust (`crates/wsl2-bridge`) | Built (start/poll/wait/cancel) | Drives processes via `wsl.exe`; stub backend implements the same trait |
| Geometry core | Rust (`crates/geometry`, no FFI) | Built (STL input; voxel wrap) | STL parsing/writing (ASCII/binary, vertex welding), open-edge-loop watertight check, fan-triangulation repair, a voxel-grid surface wrap at a user resolution with its reported maximum deviation (`wrap.rs`, Epic cWg5k62), patch naming, box-select, domain/refinement boxes, material-point-in-mesh and in-domain checks. STEP is not parsed |
| Meshing core | Rust (`crates/meshing`, no FFI) | Built | Minimal OpenFOAM case-dict generation (`blockMeshDict`/`snappyHexMeshDict`), the `blockMesh` → `snappyHexMesh` → `checkMesh` runner (with `decomposePar` → parallel `snappyHexMesh` → `reconstructParMesh` when `num_cores > 1`), `checkMesh`-output quality parsing, a documented suggested-fix rule table, a flat-plate y-plus first-layer calculator (`yplus.rs`), and layer-addition coverage parsing (`layer_coverage.rs`) |
| Case setup core | Rust (`crates/case-writer`, no FFI) | Built | Wizard state (solver family, per-patch boundary-condition role, inlet velocity/turbulence, scheme defaults) and validation; writes `fvSchemes`/`fvSolution`/`turbulenceProperties`/`0/{U,p,k,epsilon}` — never a partial case (validates first). Also writes `system/controlDict` function objects: a `forces` object per wall patch, a `forceCoeffs` object, and `decomposeParDict`; all share one `functions {}` block (`functions_block.rs`) |
| Run control core | Rust (`crates/run-control`, no FFI) | Built | `RunSession` drives `simpleFoam` over the existing `Backend` trait with no extra thread (`poll` is called once per UI frame); residual parsing/convergence, monitored-quantity convergence over a sample window (`convergence.rs`), `forceCoeffs` tailing for Cl/Cd/Cm (`force_coeffs.rs`, both OpenFOAM layouts), a `Decomposing`/`Solving`/`Reconstructing` stage machine entered only when `num_cores > 1`, a `RunHistory` shared by interactive and headless runs (persisted via `project-store::atomic_write`), and the headless sweep executor (validates a TOML sweep script, generates case variants, runs them under a worker-pool concurrency limit) |
| Numerical trust core | Rust (`crates/numerical-trust`, no FFI) | Built | Grid Convergence Index per Celik et al. (2008) with Fs = 1.25 and named errors (`gci.rs`); Pass/Fail verdict against a stated tolerance and the ±10 % asymptotic-range check (`verdict.rs`); three-mesh study preparation and queued runs (`study.rs`, `<project>.convergence.json`); four-item credibility record (`credibility.rs`, `<project>.credibility.json`); built-in validation reference library whose tolerances come only from the specification (`reference_library.rs`) |
| Change history core | Rust (`crates/change-history`, no FFI) | Built | `ChangeLog` — ordered, append-only change-history log (field/old value/new value/timestamp); `suppress`/`resolve_and_suppress` (suppress-and-replay, with dependency-graph detection between changes); reads/extends `<name>.history.jsonl` (superseded `crates/app/src/change_log.rs`, which only wrote to it) |
| Post-processing core | Rust (`crates/post-processing`, no FFI) | Built | Reads the real `constant/polyMesh/{points,faces,owner,neighbour}` and `<time>/{U,p,k,epsilon}` files OpenFOAM itself wrote (no app-specific metadata); validates mesh and patch consistency at load; axis-aligned cut-plane ray intersection and nearest-cell lookup; derived fields (`derived_fields.rs`); per-patch Force Breakdown from `forces` output in either OpenFOAM layout (`forces_reader.rs`); plain-text report generation with an optional attached credibility section |
| Live residual plot | `egui_plot` 0.28.1 | Built | Live per-field residual lines on the Run & Monitoring screen, plus a live Cl/Cd/Cm force-coefficient plot beside it |
| Geometry/visualization interop | C++ (narrow interface) | Planned | Wraps OpenCASCADE (STEP import, Phase 8a) and VTK (mesh/field data, rendering). No C++ in the tree yet; no `cpp/` directory exists |
| GPU viewport | `wgpu` 0.20 via `egui-wgpu` 0.28 | Built (minimal) | A real, minimal 3D mesh view in the Mesh Workspace: flat-shaded triangles, one directional light, an orbit camera, per-cell highlight recoloring. `eframe`'s `Renderer` is explicitly `Wgpu` (see Key Decisions below — the walking skeleton only ever wired `wgpu` as `eframe`'s *default* renderer feature, which was never actually enabled; `Renderer::default()` was resolving to `Glow` until this epic turned the `wgpu` feature on) |
| UI toolkit | `egui` 0.28.1 + `eframe` 0.28.1 (`wgpu` renderer), `egui_dock` 0.13.0, `muda` 0.13.5, `rfd` 0.14.1 | Built | Native Rust UI, docking, Windows menu bar, native file dialogs; theme tokens in `crates/app/src/theme.rs`; no web rendering layer |
| CLI | `clap` 4 | Built | `--version`, `--help`, `run-script --headless` (validates a sweep script, runs it with a concurrency limit, sets the exit code per TOR-04-S1KOUGW) |
| Logging | `tracing` 0.1 + `tracing-subscriber` 0.3 | Built | Level-first plain-text logs to stderr |
| CI | GitHub Actions | Built | `.github/workflows/ci.yml`: build, test, clippy, fmt on `windows-latest` for push to `develop`/`main` and every PR |
| Project storage | Plain-text OpenFOAM-compatible dictionaries + JSON-lines change log + JSON run history | Built | No database. The change log (`<name>.history.jsonl`) is read and extended, never rewritten, by `crates/change-history`'s `ChangeLog` (Epic notBBDU) |
| External solver | OpenFOAM v2406 / OpenFOAM 11 under WSL2 | Built (via `Backend`) / Planned (real validation) | Real CFD computation — `simpleFoam`/`blockMesh`/`snappyHexMesh`/`checkMesh` are driven against the stub backend in fast tests; a real run is the nightly/weekly validation gate's job |

---

## 3. Data Sources

Geometry input is STL (ASCII and binary), parsed by `crates/geometry/src/stl.rs` with bounded
allocation. The file dialog offers STL, STEP, and STP, but only STL is parsed: a `.step` or `.stp`
file is rejected with the named error "Could not import this file: unsupported format. Choose an
STL file." and a Retry action. Project files are written as `<name>.stokesfoam.json`
(`crates/app/src/project.rs`). `crates/meshing/src/case_writer.rs` writes a minimal OpenFOAM case
(`system/controlDict`, `system/blockMeshDict`, `system/snappyHexMeshDict`,
`constant/triSurface/geometry.stl`) under `<project-dir>/case/` — just what `blockMesh`,
`snappyHexMesh`, and `checkMesh` need; no `fvSchemes`/`fvSolution` (Case Setup Wizard's job).
`crates/app/src/change_log.rs` appends override entries to `<name>.history.jsonl`. The
reference-case catalogue (`docs/implementation-plan.md` §7.1) is not yet read.

Numerical-trust state is stored beside the project file: `<name>.convergence.json` (study
records), `<name>.credibility.json` (per-run basis choices), and a `convergence-study-<id>/`
folder holding the three study cases (`mesh-0` to `mesh-2`). Run-control state is `<name>.runs.json`.

---

## 4. IPC Contracts

### Backend trait

The `wsl2_bridge::Backend` trait is the shared interface both the real WSL2 bridge
(`crates/wsl2-bridge`, type `Wsl2Bridge`) and the stub backend (`crates/stub-backend`, type
`StubBackend`) implement: `start(distribution, program, args)` starts a process; `poll_output()`
drains output lines received since the last call; `try_wait()` returns `None` while still
running or `Some(Ok(exit_code))`/`Some(Err(_))` once it exits; `cancel()` kills it. The real
bridge runs `wsl.exe -d <distribution> <program> <args...>` with piped stdout/stderr read on a
background thread into a shared buffer `poll_output` drains; the stub (`StubBackend`) is
builder-configured (`with_output`, `with_exit_code`, `with_delay_polls`) so a fast test can
simulate a long-running, then-completing-or-cancellable process deterministically.

`BackendError` has two variants:

- `Unreachable { distribution }` — the WSL2 distribution could not be reached. The Geometry
  Workspace's WSL2-unreachable banner keys on this variant (`gui.rs` maps it to
  `ErrorBanner::wsl2_unreachable`); the Mesh Workspace's mesh-run failure path also surfaces it
  as the failing stage's error.
- `ProcessError(String)` — the process could not be started or waiting on it failed.

Every argument is passed as a separate `.arg()`, never a shell string, per the Security Baseline.
`crates/meshing/src/runner.rs` is the first real caller: `run_mesh_sequence` drives `blockMesh`,
`snappyHexMesh`, and `checkMesh` in sequence over this trait, polling until each exits (checking
a shared cancellation flag between polls so Cancel stops a run within milliseconds of the flag
being set, not just at a stage boundary) before starting the next.

### CLI contract

`stokesfoam` (crate `app`, binary `stokesfoam`):

| Invocation | Behavior | Exit |
| --- | --- | --- |
| `stokesfoam --version` | Prints `stokesfoam v<semver>` to stdout | 0 |
| `stokesfoam --help` | Prints usage to stdout | 0 |
| `stokesfoam` (no subcommand) | Launches the GUI | — |
| `stokesfoam run-script <file> [--headless]` | Validates the sweep file, generates one case variant per combination, runs them under the configured concurrency limit, and prints one result line per case to stdout; a case's own outcome never changes the exit code | 0 when the sweep ran; 1 when the sweep file cannot be read or parsed |
| `stokesfoam self-check-logging` (hidden) | Emits one line per log level, used by tests | 0 |
| Invalid flag or argument | Usage hint to stderr | 2 |

Exit codes: 0 success, 1 operational failure, 2 invalid invocation. Headless sweep execution is
built by Epic YptOlU9 (Run Control & Monitoring). A hidden `--stub-backend` flag, used only by the
CLI tests, drives the deterministic stub backend instead of WSL2.

---

## 5. Backend Architecture

Eleven workspace crates (`Cargo.toml` members):

| Crate | Contents |
| --- | --- |
| `crates/app` (lib `app`, bin `stokesfoam`) | `cli.rs` (argument parsing, exit codes, `run_script` — the headless sweep entry point), `logging.rs` (startup version stamp, level-first formatter), `gui.rs` (app shell, workflow bar with a per-tab enabled gate, native menu, import dialog with STL/STEP/STP filter, Model Tree, window-state persistence, autosave/lock/recovery/undo-redo wiring), `single_instance.rs` (second-launch focus), `project.rs` (`Units` with `to_meters`, `name_problem` validation, project file creation), `project_state.rs` (`ProjectState` — the full save/reopen/undo-redo snapshot spanning both screens), `theme.rs` (tokens), `viewport.rs` (the minimal `egui-wgpu` 3D mesh viewport, now with `OrbitCamera::screen_to_ray`), `screens/geometry_workspace.rs` (S-01 state and rendering), `screens/mesh_workspace.rs` (S-02 state and rendering), `screens/case_setup_wizard.rs` (S-03 state and rendering), `screens/run_monitoring.rs` (S-04 state and rendering), `screens/post_processing.rs` (S-05 state and rendering), `screens/history_trust.rs` (S-06 region owner: the Change History region from Epic notBBDU, then the convergence and credibility regions, all in one vertical scroll area), `screens/convergence_study.rs` (S-06 Mesh Convergence / GCI Study region and form — Epic KbcEj8T), `screens/credibility_record.rs` (S-06 Credibility Record card and Attach to Report — Epic KbcEj8T), `widgets/` (`error_banner.rs`, with a per-error action label), `test_support.rs` (debug-only fault and latency switches) |
| `crates/change-history` (lib, pure Rust, no `app` dependency) | `ChangeEntry` (field/old value/new value/timestamp, plus `patch_created`/`patch_referenced` for dependency detection, `suppresses`/`resolves` for the two meta-entry kinds), `ChangeLog` (`load`/`record`/`rebuild_full`/`suppress`/`resolve_and_suppress`/`dependents_of`/`effective_patch_referenced`/`persist_from`), `diff`, `append_entry`/`now_rfc3339` (moved from the walking skeleton's `crates/app/src/change_log.rs`, now deleted) — Epic notBBDU |
| `crates/geometry` (lib, pure Rust) | `stl.rs` (`parse`, `parse_bytes`, `write`, `is_supported_extension`), `mesh.rs` (`TriangleMesh`, bounding box, centroid, signed volume), `watertight.rs` (O(E) ordered boundary walk for open-edge loops), `repair.rs` (fan-triangulation hole closing, `RepairReport`), `wrap.rs` (voxel-grid wrap, `WrapReport`, `point_to_mesh_distance`; Epic cWg5k62), `patch.rs` (`PatchSet`, `faces_in_box` spatial box-select), `domain.rs` (`DomainBox` in chord multiples, `RefinementBox`, `world_bounds`, `point_in_mesh`, `point_in_box`, `check_material_point`) — state types now serde-serializable for `ProjectState` |
| `crates/meshing` (lib, pure Rust) | `case_writer.rs` (writes `system/blockMeshDict`/`system/snappyHexMeshDict`/`system/controlDict` and the geometry STL — `controlDict`'s `endTime` is 1000, not 1, since Epic YptOlU9's `simpleFoam` run reads it and `residualControl` stops it early on convergence), `runner.rs` (`run_mesh_sequence`, `MeshStage`, `MeshRunOutcome`, `log_from_stage`), `quality_parser.rs` (`QualityCheck`, `parse_checkmesh_output`), `suggested_fix.rs` (`suggest_fix`), `yplus.rs` (first-layer thickness from `Cf = 0.026 Re^(-1/7)`), `layer_coverage.rs` (`parse_layer_addition_log`); `runner.rs`'s `run_mesh_sequence` takes `num_cores` and adds `DecomposePar`/`ReconstructParMesh` stages (Epic cWg5k62) — `MeshRunOutcome`/`QualityCheck`/`MeshStage` now serde-serializable |
| `crates/case-writer` (lib, pure Rust, depends on `geometry`) | `wizard_state.rs` (`SolverFamily`, `PatchRole`, `PatchAssignment`, `SchemeDefaults`, `WizardState`, `FieldError`), `dict_writer.rs` (`write_case` — validates first via `WizardState::all_errors`, writes `system/fvSchemes`/`system/fvSolution`/`constant/turbulenceProperties`/`0/{U,p,k,epsilon}` only on success), `forces_function_object.rs` (a `forces` object per wall patch), `functions_block.rs` (one shared `functions {}` block that every controlDict writer merges into), and `dict_writer.rs`'s `decomposeParDict` and `forceCoeffs` writers (Epic cWg5k62, QS1WSmb) |
| `crates/run-control` (lib, pure Rust, depends on `wsl2-bridge` and `project-store`) | `residual.rs` (`ResidualSample`, `ResidualAccumulator`, `is_converged` against the fixed `fvSolution` criteria), `session.rs` (`RunSession` — drives one `Backend` with no extra thread; `RunStatus`, `RunEvent`), `history.rs` (`RunRecord`, `RunSource`, `RunHistory` — `save`/`load` via `project_store::atomic_write`), `sweep.rs` (`SweepFile`/`parse_sweep_file` — TOML `[[combinations]]` rows; `generate_case_variants`; `run_sweep` — a worker-pool over a shared queue, one worker per concurrency slot, each running one `RunSession` to completion before pulling the next case); `convergence.rs` (`ConvergenceCriterion`, monitored-quantity `is_converged` over a sample window), `force_coeffs.rs` (`ForceCoeffsFileFormat` dual-layout parsing, `find_force_coeffs_file`); `session.rs`'s `Decomposing`/`Solving`/`Reconstructing` stages, entered only when `num_cores > 1` (Epic cWg5k62) |
| `crates/project-store` (lib, pure Rust, no `app` dependency) | `atomic_write.rs` (`atomic_write`, `save_json`/`load_json`), `autosave.rs` (`should_autosave`, rotating-segment `write_recovery_segment`/`recover`), `lock.rs` (`acquire_lock`/`release_lock`/`was_unclean_shutdown`), `undo.rs` (`UndoStack<T>`), `run_lock.rs` (`Run`, `RunLockedError`) — generic over the caller's own state type, so it has no dependency on `app` and no cycle |
| `crates/wsl2-bridge` | `Backend` trait (`start`/`poll_output`/`try_wait`/`cancel`), `BackendError`, `Wsl2Bridge` (drives `wsl.exe` with piped output and a kept `Child` handle), `detected_default_core_count` (physical cores minus one, the default for the core-count setting) |
| `crates/stub-backend` | `StubBackend` (succeeds by default; `forced_unreachable(distribution)` returns `Unreachable`; `with_output`/`with_exit_code`/`with_delay_polls`/`with_output_per_poll` builders for deterministic progress/cancel/streaming tests) |
| `crates/post-processing` (lib, pure Rust, no FFI, no `app` dependency) | `poly_mesh.rs` (`parse_points`/`parse_faces`/`parse_owner_or_neighbour`, `compute_cell_centers` — averages every touching face's center), `field_reader.rs` (`parse_field_file` — `uniform`/`nonuniform` `internalField`, `find_latest_time_dir`, `read_result_fields`), `cut_plane.rs` (`Axis`, `CutPlane`, `ray_plane_intersection`, `nearest_cell`), `derived_fields.rs` (total pressure, vorticity, Q-criterion, wall shear stress, y+), `forces_reader.rs` (per-patch Force Breakdown, nested or flat `forces` layout), `report.rs` (`generate_report_text`, `write_report`, `append_credibility_section` — takes plain lines so this crate does not depend on `numerical-trust`) — reads only real on-disk OpenFOAM files, never any `app`-specific metadata |
| `crates/numerical-trust` (lib, pure Rust; depends on `meshing`, `run-control`, `post-processing`, `project-store`, `wsl2-bridge`) | `gci.rs`, `verdict.rs`, `study.rs`, `credibility.rs`, `reference_library.rs` — contents are described in the Numerical trust core row of §2 (Epic KbcEj8T) |

Geometry import and mesh generation both run on a background thread with the same
channel-plus-shared-cancellation-flag shape: `GeometryWorkspace::begin_import`/`poll_import`/
`cancel_import` for the STL parse; `MeshWorkspace::begin_mesh`/`poll_mesh`/`cancel_mesh` for the
`blockMesh`/`snappyHexMesh`/`checkMesh` sequence (injecting a `Backend` via a constructor closure,
so a real `Wsl2Bridge` is used in `gui.rs` and a `StubBackend` in tests). `import_from_path` is
the blocking wrapper used by headless code and tests for import; mesh generation has no such
headless wrapper yet (not needed by this epic's TORs).

**Reliability (Epic l44GpCB).** `StokesFoamApp::with_undo_snapshot` wraps the central panel's
render call each frame: it captures `ProjectState` before and after, and — if anything actually
changed — pushes the pre-edit snapshot onto `undo: UndoStack<ProjectState>` and atomically saves
the new state to the open project's file. This single generic hook covers every mutating action
on either screen with no per-action wiring. `maybe_autosave` separately writes a full
`ProjectState` snapshot to one of two rotating recovery-segment files every 30 seconds. A
`<name>.lock` file is created when a project opens and removed only in `on_exit` (never called on
a force-kill), so its presence at the next launch means the previous shutdown was unclean —
`StokesFoamApp::new` checks this and opens the (already-existing, previously-demo-only) "Recover
Project?" dialog for the first time anything real triggers it.

**Case setup (Epic OD4mavv).** `crates/case-writer` models the wizard as a `WizardState` that is
checked, not trusted: `WizardState::all_errors()` (every unassigned patch role plus the
boundary-condition field checks) is the *same* function both the Case Setup Wizard's "Solve"
button (`add_enabled`) and `dict_writer::write_case` itself call — the UI gate and the writer's
own validation can never disagree, since there is only one validation function. The dict content
only needs `WizardState`, never `TriangleMesh` directly, so `write_case` has no dependency on the
mesh beyond the patch names already carried in `WizardState::patch_roles`.

**Run control (Epic YptOlU9).** `RunSession` is driven directly from the UI thread's own
per-frame `poll()` call — unlike `meshing::runner::run_mesh_sequence`, it needs no
`std::thread::spawn` of its own, because `Backend::poll_output`/`try_wait` are already
non-blocking (the real `Wsl2Bridge`'s reader threads already live inside the `Backend`
implementation itself). `run_control::sweep::run_sweep`'s worker pool reuses `RunSession`
per case, so the headless path and the interactive path share the exact same convergence/failure
logic — a case run headlessly and one run from the GUI are told apart only by `RunRecord::source`
in the shared `RunHistory`, not by any different code path. `crates/app/src/cli.rs::run_script`
gains a hidden `--stub-backend` test-only flag (mirroring the existing hidden
`self-check-logging` subcommand) so `assert_cmd` can exercise the full headless path with no
WSL2/OpenFOAM installation.

**Post-processing (Epic jNF7Dy7).** `crates/post-processing` reads real OpenFOAM output files
directly — `constant/polyMesh/{points,faces,owner,neighbour}` and `<time>/{U,p,k,epsilon}` — with
no dependency on `run_control::session::RunSession` or any other in-app run metadata, so a case
solved from a plain WSL terminal (TOR-05-jOrfkkV) reads identically to one solved through the
GUI. A cell's center is the average of the centers of every face that touches it (via `owner` for
every face, `neighbour` for internal faces) — a documented simplification of the true
volume-weighted centroid, in the same spirit as `meshing::quality_parser`'s own disclaimer. The
cut plane is logically axis-aligned, and the picked point comes from ray–plane intersection
against it (`OrbitCamera::screen_to_ray` → `cut_plane::ray_plane_intersection` →
`cut_plane::nearest_cell`) — never mesh/triangle ray casting. The plane and the picked point are
drawn as a 2D `egui` painter overlay on the *same* `MeshViewport` rect Mesh Workspace already
uses (`PostProcessing::draw_viewport_overlay`), not a second `wgpu` render pipeline —
`MeshViewport`'s existing flat-shaded-triangle path is completely unchanged. `MeshWorkspace` and
`PostProcessing` each get their own `MeshViewport` instance (`gui.rs`'s `viewport` and
`post_viewport` fields).

**Change history & rollback (Epic notBBDU).** `crates/change-history`'s `ChangeLog` is an
in-memory view over the same `<name>.history.jsonl` file the walking skeleton wrote
(`crates/app/src/change_log.rs`, now deleted — that module's `append_entry`/`now_rfc3339` moved
into this crate unchanged, and `ChangeEntry` is a strict superset of its old `ChangeLogEntry`
schema, so pre-existing log files still parse). The log is append-only end to end: suppressing a
change, or resolving a dependency conflict, never rewrites an earlier entry — each is recorded
as a new entry (`kind: "suppression"` / `"dependency_resolution"`) that *marks* an earlier one,
so "is change #N suppressed" and "what does change #N currently reference" are derived by
replaying the log (`is_suppressed`, `effective_patch_referenced`), never stored as mutable
flags. A dependency exists when a live change's effective `patch_referenced` matches another
change's `patch_created` — a minimal, generic model, not patch-specific logic baked into the
log. The History & Trust screen (S-06, `crates/app/src/screens/history_trust.rs`) owns only the
Change History table and the dependency-conflict `AlertDialog` region. The same screen also hosts
the mesh-convergence/GCI and credibility-record regions (Epic KbcEj8T, described below).

**Parallel meshing and solving (Epic cWg5k62).** `num_cores` of 1 keeps the single-process path
exactly as it was. Above 1, meshing runs `decomposePar` → `snappyHexMesh -parallel` →
`reconstructParMesh` before `checkMesh`, and `RunSession` runs the same decompose / parallel solve /
reconstruct sequence. A run that meets its monitored-quantity criterion (`convergence.rs`) stops
the solver even when the residual criterion has not yet been met. The `forceCoeffs` and `forces`
function objects are written into `system/controlDict` through the shared `functions {}` block, so
the two writers can run in either order without producing two sibling blocks, which OpenFOAM would
not merge.

**Derived fields and forces (Epic QS1WSmb).** `derived_fields.rs` computes gradients by
directional divided differences along each cell's neighbour links, not by a Green-Gauss flux
reconstruction. Wall shear stress and y+ assume a no-slip wall and a linear near-wall profile, and
`nu` is read from `constant/transportProperties` (v2406) or `constant/physicalProperties` (OpenFOAM
11). If neither gives a valid `nu`, those fields show a named "unavailable" message, never a
default. `forces_reader.rs` reads the `forces` output in whichever layout the installed OpenFOAM
writes it.

**Numerical trust (Epic KbcEj8T).** A Grid Convergence Index study runs three cases through one
queue: the original plus two refinements at √2 or 2. `prepare_study` copies the case into
`convergence-study-<id>/mesh-0..2`, scales the blockMesh background cell counts by r and r², and
removes `polyMesh` so the refined meshes are generated again. `run_study` runs on a background
thread and polls the solver every 20 ms. The GCI (Celik et al. 2008, Fs = 1.25) is shown only after
all three cases succeed. The credibility record is built from the latest completed study for the
case, the selected run's convergence status, and reference-library entries whose tolerances come
from the specification. `post_processing::report::append_credibility_section` receives plain lines,
so `post-processing` does not depend on `numerical-trust`.

Not built yet: the job runner beyond `run-control`, any OpenFOAM case-file *reader* beyond
`crates/post-processing` (the writer exists, minimally, in `crates/meshing`, `crates/case-writer`,
and the residual-log reader in `crates/run-control`), and any confirmation against a real WSL2
OpenFOAM run of the GCI study, the parallel path, or either forces/forceCoeffs layout. Those belong
to the nightly/weekly reference-case gate (`docs/implementation-plan.md` §7.1); host tests use the
stub backend and a fake solver that writes the same files.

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
  `StokesFoamApp::tab_enabled(index)` gates tab 2 (Case Setup) behind
  `MeshWorkspace::case_setup_unlocked()` (every mesh-quality check passed, or a justified
  override recorded) and tab 3 (Run & Monitor) behind `CaseSetupWizard::solved` (a validated,
  written case); every other tab is always enabled. Rendered via `ui.add_enabled`, which greys
  the tab and blocks activation without removing it from the keyboard focus order. Reaching
  convergence on Run & Monitoring switches `active_tab` to Post-Processing (index 4)
  automatically — see the Run & Monitoring paragraph below.
- **Native menu:** File, Edit, View, Window, Help, built from `muda` predefined items with standard
  roles. Help holds the in-app About item.
- **Window state:** size, position, and maximized state are tracked from `egui`'s viewport each
  frame, persisted under the storage key `stokesfoam-window-state`, and clamped to a visible
  display on restore.
- **Single instance:** see `single_instance.rs` below.

Screens live under `crates/app/src/screens/`, one module per screen. Each is a plain state struct
kept separate from its `egui` rendering, so UX-contract logic (form validation, state transitions,
progress-visibility thresholds) stays unit-testable without a windowing system. The reference
pattern is `crates/app/src/screens/geometry_workspace.rs`, now joined by
`crates/app/src/screens/mesh_workspace.rs`, `crates/app/src/screens/case_setup_wizard.rs`,
`crates/app/src/screens/run_monitoring.rs`, `crates/app/src/screens/post_processing.rs`, and
`crates/app/src/screens/history_trust.rs`; `gui.rs`'s screen dispatch is still a plain
`if self.active_tab == N` chain (tab 0 → Geometry Workspace, tab 1 → Mesh Workspace, …, tab 4 →
Post-Processing, tab 5 → History & Trust), not a shared `Screen` trait. Each screen's `render_*`
methods are called by both `gui.rs` and the integration tests.

The Geometry Workspace renders the mesh as a 2D top-down (XY) preview. Patches are named from a
clicked face (right-click context menu) or from a rectangle drag that selects faces by their
projected centroid (`geometry::patch::faces_in_box`). The Model Tree renders
`GeometryWorkspace::geometry_tree_lines`: the thousands-separated triangle count, the watertight
result, the patches, and the refinement boxes. Lengths are interpreted in the project's unit
(`GeometryWorkspace::length_units`, `domain_dimensions_meters`), and no unit is assumed before a
project exists.

A Wrap Surface panel (Epic cWg5k62) replaces a surface that `Repair` cannot close with a voxel-grid
wrap at a resolution the user enters in mm, and reports the wrapped surface's largest deviation
from the original. The material-point editor on the same screen feeds the Mesh Workspace's
pre-mesh check, which blocks meshing with a named message when the point is inside the geometry or
outside the domain box.

The Mesh Workspace (S-02) writes a minimal OpenFOAM case (`meshing::case_writer::write_case`) and
runs `blockMesh` → `snappyHexMesh` → `checkMesh` on a background thread
(`MeshWorkspace::begin_mesh`/`poll_mesh`/`cancel_mesh`), showing a progress indicator always and a
Cancel control after 10 seconds. Its Populated state renders `crates/app/src/viewport.rs`'s
`MeshViewport` — a real, minimal `egui-wgpu` 3D view (flat-shaded triangles, one directional
light, an orbit camera driven by drag/scroll) — above an `egui::Grid` Mesh Check table; clicking a
failed row highlights exactly that check's cells in the viewport
(`MeshWorkspace::toggle_highlighted_check`). A "Suggested Fix" card (from
`meshing::suggested_fix::suggest_fix`'s documented rule table) offers "Apply and Re-mesh"; an
"Override…" `egui::Window` (mirroring the Repair/Name-as-patch confirmation pattern) records a
justified override into the change-history log and unlocks the Case Setup tab. **The 3D viewport
needed `eframe`'s `wgpu` Cargo feature explicitly enabled** — `eframe`'s default features include
`glow`, not `wgpu`, so `Renderer::default()` was resolving to `Glow` the whole time, despite
`CLAUDE.md`'s Tech Stack row naming `wgpu` as the GPU viewport technology; no screen actually
needed GPU-backed custom rendering until this epic. See Key Decisions in this epic's handoff.

Epic cWg5k62 added three controls to the same screen. A y-plus calculator states its
`Cf = 0.026 Re^(-1/7)` estimate and returns the first-layer thickness for a target y+. A Layer
Coverage row per wall patch is parsed from the snappyHexMesh layer-addition log. A core-count field
(default: physical cores minus one) sets the parallel decomposition used for meshing.

The Case Setup Wizard (S-03) is a four-step stepper (Patch Roles → Boundary Conditions →
Numerics → Review) over `case_writer::wizard_state::WizardState`. Choosing the one real solver
family in its Empty state seeds one `PatchAssignment` (role unset) per patch already assigned in
the Geometry Workspace. `CaseSetupWizard::try_advance` mirrors the New Project dialog's
field-error-and-focus pattern (`GeometryWorkspace::render_new_project_dialog`): advancing past a
step with a problem sets `step_error` and `needs_focus`, which the next render moves keyboard
focus to (e.g. the inlet-velocity field via `inlet_velocity_field_id()`) rather than just leaving a
message on screen. The Review step's "Solve" button is gated by
`WizardState::all_errors().is_empty()` checked against every step's fields, not just the one
showing — an unresolved Patch Roles problem keeps Solve disabled even while Review looks complete.
Clicking Solve calls `case_writer::dict_writer::write_case` against `MeshWorkspace::case_dir`,
which re-validates before writing anything.

The Run & Monitoring screen (S-04) owns one `Option<run_control::session::RunSession>` and a
`run_control::history::RunHistory`. Clicking "Run" (Empty state) calls
`RunMonitoring::begin_run`, which starts the session against the real `Wsl2Bridge` and writes a
`Running` `RunRecord` to `<project_name>.runs.json` immediately; a failed start (e.g. an
unreachable WSL2 distribution) shows `ErrorBanner::solver_stopped_unexpectedly()` directly, with
no case ever recorded as started. Every frame while a run is in flight,
`StokesFoamApp::render_run_monitoring` calls `RunMonitoring::poll`, which delegates to
`RunSession::poll` — no background thread, since `Backend::poll_output`/`try_wait` are already
non-blocking; the Loading state (a brief "Starting solver…") becomes Populated once the first
residual sample arrives. The Populated state renders one `egui_plot::Line` per residual field
from `RunSession::samples()`, a status line, a Stop button, and a Run History
`egui::Grid` whose row click opens that run's log file (written to
`<case_dir>/<run_id>.log` by `RunMonitoring::finish_run`, then opened via the same
`notepad`-spawn pattern `gui.rs::open_mesh_log` already uses). Reaching convergence
(`run_control::residual::is_converged` against the fixed `fvSolution` criteria) switches
`StokesFoamApp::active_tab` to Post-Processing and calls `PostProcessing::open` directly, so the
screen already has fields loaded the instant the tab switches.

Epic cWg5k62 added a live Cl/Cd/Cm plot beside the residual plot, tailed from the `forceCoeffs`
output. A monitored-quantity convergence editor (quantity, tolerance, and window) marks a run
"Converged — <criterion>" and stops the solver independently of the residual criterion. The same
panel holds the core-count field, which drives the parallel decompose / solve / reconstruct
sequence described in §5.

The Post-Processing screen (S-05) reads straight from disk, never from `RunSession`/`RunHistory`
or any other in-app run metadata — `PostProcessing::open` calls
`post_processing::field_reader::find_latest_time_dir` and `read_result_fields`, then
`post_processing::poly_mesh::load_poly_mesh`, so a case solved from a plain WSL terminal reads
identically to one solved through the GUI (TOR-05-jOrfkkV). `PostProcessing::maybe_open` (called
every frame the tab renders) keeps the Empty state showing with zero disk access until some time
directory beyond `0` exists (a practical, file-only proxy for "a run has happened here"), then
makes a real `open` attempt — `open` itself is what Retry calls again on the same `case_dir`.
"Add Cut Plane" picks an axis-aligned plane through the mesh's own bounding-box center
(`cut_plane::default_cut_plane`); clicking inside the Populated state's viewport calls
`MeshViewport::screen_to_ray` (an `OrbitCamera` passthrough) and intersects the resulting
world-space ray with that plane (`cut_plane::ray_plane_intersection`), then looks up the nearest
real cell center (`cut_plane::nearest_cell`, computed from the polyMesh `owner`/`neighbour`
face-touch average, never mesh/triangle ray casting) to read every loaded field at that cell. The
plane and the picked point are drawn as a 2D `egui` painter overlay directly on the viewport's
own `rect` (`PostProcessing::draw_viewport_overlay`) — `MeshViewport`'s `wgpu` pipeline is
completely unchanged; Post-Processing gets its own `MeshViewport` instance (`gui.rs`'s
`post_viewport` field) rather than sharing Mesh Workspace's. "Export Report…" writes
`post_processing::report::generate_report_text`'s output to a native Save dialog's chosen path.

Epic QS1WSmb added a derived-field selector (total pressure, vorticity, Q-criterion, wall shear
stress, y+) over the raw `U` and `p` fields, and a per-patch Force Breakdown table. When no valid
kinematic viscosity exists, the selected wall-shear or y+ field shows a named "unavailable" message
instead of disappearing. The Report Preview and the exported report include the attached
credibility record when one has been attached on S-06.

The History & Trust screen (S-06) owns a
`change_history::ChangeLog`, opened lazily (`HistoryTrust::open`, via
`StokesFoamApp::history_trust_opened`) the first time the tab is shown or a project is
(re)opened, from `<project_name>.history.jsonl`. The Populated state's `egui::Grid` lists every
entry (`#`, Field, Old → New, Time, a "Suppress this change" action); clicking it calls
`ChangeLog::suppress`, which either applies the suppression directly or returns a
`DependencyConflict` that opens a dependency-conflict `egui::Window` (mirroring the Mesh
Workspace's override-dialog focus-trap pattern — Escape closes it, "Cancel" gets the initial,
safe-default focus) naming the dependent change(s); "Resolve and Suppress" calls
`ChangeLog::resolve_and_suppress`. Both paths persist only the new entries they append
(`ChangeLog::persist_from`) — the log on disk is never rewritten.

Below the Change History region, the same screen (Epic KbcEj8T) renders two more regions inside one
vertical `ScrollArea`, so the Attach to Report control stays reachable at 1024x768. The Mesh
Convergence (GCI) Study region lists each study with its three cases, its status, and the chosen
refinement ratio and tolerance. "New Convergence Study…" opens a form dialog; closing it returns
focus to that button. A completed study shows the GCI, a Pass/Fail verdict against the stated
tolerance, the apparent order p, and the asymptotic-range ratio with its ±10 % band. The Credibility
Record card always lists four items (mesh convergence, iterative convergence, code-verification
basis, validation basis). Any item without evidence reads "Not Done", and each cited reference
shows its basis and tolerance. "Attach to Report" hands the record's report lines to
Post-Processing (S-05).

`crates/app/src/single_instance.rs` takes an OS-level single-instance lock (`single-instance`
crate). A second launch signals the first instance over a loopback TCP port and exits before
creating a window. The first instance's listener requests focus and un-minimizes the window.

`crates/app/src/widgets/error_banner.rs` is the shared named-problem-and-next-action error widget.

A command registry (UIX-32/33) is not yet built. The workflow bar is the only navigation surface.

---

## 7. Background Services

Autosave is a per-frame timer check (`maybe_autosave`, Epic l44GpCB), not a background thread.
Live residual "tailing" (Epic YptOlU9) is likewise not a background thread — `RunSession::poll`
drains whatever output the `Backend`'s own reader thread (inside `Wsl2Bridge`) has buffered,
called once per UI frame. Geometry import and mesh runs use background threads (§5). Beyond those,
`run_control::sweep::run_sweep`'s headless worker pool uses one thread per concurrency slot, each
blocking on its own case until it completes. `numerical-trust::study::run_study` uses one background
thread for its three-case GCI queue, polling the solver every 20 ms.

---

## 8. Packaging & Distribution

*(to be completed during implementation — Windows installer, code signing (VER-16), update
mechanism (VER-17/18))*

---

## 9. Security & Access

*(to be completed during implementation — no accounts; see CLAUDE.md Security Baseline for the
load-bearing reminders)*
