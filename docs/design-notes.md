# StokesFOAM — Design Decision Notes

> **Note:** Refreshed 2026-11-13 after Epic 5SBgt9C (Geometry Import & Preparation) completed, on
> top of Epic mVeMcNZ (Walking Skeleton). Decisions are
> drawn from the CLAUDE.md baseline, session handoffs, and the as-built source. Run
> `/peak-workflow:refresh-docs` after completing further epics to consolidate new decisions.

---

These notes capture design decisions and rationale that complement the Architecture Document.

---

## 1. Language Split: Rust Core, Narrow C++ Interop

**Decision:** The application and job-orchestration layers are Rust. OpenCASCADE and VTK are
wrapped behind a narrow C++ interface rather than used directly from the Rust layer. (The C++
interface is not yet present in the tree; it is built with the geometry and visualization epics.)

**Rationale:** `docs/implementation-plan.md` §2.1 (ARC-01, ARC-10) requires a single native
executable with no Python, .NET, Java, or Electron component, and a per-module CI build. Keeping
the C++ surface narrow limits the blast radius of the two heavyweight C++ geometry/visualization
libraries on build time, binary size, and memory safety.

## 2. Stub Backend Before Real Solver Integration

**Decision:** A stub OpenFOAM backend implementing the same interface as the real WSL2 bridge is
built in Phase 0, before most feature work.

**Rationale:** Lets integration and fault-injection tests run fast and without WSL2/OpenFOAM
installed, and de-risks the WSL2 bridge contract early (`docs/implementation-plan.md` §7.2 risk
register: "Reading the solver files while the solver writes them gives partial data").

## 3. No Web Rendering Layer

**Decision:** The UI is a native Rust GUI with its own GPU viewport, not an Electron/web-based
shell. No shadcn/Tailwind design system applies; a native theme-token system is chosen in Phase 1.

**Rationale:** ARC-01 explicitly excludes Electron from the dependency scan, driven by install
size and cold-start requirements (ARC-02, ARC-03) that a Chromium-based shell would jeopardize.

## 4. Offline-First, No Telemetry

**Decision:** The full workflow (import → mesh → solve → plot) must complete with the network
off, and the application sends no project data externally without an explicit user action.

**Rationale:** INT-22, INT-23, and VER-22 require this for locked-down engineering environments;
it also keeps proprietary CAD/CFD data on the user's machine by default.

## 5. UI Toolkit: egui/eframe, not a Component Library

**Decision:** The GPU viewport uses `wgpu` (planned; not yet wired into the app); the UI is built
with `egui` + `eframe` 0.28.1, `egui_dock` 0.13.0 for docking, `muda` 0.13.5 for the native
Windows menu bar, and `rfd` 0.14.1 for native file dialogs. Theme tokens live in one file
(`crates/app/src/theme.rs`), not per-widget literals.

**Rationale:** Immediate-mode `egui` pairs directly with `wgpu` with no intermediate retained
widget tree, keeping the dependency surface small and native (decision 3 above). `muda` and `rfd`
exist specifically because `egui` alone has no real OS menu bar or native file dialog — both are
required by the UX Baseline's Desktop conventions (TOR-01-pjmjYL8, TOR-01-3pa5mhK).

## 6. Shared Native Target: The Geometry Workspace Pattern

**Decision:** Each screen separates a plain state struct (validation, state transitions,
progress thresholds) from its `egui` rendering. The `render_*` methods on the state struct are
called both by the application shell (`gui.rs`) and by the integration tests, so tests drive the
production code path rather than a stand-in.

**Rationale:** Keeps UX-contract logic unit-testable without a windowing system. The walking
skeleton's first verification failed 14 TORs whose tests mirrored expected behavior instead of
exercising it; the shared `render_*` path is the fix that made the tests meaningful
(`crates/app/src/screens/geometry_workspace.rs`, `crates/app/tests/geometry_workspace.rs`).

