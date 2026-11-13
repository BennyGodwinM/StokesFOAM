## What Was Built

The Rust workspace (`crates/app`, `crates/wsl2-bridge`, `crates/stub-backend`), a working
`stokesfoam` binary with `--version`/`--help`/exit codes and a `run-script --headless` CLI entry
point, a native-Windows GUI (`egui`/`eframe`/`wgpu`, `egui_dock` docking layout, `muda` native
menu bar, `rfd` native file dialogs), a theme-token system with WCAG-passing contrast in both
themes, and the Geometry Workspace (S-01) reference screen proving every baseline UX and
Tool Hygiene requirement. GitHub Actions CI builds, tests, clippies, and fmt-checks on every
push/PR.

## Deferrals

Count: 2

| TOR ID | Unmet | Why | Decision | Successor epic | By | Date |
|--------|-------|-----|----------|-----------------|-----|------|
| TOR-01-wCJb3Tc | Given names `run-script sweep.toml --headless`, which does not exist in this epic | Scoping slip at requirements capture — Tool Hygiene stdout/stderr example should have used `--version`/`--help`; the headless run-script command is Epic YptOlU9's | Defer | YptOlU9 | BennyGodwinM | 2026-11-12 |
| TOR-01-3Vko3rn | Given names `run-script missing.toml --headless`, which does not exist in this epic | Same as above | Defer | YptOlU9 | BennyGodwinM | 2026-11-12 |

## Key Files

- `Cargo.toml`, `crates/app/Cargo.toml`, `crates/wsl2-bridge/Cargo.toml`, `crates/stub-backend/Cargo.toml` — workspace and crate manifests
- `.gitignore`, `.github/workflows/ci.yml` — hygiene and CI
- `crates/app/src/main.rs`, `lib.rs`, `cli.rs`, `logging.rs`, `gui.rs`, `theme.rs`, `single_instance.rs`, `test_support.rs` — application core
- `crates/app/src/screens/geometry_workspace.rs` — reference screen state/logic
- `crates/app/src/widgets/error_banner.rs` — named-problem-and-next-action error widget
- `crates/wsl2-bridge/src/lib.rs`, `crates/stub-backend/src/lib.rs` — shared `Backend` trait and its stub implementation
- `crates/app/tests/cli.rs`, `crates/app/tests/geometry_workspace.rs` — integration tests
- `CLAUDE.md`, `docs/architecture.md`, `docs/design-notes.md` — TBD values resolved, decisions recorded
- `docs/implementation-plan/phase-2-first-solve/epic-YptOlU9-run-control.md`, `docs/implementation-plan/status/epic-YptOlU9.md` — received the two deferred anchors

## Spec Deviations

None — every implemented TOR matches its Given/When/Then as written. (The two deferred TORs are
not deviations; they are unmet-as-written and recorded above.)

## Key Decisions

- GPU viewport: `wgpu` (Vulkan/DX12). UI toolkit: `egui` + `eframe`, `egui_dock` for docking,
  `muda` for the native Windows menu bar, `rfd` for native file dialogs. CI: GitHub Actions.
  All three resolve the `TBD` lines `/peak-workflow:setup` left in `CLAUDE.md`.
- Theme tokens (`crates/app/src/theme.rs`) use a graphite/instrument-blue palette tuned so both
  the line/boundary color and the accent clear WCAG's 3:1 non-text contrast minimum against
  each theme's background — the originally sketched colors from the Design pass needed
  darkening/lightening to actually pass (see the code comments there).
- The native menu's Undo/Redo roles are OS-predefined items; the actual Ctrl+Z-performs-undo
  behavior (TOR-01-i2wX5oD) is wired through `egui`'s own key handling with a minimal in-memory
  demo undo stack, not through the real `crates/change-history` crate (Epic notBBDU builds that).
- Environment note for future sessions: this machine needed the Windows 11 SDK installed
  (`Microsoft.VisualStudio.Component.Windows11SDK.22621`) before anything could link — done
  during this epic, with the user's approval, via an elevated VS Installer modify.
- Design skills used: `frontend-design:frontend-design` (visual-design guidance for the app
  shell, theme tokens, and reference screen — no shadcn/component library, per the UX Baseline's
  "no web rendering layer" declaration).

## TOR Coverage (self-assessment)

