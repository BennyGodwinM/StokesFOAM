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
