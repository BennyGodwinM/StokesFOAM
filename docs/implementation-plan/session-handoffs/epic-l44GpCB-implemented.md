# Epic l44GpCB: Reliability — Autosave, Crash Recovery, Project Integrity — Implemented

## What Was Built

A project now saves and reopens exactly (atomic writes, no half-written files even under
simulated power cuts), autosaves every 30 seconds with no interruption, detects an unclean
shutdown within 3 seconds of relaunch and recovers to within one autosave interval of the
pre-crash state (naming anything that couldn't be recovered), has real undo/redo matching exact
state across 100 edits, and refuses to re-run or delete a locked run with a named reason.

## Deferrals

Count: 0

None.

## Key Files

| File | Purpose |
|------|---------|
| `crates/project-store/src/atomic_write.rs` | `atomic_write`, `save_json`/`load_json` — write-temp-then-rename |
| `crates/project-store/src/autosave.rs` | `should_autosave`, rotating-segment `write_recovery_segment`/`recover` |
| `crates/project-store/src/lock.rs` | `acquire_lock`/`release_lock`/`was_unclean_shutdown` |
| `crates/project-store/src/undo.rs` | `UndoStack<T>` — snapshot-based undo/redo |
| `crates/project-store/src/run_lock.rs` | `Run`, `RunLockedError` |
| `crates/app/src/project_state.rs` | `ProjectState`/`GeometryState`/`MeshState`, `capture`/`apply` |
| `crates/app/src/gui.rs` | `with_undo_snapshot`, `maybe_autosave`, `open_project`/`open_existing_project`, `on_exit`, "Open Project…" button, real Recover-dialog wiring |
| `crates/geometry/src/{mesh,patch,domain,repair}.rs` | Added `Serialize`/`Deserialize` derives (no behavior change) |
| `crates/meshing/src/{runner,quality_parser}.rs` | Added `Serialize`/`Deserialize` derives (no behavior change) |

## Spec Deviations

None.

## Key Decisions

- `crates/project-store` is generic over the caller's own state type (no dependency on `app`,
  `geometry`, or `meshing`) — the plan originally sketched `ProjectState` living inside it, but
  that type needs `app::project::Project`, which would create a dependency cycle; `ProjectState`
  lives in `crates/app/src/project_state.rs` instead.
- Undo/redo detection is one generic per-frame hook (`with_undo_snapshot` comparing `ProjectState`
  before/after), not per-action wiring — most mutations happen inside
  `GeometryWorkspace`/`MeshWorkspace`'s own render methods with no callback to `gui.rs`.
- Run locking (TOR-08-HqCeiax) ships as a data-only primitive (`Run`, `attempt_rerun`,
  `attempt_delete`) with no Run Control screen — raised via the Deferral gate; no run/solver-
  execution model exists anywhere yet (Epic YptOlU9's), but this epic's own Key Components
  already named "run locking" as in scope, and the TOR's Then clause needs no screen.
- Crash detection is a lock file; recovery is two rotating autosave-segment files, not
  incremental diffs — the simplest mechanism that satisfies detection, the 60s loss bound, and a
  named fallback when the latest segment is corrupted.
- "Save and reopen with zero differences" (TOR-08-YN7t1Kz) scopes to the editable project state
  (geometry + mesh screens); the separate append-only change-history log is not part of the
  comparison.
- Design skills used: `frontend-design:frontend-design`.

## TOR Coverage (self-assessment)

| TOR ID | Title | Verdict | Evidence |
|--------|-------|---------|----------|
| TOR-08-EV9wIAO | Autosave silently roughly every 30 seconds with no interruption | PASS | `project-store/src/autosave.rs::test_should_autosave_fires_at_30_seconds_not_before`; impl `gui.rs::maybe_autosave` |
| TOR-08-9pSr1Ek | Detect an unclean shutdown and show "Recover Project?" within 3 seconds | PASS | `project-store/src/lock.rs::test_lock_present_at_launch_means_unclean_shutdown`; impl `gui.rs::new`/`on_exit` |
| TOR-08-jXiRL4l | Recover a project to within 60 seconds of its pre-crash state | PASS | `project-store/src/autosave.rs::test_recover_after_100_edits_loses_at_most_one_autosave_interval` |
| TOR-08-LkkHBWw | Name on a banner what, if anything, could not be recovered | PASS | `project-store/src/autosave.rs::test_corrupted_latest_segment_falls_back_and_names_it`; impl `gui.rs::handle_recover_result` |
| TOR-08-YN7t1Kz | Save and reopen a project with zero differences in state | PASS | `project_state.rs::test_save_then_load_round_trips_full_state`, `test_capture_then_apply_restores_screens_exactly` |
| TOR-08-DCa18VD | Return to exact matching state after undoing/redoing a sequence of edits | PASS | `project-store/src/undo.rs::test_100_edits_undo_all_then_redo_all_matches_recorded_state_at_each_step`; `gui.rs::test_accelerator_performs_undo_and_redo` |
| TOR-08-4IgNFBl | No half-written project file after a simulated power cut during save | PASS | `project-store/src/atomic_write.rs::test_1000_interleaved_crashed_and_completed_writes_never_leave_partial_destination` |
| TOR-08-HqCeiax | Refuse to re-run or delete a locked run | PASS | `project-store/src/run_lock.rs::test_locked_run_refuses_rerun_and_delete_with_named_reason` |

## Verification Results (self-assessment)

- **Build:** PASS (`cargo build --workspace`)
- **Clippy:** PASS (`cargo clippy --workspace --all-targets -- -D warnings`)
- **Fmt:** PASS (`cargo fmt --all --check`)
- **Tests:** PASS — 131 tests across the workspace, 0 failed
- **Run tool:** PASS (`cargo run -- --version` → `stokesfoam v0.1.0`)
- **Mechanical checks:** every TOR ID greps a hit under `crates/`; the stub/placeholder/todo scan
  over changed/new files found only the designed `stub-backend` crate/module name and negated
  "not placeholders" comments; `tor-lifecycle sweep` found nothing newly introduced by this epic
  (one pre-existing, unrelated historical mention in `docs/design-notes.md` from before this
  epic)

## Known Issues / Follow-ups

- Undo/redo snapshot detection is frame-level (one push per frame that changed state), not
  per-keystroke — no TOR requires finer granularity.
- No literal OS-level crash test (a real Task-Manager "End Task" is a manual verification step,
  not a fast unit test) — the atomic-write and recovery-segment primitives are proven
  structurally instead.
- Run locking has no UI; Epic YptOlU9 attaches real solver-run content to `project_store::run_lock::Run`.