## 7. Theme Contrast Is Checked Against What Is Rendered

**Decision:** Theme tokens are chosen so that the control boundary (`line`) and accent clear
WCAG's 3:1 non-text minimum against the panel background (`fill`), not the window background
(`paper`). `egui_visuals()` applies `line` and `accent` to the real widget strokes, and the
contrast test reads those applied strokes.

**Rationale:** Panels render against `fill`. Checking the raw token values against `paper` passed
while the rendered controls did not meet the minimum. The palette was darkened (light theme) and
lightened (dark theme) to pass (`crates/app/src/theme.rs`, `test_rendered_visuals_carry_contrast`).
Body text is checked against 4.5:1 under the same rule (TOR-01-BFxMmJO).

## 8. Single Instance by Focus Signal, Not by Second Window

**Decision:** An OS-level single-instance lock identifies the first instance. A second launch
connects to a loopback TCP listener on `127.0.0.1` owned by the first instance, then exits before
creating a window. The first instance requests focus and un-minimizes its window on receipt.

**Rationale:** TOR-01-mT5p854 requires a second launch to restore the existing window rather than
start a second instance. The second process exits before it creates a window
(`crates/app/src/single_instance.rs`, `crates/app/src/gui.rs`).

## 9. Window State Persistence With Visible-Display Clamp

**Decision:** Window size, position, and maximized state are read from the live viewport each
frame and persisted through `eframe` storage (key `stokesfoam-window-state`). On restore, a
position that falls outside every connected display is moved onto the primary display.

**Rationale:** TOR-01-vMMxqON. Persisting placeholder values would restore the wrong window
geometry; the clamp keeps a saved position from opening off-screen after a display change
(`crates/app/src/gui.rs`: `save`, `clamp_to_visible_display`).

## 10. Backend Interface: Separate Arguments, Named Errors

**Decision:** The `Backend` trait takes distribution, program, and arguments as separate values.
The real bridge calls `.arg()` for each argument. Failures are typed (`BackendError::Unreachable`
carrying the distribution name, `ProcessError`), and the stub has a forced-unreachable mode for
error-path tests.

**Rationale:** The CLAUDE.md Security Baseline forbids building shell strings from user input, so
case paths cannot be injected into `wsl.exe` arguments. A named error lets screens show the
distribution the user must fix, per the error-message standard (`crates/wsl2-bridge/src/lib.rs`,
`crates/stub-backend/src/lib.rs`).

## 11. Test Fault Injection Compiled Out of Release Builds

**Decision:** Fault and latency switches (`STOKESFOAM_TEST_FAULT`, `STOKESFOAM_TEST_LATENCY_MS`)
are read only in debug builds. `TestSwitches::from_env()` always returns the all-disabled default
in release.

**Rationale:** A packaged install must never be driven by test switches
(`crates/app/src/test_support.rs`).

## 12. Plain-Text, Level-First Logging

**Decision:** Logs go to stderr as plain text with ANSI disabled. Each line begins with the level
name (`DEBUG`, `INFO`, `WARN`, `ERROR`), followed by the message.

**Rationale:** Tool Hygiene logging convention (CLAUDE.md) requires human-readable plain text, and
level-first lines are greppable and parse cleanly in automation. The first version used a
timestamp-first colorized line and was changed during rework (`crates/app/src/logging.rs`,
`LevelFirstFormat`; TOR-01-p7EFKC0).

## 13. Native Menu Uses Standard Roles; Undo Is Temporary

**Decision:** Edit menu items (Undo, Redo, Cut, Copy, Paste, Select All) use `muda`'s predefined
roles so the OS handles them. Ctrl+Z is handled by `egui`'s key handling against a minimal
in-memory demo undo stack, not the real change history.

**Rationale:** Predefined roles give standard behavior and accelerators for free (TOR-01-pjmjYL8,
TOR-01-i2wX5oD). The real undo must be backed by the change-history log so that undo survives
restarts and is auditable (PHY-35/36/38). That crate does not exist yet; the demo stack is a
placeholder until Epic notBBDU replaces it.