| TOR ID | Verdict | Test | Impl |
|---|---|---|---|
| TOR-01-uC0G9EH | PASS | gui.rs::tests::test_about_dialog_shows_version | gui.rs (about_dialog_version_text, About window) |
| TOR-01-SXtfmvw | PASS | tests/cli.rs::test_version_flag | cli.rs (parse) |
| TOR-01-L7NStxy | PASS | tests/cli.rs::test_startup_log_line | logging.rs (init) |
| TOR-01-p7EFKC0 | PASS | tests/cli.rs::test_log_levels | logging.rs (init) |
| TOR-01-WdZJz4m | PASS | tests/cli.rs::test_invalid_flag_exit_code | cli.rs (parse) |
| TOR-01-wCJb3Tc | FAIL (deferred) | — | — |
| TOR-01-zunCHHB | PASS | widgets/error_banner.rs::tests::test_named_error_and_next_action | widgets/error_banner.rs, gui.rs (Simulate WSL2 error) |
| TOR-01-3Vko3rn | FAIL (deferred) | — | — |
| TOR-01-5d8QhcF | PASS | screens/geometry_workspace.rs::tests::test_four_states, tests/geometry_workspace.rs::test_four_states | screens/geometry_workspace.rs |
| TOR-01-21o2j3S | PASS | tests/geometry_workspace.rs::test_keyboard_focus_and_dialog_trap | gui.rs (New Project Window) |
| TOR-01-KWk35x0 | PASS | screens/geometry_workspace.rs::tests::test_form_validation_and_focus | screens/geometry_workspace.rs (validate_new_project_name) |
| TOR-01-lC7e5HY | PASS | screens/geometry_workspace.rs::tests::test_destructive_confirm_escape_cancels | gui.rs (Recover Project? window) |
| TOR-01-1Dpr8YH | PASS | screens/geometry_workspace.rs::tests::test_progress_indicator_and_cancel | screens/geometry_workspace.rs (progress_visibility) |
| TOR-01-4yTl4vG | PASS | screens/geometry_workspace.rs::tests::test_minimum_window_size_enforced, tests/geometry_workspace.rs::test_minimum_window_size_enforced | gui.rs (NativeOptions min_inner_size) |
| TOR-01-BFxMmJO | PASS | theme.rs::tests::test_contrast_ratios | theme.rs |
| TOR-01-xluKxx4 | PASS | gui.rs::tests::test_animations_disabled_when_os_prefers_reduced_motion | gui.rs (detect_reduced_motion, update) |
| TOR-01-x9cOO3y | PASS | gui.rs::tests::test_window_title_and_heading | gui.rs (window_title_for_tab, send_viewport_cmd) |
| TOR-01-pjmjYL8 | PASS | gui.rs::tests::test_standard_menus_and_roles | gui.rs (build_native_menu) |
| TOR-01-i2wX5oD | PASS | gui.rs::tests::test_menu_items_display_accelerators, test_accelerator_performs_undo | gui.rs (build_native_menu, update's Ctrl+Z handler) |
| TOR-01-vMMxqON | PASS | gui.rs::tests::test_restores_size_position_clamped | gui.rs (PersistedState, save/new) |
| TOR-01-mT5p854 | PASS | single_instance.rs::tests::test_second_acquire_is_not_first | single_instance.rs, gui.rs (acquire) |
| TOR-01-3pa5mhK | PASS | gui.rs::tests::test_import_opens_native_filtered_dialog | gui.rs (geometry_import_filter, rfd::FileDialog) |

## Verification Results (self-assessment)

- **Build:** PASS — `cargo build --workspace`
- **Lint:** PASS — `cargo clippy --workspace --all-targets -- -D warnings`
- **Format:** PASS — `cargo fmt --all --check`
- **Tests:** PASS — `cargo test --workspace` (30/30 passed across all crates)
- **Run the tool:** PASS — `cargo run -- --version` → `stokesfoam v0.1.0`, exit 0
- **Manual GUI smoke test:** PASS — launched `stokesfoam.exe`, process stayed alive and
  responsive for the observation window, no crash
- **TOR-ID traceability grep (`crates/`):** PASS — every one of the 22 anchors found
- **stub/todo/placeholder marker scan:** PASS — every hit is an intentional reference to the
  designed `stub-backend` crate or the already-recorded deferral, none unrecorded
- **Walking-skeleton TBD scan of CLAUDE.md:** PASS — no `TBD`/`unconfirmed`/`Not decided yet` lines remain
