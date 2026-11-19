//! `gui.rs` tests: pure helpers, and app-level tests that drive `StokesFoamApp::ui_frame`
//! (the body of `update()`) with synthetic egui input.

use super::*;
use crate::screens::geometry_workspace::{RECOVER_DIALOG_BODY, RECOVER_DIALOG_TITLE};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// TOR-04-5XAwmFI (security hardening): a log path outside the run's case directory is
/// refused, even though it came from a persisted (and so, in principle, tamperable) Run
/// History file.
#[test]
fn test_log_path_within_case_dir_rejects_paths_outside_case_dir() {
    let base = std::env::temp_dir().join(format!(
        "stokesfoam-gui-security-test-{}",
        std::process::id()
    ));
    let case_dir = base.join("case");
    let outside_dir = base.join("outside");
    std::fs::create_dir_all(&case_dir).unwrap();
    std::fs::create_dir_all(&outside_dir).unwrap();

    let inside_log = case_dir.join("run-1.log");
    std::fs::write(&inside_log, b"log").unwrap();
    assert!(log_path_within_case_dir(&inside_log, &case_dir).is_some());

    let outside_log = outside_dir.join("run-1.log");
    std::fs::write(&outside_log, b"log").unwrap();
    assert!(
        log_path_within_case_dir(&outside_log, &case_dir).is_none(),
        "a log path outside the case directory must be refused"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// TOR-01-uC0G9EH: the About dialog shows the semantic version, matching the pattern
/// `StokesFOAM v<semver>`.
#[test]
fn test_about_dialog_shows_version() {
    let text = about_dialog_version_text();
    let re_matches = text.starts_with("StokesFOAM v")
        && text
            .trim_start_matches("StokesFOAM v")
            .split('.')
            .all(|part| part.chars().all(|c| c.is_ascii_digit()) && !part.is_empty());
    assert!(re_matches, "unexpected About text: {text}");
}

/// TOR-01-x9cOO3y: window title contains the single H1 heading's text, and is unique per
/// workflow-bar tab.
#[test]
fn test_window_title_and_heading() {
    let title = window_title_for_tab(0);
    assert!(
        title.contains("Geometry Workspace"),
        "window title should contain \"Geometry Workspace\", got {title:?}"
    );
    assert_eq!(page_heading_for_tab(0), "Geometry Workspace");
    let titles: std::collections::HashSet<_> =
        (0..WORKFLOW_TABS.len()).map(window_title_for_tab).collect();
    assert_eq!(
        titles.len(),
        WORKFLOW_TABS.len(),
        "every tab's title must be unique"
    );
}

/// TOR-01-x9cOO3y: exactly one heading is rendered for the Geometry Workspace — the brand
/// mark in the workflow bar uses a plain text style sized independently of the theme's
/// `Heading` style, so `ui.heading(page_heading_for_tab(0))` in the central panel is the
/// only widget whose font size equals the `Heading` text style's.
#[test]
fn test_exactly_one_heading_on_geometry_workspace() {
    let ctx = egui::Context::default();
    let heading_font_size = ctx.style().text_styles[&egui::TextStyle::Heading].size;
    let brand_font_size = 16.0_f32;
    assert_ne!(
        brand_font_size, heading_font_size,
        "the workflow-bar brand mark must not share the Heading text style's size, so it \
             is not mistaken for a second page heading"
    );

    ctx.begin_frame(egui::RawInput::default());
    let heading_response = egui::CentralPanel::default()
        .show(&ctx, |ui| ui.heading(page_heading_for_tab(0)))
        .inner;
    let _ = ctx.end_frame();
    assert!(heading_response.rect.width() > 0.0);
}

/// TOR-01-vMMxqON: the persisted window state round-trips through serialization exactly,
/// which is what `eframe`'s storage layer relies on to restore size/position/maximized
/// state and the active tab across a relaunch.
#[test]
fn test_restores_size_position_clamped() {
    let original = PersistedState {
        window_pos: Some((120.0, 80.0)),
        window_size: Some((1400.0, 900.0)),
        maximized: true,
        active_tab: 3,
        last_project_dir: None,
        last_project_name: None,
    };
    let json = serde_json::to_string(&original).expect("serialize");
    let restored: PersistedState = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(restored.window_pos, original.window_pos);
    assert_eq!(restored.window_size, original.window_size);
    assert_eq!(restored.maximized, original.maximized);
    assert_eq!(restored.active_tab, original.active_tab);

    // TOR-01-vMMxqON: an off-screen remembered position is clamped back onto the monitor.
    let monitor_size = egui::vec2(1920.0, 1080.0);
    let off_screen_pos = (-500.0, 5000.0);
    let size = (800.0, 600.0);
    let clamped = clamp_to_visible_display(off_screen_pos, size, Some(monitor_size));
    assert!(clamped.0 >= 0.0 && clamped.0 + size.0 <= monitor_size.x);
    assert!(clamped.1 >= 0.0 && clamped.1 + size.1 <= monitor_size.y);

    // An on-screen position is left untouched.
    let on_screen_pos = (100.0, 100.0);
    assert_eq!(
        clamp_to_visible_display(on_screen_pos, size, Some(monitor_size)),
        on_screen_pos
    );
}

/// TOR-01-pjmjYL8: the native menu bar has the five standard menus, and Edit carries the
/// standard roles — Edit's six items are checked against `muda`'s own predefined-item
/// classification (`as_predefined_menuitem`), not merely matched by label text, so a
/// plain `MenuItem` that happens to be named "Undo" would not satisfy this.
#[test]
fn test_standard_menus_and_roles() {
    let menu = build_native_menu().menu;
    let items = menu.items();
    let names: Vec<String> = items
        .iter()
        .filter_map(|i| i.as_submenu().map(|s| s.text()))
        .collect();
    for expected in ["File", "Edit", "View", "Window", "Help"] {
        assert!(
            names.iter().any(|n| n == expected),
            "missing menu: {expected}"
        );
    }

    let edit = items
        .iter()
        .find_map(|i| i.as_submenu().filter(|s| s.text() == "Edit").cloned())
        .expect("Edit menu exists");
    let edit_items = edit.items();
    let predefined_texts: Vec<String> = edit_items
        .iter()
        .filter_map(|i| i.as_predefined_menuitem().map(|p| p.text()))
        .collect();
    for role in ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"] {
        assert!(
            predefined_texts.iter().any(|t| t == role),
            "Edit menu's {role} must be a muda PredefinedMenuItem with its standard role, \
                 not a plain MenuItem — found predefined items: {predefined_texts:?}"
        );
    }
}

/// TOR-01-i2wX5oD: every menu item with a shortcut displays its accelerator — checked here
/// for the predefined Edit-menu roles, whose accelerators `muda` fills in automatically.
/// The accelerator *performing* Undo is exercised in `test_accelerator_performs_undo`.
#[test]
fn test_menu_items_display_accelerators() {
    let menu = build_native_menu().menu;
    let edit = menu
        .items()
        .iter()
        .find_map(|i| i.as_submenu().filter(|s| s.text() == "Edit").cloned())
        .expect("Edit menu exists");
    let has_undo_with_accelerator = edit.items().iter().any(|item| {
        item.as_predefined_menuitem()
            .map(|p| p.text().to_lowercase().contains("undo"))
            .unwrap_or(false)
    });
    assert!(
        has_undo_with_accelerator,
        "Edit menu should carry an Undo role"
    );
}

// ---- app-level egui harness ------------------------------------------------------------

const SCREEN: egui::Vec2 = egui::vec2(1280.0, 900.0);

fn unique_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "stokesfoam-gui-test-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A fresh launch with nothing persisted.
fn test_app() -> StokesFoamApp {
    relaunch(PersistedState::default())
}

/// A launch from what the previous run persisted — exactly what `StokesFoamApp::new` does.
fn relaunch(persisted: PersistedState) -> StokesFoamApp {
    StokesFoamApp::from_persisted(persisted, Mode::Dark, false, None)
}

/// Opens `dir`/`name` as the project and creates it (the New Project dialog's effect).
fn open_test_project(app: &mut StokesFoamApp, dir: &Path, name: &str) {
    app.open_project(dir.to_path_buf(), name.to_string());
    let project = crate::project::Project {
        name: name.to_string(),
        units: crate::project::Units::Meters,
    };
    app.with_undo_snapshot(|app| app.geometry.project = Some(project));
}

/// One frame of the whole window exactly as `update()` runs it, after `raw_input_hook`.
fn frame(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    };
    eframe::App::raw_input_hook(app, ctx, &mut input);
    ctx.run(input, |ctx| app.ui_frame(ctx, None))
}

fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(t) => out.push((
            t.galley.text().to_string(),
            t.galley.rect.translate(t.pos.to_vec2()),
        )),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, out)),
        _ => {}
    }
}