## 14. Layout Floor and Single Heading

**Decision:** The app enforces a 1024x768 minimum window size (`MIN_WINDOW_SIZE`). The workflow bar
wraps rather than clipping. Each screen has one `H1` whose text matches the window title. The
brand mark in the workflow bar is plain text, not a heading.

**Rationale:** UX Baseline layout floor and navigation requirements (TOR-01-4yTl4vG,
TOR-01-x9cOO3y). A second heading-styled brand mark would create a second page H1.

## 15. Build Environment: Windows 11 SDK Required

**Decision:** Linking requires the Windows 11 SDK component `Microsoft.VisualStudio.Component.Windows11SDK.22621`
on the build machine. It was installed during the walking skeleton.

**Rationale:** Environment constraint discovered during the walking skeleton; recorded so a fresh
machine does not fail on first build.

## 16. Headless Run-Script Deferred to Run Control

**Decision:** `run-script --headless` is wired at the CLI level only. Its stdout discipline and
error-message wording are deferred to Epic YptOlU9 (Run Control & Monitoring).

**Rationale:** The two TORs that name this command (TOR-01-wCJb3Tc, TOR-01-3Vko3rn) were written
against a command that does not exist until the Run Control epic. Waived by the owner on
2026-11-12 with that successor recorded in the tracing sidecar. See Known Issues below.

## 17. STL Import, Watertight Check, and Repair Implemented Natively in Rust

**Decision:** `crates/geometry/` is a pure-Rust lib crate (no FFI) implementing STL parsing
(ASCII and binary, with vertex welding and bounded allocation), an open-edge-loop watertight check
using an O(E) ordered boundary walk, and fan-triangulation repair. No `cpp/` directory exists yet;
the OpenCASCADE/VTK interop layer is added with the epics that need it.

**Rationale:** STL is a plain triangle-soup format with no need for a B-rep kernel.
OpenCASCADE's real job — STEP import (GEO-02/03) — is Phase 8a, far outside Epic 5SBgt9C's
anchors. Pulling in the C++ interop layer for a format that needs none of it would be a
shortcut-shaped risk, not a saving (`crates/geometry/src/stl.rs`, `watertight.rs`, `repair.rs`).

## 18. Import Filter Lists STEP, but Only STL Is Parsed

**Decision:** The native "Import Geometry…" file dialog filter is `("Geometry", ["stl", "step",
"stp"])`, matching TOR-01-3pa5mhK. Only STL is parsed. A `.step` or `.stp` file (or any other
extension) is rejected with the named error "Could not import this file: unsupported format. Choose
an STL or STEP file." and a Retry action that reopens the import dialog.

**Rationale:** The filter follows the requirement's wording, so the dialog matches the spec. The
rejection message is the TOR-01-C1IHBpC wording, and `ErrorBanner` carries the Retry action label
so the user has a next step. This leaves a known mismatch: the message promises STEP support that
does not exist until Phase 8a (see Known Issues). The filter is in `crates/app/src/gui.rs`
(`geometry_import_filter`).

## 19. Patch Face Selection: Context Menu and Box-Select on a Top-Down Preview

**Decision:** A face group is named as a patch from the right-click context menu (TOR-01-38BVSPM).
A rectangle drag on the 2D top-down (XY) mesh preview names many faces as one patch in a single
action (TOR-01-HVR247g). Faces are selected by their projected centroid, using
`geometry::patch::faces_in_box`. Shift-click on a contiguous index range is not used.

**Rationale:** The earlier index-range stand-in selected faces by list order rather than by
position, so "box-select" did not mean a spatial region. A spatial box-select works on the 2D
preview now and carries over to a 3D viewport later, where only the picking input changes. True
mouse-ray picking against a 3D viewport is still unscoped and has no TOR in this epic
(`crates/app/src/screens/geometry_workspace.rs`, `crates/geometry/src/patch.rs`).

