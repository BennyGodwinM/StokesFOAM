# Changelog

All notable changes to this project are documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project adheres to [Semantic Versioning](https://semver.org/). Pre-1.0 releases are
GitHub pre-releases; the version plan and the release checklist are in
[docs/release-process.md](docs/release-process.md).

Every pull request to `develop` adds its entry under `[Unreleased]`, or carries the
`changelog: skip` label (docs/CI-only changes).

---

## [Unreleased]

### Added
### Changed
### Fixed
### Security

---

## [0.1.0] — UNDER DEVELOPMENT

First release: the walking skeleton (Phase 0/1) and the first run pipeline (Phase 2), from
STL import to a meshed, solved and post-processed OpenFOAM case, driven through WSL2 on
OpenFOAM v2406 and OpenFOAM 11. It also contains the Phase 3 epics that merged before this
release (reliability, change history, numerical trust); Phase 3 completes in 0.2.0.

### Added

**Application and command line**
- `stokesfoam` binary with `--version` (`stokesfoam v0.1.0`), `--help` and the exit-code
  convention (0 success, 1 operational failure, 2 invalid invocation); native Windows GUI on
  `egui`/`eframe` with a `wgpu` viewport, `egui_dock` docking layout, `muda` native menu bar,
  `rfd` native file dialogs, and a theme-token system with WCAG-passing contrast in dark and
  light themes (Epic mVeMcNZ, [#10](https://github.com/BennyGodwinM/StokesFOAM/pull/10),
  [#1](https://github.com/BennyGodwinM/StokesFOAM/issues/1)).
- Headless `run-script --headless <sweep.toml>`: one case variant per `[[combinations]]` row,
  run under a concurrency limit, results on stdout, diagnostics on stderr
  ([#16](https://github.com/BennyGodwinM/StokesFOAM/pull/16),
  [#33](https://github.com/BennyGodwinM/StokesFOAM/pull/33)).
- Headless `--openfoam <distribution>:<version>` installation choice and headless meshing of
  cases that have a `blockMeshDict` but no mesh
  ([#90](https://github.com/BennyGodwinM/StokesFOAM/pull/90)).
- Headless sweep `case_timeout_minutes` and clean Ctrl+C: a hung case is stopped and the
  results so far are still printed ([#140](https://github.com/BennyGodwinM/StokesFOAM/pull/140),
  [#92](https://github.com/BennyGodwinM/StokesFOAM/issues/92)).
- Single-instance: a second launch focuses the running window
  ([#10](https://github.com/BennyGodwinM/StokesFOAM/pull/10)).
- Window size, position, maximized state and last project persist in
  `%APPDATA%\StokesFOAM\app-state.json` ([#64](https://github.com/BennyGodwinM/StokesFOAM/pull/64),
  [#46](https://github.com/BennyGodwinM/StokesFOAM/issues/46)); the docking layout is restored on
  relaunch ([#168](https://github.com/BennyGodwinM/StokesFOAM/pull/168),
  [#124](https://github.com/BennyGodwinM/StokesFOAM/issues/124)).
- About dialog shows the OpenFOAM GPL v3-or-later notice and the OpenFOAM trademark attribution
  ([#157](https://github.com/BennyGodwinM/StokesFOAM/pull/157),
  [#165](https://github.com/BennyGodwinM/StokesFOAM/pull/165),
  [#52](https://github.com/BennyGodwinM/StokesFOAM/issues/52),
  [#161](https://github.com/BennyGodwinM/StokesFOAM/issues/161)).
- Settings > OpenFOAM (S-07): detects WSL2 distributions and OpenFOAM v2406 / 11 installations,
  Browse… for others, and uses the chosen installation for meshing, runs and studies; Mesh/Run
  are refused with an "Open Settings" action when none is usable
  ([#78](https://github.com/BennyGodwinM/StokesFOAM/pull/78),
  [#99](https://github.com/BennyGodwinM/StokesFOAM/pull/99),
  [#48](https://github.com/BennyGodwinM/StokesFOAM/issues/48)).
- Settings > General (S-08): theme (dark / light / follow system), default unit for new
  projects, autosave interval ([#162](https://github.com/BennyGodwinM/StokesFOAM/pull/162),
  [#73](https://github.com/BennyGodwinM/StokesFOAM/issues/73)).

**Geometry (S-01)**
- STL import (ASCII and binary), project units, Repair, patch naming with box-select, domain box
  and refinement boxes (Epic 5SBgt9C, [#11](https://github.com/BennyGodwinM/StokesFOAM/pull/11),
  [#2](https://github.com/BennyGodwinM/StokesFOAM/issues/2)).
- Wrap Surface (watertight voxel wrap with reported deviation) and a material-point editor
  (Epic cWg5k62, [#24](https://github.com/BennyGodwinM/StokesFOAM/pull/24),
  [#35](https://github.com/BennyGodwinM/StokesFOAM/pull/35),
  [#19](https://github.com/BennyGodwinM/StokesFOAM/issues/19)).

**Meshing (S-02)**
- blockMesh → snappyHexMesh → checkMesh with progress and cancel, a mesh-quality table,
  failed-cell highlighting in the 3D viewport, suggested fixes, and a quality gate before Case
  Setup with a justified override (Epic REIorbV,
  [#12](https://github.com/BennyGodwinM/StokesFOAM/pull/12),
  [#27](https://github.com/BennyGodwinM/StokesFOAM/pull/27),
  [#3](https://github.com/BennyGodwinM/StokesFOAM/issues/3)).
- Parallel meshing on the project core count, y+ first-layer calculator, per-patch layer
  coverage, pre-mesh material-point check (Epic cWg5k62,
  [#24](https://github.com/BennyGodwinM/StokesFOAM/pull/24),
  [#35](https://github.com/BennyGodwinM/StokesFOAM/pull/35)).
- Mesh resolution panel: base cell size, per-surface levels, box/sphere/cylinder/surface
  refinement zones, geometry-derived defaults, and a "Named patches" check that fails on a
  0-face patch (Epic wrFr73e, [#86](https://github.com/BennyGodwinM/StokesFOAM/pull/86),
  [#188](https://github.com/BennyGodwinM/StokesFOAM/pull/188),
  [#55](https://github.com/BennyGodwinM/StokesFOAM/issues/55)).
- Distance refinement shells graded outward from the surface, with a cell-count limit check
  (Epic hjPfSiw, [#174](https://github.com/BennyGodwinM/StokesFOAM/pull/174),
  [#76](https://github.com/BennyGodwinM/StokesFOAM/issues/76)).

**Case setup (S-03)**
- Four-step Case Setup Wizard (patch roles, boundary conditions, numerics, review) writing a
  solver-ready steady incompressible RANS (`simpleFoam`) case (Epic OD4mavv,
  [#15](https://github.com/BennyGodwinM/StokesFOAM/pull/15),
  [#29](https://github.com/BennyGodwinM/StokesFOAM/pull/29),
  [#4](https://github.com/BennyGodwinM/StokesFOAM/issues/4)).
- Force and moment references: opt-in force monitoring with moment centre, freestream density,
  reference length/area and drag/lift directions, written in SI (Epic KkBQccl,
  [#96](https://github.com/BennyGodwinM/StokesFOAM/pull/96),
  [#189](https://github.com/BennyGodwinM/StokesFOAM/pull/189),
  [#39](https://github.com/BennyGodwinM/StokesFOAM/issues/39)).

**Run and monitoring (S-04)**
- Start/stop `simpleFoam`, live residual plot, convergence detection from `fvSolution`, named
  cause on an unexpected stop, shared run history with a per-run log (Epic YptOlU9,
  [#16](https://github.com/BennyGodwinM/StokesFOAM/pull/16),
  [#33](https://github.com/BennyGodwinM/StokesFOAM/pull/33),
  [#5](https://github.com/BennyGodwinM/StokesFOAM/issues/5)).
- Live Cl/Cd/Cm plot, monitored-quantity convergence criteria, and a core-count field driving
  decompose → parallel solve → reconstruct (Epic cWg5k62,
  [#24](https://github.com/BennyGodwinM/StokesFOAM/pull/24),
  [#35](https://github.com/BennyGodwinM/StokesFOAM/pull/35)).

**Post-processing (S-05)**
- Reads results straight from `constant/polyMesh` and the time directories, so cases solved
  outside the app read identically; cut planes with click-to-probe; text report export
  (Epic jNF7Dy7, [#17](https://github.com/BennyGodwinM/StokesFOAM/pull/17),
  [#34](https://github.com/BennyGodwinM/StokesFOAM/pull/34),
  [#6](https://github.com/BennyGodwinM/StokesFOAM/issues/6)).
- Derived fields (total pressure, vorticity, Q-criterion, wall shear stress, y+) and a per-patch
  Force Breakdown table (Epic QS1WSmb, [#23](https://github.com/BennyGodwinM/StokesFOAM/pull/23),
  [#36](https://github.com/BennyGodwinM/StokesFOAM/pull/36),
  [#20](https://github.com/BennyGodwinM/StokesFOAM/issues/20)).
- Moments about the Case Setup centre and an "Along the case axes" table (Drag, Lift, Pitching
  moment) ([#96](https://github.com/BennyGodwinM/StokesFOAM/pull/96)).

**Reliability, history and trust (Phase 3 epics already merged)**
- Crash-atomic project writes, background autosave with rotating recovery segments, crash
  detection with a Recover Project? prompt, Open Project, snapshot undo/redo (Epic l44GpCB,
  [#13](https://github.com/BennyGodwinM/StokesFOAM/pull/13),
  [#31](https://github.com/BennyGodwinM/StokesFOAM/pull/31),
  [#7](https://github.com/BennyGodwinM/StokesFOAM/issues/7)).
- Change history (S-06): append-only log of every edit with old/new value and timestamp,
  suppress-and-replay for Case Setup changes, dependency-conflict dialog (Epic notBBDU,
  [#22](https://github.com/BennyGodwinM/StokesFOAM/pull/22),
  [#32](https://github.com/BennyGodwinM/StokesFOAM/pull/32),
  [#8](https://github.com/BennyGodwinM/StokesFOAM/issues/8)).
- Numerical trust: three-mesh convergence study with GCI (Celik et al. 2008), asymptotic-range
  check, and a Credibility Record that can be attached to the report (Epic KbcEj8T,
  [#25](https://github.com/BennyGodwinM/StokesFOAM/pull/25),
  [#9](https://github.com/BennyGodwinM/StokesFOAM/issues/9)); 2D case support
  ([#119](https://github.com/BennyGodwinM/StokesFOAM/pull/119),
  [#41](https://github.com/BennyGodwinM/StokesFOAM/issues/41)).

**Tooling**
- GitHub Actions CI on `windows-latest`: fmt, clippy `-D warnings`, tests, cargo cache; docs-only
  changes and drafts are skipped ([#10](https://github.com/BennyGodwinM/StokesFOAM/pull/10),
  [#88](https://github.com/BennyGodwinM/StokesFOAM/pull/88)).
- Golden old-format project files and a schema guard so saved-format changes cannot break older
  projects ([#180](https://github.com/BennyGodwinM/StokesFOAM/pull/180),
  [#191](https://github.com/BennyGodwinM/StokesFOAM/pull/191),
  [#118](https://github.com/BennyGodwinM/StokesFOAM/issues/118),
  [#187](https://github.com/BennyGodwinM/StokesFOAM/issues/187)).

### Changed
- On 1 core, meshing runs serially instead of `mpirun -np 1 snappyHexMesh -parallel`
  ([#102](https://github.com/BennyGodwinM/StokesFOAM/pull/102),
  [#80](https://github.com/BennyGodwinM/StokesFOAM/issues/80)).
- A parallel solve reconstructs only the latest/new times (`reconstructPar -latestTime
  -newTimes`), and S-04 shows the reconstruct stage
  ([#109](https://github.com/BennyGodwinM/StokesFOAM/pull/109),
  [#84](https://github.com/BennyGodwinM/StokesFOAM/issues/84)).
- The headless sweep splits cores across concurrent cases instead of oversubscribing
  ([#129](https://github.com/BennyGodwinM/StokesFOAM/pull/129),
  [#93](https://github.com/BennyGodwinM/StokesFOAM/issues/93)).
- The Mesh Check gate ignores `checkMesh -allGeometry` advisory checks
  ([#111](https://github.com/BennyGodwinM/StokesFOAM/pull/111),
  [#81](https://github.com/BennyGodwinM/StokesFOAM/issues/81)).
- Wrap Surface makes one outer shell and reports both deviation directions
  ([#148](https://github.com/BennyGodwinM/StokesFOAM/pull/148),
  [#44](https://github.com/BennyGodwinM/StokesFOAM/issues/44)).
- The change history records geometry, patch, domain, refinement-box, material-point, mesh and
  core-count edits, not only Case Setup ([#128](https://github.com/BennyGodwinM/StokesFOAM/pull/128),
  [#49](https://github.com/BennyGodwinM/StokesFOAM/issues/49)).
- User-facing file errors name the file relative to the case (no full path) plus the next
  action ([#170](https://github.com/BennyGodwinM/StokesFOAM/pull/170),
  [#173](https://github.com/BennyGodwinM/StokesFOAM/pull/173),
  [#151](https://github.com/BennyGodwinM/StokesFOAM/issues/151)).
- The Log panel shows the last 500 log lines; requirement IDs no longer appear in UI text
  ([#120](https://github.com/BennyGodwinM/StokesFOAM/pull/120),
  [#154](https://github.com/BennyGodwinM/StokesFOAM/pull/154),
  [#53](https://github.com/BennyGodwinM/StokesFOAM/issues/53),
  [#125](https://github.com/BennyGodwinM/StokesFOAM/issues/125)).
- The numerical-trust study writes INFO/WARN/ERROR log lines
  ([#116](https://github.com/BennyGodwinM/StokesFOAM/pull/116),
  [#42](https://github.com/BennyGodwinM/StokesFOAM/issues/42)).
- Keyboard: disabled controls no longer end the Tab order, dock gutters are reachable, and focus
  lands on the open tab after a confirmed discard
  ([#182](https://github.com/BennyGodwinM/StokesFOAM/pull/182),
  [#184](https://github.com/BennyGodwinM/StokesFOAM/pull/184),
  [#177](https://github.com/BennyGodwinM/StokesFOAM/issues/177),
  [#183](https://github.com/BennyGodwinM/StokesFOAM/issues/183)).

### Fixed
- Meshing on real OpenFOAM: minimal `fvSchemes`/`fvSolution` are written so snappyHexMesh runs
  ([#56](https://github.com/BennyGodwinM/StokesFOAM/pull/56),
  [#54](https://github.com/BennyGodwinM/StokesFOAM/issues/54)).
- mm and inch projects write the OpenFOAM case in metres; pre-SI cases explain the Suggested Fix
  ([#59](https://github.com/BennyGodwinM/StokesFOAM/pull/59),
  [#150](https://github.com/BennyGodwinM/StokesFOAM/pull/150),
  [#38](https://github.com/BennyGodwinM/StokesFOAM/issues/38),
  [#62](https://github.com/BennyGodwinM/StokesFOAM/issues/62)).
- OpenFOAM 11 parallel mesh reaches the case root, and re-meshing works
  ([#86](https://github.com/BennyGodwinM/StokesFOAM/pull/86),
  [#103](https://github.com/BennyGodwinM/StokesFOAM/pull/103),
  [#95](https://github.com/BennyGodwinM/StokesFOAM/issues/95)).
- The first parallel solve after a parallel mesh decomposes cleanly; resume and re-run too
  ([#139](https://github.com/BennyGodwinM/StokesFOAM/pull/139),
  [#79](https://github.com/BennyGodwinM/StokesFOAM/issues/79)).
- Stop waits for the solver/mesher to exit before offering Resume; post-processing treats a
  partially reconstructed time as incomplete
  ([#169](https://github.com/BennyGodwinM/StokesFOAM/pull/169),
  [#101](https://github.com/BennyGodwinM/StokesFOAM/issues/101),
  [#134](https://github.com/BennyGodwinM/StokesFOAM/issues/134)).
- The headless sweep meshes blockMesh-only cases (e.g. pitzDaily) before solving
  ([#106](https://github.com/BennyGodwinM/StokesFOAM/pull/106),
  [#94](https://github.com/BennyGodwinM/StokesFOAM/issues/94)).
- Headless runs: absolute case paths for relative sweeps, named invalid options, named missing
  OpenFOAM ([#45](https://github.com/BennyGodwinM/StokesFOAM/pull/45)).
- Cm sign on OpenFOAM v2406 (pitch axis written as lift × drag), and the force readers match
  real v2406 and OpenFOAM 11 output ([#96](https://github.com/BennyGodwinM/StokesFOAM/pull/96),
  [#63](https://github.com/BennyGodwinM/StokesFOAM/issues/63),
  [#43](https://github.com/BennyGodwinM/StokesFOAM/issues/43)).
- Force monitoring off: safe `writePrecision` restore, orphaned `<patch>_forces` removed, and
  owner-marker/`$`/trailing-entry edge cases
  ([#105](https://github.com/BennyGodwinM/StokesFOAM/pull/105),
  [#127](https://github.com/BennyGodwinM/StokesFOAM/pull/127),
  [#97](https://github.com/BennyGodwinM/StokesFOAM/issues/97),
  [#108](https://github.com/BennyGodwinM/StokesFOAM/issues/108)).
- The Credibility Record's mesh-convergence item is tied to the selected run
  ([#107](https://github.com/BennyGodwinM/StokesFOAM/pull/107),
  [#40](https://github.com/BennyGodwinM/StokesFOAM/issues/40)).
- Binary-format meshes and fields: failed-cell highlighting and post-processing read them;
  compressed files get a named refusal ([#152](https://github.com/BennyGodwinM/StokesFOAM/pull/152),
  [#166](https://github.com/BennyGodwinM/StokesFOAM/pull/166),
  [#112](https://github.com/BennyGodwinM/StokesFOAM/issues/112),
  [#153](https://github.com/BennyGodwinM/StokesFOAM/issues/153)).
- Undo/Redo keeps case files on disk consistent, or refuses with a named reason
  ([#126](https://github.com/BennyGodwinM/StokesFOAM/pull/126),
  [#57](https://github.com/BennyGodwinM/StokesFOAM/issues/57)).
- New Project switches projects and never overwrites an existing one; a project switch keeps
  every project's files intact ([#147](https://github.com/BennyGodwinM/StokesFOAM/pull/147),
  [#172](https://github.com/BennyGodwinM/StokesFOAM/pull/172),
  [#138](https://github.com/BennyGodwinM/StokesFOAM/issues/138),
  [#149](https://github.com/BennyGodwinM/StokesFOAM/issues/149)).
- Projects saved before layer coverage was persisted load again
  ([#117](https://github.com/BennyGodwinM/StokesFOAM/pull/117)).
- Add Refinement Box encloses fluid around and behind the body; the Mesh Workspace refreshes
  moved or resized box bounds ([#131](https://github.com/BennyGodwinM/StokesFOAM/pull/131),
  [#132](https://github.com/BennyGodwinM/StokesFOAM/pull/132),
  [#83](https://github.com/BennyGodwinM/StokesFOAM/issues/83),
  [#100](https://github.com/BennyGodwinM/StokesFOAM/issues/100)).
- The Mesh/Run refusal banner clears as soon as an OpenFOAM installation is chosen
  ([#104](https://github.com/BennyGodwinM/StokesFOAM/pull/104),
  [#98](https://github.com/BennyGodwinM/StokesFOAM/issues/98)).
- Window: File > Quit exits cleanly; Close/Alt+F4 work while minimized; restore keeps the same
  apparent size across DPI scales; the client area is at least 1024×768 including the menu bar
  ([#60](https://github.com/BennyGodwinM/StokesFOAM/pull/60),
  [#67](https://github.com/BennyGodwinM/StokesFOAM/pull/67),
  [#68](https://github.com/BennyGodwinM/StokesFOAM/pull/68),
  [#71](https://github.com/BennyGodwinM/StokesFOAM/pull/71),
  [#50](https://github.com/BennyGodwinM/StokesFOAM/issues/50),
  [#66](https://github.com/BennyGodwinM/StokesFOAM/issues/66),
  [#65](https://github.com/BennyGodwinM/StokesFOAM/issues/65),
  [#70](https://github.com/BennyGodwinM/StokesFOAM/issues/70)).
- Selected items are readable: selection fill is a tint and text stays the accent colour
  ([#58](https://github.com/BennyGodwinM/StokesFOAM/pull/58),
  [#47](https://github.com/BennyGodwinM/StokesFOAM/issues/47)).
- Box-select near a dock edge no longer resizes the panels
  ([#171](https://github.com/BennyGodwinM/StokesFOAM/pull/171),
  [#123](https://github.com/BennyGodwinM/StokesFOAM/issues/123)).
- Flaky tests made deterministic (native menu, 2D study, background save, recover-prompt timing,
  wall-clock gates) ([#114](https://github.com/BennyGodwinM/StokesFOAM/pull/114),
  [#135](https://github.com/BennyGodwinM/StokesFOAM/pull/135),
  [#136](https://github.com/BennyGodwinM/StokesFOAM/pull/136),
  [#143](https://github.com/BennyGodwinM/StokesFOAM/pull/143),
  [#179](https://github.com/BennyGodwinM/StokesFOAM/pull/179),
  [#192](https://github.com/BennyGodwinM/StokesFOAM/pull/192),
  [#91](https://github.com/BennyGodwinM/StokesFOAM/issues/91),
  [#130](https://github.com/BennyGodwinM/StokesFOAM/issues/130),
  [#144](https://github.com/BennyGodwinM/StokesFOAM/issues/144),
  [#175](https://github.com/BennyGodwinM/StokesFOAM/issues/175)).

### Security
- Project files and autosave segments are validated (indices, finite floats, patch and project
  names) before they are applied, and patch names cannot inject OpenFOAM dictionary syntax
  ([#14](https://github.com/BennyGodwinM/StokesFOAM/pull/14)).
- A second launch only treats its own instance's acknowledgement as "focused", and a slow local
  client can no longer hold the single-instance listener
  ([#160](https://github.com/BennyGodwinM/StokesFOAM/pull/160),
  [#178](https://github.com/BennyGodwinM/StokesFOAM/pull/178),
  [#155](https://github.com/BennyGodwinM/StokesFOAM/issues/155),
  [#163](https://github.com/BennyGodwinM/StokesFOAM/issues/163)).
- The project lock is honoured across instances, and a failed history flush no longer leaks into
  the next project's log ([#172](https://github.com/BennyGodwinM/StokesFOAM/pull/172),
  [#149](https://github.com/BennyGodwinM/StokesFOAM/issues/149)).
- Error messages no longer show full local file paths
  ([#173](https://github.com/BennyGodwinM/StokesFOAM/pull/173),
  [#151](https://github.com/BennyGodwinM/StokesFOAM/issues/151)).

### Known limitations
- The binary is unsigned until the signed installer ships (VER-16, v1.0.0).
- STL only: the import dialog offers STEP, which is then refused
  ([#200](https://github.com/BennyGodwinM/StokesFOAM/issues/200)).
- One solver family: steady incompressible RANS (`simpleFoam`).
- The 3D viewport draws a flat outline, not a shaded model
  ([#121](https://github.com/BennyGodwinM/StokesFOAM/issues/121)).
- Roll back and suppress cover Case Setup changes only; geometry and mesh changes follow in
  0.2.0 ([#156](https://github.com/BennyGodwinM/StokesFOAM/issues/156)).
- On real WSL2, a monitored-quantity convergence stop ends through the 120 s kill instead of
  `stopAt writeNow` ([#89](https://github.com/BennyGodwinM/StokesFOAM/issues/89)); Stop can
  truncate the newest processor time so Resume fails
  ([#193](https://github.com/BennyGodwinM/StokesFOAM/issues/193)).
- After a parallel run, intermediate times exist only in `processor*`
  ([#110](https://github.com/BennyGodwinM/StokesFOAM/issues/110)).
- Repair's reported volume change for an open mesh depends on the coordinate origin
  ([#122](https://github.com/BennyGodwinM/StokesFOAM/issues/122)).
- Cm differs by about 5.6% between v2406 and OpenFOAM 11 on separately meshed cases
  ([#190](https://github.com/BennyGodwinM/StokesFOAM/issues/190)).
- No re-import or File > New/Save/Import in the Geometry Workspace
  ([#51](https://github.com/BennyGodwinM/StokesFOAM/issues/51)); Edit > Undo/Redo show no
  accelerator and Ctrl+Y does not redo ([#199](https://github.com/BennyGodwinM/StokesFOAM/issues/199)).
- Undo vs hand-edited case files and atomic restore follow-ups
  ([#141](https://github.com/BennyGodwinM/StokesFOAM/issues/141)).
- The §7.1 reference cases have not yet been run as a release gate against the real WSL2
  backend ([#37](https://github.com/BennyGodwinM/StokesFOAM/issues/37)), and owner on-screen
  checks are pending ([#167](https://github.com/BennyGodwinM/StokesFOAM/issues/167)).

---

[Unreleased]: https://github.com/BennyGodwinM/StokesFOAM/compare/v0.1.0...develop
[0.1.0]: https://github.com/BennyGodwinM/StokesFOAM/releases/tag/v0.1.0