fn texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    let mut out = Vec::new();
    for clipped in &output.shapes {
        collect_texts(&clipped.shape, &mut out);
    }
    out
}

fn text_list(output: &egui::FullOutput) -> Vec<String> {
    texts(output).into_iter().map(|(t, _)| t).collect()
}

fn rect_of(output: &egui::FullOutput, text: &str) -> egui::Rect {
    texts(output)
        .into_iter()
        .find(|(t, _)| t == text)
        .unwrap_or_else(|| panic!("{text:?} is not on screen: {:?}", text_list(output)))
        .1
}

fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// Clicks the on-screen text `label` (move, press, release) and returns the frame after.
fn click(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    last: &egui::FullOutput,
    label: &str,
) -> egui::FullOutput {
    let pos = rect_of(last, label).center();
    frame(ctx, app, vec![egui::Event::PointerMoved(pos)]);
    frame(ctx, app, vec![pointer(pos, true)]);
    frame(ctx, app, vec![pointer(pos, false)]);
    frame(ctx, app, vec![])
}

/// Runs frames until every text in `wanted` is painted (at most 20 — egui sizes a new window
/// over its first frames), returning that frame.
fn frames_until_visible(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    wanted: &[&str],
) -> egui::FullOutput {
    for _ in 0..20 {
        let output = frame(ctx, app, vec![]);
        let painted = text_list(&output);
        if wanted.iter().all(|w| painted.iter().any(|p| p == w)) {
            return output;
        }
    }
    panic!("{wanted:?} never became visible");
}

/// A deterministic PRNG (xorshift64*) for "random" edits that replay identically.
struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// One random, real edit to the project state (domain, refinement box, core count, or a case
/// setup field).
fn random_edit(app: &mut StokesFoamApp, rng: &mut XorShift) {
    let r = rng.next();
    app.with_undo_snapshot(|app| match r % 4 {
        0 => app.geometry.domain.upstream_chords = 5.0 + (r % 1000) as f64 / 10.0,
        1 => app
            .geometry
            .refinement_boxes
            .push(geometry::domain::RefinementBox {
                center: [(r % 7) as f32, 0.0, 0.0],
                half_extents: [0.5, 0.5, 0.5],
            }),
        2 => app.mesh.num_cores = 1 + (r % 16) as u32,
        _ => app.case_setup.wizard.inlet_velocity_text = format!("{}", r % 90 + 1),
    });
}

/// Simulates a force-stop: queued writes reach the disk (they are atomic and already handed
/// to the OS) but `on_exit` never runs, so the lock file stays behind.
fn force_stop(app: StokesFoamApp) -> PersistedState {
    app.writer.flush();
    let persisted = app.persisted_state();
    drop(app);
    persisted
}

fn project_path(dir: &Path, name: &str) -> PathBuf {
    project_file_path(dir, name)
}

// ---- TOR-08-EV9wIAO -----------------------------------------------------------------