## 20. Domain "Chord" Approximated as Bounding-Box X-Extent, in Project Units

**Decision:** `DomainBox::dimensions(chord)` multiplies the chord length by the upstream and
downstream chord counts. The chord is the imported mesh's bounding-box X-extent. Entered lengths are
interpreted in the project's unit through `Units::to_meters` (mm, m, or in) and converted by
`GeometryWorkspace::domain_dimensions_meters`. No unit is assumed before a project exists.

**Rationale:** TOR-01-Mni3Uff requires sizing the domain in "chords," but a raw STL carries no
chord-line definition, so the bounding-box X-extent is a disclosed stand-in until a per-airfoil
chord definition is required by a future TOR. Interpreting lengths in the project unit prevents a
silent scale error between the entered value and the OpenFOAM case in meters
(`crates/geometry/src/domain.rs`, `crates/app/src/project.rs`).

## 21. Project File Is a Plain Write With Validated Names, Not Yet Atomic or Autosaved

**Decision:** `project::create()` writes `<name>.stokesfoam.json` directly with `serde_json`. Before
writing, `project::name_problem` rejects an empty name, path separators and other reserved characters,
control characters, and a trailing period, and the New Project dialog shows the problem next to the
name field. There is no atomic
write, autosave, or crash recovery yet.

**Rationale:** The project name becomes part of a file path, so an unchecked name allows path
traversal (CLAUDE.md Security Baseline). TOR-01-SSU1p1F requires a project file with the chosen name
after "Create." The atomic-write, autosave, and crash-recovery machinery is Epic l44GpCB's
(Reliability, Not Started) and will wrap this file format later
(`crates/app/src/project.rs`).

## 22. Geometry Import Runs on a Background Thread

**Decision:** `GeometryWorkspace::begin_import` starts the STL parse on a background thread.
`poll_import` is called each frame and moves the screen to the populated or error state, and
`cancel_import` stops a long import. `import_from_path` is a blocking wrapper for headless use and
tests.

**Rationale:** A large STL parse on the UI thread would freeze the window, which breaks the
responsiveness budget (frame time under 50 ms during import). Running the parse off-thread makes
the Loading state (TOR-01-1Dpr8YH, progress shown within 1 s, cancel after 10 s) real rather than
cosmetic. The walking skeleton's Loading state had no real work behind it
(`crates/app/src/screens/geometry_workspace.rs`).

---

## Known Issues and Deferred Work

- **Headless run-script unmet (TOR-01-wCJb3Tc, TOR-01-3Vko3rn):** `run-script` writes no results
  to stdout and prints "not yet implemented" with exit 1. The error text reads "sweep file ... was
  not read" rather than the "not found" wording. Both are owned by Epic YptOlU9.
- **STEP message promises unsupported format (TOR-01-C1IHBpC):** the mandated text tells users to
  choose an STL or STEP file, and the dialog offers `.step`/`.stp`, but STEP parsing is Phase 8a.
  A STEP file is rejected with that message. Settle the wording with
  `/peak-workflow:capture-requirements TOR-01-C1IHBpC`.
- **Repair assumes planar or convex holes:** fan triangulation does not orient the new triangles'
  winding, so non-planar or concave holes may close with inconsistent normals.
- **Box-select is 2D only:** the box-select runs on the top-down (XY) preview and moves to the 3D
  viewport once mesh rendering exists there.
- **Undo is a demo stack:** Ctrl+Z works against an in-memory stack, not `crates/change-history`
  (Epic notBBDU).
- **Backend streaming not defined:** the `Backend` trait has no output-streaming method yet; the
  trait doc comment refers to `poll_output`, which will be added when the first epic needs it.
- **Planned dependencies not yet present:** `rayon`, `wgpu` as a direct dependency, and the C++
  OpenCASCADE/VTK interface are declared in the stack but absent from the tree.