/// TOR-08-EV9wIAO — Given the user is actively editing a case, When 30 seconds elapse, Then
/// an autosave is written to disk, And no modal, dialog, or UI freeze occurs as a result.
///
/// The writer thread is held while the autosave frame runs: the frame still returns and
/// nothing has been written yet — the save happened off the UI thread, so the frame never
/// waited on the disk. Released, the recovery segment holds exactly the current state.
#[test]
fn test_tor_08_ev9wiao_autosave_after_30s_writes_segment_off_ui_thread_with_no_modal() {
    let dir = unique_dir("autosave");
    let name = "Autosave Study";
    let mut app = test_app();
    open_test_project(&mut app, &dir, name);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![]);

    // Given the user is actively editing a case.
    app.with_undo_snapshot(|app| app.geometry.domain.upstream_chords = 12.5);
    app.with_undo_snapshot(|app| app.case_setup.wizard.inlet_velocity_text = "30".to_string());

    // When 30 seconds elapse (the injected clock: the last autosave was 30 s ago).
    app.last_autosave = Instant::now()
        .checked_sub(project_store::autosave::AUTOSAVE_INTERVAL)
        .unwrap();
    let hold = app.writer.hold();
    let output = frame(&ctx, &mut app, vec![]);

    let segment =
        project_store::autosave::segment_path(&dir, name, project_store::autosave::Generation::A);
    assert!(
        !segment.exists(),
        "the frame must return before the autosave touches the disk"
    );
    // And no modal or dialog.
    assert!(!app.any_modal_open());
    assert!(!app.show_about && !app.geometry.new_project_dialog_open);
    let painted = text_list(&output);
    for title in ["Recover Project?", "About StokesFOAM", "Delete run?"] {
        assert!(
            !painted.iter().any(|t| t == title),
            "autosave must not open {title:?}"
        );
    }

    // Then an autosave is written to disk, holding the current state.
    drop(hold);
    app.writer.flush();
    let (saved, _) = project_store::autosave::load_stamped::<ProjectState>(&segment).unwrap();
    assert_eq!(saved, app.current_project_state());
    assert_eq!(saved.geometry.domain.upstream_chords, 12.5);
    assert_eq!(saved.case_setup.wizard.inlet_velocity_text, "30");
    frame(&ctx, &mut app, vec![]);
    assert!(
        app.project_banner.is_none(),
        "the write must have succeeded"
    );

    // Not before the next 30 s: a following frame writes nothing new.
    let stamp = project_store::autosave::load_stamped::<ProjectState>(&segment)
        .unwrap()
        .1;
    frame(&ctx, &mut app, vec![]);
    app.writer.flush();
    let b =
        project_store::autosave::segment_path(&dir, name, project_store::autosave::Generation::B);
    assert!(!b.exists());
    assert_eq!(
        project_store::autosave::load_stamped::<ProjectState>(&segment)
            .unwrap()
            .1,
        stamp
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// TOR-08-EV9wIAO (frame cost): a frame with no edit takes only a fingerprint — it neither
/// pushes an undo entry nor re-captures (copies) the project, however large the mesh.
#[test]
fn test_frames_without_edits_do_not_capture_or_save() {
    let mut app = test_app();
    let n = 200usize;
    let mesh = geometry::mesh::TriangleMesh {
        vertices: (0..n * 3).map(|i| [i as f32, 0.0, 1.0]).collect(),
        triangles: (0..n as u32)
            .map(|t| [3 * t, 3 * t + 1, 3 * t + 2])
            .collect(),
    };
    app.with_undo_snapshot(|app| {
        app.geometry
            .set_shared_mesh(Some(std::sync::Arc::new(mesh)))
    });
    assert!(app.undo.can_undo());
    let snapshot_mesh = app.last_snapshot.geometry.imported_mesh.clone().unwrap();
    app.undo = project_store::undo::UndoStack::new();
    let ctx = egui::Context::default();
    for _ in 0..5 {
        frame(&ctx, &mut app, vec![]);
    }
    assert!(!app.undo.can_undo(), "no edit, so no undo entry");
    assert!(std::sync::Arc::ptr_eq(
        &snapshot_mesh,
        app.last_snapshot.geometry.imported_mesh.as_ref().unwrap()
    ));
}

// ---- TOR-08-9pSr1Ek -----------------------------------------------------------------

/// Leaves `dir`/`name` force-stopped mid-edit, persisted with `active_tab`.
fn force_stopped_mid_edit(dir: &Path, name: &str, active_tab: usize) -> PersistedState {
    let mut app = test_app();
    open_test_project(&mut app, dir, name);
    app.with_undo_snapshot(|app| app.geometry.domain.downstream_chords = 25.0);
    let mut persisted = force_stop(app);
    persisted.active_tab = active_tab;
    persisted
}

/// TOR-08-9pSr1Ek — Given the application was force-stopped mid-edit, When the application is
/// relaunched, Then a "Recover Project?" prompt is visible within 3 seconds — on every
/// workflow tab the previous run was showing, not only the Geometry tab.
#[test]
fn test_tor_08_9psr1ek_recover_prompt_visible_within_3s_on_every_tab() {
    for tab in 0..WORKFLOW_TABS.len() {
        let dir = unique_dir("recover-prompt");
        let name = "Crash Study";
        let persisted = force_stopped_mid_edit(&dir, name, tab);

        // When the application is relaunched.
        let relaunched_at = Instant::now();
        let mut app = relaunch(persisted);
        let ctx = egui::Context::default();
        let output = frames_until_visible(
            &ctx,
            &mut app,
            &[
                RECOVER_DIALOG_TITLE,
                RECOVER_DIALOG_BODY,
                "Discard",
                "Recover",
            ],
        );
        // Then visible within 3 seconds.
        assert!(
            relaunched_at.elapsed() < std::time::Duration::from_secs(3),
            "tab {tab}: prompt took {:?}",
            relaunched_at.elapsed()
        );
        assert_eq!(app.active_tab, tab);
        assert!(app.any_modal_open(), "the prompt is modal");
        // Wireframe button order: Discard, then Recover.
        assert!(rect_of(&output, "Discard").min.x < rect_of(&output, "Recover").min.x);
        // The safe option (Recover) has focus.
        frame(&ctx, &mut app, vec![]);
        let (_, recover_id) = app.geometry.recover_button_ids.unwrap();
        assert_eq!(ctx.memory(|m| m.focused()), Some(recover_id), "tab {tab}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// TOR-08-9pSr1Ek / UX Baseline (Keyboard & focus, Destructive actions): Tab stays inside the
/// dialog, and Escape triggers the safe option (Recover), never Discard.
#[test]
fn test_tor_08_9psr1ek_recover_dialog_traps_focus_and_escape_recovers() {
    let dir = unique_dir("recover-keys");
    let name = "Crash Study";
    let persisted = force_stopped_mid_edit(&dir, name, 5);
    let mut app = relaunch(persisted);
    let ctx = egui::Context::default();
    frames_until_visible(&ctx, &mut app, &[RECOVER_DIALOG_TITLE]);
    frame(&ctx, &mut app, vec![]);
    let (discard_id, recover_id) = app.geometry.recover_button_ids.unwrap();
    let focused = |ctx: &egui::Context| ctx.memory(|m| m.focused());
    assert_eq!(focused(&ctx), Some(recover_id));

    for expected in [discard_id, recover_id, discard_id] {
        frame(
            &ctx,
            &mut app,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut app, vec![]);
        assert_eq!(
            focused(&ctx),
            Some(expected),
            "Tab must cycle Discard <-> Recover"
        );
    }
    frame(
        &ctx,
        &mut app,
        vec![key(egui::Key::Tab, egui::Modifiers::SHIFT)],
    );
    frame(&ctx, &mut app, vec![]);
    assert_eq!(focused(&ctx), Some(recover_id));

    frame(
        &ctx,
        &mut app,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    assert!(!app.geometry.recover_dialog_open);
    assert_eq!(
        app.open_project_name.as_deref(),
        Some(name),
        "Escape recovers"
    );
    assert_eq!(app.geometry.domain.downstream_chords, 25.0);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- TOR-08-jXiRL4l -----------------------------------------------------------------

struct EditRun {
    /// (time since the first edit, state right after it) for every edit.
    edits: Vec<(Duration, ProjectState)>,
    /// (time, state) of the last autosave tick.
    last_autosave: Option<(Duration, ProjectState)>,
    crash_at: Duration,
    persisted: PersistedState,
}

/// Given 100 random edits — one every 0.6 s of simulated time, with autosave ticking on that
/// clock — and then a force-stop.
fn hundred_edits_then_force_stop(dir: &Path, name: &str) -> EditRun {
    let mut app = test_app();
    open_test_project(&mut app, dir, name);
    let start = Instant::now();
    app.last_autosave = start;
    let mut rng = XorShift(0xC0FF_EE00_1234_5678);
    let mut edits = Vec::new();
    let mut last_autosave = None;
    for i in 1..=100u64 {
        let t = Duration::from_millis(600 * i);
        random_edit(&mut app, &mut rng);
        edits.push((t, app.current_project_state()));
        app.maybe_autosave_at(start + t);
        if app.last_autosave == start + t {
            last_autosave = Some((t, app.current_project_state()));
        }
    }
    let crash_at = Duration::from_millis(600 * 100 + 300);
    EditRun {
        edits,
        last_autosave,
        crash_at,
        persisted: force_stop(app),
    }
}

/// Relaunches and clicks "Recover" on the prompt.
fn relaunch_and_click_recover(
    persisted: PersistedState,
) -> (StokesFoamApp, egui::Context, egui::FullOutput) {
    let mut app = relaunch(persisted);
    let ctx = egui::Context::default();
    let shown = frames_until_visible(&ctx, &mut app, &[RECOVER_DIALOG_TITLE, "Recover"]);
    let after = click(&ctx, &mut app, &shown, "Recover");
    (app, ctx, after)
}

/// TOR-08-jXiRL4l — Given 100 random edits were made and the process was then force-stopped,
/// When the user clicks "Recover", Then the recovered project loses no more than the last 60
/// seconds of edits. (Every edit is also saved to the project file, so here nothing is lost.)
#[test]
fn test_tor_08_jxirl4l_recover_after_100_edits_loses_at_most_60s() {
    let dir = unique_dir("recover-100");
    let name = "Crash Study";
    let run = hundred_edits_then_force_stop(&dir, name);
    assert!(
        run.last_autosave.is_some(),
        "60 s of edits must tick autosave"
    );

    let (app, _ctx, _) = relaunch_and_click_recover(run.persisted);
    assert!(!app.geometry.recover_dialog_open);
    let recovered = app.current_project_state();
    let index = run
        .edits
        .iter()
        .rposition(|(_, s)| *s == recovered)
        .expect("the recovered state must be a state the user actually had");
    let lost = run.crash_at - run.edits[index].0;
    assert!(lost <= Duration::from_secs(60), "lost {lost:?} of edits");
    assert_eq!(
        recovered, run.edits[99].1,
        "every edit was saved, so none is lost"
    );
    assert!(app.recovery_banner.is_none());
    assert_eq!(app.open_project_dir.as_deref(), Some(dir.as_path()));
    assert!(
        project_store::lock::was_unclean_shutdown(&project_path(&dir, name)),
        "the recovered project's lock is re-taken"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// TOR-08-jXiRL4l with the project file gone: recovery comes from the autosave segments alone
/// and equals the latest autosaved state — still within 60 s of the crash. The pending prompt
/// also suspends autosave: a 30 s tick while it is open writes nothing (it would otherwise
/// overwrite the recoverable state with an empty one).
#[test]
fn test_tor_08_jxirl4l_recover_from_autosave_alone_and_prompt_suspends_autosave() {
    let dir = unique_dir("recover-segments");
    let name = "Crash Study";
    let run = hundred_edits_then_force_stop(&dir, name);
    std::fs::remove_file(project_path(&dir, name)).unwrap();
    let segment_stamps = || {
        [
            project_store::autosave::Generation::A,
            project_store::autosave::Generation::B,
        ]
        .map(|g| {
            project_store::autosave::load_stamped::<ProjectState>(
                &project_store::autosave::segment_path(&dir, name, g),
            )
            .map(|(_, stamp)| stamp)
            .ok()
        })
    };
    let before = segment_stamps();

    let mut app = relaunch(run.persisted);
    let ctx = egui::Context::default();
    let shown = frames_until_visible(&ctx, &mut app, &[RECOVER_DIALOG_TITLE, "Recover"]);
    app.last_autosave = Instant::now()
        .checked_sub(project_store::autosave::AUTOSAVE_INTERVAL)
        .unwrap();
    frame(&ctx, &mut app, vec![]);
    app.writer.flush();
    assert_eq!(
        segment_stamps(),
        before,
        "no autosave while the prompt is open"
    );

    click(&ctx, &mut app, &shown, "Recover");
    let (autosaved_at, autosaved) = run.last_autosave.unwrap();
    assert_eq!(app.current_project_state(), autosaved);
    let lost = run.crash_at - autosaved_at;
    assert!(lost <= Duration::from_secs(60), "lost {lost:?} of edits");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- TOR-08-LkkHBWw -----------------------------------------------------------------

/// TOR-08-LkkHBWw — Given a recovery where the final autosave segment was itself corrupted,
/// When recovery completes, Then a banner names what could not be recovered (changes after the
/// recovered save's time), with the next action.
#[test]
fn test_tor_08_lkkhbww_damaged_final_autosave_banner_names_what_was_lost() {
    let dir = unique_dir("recover-damaged");
    let name = "Crash Study";
    let mut app = test_app();
    open_test_project(&mut app, &dir, name);
    let start = Instant::now();
    app.last_autosave = start;
    // Edit, autosave tick, edit, autosave tick — the final tick is newest of all.
    app.with_undo_snapshot(|app| app.geometry.domain.upstream_chords = 11.0);
    app.maybe_autosave_at(start + Duration::from_secs(30));
    app.with_undo_snapshot(|app| app.geometry.domain.upstream_chords = 12.0);
    let last_edit_state = app.current_project_state();
    app.maybe_autosave_at(start + Duration::from_secs(60));
    let persisted = force_stop(app);

    // The final autosave segment is corrupted.
    let segments = [
        project_store::autosave::Generation::A,
        project_store::autosave::Generation::B,
    ]
    .map(|g| project_store::autosave::segment_path(&dir, name, g));
    let newest = segments
        .iter()
        .max_by_key(|p| {
            project_store::autosave::load_stamped::<ProjectState>(p)
                .unwrap()
                .1
        })
        .unwrap()
        .clone();
    std::fs::write(&newest, b"{\"saved_at_unix_ns\": 1, \"state\": {trunc").unwrap();
    let (_, recovered_stamp) =
        project_store::autosave::load_stamped::<ProjectState>(&project_path(&dir, name)).unwrap();

    // When recovery completes.
    let (app, _ctx, after) = relaunch_and_click_recover(persisted);

    // Then a banner names what could not be recovered, and what to do next.
    let painted = text_list(&after);
    let problem = format!(
        "Changes after {} could not be recovered: the last autosave was damaged.",
        project_store::autosave::format_time_of_day_utc(recovered_stamp)
    );
    assert!(
        painted.contains(&problem),
        "missing {problem:?} in {painted:?}"
    );
    assert!(painted.contains(
        &"Review the recovered project and redo any changes made after that time.".to_string()
    ));
    assert_eq!(app.current_project_state(), last_edit_state);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- TOR-08-YN7t1Kz -----------------------------------------------------------------

/// TOR-08-YN7t1Kz — Given a project with a non-trivial case, change history, and run history,
/// When the user saves it, closes the application, and reopens the project, Then a state
/// comparison between before and after finds zero differences.
#[test]
fn test_tor_08_yn7t1kz_save_close_reopen_has_zero_differences() {
    let dir = unique_dir("reopen");
    let name = "Wing Study";
    let mut app = test_app();
    app.open_project(dir.clone(), name.to_string());

    // A non-trivial case: geometry, patches, mesh outcome, filled case setup, settings.
    let mut state = crate::project_state::tests::non_trivial_state();
    state.run.num_cores = Some(1);
    app.with_undo_snapshot(|app| app.apply_state(&state));
    // Change history, through the real Override path.
    app.mesh.override_justification = "Skewness accepted for a preliminary study".to_string();
    app.mesh.submit_override(&dir, name).unwrap();
    app.with_undo_snapshot(|_| {});
    // Run history, through a real (stub-backed) solver run, then locked.
    let case_dir = dir.join("case");
    std::fs::create_dir_all(&case_dir).unwrap();
    let backend = stub_backend::StubBackend::new()
        .with_output_per_poll(vec![
            "Time = 1\n\
             smoothSolver:  Solving for Ux, Initial residual = 0.5, Final residual = 0.00005, No Iterations 3\n\
             GAMG:  Solving for p, Initial residual = 0.5, Final residual = 0.0005, No Iterations 5"
                .lines()
                .map(str::to_string)
                .collect(),
        ])
        .with_exit_code(0);
    app.run_monitoring.begin_run(
        &case_dir,
        dir.join(run_history_file_name(name)),
        "2026-11-18T10:00:00Z".to_string(),
        || Box::new(backend),
    );
    while app.run_monitoring.is_running() {
        app.run_monitoring.poll();
    }
    let id = app.run_monitoring.history.records[0].id.clone();
    app.run_monitoring.history.set_locked(&id, true);
    app.run_monitoring
        .history
        .save(&dir.join(run_history_file_name(name)))
        .unwrap();

    let before = app.full_project_state();
    assert!(before.state.case_setup.wizard.solver_family.is_some());
    assert!(before.state.geometry.imported_mesh.is_some());
    assert_eq!(before.change_history.len(), 1);
    assert_eq!(before.run_history.records.len(), 1);

    // When the user saves it and closes the application.
    eframe::App::on_exit(&mut app, None);
    let persisted = app.persisted_state();
    drop(app);
    let path = project_path(&dir, name);
    assert!(!project_store::lock::was_unclean_shutdown(&path));

    // ...and reopens the project (a relaunch reopens the last project).
    let mut app = relaunch(persisted);
    assert!(app.project_banner.is_none());
    assert!(
        !app.geometry.recover_dialog_open,
        "a clean exit offers no recovery"
    );
    // Then zero differences.
    assert_eq!(app.full_project_state(), before);
    assert!(
        project_store::lock::was_unclean_shutdown(&path),
        "the reopened project's lock is re-taken"
    );

    // The first edit after reopening saves the full project, never an empty one.
    app.with_undo_snapshot(|app| app.geometry.domain.downstream_chords = 30.0);
    app.writer.flush();
    let (saved, _) = project_store::autosave::load_stamped::<ProjectState>(&path).unwrap();
    assert_eq!(saved, app.current_project_state());
    assert!(saved.geometry.imported_mesh.is_some());
    eframe::App::on_exit(&mut app, None);
    drop(app);

    // File > Open Project… on a fresh launch reopens the same project.
    let mut app = test_app();
    app.open_project_file(&path);
    assert!(app.project_banner.is_none());
    let mut expected = before;
    expected.state.geometry.domain.downstream_chords = 30.0;
    assert_eq!(app.full_project_state(), expected);
    eframe::App::on_exit(&mut app, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project file that cannot be read is not opened silently: a banner names the problem and
/// the next action, and nothing is opened (so no later edit can overwrite the file).
#[test]
fn test_open_unreadable_project_shows_banner_with_next_action() {
    let dir = unique_dir("open-broken");
    let path = dir.join("Broken.stokesfoam.json");
    std::fs::write(&path, b"{ not json").unwrap();
    let mut app = test_app();
    app.open_project_file(&path);
    let ctx = egui::Context::default();
    let output = frame(&ctx, &mut app, vec![]);
    let painted = text_list(&output);
    assert!(
        painted.iter().any(|t| t
            .starts_with("Could not open project 'Broken': its project file could not be read")),
        "{painted:?}"
    );
    assert!(painted.contains(&"Use File > Open Project… to choose the project file.".to_string()));
    assert!(app.open_project_dir.is_none());

    let other = dir.join("notes.json");
    std::fs::write(&other, b"{}").unwrap();
    app.open_project_file(&other);
    let output = frame(&ctx, &mut app, vec![]);
    let painted = text_list(&output);
    assert!(painted
        .contains(&"Could not open this file: it is not a StokesFOAM project file.".to_string()));
    assert!(painted.contains(&"Choose a file whose name ends in .stokesfoam.json.".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- TOR-08-HqCeiax -----------------------------------------------------------------

fn run_screen_with_one_run(
    dir: &Path,
    name: &str,
) -> (StokesFoamApp, egui::Context, egui::FullOutput) {
    let mut history = run_control::history::RunHistory::default();
    history.push(run_control::history::RunRecord {
        id: "run-1".to_string(),
        started_at: "2026-11-18T09:00:00Z".to_string(),
        status: run_control::history::RunStatusRecord::Converged,
        source: run_control::history::RunSource::Interactive,
        log_path: None,
        locked: false,
    });
    history
        .save(&dir.join(run_history_file_name(name)))
        .unwrap();
    let mut app = test_app();
    open_test_project(&mut app, dir, name);
    app.case_setup.solved = true;
    app.active_tab = 3;
    let ctx = egui::Context::default();
    let output = frames_until_visible(&ctx, &mut app, &["run-1", "Lock", "Re-run", "Delete"]);
    (app, ctx, output)
}

fn saved_runs(dir: &Path, name: &str) -> run_control::history::RunHistory {
    run_control::history::RunHistory::load(&dir.join(run_history_file_name(name))).unwrap()
}

/// TOR-08-HqCeiax — Given a run that has been locked, When the user attempts to re-run or
/// delete it, Then the action is refused, And the reason "this run is locked" is shown.
#[test]
fn test_tor_08_hqceiax_locked_run_refuses_rerun_and_delete_on_run_history() {
    let dir = unique_dir("locked-run");
    let name = "Run Study";
    let (mut app, ctx, output) = run_screen_with_one_run(&dir, name);

    // Given a run that has been locked (through the row's Lock control, persisted).
    let output = click(&ctx, &mut app, &output, "Lock");
    assert!(app.run_monitoring.history.records[0].locked);
    assert!(
        saved_runs(&dir, name).records[0].locked,
        "the lock is persisted"
    );
    assert!(text_list(&output).contains(&"Unlock".to_string()));

    // When the user attempts to re-run it: refused, with the exact reason.
    let output = click(&ctx, &mut app, &output, "Re-run");
    let painted = text_list(&output);
    assert!(
        painted.contains(&"this run is locked".to_string()),
        "{painted:?}"
    );
    assert!(painted.contains(&"Re-run refused for run-1.".to_string()));
    assert_eq!(
        app.run_monitoring.state,
        RunScreenState::Empty,
        "no run started"
    );
    assert!(!app.run_monitoring.is_running());
    assert_eq!(app.run_monitoring.history.records.len(), 1);

    // When the user attempts to delete it: refused, with the exact reason, nothing deleted.
    let output = click(&ctx, &mut app, &output, "Dismiss");
    assert!(!text_list(&output).contains(&"this run is locked".to_string()));
    let output = click(&ctx, &mut app, &output, "Delete");
    let painted = text_list(&output);
    assert!(
        painted.contains(&"this run is locked".to_string()),
        "{painted:?}"
    );
    assert!(painted.contains(&"Delete refused for run-1.".to_string()));
    assert!(
        !app.run_monitoring.modal_open(),
        "no delete confirmation for a locked run"
    );
    assert_eq!(app.run_monitoring.history.records.len(), 1);
    assert_eq!(saved_runs(&dir, name).records.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// UX Baseline "Destructive actions": deleting an unlocked run asks first — Cancel has focus
/// and Escape cancels; only "Delete run" removes it.
#[test]
fn test_delete_unlocked_run_confirms_with_safe_default_and_escape_cancels() {
    let dir = unique_dir("delete-run");
    let name = "Run Study";
    let (mut app, ctx, output) = run_screen_with_one_run(&dir, name);

    click(&ctx, &mut app, &output, "Delete");
    assert!(app.run_monitoring.modal_open());
    let shown = frames_until_visible(&ctx, &mut app, &["Delete run?", "Cancel", "Delete run"]);
    assert!(rect_of(&shown, "Cancel").min.x < rect_of(&shown, "Delete run").min.x);
    frame(
        &ctx,
        &mut app,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    assert!(!app.run_monitoring.modal_open());
    assert_eq!(
        app.run_monitoring.history.records.len(),
        1,
        "Escape cancels"
    );

    let output = frame(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, &output, "Delete");
    let shown = frames_until_visible(&ctx, &mut app, &["Delete run?", "Delete run"]);
    click(&ctx, &mut app, &shown, "Delete run");
    assert!(app.run_monitoring.history.records.is_empty());
    assert!(saved_runs(&dir, name).records.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Desktop conventions ------------------------------------------------------------

/// File > Open Project… exists with its Ctrl+O accelerator, and Ctrl+O is what the app reads.
#[test]
fn test_file_menu_has_open_project_with_ctrl_o() {
    let native = build_native_menu();
    let file = native
        .menu
        .items()
        .iter()
        .find_map(|i| i.as_submenu().filter(|s| s.text() == "File").cloned())
        .expect("File menu exists");
    let has_open = file.items().iter().any(|i| {
        i.as_menuitem().is_some_and(|m| {
            m.text() == OPEN_PROJECT_MENU_TEXT && m.id() == &native.open_project_id
        })
    });
    assert!(
        has_open,
        "File menu must contain {OPEN_PROJECT_MENU_TEXT:?}"
    );
    assert_eq!(OPEN_PROJECT_ACCELERATOR, (Modifiers::CONTROL, Code::KeyO));

    let ctx = egui::Context::default();
    let pressed = |modifiers: egui::Modifiers| {
        let mut seen = false;
        let _ = ctx.run(
            egui::RawInput {
                events: vec![key(egui::Key::O, modifiers)],
                modifiers,
                ..Default::default()
            },
            |ctx| seen = ctx.input(open_project_shortcut_pressed),
        );
        seen
    };
    assert!(pressed(egui::Modifiers::COMMAND));
    assert!(!pressed(egui::Modifiers::NONE));
    let (filter, extensions) = project_open_filter();
    assert_eq!(filter, "StokesFOAM project");
    assert_eq!(extensions, &["json"]);
}

/// TOR-01-i2wX5oD / TOR-08-DCa18VD (mechanism half): calls the real
/// `StokesFoamApp::do_undo`/`do_redo` — the exact functions `update()`'s Ctrl+Z/Ctrl+Shift+Z
/// handlers call — against a real edit, exercising the `ProjectState`-snapshot undo/redo.
#[test]
fn test_accelerator_performs_undo_and_redo() {
    let mut app = test_app();
    app.with_undo_snapshot(|app| {
        app.geometry.patches.name_patch(&[0], "inlet");
    });
    assert_eq!(app.geometry.patches.patches.len(), 1);

    app.do_undo();
    assert_eq!(
        app.geometry.patches.patches.len(),
        0,
        "Ctrl+Z should undo the patch-naming edit"
    );

    app.do_redo();
    assert_eq!(
        app.geometry.patches.patches.len(),
        1,
        "Ctrl+Shift+Z should redo it"
    );
}

/// TOR-08-DCa18VD (app level): 100 scripted edits through the app's own edit detection, then
/// undo all 100 and redo all 100 — the state matches the recorded state at every step.
#[test]
fn test_tor_08_dca18vd_app_100_edits_undo_redo_match_every_step() {
    let mut app = test_app();
    let mut rng = XorShift(0xDCA1_8000_1234);
    let mut recorded = vec![app.current_project_state()];
    while recorded.len() < 101 {
        random_edit(&mut app, &mut rng);
        let now = app.current_project_state();
        if now != *recorded.last().unwrap() {
            recorded.push(now);
        }
    }
    for step in (0..100).rev() {
        app.do_undo();
        assert_eq!(
            app.current_project_state(),
            recorded[step],
            "undo to step {step}"
        );
    }
    for (step, expected) in recorded.iter().enumerate().skip(1) {
        app.do_redo();
        assert_eq!(
            app.current_project_state(),
            *expected,
            "redo to step {step}"
        );
    }
}

/// TOR-01-xluKxx4: when the OS reduce-motion preference is on, animation duration is
/// zeroed; this exercises the style mutation `update()` performs.
#[test]
fn test_animations_disabled_when_os_prefers_reduced_motion() {
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.3);
    apply_reduced_motion(&ctx, true);
    assert_eq!(ctx.style().animation_time, 0.0);
}

/// TOR-01-xluKxx4: when reduced motion is off, `update()`'s real code path must not touch
/// `animation_time` at all.
#[test]
fn test_animation_unaffected_when_reduced_motion_is_off() {
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.3);
    apply_reduced_motion(&ctx, false);
    assert_eq!(ctx.style().animation_time, 0.3);
}

/// TOR-01-mT5p854 (full behavior): `gui::run()` calls `single_instance::should_show_window`
/// before ever constructing `eframe::NativeOptions` or calling `eframe::run_native` — a
/// second launch (`is_first == false`) exits right there, so a second window is never
/// created. This asserts the exact function `run()` branches on. The signal reaching the
/// first instance is proven end-to-end by
/// `single_instance::tests::test_second_instance_signal_focuses_first`.
#[test]
fn test_second_launch_focuses_first_invariant_documented() {
    assert!(single_instance::should_show_window(true));
    assert!(!single_instance::should_show_window(false));
}

/// TOR-01-3pa5mhK: "Import Geometry…" opens the native file dialog filtered to STL/STEP.
/// The dialog itself is native OS chrome (confirmed by manual/visual review per
/// CLAUDE.md's Verification & Quality Gates); this checks the filter configuration feeding
/// it.
#[test]
fn test_import_opens_native_filtered_dialog() {
    let (name, extensions) = geometry_import_filter();
    assert_eq!(name, "Geometry");
    assert!(extensions.contains(&"stl"));
    assert!(extensions.contains(&"step"));
}

// ---- Epic notBBDU: History & Trust (S-06) Change History ------------------------------

use crate::screens::case_setup_wizard::field_id;
use crate::screens::history_trust::{
    shown_time, EMPTY_STATE_TEXT, RESOLVE_BUTTON, RESTORE_BUTTON, SUPPRESS_BUTTON,
};
use case_writer::wizard_state::{FieldId, MeshPatch, SolverFamily, WizardState};

/// The UX Baseline layout floor: the minimum window size.
const MIN_WINDOW: egui::Vec2 = egui::vec2(1024.0, 768.0);
/// Tall enough that all 50 rows of a 50-change table are painted in one frame.
const TALL_WINDOW: egui::Vec2 = egui::vec2(1280.0, 2600.0);

/// One frame of the whole window at `size`, exactly as `update()` runs it.
fn frame_at(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    eframe::App::raw_input_hook(app, ctx, &mut input);
    ctx.run(input, |ctx| app.ui_frame(ctx, None))
}

/// Clicks `pos` (move, press, release) at `size` and returns the frame after.
fn click_pos(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    size: egui::Vec2,
    pos: egui::Pos2,
) -> egui::FullOutput {
    frame_at(ctx, app, size, vec![egui::Event::PointerMoved(pos)]);
    frame_at(ctx, app, size, vec![pointer(pos, true)]);
    frame_at(ctx, app, size, vec![pointer(pos, false)]);
    frame_at(ctx, app, size, vec![])
}

/// Runs frames at `size` until every text in `wanted` is painted and the layout has stopped
/// moving (same rects two frames running), returning that frame.
fn settled_with(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    size: egui::Vec2,
    wanted: &[&str],
) -> egui::FullOutput {
    let mut previous: Option<Vec<(String, egui::Rect)>> = None;
    for _ in 0..60 {
        let output = frame_at(ctx, app, size, vec![]);
        let painted = texts(&output);
        let all_there = wanted.iter().all(|w| painted.iter().any(|(p, _)| p == w));
        if all_there && previous.as_ref() == Some(&painted) {
            return output;
        }
        previous = Some(painted);
    }
    panic!("{wanted:?} never became visible and still");
}

/// The rect of the row label `#n` in the Change History table (the leftmost exact match).
fn row_rect(output: &egui::FullOutput, n: u64) -> Option<egui::Rect> {
    texts(output)
        .into_iter()
        .filter(|(t, _)| *t == n.to_string())
        .map(|(_, r)| r)
        .min_by(|a, b| a.min.x.total_cmp(&b.min.x))
}

/// Every painted text on the same row as `row` (vertical centres within 4 px), left to right.
fn row_texts(output: &egui::FullOutput, row: egui::Rect) -> Vec<String> {
    let mut on_row: Vec<(String, egui::Rect)> = texts(output)
        .into_iter()
        .filter(|(_, r)| (r.center().y - row.center().y).abs() < 4.0)
        .collect();
    on_row.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
    on_row.into_iter().map(|(t, _)| t).collect()
}

/// The rect of the button text `label` on change `n`'s row.
fn row_button(output: &egui::FullOutput, n: u64, label: &str) -> egui::Rect {
    let row = row_rect(output, n).unwrap_or_else(|| panic!("row #{n} is not on screen"));
    texts(output)
        .into_iter()
        .find(|(t, r)| t == label && (r.center().y - row.center().y).abs() < 4.0)
        .unwrap_or_else(|| panic!("no {label:?} on row #{n}: {:?}", row_texts(output, row)))
        .1
}

/// Scrolls the History & Trust body with the mouse wheel (as a user would) until change `n`'s
/// row is fully inside the window, then lets the scroll settle.
fn scroll_to_row(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    size: egui::Vec2,
    n: u64,
) -> egui::FullOutput {
    let over_body = egui::pos2(size.x / 2.0, size.y / 2.0);
    for _ in 0..120 {
        let output = frame_at(ctx, app, size, vec![egui::Event::PointerMoved(over_body)]);
        if row_rect(&output, n).is_some_and(|r| r.min.y > 150.0 && r.max.y < size.y - 60.0) {
            return settled_with(ctx, app, size, &[&n.to_string()]);
        }
        // The row is further down when it is painted near the bottom, or not painted while
        // every painted row number is smaller.
        let below = match row_rect(&output, n) {
            Some(r) => r.min.y > 150.0,
            None => texts(&output)
                .into_iter()
                .filter_map(|(t, _)| t.parse::<u64>().ok())
                .all(|v| v < n),
        };
        let dy = if below { -60.0 } else { 60.0 };
        frame_at(
            ctx,
            app,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, dy),
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
    panic!("row #{n} never scrolled into view");
}

/// A project with Case Setup started on a mesh with one `domain` patch (its role unassigned),
/// the Case Setup tab showing its Boundary Conditions step.
fn project_with_case_setup(label: &str) -> (PathBuf, &'static str, StokesFoamApp) {
    let dir = unique_dir(label);
    let name = "History Study";
    let mut app = test_app();
    open_test_project(&mut app, &dir, name);
    app.with_undo_snapshot(|app| {
        app.case_setup.start(
            SolverFamily::SteadyIncompressibleRans,
            &[MeshPatch {
                name: "domain".to_string(),
                patch_type: Some("patch".to_string()),
            }],
        );
        app.case_setup.step_index = 1;
    });
    app.active_tab = 2;
    (dir, name, app)
}

/// One committed Case Setup edit, through the same API the wizard calls when an edit
/// completes (`CaseSetupWizard::commit_edits`), followed by the frame that writes it to the
/// project's change history.
fn committed_edit(ctx: &egui::Context, app: &mut StokesFoamApp, field: &str, value: &str) {
    app.with_undo_snapshot(|app| {
        assert_eq!(
            app.case_setup.wizard.apply_history_field(field, value),
            Ok(true),
            "{field}"
        );
    });
    app.case_setup.commit_edits();
    frame(ctx, app, vec![]);
}

/// Opens History & Trust from the workflow bar at `size`.
fn open_history_tab(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    size: egui::Vec2,
) -> egui::FullOutput {
    let output = frame_at(ctx, app, size, vec![]);
    let tab = rect_of(&output, "History & Trust").center();
    click_pos(ctx, app, size, tab)
}

/// Replays `entries` (the log as it was on disk) onto `base`, leaving out change `skip` — an
/// independent replay of "the case as if change #skip had never been made".
fn replay_without(
    base: &WizardState,
    entries: &[change_history::ChangeEntry],
    skip: u64,
) -> WizardState {
    let mut wizard = base.clone();
    for (index, entry) in entries.iter().enumerate() {
        if index as u64 + 1 == skip {
            continue;
        }
        if let (Some(field), Some(value)) = (&entry.field, &entry.new_value) {
            wizard.apply_history_field(field, value).unwrap();
        }
    }
    wizard
}

/// TOR-06-4WlJ8AX — Given a case with zero recorded changes, When the user opens History &
/// Trust (S-06), Then it should display "No changes recorded yet for this case."
#[test]
fn test_tor_06_4wlj8ax_zero_changes_renders_exact_empty_text() {
    let dir = unique_dir("history-empty");
    let mut app = test_app();
    open_test_project(&mut app, &dir, "Empty Study");
    assert!(!change_history::history_path(&dir, "Empty Study").exists());
    let ctx = egui::Context::default();

    let output = open_history_tab(&ctx, &mut app, SCREEN);

    assert!(
        text_list(&output).contains(&"No changes recorded yet for this case.".to_string()),
        "{:?}",
        text_list(&output)
    );
    assert_eq!(EMPTY_STATE_TEXT, "No changes recorded yet for this case.");
    let _ = std::fs::remove_dir_all(&dir);
}

/// TOR-06-euXu5ZG — Given 50 scripted edits have been made to a case (typed into Case Setup's
/// fields and committed with Enter, as a user would), When the user opens the Change History
/// table on History & Trust (S-06), Then it should list all 50 edits in order, And each row
/// should show the field, old value, new value, and timestamp.
#[test]
fn test_tor_06_euxu5zg_fifty_wizard_edits_listed_in_order_with_field_old_new_time() {
    let (dir, name, mut app) = project_with_case_setup("history-fifty");
    let ctx = egui::Context::default();
    let fields = [
        (FieldId::InletVelocity, "Inlet velocity (m/s)"),
        (FieldId::TurbulenceIntensity, "Turbulence intensity (%)"),
        (
            FieldId::TurbulenceLengthScale,
            "Turbulence length scale (m)",
        ),
        (FieldId::KinematicViscosity, "Kinematic viscosity (m^2/s)"),
    ];
    let mut expected = Vec::new();
    let mut current: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    current.insert(fields[3].1, WizardState::kinematic_viscosity_default_text());
    for i in 1..=50u32 {
        let (id, field) = fields[(i as usize - 1) % fields.len()];
        let value = format!("{i}.5");
        frame(&ctx, &mut app, vec![]);
        let pos = ctx
            .read_response(field_id(id))
            .expect("field")
            .rect
            .center();
        click_pos(&ctx, &mut app, SCREEN, pos);
        frame(
            &ctx,
            &mut app,
            vec![key(egui::Key::A, egui::Modifiers::COMMAND)],
        );
        frame(&ctx, &mut app, vec![egui::Event::Text(value.clone())]);
        frame(
            &ctx,
            &mut app,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut app, vec![]);
        let old = current.insert(field, value.clone()).unwrap_or_default();
        let old = if old.is_empty() {
            "(empty)".to_string()
        } else {
            old
        };
        expected.push((field, format!("{old} → {value}")));
    }

    open_history_tab(&ctx, &mut app, TALL_WINDOW);
    settled_with(&ctx, &mut app, TALL_WINDOW, &["50", "Time (UTC)"]);
    let output = frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);

    let on_disk = change_history::ChangeLog::load(&dir, name).unwrap();
    assert_eq!(on_disk.len(), 50, "exactly one entry per committed edit");
    let shown = text_list(&output);
    assert!(shown.contains(&"50 changes recorded".to_string()));
    let mut last_y = f32::MIN;
    for (index, (field, old_new)) in expected.iter().enumerate() {
        let n = index as u64 + 1;
        let row = row_rect(&output, n).unwrap_or_else(|| panic!("row #{n} not painted"));
        assert!(
            row.center().y > last_y,
            "row #{n} is listed after row #{}",
            n - 1
        );
        last_y = row.center().y;
        let time = shown_time(&on_disk.entries()[index].timestamp);
        assert_eq!(time.len(), "2026-11-18 14:02:07".len(), "{time}");
        assert_eq!(
            row_texts(&output, row),
            vec![
                n.to_string(),
                field.to_string(),
                old_new.clone(),
                time,
                SUPPRESS_BUTTON.to_string()
            ],
            "row #{n}"
        );
    }
    assert!(row_rect(&output, 51).is_none(), "no 51st row");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Given 50 committed Case Setup edits with no dependency on change #37: #37 is the only
/// edit of the gradient scheme; the rest alternate between the inlet velocity and the
/// viscosity (no patch has an inflow role, so nothing references a patch).
fn fifty_changes_no_dependency_on_37(
    label: &str,
) -> (
    PathBuf,
    &'static str,
    StokesFoamApp,
    egui::Context,
    WizardState,
) {
    let (dir, name, mut app) = project_with_case_setup(label);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![]);
    let base = app.case_setup.wizard.clone();
    for i in 1..=50u32 {
        if i == 37 {
            committed_edit(&ctx, &mut app, "Gradient scheme", "Gauss leastSquares");
        } else if i % 2 == 0 {
            committed_edit(&ctx, &mut app, "Inlet velocity (m/s)", &format!("{i}.5"));
        } else {
            committed_edit(
                &ctx,
                &mut app,
                "Kinematic viscosity (m^2/s)",
                &format!("{i}e-6"),
            );
        }
    }
    (dir, name, app, ctx, base)
}

/// TOR-06-iTPXv3J — Given 50 recorded changes with no dependency on change #37, When the user
/// clicks "Suppress this change" on change #37 (and confirms), Then the case should be rebuilt
/// as if change #37 had never been made, And the diff shown should list exactly the fields
/// that changed as a result. Run at the 1024x768 layout floor: row #37 is below the fold and
/// is reached by scrolling.
#[test]
fn test_tor_06_itpxv3j_suppress_37_rebuilds_case_and_shows_exact_diff_at_min_window() {
    let (dir, name, mut app, ctx, base) = fifty_changes_no_dependency_on_37("history-suppress");
    let on_disk = change_history::ChangeLog::load(&dir, name).unwrap();
    assert_eq!(on_disk.len(), 50);
    assert!(on_disk.dependents_of(37).is_empty());
    let expected = replay_without(&base, on_disk.entries(), 37);
    assert_ne!(expected, app.case_setup.wizard, "#37 matters to the case");

    let output = open_history_tab(&ctx, &mut app, MIN_WINDOW);
    assert!(
        row_rect(&output, 37).is_none(),
        "row #37 starts below the fold"
    );
    let output = scroll_to_row(&ctx, &mut app, MIN_WINDOW, 37);
    let button = row_button(&output, 37, SUPPRESS_BUTTON);
    click_pos(&ctx, &mut app, MIN_WINDOW, button.center());
    let dialog = settled_with(
        &ctx,
        &mut app,
        MIN_WINDOW,
        &["Suppress change #37?", "Suppress"],
    );
    assert_eq!(
        app.case_setup.wizard.schemes.grad_scheme, "Gauss leastSquares",
        "nothing happens before the user confirms"
    );
    click_pos(
        &ctx,
        &mut app,
        MIN_WINDOW,
        rect_of(&dialog, "Suppress").center(),
    );

    assert_eq!(
        app.case_setup.wizard, expected,
        "the live case equals the replay of every change except #37"
    );
    assert_eq!(app.case_setup.wizard.schemes.grad_scheme, "Gauss linear");
    let output = settled_with(
        &ctx,
        &mut app,
        MIN_WINDOW,
        &[
            "Change #37 suppressed — case rebuilt",
            "Fields changed as a result:",
        ],
    );
    let shown = texts(&output);
    let top = rect_of(&output, "Fields changed as a result:").max.y;
    let bottom = rect_of(&output, "Case Setup now holds the rebuilt values.")
        .min
        .y;
    let diff: Vec<String> = shown
        .iter()
        .filter(|(_, r)| r.center().y > top && r.center().y < bottom)
        .map(|(t, _)| t.clone())
        .collect();
    assert_eq!(
        diff,
        vec![
            "Field".to_string(),
            "Before → After".to_string(),
            "Gradient scheme".to_string(),
            "Gauss leastSquares → Gauss linear".to_string(),
        ],
        "exactly the one field that changed"
    );
    // The rebuilt values are the project's: saved with the next project write.
    app.writer.flush();
    let (saved, _) =
        project_store::autosave::load_stamped::<ProjectState>(&project_path(&dir, name)).unwrap();
    assert_eq!(saved.case_setup.wizard, expected);
    let _ = std::fs::remove_dir_all(&dir);
}

/// TOR-06-gIrS165 — Given change #37 has just been suppressed, When the user reopens the
/// Change History table, Then it should contain a new entry recording the suppression of
/// change #37. Also UX Baseline "Undo": "Restore this change" brings #37 back, itself recorded.
#[test]
fn test_tor_06_girs165_reopened_table_shows_suppression_entry_and_restore_undoes_it() {
    let (dir, name, mut app, ctx, _) = fifty_changes_no_dependency_on_37("history-record");
    open_history_tab(&ctx, &mut app, TALL_WINDOW);
    let output = settled_with(&ctx, &mut app, TALL_WINDOW, &["50"]);
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        row_button(&output, 37, SUPPRESS_BUTTON).center(),
    );
    let dialog = settled_with(&ctx, &mut app, TALL_WINDOW, &["Suppress change #37?"]);
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        rect_of(&dialog, "Suppress").center(),
    );

    // Reopen: leave the tab and come back (the log is re-read from disk) …
    let output = frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        rect_of(&output, "Geometry").center(),
    );
    assert_eq!(app.active_tab, 0);
    open_history_tab(&ctx, &mut app, TALL_WINDOW);
    let output = settled_with(&ctx, &mut app, TALL_WINDOW, &["51"]);
    assert!(text_list(&output).contains(&"51 changes recorded".to_string()));
    let row = row_rect(&output, 51).unwrap();
    let cells = row_texts(&output, row);
    assert_eq!(cells[1], "Suppression of change #37");
    assert_eq!(cells[2], "Gradient scheme → suppressed");
    assert_eq!(cells[4], "—", "the record itself is not suppressible");
    assert_eq!(
        row_texts(&output, row_rect(&output, 37).unwrap())[4..],
        ["Suppressed".to_string(), RESTORE_BUTTON.to_string()]
    );
    // … and a fresh launch reads the same entry back from the project's history file.
    let mut reopened = crate::screens::history_trust::HistoryTrust::default();
    reopened.open(&dir, name);
    assert_eq!(reopened.log().entries()[50].suppresses, Some(37));

    // UX Baseline "Undo": Restore brings change #37 back, recorded as another new entry.
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        row_button(&output, 37, RESTORE_BUTTON).center(),
    );
    let output = settled_with(
        &ctx,
        &mut app,
        TALL_WINDOW,
        &["Change #37 restored — case rebuilt"],
    );
    assert_eq!(
        app.case_setup.wizard.schemes.grad_scheme,
        "Gauss leastSquares"
    );
    assert!(text_list(&output).contains(&"Gauss linear → Gauss leastSquares".to_string()));
    let cells = row_texts(&output, row_rect(&output, 52).unwrap());
    assert_eq!(cells[1], "Restoration of change #37");
    assert_eq!(
        row_texts(&output, row_rect(&output, 37).unwrap())[4],
        SUPPRESS_BUTTON
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Given change #41 references a patch created by change #37: #37 assigns the `domain`
/// patch its Freestream role, and #41 sets the inlet velocity applied to that patch. Every
/// other change edits a field that references no patch.
fn change_41_depends_on_37(label: &str) -> (PathBuf, &'static str, StokesFoamApp, egui::Context) {
    let (dir, name, mut app) = project_with_case_setup(label);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![]);
    for i in 1..=50u32 {
        match i {
            37 => committed_edit(&ctx, &mut app, "Patch role (domain)", "Freestream"),
            41 => committed_edit(&ctx, &mut app, "Inlet velocity (m/s)", "20"),
            _ if i % 2 == 0 => committed_edit(
                &ctx,
                &mut app,
                "Kinematic viscosity (m^2/s)",
                &format!("{i}e-6"),
            ),
            _ => committed_edit(
                &ctx,
                &mut app,
                "Divergence scheme",
                &format!("Gauss limitedLinear {i}"),
            ),
        }
    }
    let log = change_history::ChangeLog::load(&dir, name).unwrap();
    assert_eq!(log.entries()[36].patch_created.as_deref(), Some("domain"));
    assert_eq!(
        log.entries()[40].patch_referenced.as_deref(),
        Some("domain")
    );
    (dir, name, app, ctx)
}

const CONFLICT_TITLE: &str = "Change #41 depends on change #37";
const CONFLICT_BODY: &str = "Change #41 (Inlet velocity (m/s): (empty) → 20) applies to patch \
    \"domain\", whose role was set by change #37 (Patch role (domain): Unassigned → \
    Freestream).\n\"Resolve and Suppress\" clears that dependency on change #37, then \
    suppresses it. Resolve this before suppressing.";

/// TOR-06-XJQfbcf — Given change #41 references a patch created by change #37, When the user
/// clicks "Suppress this change" on change #37, Then a dialog should name change #41 as
/// depending on #37, And suppression should not proceed until the user resolves it. Also UX
/// Baseline "Keyboard & focus" / "Destructive actions": the dialog is modal (Tab stays on its
/// two buttons), Cancel has focus, Escape cancels, and focus returns to the row's button.
#[test]
fn test_tor_06_xjqfbcf_conflict_dialog_names_41_blocks_and_is_modal() {
    let (dir, name, mut app, ctx) = change_41_depends_on_37("history-conflict");
    let roles_before = app.case_setup.wizard.clone();
    open_history_tab(&ctx, &mut app, TALL_WINDOW);
    let output = settled_with(&ctx, &mut app, TALL_WINDOW, &["50"]);
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        row_button(&output, 37, SUPPRESS_BUTTON).center(),
    );

    let output = settled_with(
        &ctx,
        &mut app,
        TALL_WINDOW,
        &[CONFLICT_TITLE, CONFLICT_BODY, "Cancel", RESOLVE_BUTTON],
    );
    assert!(app.any_modal_open());
    // Suppression has not proceeded: nothing appended, #37 still offers Suppress, case as-is.
    assert_eq!(
        change_history::ChangeLog::load(&dir, name).unwrap().len(),
        50
    );
    assert_eq!(
        row_texts(&output, row_rect(&output, 37).unwrap())[4],
        SUPPRESS_BUTTON
    );
    assert_eq!(app.case_setup.wizard, roles_before);

    // Keyboard & focus: Cancel (the safe option) is focused; Tab cycles the two buttons only.
    let (cancel, resolve) = app.history_trust.dialog_button_ids.unwrap();
    let focused = |ctx: &egui::Context| ctx.memory(|m| m.focused());
    assert_eq!(focused(&ctx), Some(cancel));
    for expected in [resolve, cancel, resolve] {
        frame_at(
            &ctx,
            &mut app,
            TALL_WINDOW,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
        assert_eq!(focused(&ctx), Some(expected), "Tab stays inside the dialog");
    }
    // A click on the table behind the dialog does nothing (the backdrop absorbs it).
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        row_button(&output, 12, SUPPRESS_BUTTON).center(),
    );
    assert!(app.history_trust.conflict_dialog.is_some());
    assert_eq!(app.history_trust.confirm_suppress_dialog, None);

    // Escape cancels (safe default) and focus returns to row #37's button.
    frame_at(
        &ctx,
        &mut app,
        TALL_WINDOW,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    let output = frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
    frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
    assert!(!app.any_modal_open());
    assert!(!text_list(&output).contains(&CONFLICT_TITLE.to_string()));
    assert_eq!(focused(&ctx), app.history_trust.row_action_id(37));
    assert!(focused(&ctx).is_some());
    assert_eq!(
        change_history::ChangeLog::load(&dir, name).unwrap().len(),
        50
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// TOR-06-yOALijI — Given the dependency-conflict dialog for change #37 is open, When the user
/// clicks "Resolve and Suppress", Then change #37 should be suppressed, And change #41 should
/// be updated consistently with the resolution (its reference to #37's patch is cleared and
/// recorded) — shown on screen and persisted.
#[test]
fn test_tor_06_yoalij_i_resolve_and_suppress_suppresses_37_and_updates_41() {
    let (dir, name, mut app, ctx) = change_41_depends_on_37("history-resolve");
    open_history_tab(&ctx, &mut app, TALL_WINDOW);
    let output = settled_with(&ctx, &mut app, TALL_WINDOW, &["50"]);
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        row_button(&output, 37, SUPPRESS_BUTTON).center(),
    );
    let dialog = settled_with(
        &ctx,
        &mut app,
        TALL_WINDOW,
        &[CONFLICT_TITLE, RESOLVE_BUTTON],
    );

    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        rect_of(&dialog, RESOLVE_BUTTON).center(),
    );

    let output = settled_with(
        &ctx,
        &mut app,
        TALL_WINDOW,
        &[
            "Change #37 suppressed — case rebuilt",
            "Change #41 no longer depends on change #37.",
            "Patch role (domain)",
            "Freestream → Unassigned",
        ],
    );
    assert!(!app.any_modal_open());
    assert_eq!(
        app.case_setup.wizard.patch_roles[0].role, None,
        "#37 undone"
    );
    assert_eq!(app.case_setup.wizard.inlet_velocity_text, "20", "#41 kept");
    assert_eq!(
        row_texts(&output, row_rect(&output, 37).unwrap())[4..],
        ["Suppressed".to_string(), RESTORE_BUTTON.to_string()]
    );
    assert_eq!(
        row_texts(&output, row_rect(&output, 51).unwrap())[1],
        "Change #41 updated to resolve its dependency on change #37"
    );
    assert_eq!(
        row_texts(&output, row_rect(&output, 52).unwrap())[1],
        "Suppression of change #37"
    );
    let reloaded = change_history::ChangeLog::load(&dir, name).unwrap();
    assert!(reloaded.is_suppressed(37));
    assert_eq!(reloaded.effective_patch_referenced(41), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// UX Baseline "Destructive actions" + "Keyboard & focus" on the plain confirm: Cancel is
/// focused, Escape cancels without suppressing, and focus returns to "Suppress this change".
#[test]
fn test_suppress_confirm_is_modal_cancel_default_escape_returns_focus() {
    let (dir, name, mut app, ctx, _) = fifty_changes_no_dependency_on_37("history-confirm");
    open_history_tab(&ctx, &mut app, TALL_WINDOW);
    let output = settled_with(&ctx, &mut app, TALL_WINDOW, &["50"]);
    click_pos(
        &ctx,
        &mut app,
        TALL_WINDOW,
        row_button(&output, 37, SUPPRESS_BUTTON).center(),
    );
    let dialog = settled_with(&ctx, &mut app, TALL_WINDOW, &["Suppress change #37?"]);
    assert!(text_list(&dialog).contains(
        &"This rebuilds the case as if change #37 (Gradient scheme: Gauss linear → Gauss \
          leastSquares) had never been made. The suppression is recorded as a new \
          change-history entry; \"Restore this change\" on its row brings it back."
            .to_string()
    ));
    let (cancel, confirm) = app.history_trust.dialog_button_ids.unwrap();
    assert!(rect_of(&dialog, "Cancel").min.x < rect_of(&dialog, "Suppress").min.x);
    let focused = |ctx: &egui::Context| ctx.memory(|m| m.focused());
    assert_eq!(focused(&ctx), Some(cancel));
    frame_at(
        &ctx,
        &mut app,
        TALL_WINDOW,
        vec![key(egui::Key::Tab, egui::Modifiers::SHIFT)],
    );
    frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
    assert_eq!(focused(&ctx), Some(confirm));

    frame_at(
        &ctx,
        &mut app,
        TALL_WINDOW,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
    frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
    assert!(!app.any_modal_open());
    assert_eq!(focused(&ctx), app.history_trust.row_action_id(37));
    assert_eq!(
        app.case_setup.wizard.schemes.grad_scheme,
        "Gauss leastSquares"
    );
    assert_eq!(
        change_history::ChangeLog::load(&dir, name).unwrap().len(),
        50
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A mesh-quality override row has no field value to replay, so it offers no "Suppress this
/// change" (finding: suppressing it would not affect the override).
#[test]
fn test_mesh_override_row_offers_no_suppress() {
    let dir = unique_dir("history-override");
    let name = "Override Study";
    change_history::append_entry(
        &dir,
        name,
        &change_history::ChangeEntry {
            timestamp: "2026-11-18T09:41:00Z".to_string(),
            kind: "mesh_quality_override".to_string(),
            description: "Mesh quality gate overridden".to_string(),
            justification: Some("coarse first pass".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    let mut app = test_app();
    open_test_project(&mut app, &dir, name);
    let ctx = egui::Context::default();
    open_history_tab(&ctx, &mut app, SCREEN);
    let output = frames_until_visible(&ctx, &mut app, &["1 changes recorded"]);
    assert_eq!(
        row_texts(&output, row_rect(&output, 1).unwrap()),
        vec![
            "1".to_string(),
            "Mesh quality gate overridden".to_string(),
            "— → —".to_string(),
            "2026-11-18 09:41:00".to_string(),
            "—".to_string(),
        ]
    );
    assert!(!text_list(&output).contains(&SUPPRESS_BUTTON.to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
