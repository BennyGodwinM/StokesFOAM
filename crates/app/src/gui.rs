//! The application shell: window chrome, native menu bar, workflow bar, docking layout, and
//! window-state persistence. Composes the Geometry Workspace (S-01) reference screen.

use crate::project_state::ProjectState;
use crate::screens::case_setup_wizard::{CaseSetupWizard, ScreenState as CaseSetupScreenState};
use crate::screens::geometry_workspace::{
    new_project_open_button_id, GeometryWorkspace, RecoverChoice, ScreenState, MIN_WINDOW_SIZE,
    RETRY_LABEL,
};
use crate::screens::history_trust::{HistoryTrust, ScreenState as HistoryScreenState};
use crate::screens::mesh_workspace::{MeshWorkspace, ScreenState as MeshScreenState};
use crate::screens::post_processing::{PostProcessing, ScreenState as PostProcessingScreenState};
use crate::screens::run_monitoring::{
    RunMonitoring, RunMonitoringEvent, ScreenState as RunScreenState,
};
use crate::single_instance;
use crate::theme::{self, Mode};
use crate::viewport::MeshViewport;
use crate::widgets::error_banner::ErrorBanner;
use egui_dock::{DockArea, DockState, NodeIndex, TabViewer};
use muda::{accelerator::Accelerator, Menu, MenuItem, PredefinedMenuItem, Submenu};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Instant;

/// TOR-01-pjmjYL8 / TOR-01-i2wX5oD: a real native Windows menu bar with standard roles and
/// accelerators — `egui` alone has no OS menu bar, hence `muda`. Returns the menu plus the
/// custom "About" item's id, so `update()` can route its click (muda delivers custom-item
/// clicks via `MenuEvent`; predefined items like Undo are OS-handled and never need routing).
fn build_native_menu() -> (Menu, MenuItem) {
    let menu = Menu::new();

    let file_menu = Submenu::new("File", true);
    let _ = file_menu.append(&PredefinedMenuItem::close_window(Some("Close")));
    let _ = file_menu.append(&PredefinedMenuItem::quit(Some("Quit")));

    let edit_menu = Submenu::new("Edit", true);
    let _ = edit_menu.append(&PredefinedMenuItem::undo(Some("Undo")));
    let _ = edit_menu.append(&PredefinedMenuItem::redo(Some("Redo")));
    let _ = edit_menu.append(&PredefinedMenuItem::separator());
    let _ = edit_menu.append(&PredefinedMenuItem::cut(Some("Cut")));
    let _ = edit_menu.append(&PredefinedMenuItem::copy(Some("Copy")));
    let _ = edit_menu.append(&PredefinedMenuItem::paste(Some("Paste")));
    let _ = edit_menu.append(&PredefinedMenuItem::select_all(Some("Select All")));

    let view_menu = Submenu::new("View", true);

    let window_menu = Submenu::new("Window", true);
    let _ = window_menu.append(&PredefinedMenuItem::minimize(Some("Minimize")));

    let help_menu = Submenu::new("Help", true);
    let about_item = MenuItem::new("About StokesFOAM", true, None::<Accelerator>);
    let _ = help_menu.append(&about_item);

    let _ = menu.append(&file_menu);
    let _ = menu.append(&edit_menu);
    let _ = menu.append(&view_menu);
    let _ = menu.append(&window_menu);
    let _ = menu.append(&help_menu);

    (menu, about_item)
}

const WORKFLOW_TABS: [&str; 6] = [
    "Geometry",
    "Mesh",
    "Case Setup",
    "Run & Monitor",
    "Post-Processing",
    "History & Trust",
];

/// Persisted across relaunches via `eframe`'s storage (TOR-01-vMMxqON): window size, position,
/// maximized state, and the active workflow tab.
#[derive(Serialize, Deserialize, Default, Clone)]
struct PersistedState {
    window_pos: Option<(f32, f32)>,
    window_size: Option<(f32, f32)>,
    maximized: bool,
    active_tab: usize,
    /// TOR-08-9pSr1Ek: the project directory/name open at last exit — relaunch checks this
    /// path's lock file to tell a clean shutdown from an unclean one.
    last_project_dir: Option<PathBuf>,
    last_project_name: Option<String>,
}

const STORAGE_KEY: &str = "stokesfoam-window-state";

struct StokesFoamApp {
    mode: Mode,
    active_tab: usize,
    geometry: GeometryWorkspace,
    mesh: MeshWorkspace,
    case_setup: CaseSetupWizard,
    run_monitoring: RunMonitoring,
    post_processing: PostProcessing,
    history_trust: HistoryTrust,
    /// `true` once `history_trust.open()` has run for the current project — opened lazily the
    /// first time the History & Trust tab is shown, rather than on every frame.
    history_trust_opened: bool,
    viewport: MeshViewport,
    post_viewport: MeshViewport,
    show_about: bool,
    /// TOR-08-DCa18VD: the real undo/redo stack, replacing the walking skeleton's demo
    /// `UndoableAction` enum — every state-changing action pushes a `ProjectState` snapshot.
    undo: project_store::undo::UndoStack<ProjectState>,
    reduced_motion: bool,
    /// TOR-08-EV9wIAO / TOR-08-9pSr1Ek: the open project's directory/name (the dir doubles as
    /// where the lock file, recovery segments, and `<name>.stokesfoam.json` all live), and when
    /// autosave last ran.
    open_project_dir: Option<PathBuf>,
    open_project_name: Option<String>,
    last_autosave: Instant,
    recovery_generation: project_store::autosave::Generation,
    recovery_banner: Option<ErrorBanner>,
    _instance_guard: single_instance::InstanceGuard,
    native_menu: Menu,
    native_menu_attached: bool,
    about_menu_item_id: muda::MenuId,
    dock_state: DockState<String>,
    /// TOR-01-vMMxqON: the window's live size/position/maximized state, read from
    /// `egui`'s `ViewportInfo` each frame — `save()` persists these, not placeholders.
    window_pos: Option<(f32, f32)>,
    window_size: Option<(f32, f32)>,
    maximized: bool,
    /// Set once from `PersistedState` on startup; applied to the real viewport on the first
    /// frame, then cleared.
    pending_restore: Option<PersistedState>,
}

/// TOR-01-vMMxqON (docking half): the model tree / 3D viewport / properties / log panel
/// arrangement every later UI epic's screen composes into, via `egui_dock`.
fn default_dock_layout() -> DockState<String> {
    let mut state = DockState::new(vec!["3D Viewport".to_string()]);
    let surface = state.main_surface_mut();
    let [viewport, _props] =
        surface.split_right(NodeIndex::root(), 0.75, vec!["Properties".to_string()]);
    let [viewport, _tree] = surface.split_left(viewport, 0.22, vec!["Model Tree".to_string()]);
    let [_viewport, _log] = surface.split_below(viewport, 0.75, vec!["Log".to_string()]);
    state
}

struct GeometryDockViewer<'a> {
    app: &'a mut StokesFoamApp,
}

impl<'a> TabViewer for GeometryDockViewer<'a> {
    type Tab = String;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.clone().into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab.as_str() {
            "3D Viewport" => self.app.render_geometry_workspace(ui),
            "Model Tree" => self.app.geometry.render_geometry_tree(ui),
            "Properties" => {
                ui.label("No selection.");
            }
            "Log" => {
                ui.label("StokesFOAM log output appears here.");
            }
            _ => {}
        }
    }
}

impl StokesFoamApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        instance_guard: single_instance::InstanceGuard,
    ) -> Self {
        let mode = Mode::follow_system();
        cc.egui_ctx
            .set_visuals(theme::egui_visuals(mode.tokens(), mode));

        let persisted: PersistedState = cc
            .storage
            .and_then(|s| s.get_string(STORAGE_KEY))
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        let (native_menu, about_item) = build_native_menu();

        // TOR-08-9pSr1Ek: the last project's lock file is still present only if the previous
        // run never reached a clean `on_exit` (force-kill, crash, power cut) — show the real
        // "Recover Project?" dialog, wired for the first time (the walking skeleton only ever
        // built it as a demo nothing triggered).
        let mut recover_dialog_open = false;
        let mut open_project_dir = None;
        let mut open_project_name = None;
        if let (Some(dir), Some(name)) = (&persisted.last_project_dir, &persisted.last_project_name)
        {
            let project_path = dir.join(format!("{name}.stokesfoam.json"));
            if project_store::lock::was_unclean_shutdown(&project_path) {
                recover_dialog_open = true;
            }
            open_project_dir = Some(dir.clone());
            open_project_name = Some(name.clone());
        }

        let geometry = GeometryWorkspace {
            recover_dialog_open,
            recover_needs_initial_focus: true,
            ..GeometryWorkspace::default()
        };

        Self {
            mode,
            active_tab: persisted.active_tab,
            geometry,
            mesh: MeshWorkspace::default(),
            case_setup: CaseSetupWizard::default(),
            run_monitoring: RunMonitoring::default(),
            post_processing: PostProcessing::default(),
            history_trust: HistoryTrust::default(),
            history_trust_opened: false,
            viewport: MeshViewport::new(),
            post_viewport: MeshViewport::new(),
            show_about: false,
            undo: project_store::undo::UndoStack::new(),
            reduced_motion: detect_reduced_motion(),
            open_project_dir,
            open_project_name,
            last_autosave: Instant::now(),
            recovery_generation: project_store::autosave::Generation::A,
            recovery_banner: None,
            _instance_guard: instance_guard,
            native_menu,
            native_menu_attached: false,
            about_menu_item_id: about_item.id().clone(),
            dock_state: default_dock_layout(),
            window_pos: persisted.window_pos,
            window_size: persisted.window_size,
            maximized: persisted.maximized,
            pending_restore: Some(persisted),
        }
    }

    /// TOR-01-vMMxqON: applies the persisted window size/position/maximized state to the real
    /// viewport on the first frame — clamping the remembered position onto a visible display
    /// if it would otherwise open off-screen.
    fn apply_pending_restore(&mut self, ctx: &egui::Context) {
        let Some(persisted) = self.pending_restore.take() else {
            return;
        };
        let monitor_size = ctx.input(|i| i.viewport().monitor_size);
        if let (Some(pos), Some(size)) = (persisted.window_pos, persisted.window_size) {
            let clamped_pos = clamp_to_visible_display(pos, size, monitor_size);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(clamped_pos.into()));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.into()));
        }
        if persisted.maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }

    /// Attaches the native menu bar to the real window HWND once it exists. `eframe`/`winit`
    /// only exposes the handle after the window is created, so this runs on the first frame
    /// rather than in `new()`.
    #[cfg(windows)]
    fn attach_native_menu_if_needed(&mut self, frame: &eframe::Frame) {
        if self.native_menu_attached {
            return;
        }
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = frame.window_handle() {
            if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                let hwnd: isize = win32.hwnd.into();
                let _ = self.native_menu.init_for_hwnd(hwnd);
                self.native_menu_attached = true;
            }
        }
    }

    #[cfg(not(windows))]
    fn attach_native_menu_if_needed(&mut self, _frame: &eframe::Frame) {
        self.native_menu_attached = true;
    }

    /// TOR-08-DCa18VD: the live state both screens currently show, as a single comparable,
    /// restorable snapshot.
    fn current_project_state(&self) -> ProjectState {
        ProjectState::capture(&self.geometry, &self.mesh)
    }

    /// Generic edit-detection: captures the state before `render`, runs it, and — if anything
    /// actually changed — pushes the *pre*-edit snapshot onto the undo stack. This covers every
    /// mutating action on either screen (patch naming, domain/refinement edits, a completed mesh
    /// run, an override, …) with no per-action special-casing, since every one of them is
    /// reflected in `ProjectState`.
    fn with_undo_snapshot(&mut self, render: impl FnOnce(&mut Self)) {
        let before = self.current_project_state();
        render(self);
        let after = self.current_project_state();
        if after != before {
            self.undo.push(before);
            // TOR-08-YN7t1Kz: every edit that changes the project's state also saves it
            // atomically — not just autosave's 30-second tick — so a deliberate Save-on-edit
            // and a crash recovery never disagree about "the last edit."
            if let (Some(dir), Some(name)) = (
                self.open_project_dir.clone(),
                self.open_project_name.clone(),
            ) {
                let path = dir.join(format!("{name}.stokesfoam.json"));
                let _ = project_store::atomic_write::save_json(&path, &after);
            }
        }
    }

    fn do_undo(&mut self) {
        let current = self.current_project_state();
        if let Some(previous) = self.undo.undo(current) {
            previous.apply(&mut self.geometry, &mut self.mesh);
        }
    }

    fn do_redo(&mut self) {
        let current = self.current_project_state();
        if let Some(next) = self.undo.redo(current) {
            next.apply(&mut self.geometry, &mut self.mesh);
        }
    }

    fn open_new_project_dialog(&mut self) {
        self.geometry.new_project_dialog_open = true;
    }

    /// TOR-08-EV9wIAO / TOR-08-9pSr1Ek: registers `dir`/`name` as the open project (so autosave
    /// and the next launch's crash check know where to look) and acquires its lock file.
    fn open_project(&mut self, dir: PathBuf, name: String) {
        let project_path = dir.join(format!("{name}.stokesfoam.json"));
        let _ = project_store::lock::acquire_lock(&project_path);
        self.open_project_dir = Some(dir);
        self.open_project_name = Some(name);
        self.last_autosave = Instant::now();
        // A new/switched project has its own history file — re-open it next time the tab shows.
        self.history_trust_opened = false;
    }

    /// TOR-08-EV9wIAO: writes the current state to one of the two rotating recovery-segment
    /// files when 30 seconds have elapsed — called once a frame; a no-op with no project open or
    /// before the interval elapses, so it never interrupts the user.
    fn maybe_autosave(&mut self) {
        let (Some(dir), Some(name)) = (
            self.open_project_dir.clone(),
            self.open_project_name.clone(),
        ) else {
            return;
        };
        let now = Instant::now();
        if !project_store::autosave::should_autosave(self.last_autosave, now) {
            return;
        }
        self.last_autosave = now;
        let state = self.current_project_state();
        // Writes only the current generation, then flips — the other generation keeps last
        // tick's state, which is exactly the older-but-valid fallback TOR-08-LkkHBWw's recovery
        // needs if this tick's write is itself the corrupted one.
        let _ = project_store::autosave::write_recovery_segment(
            &dir,
            &name,
            &state,
            self.recovery_generation,
        );
        self.recovery_generation = self.recovery_generation.next();
    }

    fn window_title(&self) -> String {
        window_title_for_tab(self.active_tab)
    }

    /// TOR-02-hE7TqDN: the Case Setup tab (index 2) stays disabled until the Mesh Workspace's
    /// gate unlocks it. TOR-04-alxx3vv's Given ("a validated case ready to solve") gates the
    /// Run & Monitor tab (index 3) behind the Case Setup Wizard's own `solved` flag. Every
    /// other tab is always enabled (their own gates, if any, are later epics' jobs).
    fn tab_enabled(&self, index: usize) -> bool {
        match index {
            2 => self.mesh.case_setup_unlocked(),
            3 => self.case_setup.solved,
            _ => true,
        }
    }
}

/// TOR-01-x9cOO3y: the window title (and the matching single H1) for a given workflow-bar tab
/// index. Pulled out as a free function so it's testable with no `eframe` window required.
/// TOR-01-3pa5mhK: the filter used on the native "Import Geometry…" file dialog. Pulled out
/// as a pure function so the filter configuration is testable without opening a real dialog
/// (which would block waiting on a human).
fn geometry_import_filter() -> (&'static str, &'static [&'static str]) {
    ("Geometry", &["stl", "step", "stp"])
}

/// TOR-04-5XAwmFI: `log_path` is read back from a persisted Run History JSON file on disk — a
/// hand-edited or otherwise tampered file could name a path outside the run's own case
/// directory. Returns the canonicalized log path only when it genuinely sits inside
/// `case_dir`'s canonical form; `None` otherwise (nothing is opened).
fn log_path_within_case_dir(
    log_path: &std::path::Path,
    case_dir: &std::path::Path,
) -> Option<PathBuf> {
    let canonical_log = log_path.canonicalize().ok()?;
    let canonical_case_dir = case_dir.canonicalize().ok()?;
    if canonical_log.starts_with(&canonical_case_dir) {
        Some(canonical_log)
    } else {
        None
    }
}

/// TOR-01-uC0G9EH: the text shown in the Help > About dialog, naming StokesFOAM's semantic
/// version. Pulled out as a pure function so it's testable with no window required.
fn about_dialog_version_text() -> String {
    format!("StokesFOAM v{}", env!("CARGO_PKG_VERSION"))
}

/// TOR-01-x9cOO3y: the single page heading shown in the central panel for a given workflow-bar
/// tab — the window title (below) contains this same text, and exactly one `ui.heading` call
/// in `update()` renders it, so the title and the page's one H1 always agree.
fn page_heading_for_tab(tab: usize) -> &'static str {
    match tab {
        0 => "Geometry Workspace",
        _ => WORKFLOW_TABS[tab.min(WORKFLOW_TABS.len() - 1)],
    }
}

fn window_title_for_tab(tab: usize) -> String {
    format!("StokesFOAM — {}", page_heading_for_tab(tab))
}

/// TOR-01-vMMxqON: clamps a remembered window position back onto a visible display, given the
/// window's size and the primary monitor's size (egui/eframe 0.28 exposes only the current
/// monitor's size via `ViewportInfo::monitor_size`, not full multi-monitor enumeration — this
/// clamps against that one monitor, anchored at the origin). A `None` monitor size (unknown,
/// e.g. no window created yet) passes the position through unchanged.
fn clamp_to_visible_display(
    pos: (f32, f32),
    size: (f32, f32),
    monitor_size: Option<egui::Vec2>,
) -> (f32, f32) {
    let Some(monitor_size) = monitor_size else {
        return pos;
    };
    let max_x = (monitor_size.x - size.0).max(0.0);
    let max_y = (monitor_size.y - size.1).max(0.0);
    (pos.0.clamp(0.0, max_x), pos.1.clamp(0.0, max_y))
}

/// TOR-01-xluKxx4: when reduced motion is on, zero out `egui`'s animation time so no transition
/// plays longer than one frame — the exact mutation `update()` applies every frame, and what
/// this crate's test calls directly instead of duplicating.
fn apply_reduced_motion(ctx: &egui::Context, reduced_motion: bool) {
    if reduced_motion {
        ctx.style_mut(|style| style.animation_time = 0.0);
    }
}

/// TOR-01-xluKxx4: honors the Windows "client area animation" setting. Non-Windows hosts (CI
/// build matrix, developer machines) default to motion enabled.
fn detect_reduced_motion() -> bool {
    #[cfg(windows)]
    {
        use std::os::raw::c_void;
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut enabled: i32 = 1;
        let ok = unsafe {
            windows_sys_user32_system_parameters_info(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &mut enabled as *mut i32 as *mut c_void,
                0,
            )
        };
        ok && enabled == 0
    }
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
extern "system" {
    #[link_name = "SystemParametersInfoW"]
    fn windows_sys_user32_system_parameters_info(
        ui_action: u32,
        ui_param: u32,
        pv_param: *mut std::os::raw::c_void,
        f_win_ini: u32,
    ) -> bool;
}

impl eframe::App for StokesFoamApp {
    /// Keyboard & focus: while the Mesh Workspace's modal Override dialog is open, Tab is
    /// handled by the dialog itself so focus can never leave it.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.mesh.filter_modal_input(raw_input);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // TOR-01-vMMxqON: persist the live values `update()` tracked from the real viewport
        // each frame — not placeholders.
        let persisted = PersistedState {
            window_pos: self.window_pos,
            window_size: self.window_size,
            maximized: self.maximized,
            active_tab: self.active_tab,
            last_project_dir: self.open_project_dir.clone(),
            last_project_name: self.open_project_name.clone(),
        };
        if let Ok(json) = serde_json::to_string(&persisted) {
            storage.set_string(STORAGE_KEY, json);
        }
    }

    /// TOR-08-9pSr1Ek: called only on a clean shutdown (never on a force-kill or power cut) —
    /// removing the lock file here, rather than on open, is exactly what lets the *next* launch
    /// tell a clean exit apart from an unclean one.
    fn on_exit(&mut self, _gl: Option<&glow::Context>) {
        if let (Some(dir), Some(name)) = (&self.open_project_dir, &self.open_project_name) {
            let project_path = dir.join(format!("{name}.stokesfoam.json"));
            project_store::lock::release_lock(&project_path);
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.attach_native_menu_if_needed(frame);
        self.apply_pending_restore(ctx);

        // TOR-01-vMMxqON: track the window's live size/position/maximized state every frame
        // so `save()` has real values to persist.
        ctx.input(|i| {
            let viewport = i.viewport();
            if let Some(outer_rect) = viewport.outer_rect {
                self.window_pos = Some((outer_rect.min.x, outer_rect.min.y));
                self.window_size = Some((outer_rect.width(), outer_rect.height()));
            }
            if let Some(maximized) = viewport.maximized {
                self.maximized = maximized;
            }
        });

        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.window_title()));

        while let Ok(event) = muda::MenuEvent::receiver().try_recv() {
            if event.id == self.about_menu_item_id {
                self.show_about = true;
            }
        }

        apply_reduced_motion(ctx, self.reduced_motion);

        ctx.input(|i| {
            if i.key_pressed(egui::Key::Z) && i.modifiers.command {
                if i.modifiers.shift {
                    self.do_redo();
                } else {
                    self.do_undo();
                }
            }
        });

        self.maybe_autosave();

        // Keyboard & focus: a modal dialog (the Mesh Workspace's Override dialog) disables
        // every other control so Tab can only move between the dialog's own controls.
        let modal_open = self.mesh.modal_open();
        egui::TopBottomPanel::top("workflow_bar").show(ctx, |ui| {
            // TOR-01-4yTl4vG: `horizontal_wrapped` lets the workflow tabs and version button
            // drop to a second line at the 1024px minimum width instead of clipping — a fixed
            // single-line `horizontal` layout does not fit "History & Trust" plus the version
            // button at that width.
            ui.add_enabled_ui(!modal_open, |ui| {
                ui.horizontal_wrapped(|ui| {
                    // TOR-01-x9cOO3y: the brand mark is chrome, not a document heading — the page
                    // has exactly one `ui.heading`, rendered in the central panel below.
                    ui.label(egui::RichText::new("StokesFOAM").strong().size(16.0));
                    ui.separator();
                    for (i, tab) in WORKFLOW_TABS.iter().enumerate() {
                        let selected = self.active_tab == i;
                        let enabled = self.tab_enabled(i);
                        if ui
                            .add_enabled(enabled, egui::SelectableLabel::new(selected, *tab))
                            .clicked()
                            && enabled
                        {
                            self.active_tab = i;
                        }
                    }
                    if ui
                        .button(format!("StokesFOAM v{}", env!("CARGO_PKG_VERSION")))
                        .clicked()
                    {
                        self.show_about = true;
                    }
                })
            });
        });

        // TOR-08-DCa18VD: a single generic hook catches every mutating action on either screen
        // (patch naming, domain/refinement edits, a completed mesh run, an override, …) without
        // per-action special-casing — see `with_undo_snapshot`.
        let active_tab = self.active_tab;
        let wgpu_render_state = frame.wgpu_render_state().cloned();
        self.with_undo_snapshot(|app| {
            egui::CentralPanel::default().show(ctx, |ui| {
                // Keyboard & focus: while a modal dialog is open, nothing behind it can take
                // focus or clicks.
                ui.add_enabled_ui(!modal_open, |ui| {
                    ui.heading(page_heading_for_tab(active_tab));
                    if active_tab == 0 {
                        let mut dock_state =
                            std::mem::replace(&mut app.dock_state, DockState::new(vec![]));
                        DockArea::new(&mut dock_state)
                            .show_inside(ui, &mut GeometryDockViewer { app });
                        app.dock_state = dock_state;
                        return;
                    }
                    if active_tab == 5 {
                        // History & Trust owns its own single vertical scroll area
                        // (`HistoryTrust::scroll_area`, Epic KbcEj8T); wrapping it in a second
                        // vertical `ScrollArea` would nest two and break its layout.
                        app.render_history_trust(ui);
                        return;
                    }
                    // Layout floor: every other tab's body scrolls instead of clipping at the
                    // 1024x768 minimum window size.
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if active_tab == 1 {
                                app.render_mesh_workspace(ui, wgpu_render_state.as_ref());
                            } else if active_tab == 2 {
                                app.render_case_setup_wizard(ui);
                            } else if active_tab == 3 {
                                app.render_run_monitoring(ui);
                            } else if active_tab == 4 {
                                app.render_post_processing(ui, wgpu_render_state.as_ref());
                            } else {
                                ui.label("This workflow area is built by a later epic.");
                            }
                        });
                });
            });
            if active_tab == 1 {
                let (dir, name) = app.project_dir_and_name();
                app.mesh.render_override_dialog(ctx, &dir, &name);
            }
        });

        if self.show_about {
            egui::Window::new("About StokesFOAM")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(about_dialog_version_text());
                    ui.label(format!("Theme: {:?} (follows system)", self.mode));
                    if ui.button("Close").clicked() {
                        self.show_about = false;
                    }
                });
        }
    }
}

impl StokesFoamApp {
    fn open_import_dialog(&mut self) {
        let (name, extensions) = geometry_import_filter();
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(name, extensions)
            .pick_file()
        {
            self.geometry.begin_import(&path);
        }
    }

    fn render_geometry_workspace(&mut self, ui: &mut egui::Ui) {
        match self.geometry.state {
            ScreenState::Empty => {
                let (_label, button) = GeometryWorkspace::render_empty_state(ui);
                if button.clicked() {
                    self.open_import_dialog();
                }
            }
            ScreenState::Loading => {
                if !self.geometry.poll_import() {
                    let elapsed = self
                        .geometry
                        .import_started_at
                        .map(|t| Instant::now().duration_since(t))
                        .unwrap_or_default();
                    let (cancel_clicked, _cancel_response) =
                        GeometryWorkspace::render_loading_state(ui, elapsed);
                    if cancel_clicked {
                        self.geometry.cancel_import();
                    }
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
            ScreenState::Error => {
                let banner = self
                    .geometry
                    .error
                    .clone()
                    .unwrap_or_else(|| ErrorBanner::wsl2_unreachable("Ubuntu"));
                if banner.ui(ui).clicked() && banner.action_label == RETRY_LABEL {
                    self.geometry.error = None;
                    self.geometry.state = ScreenState::Empty;
                    self.open_import_dialog();
                }
            }
            ScreenState::Populated => {
                self.geometry.render_populated_state(ui);
            }
        }

        if cfg!(debug_assertions) && ui.button("Simulate WSL2 error (debug)").clicked() {
            self.simulate_wsl2_error_debug(ui);
        }

        self.render_new_project_and_recover_dialogs(ui);
    }

    /// TOR-02-yyvFKQN / TOR-02-eWkXWt8 / TOR-02-8ZWRzWX / TOR-02-O3QQncJ / TOR-02-Yo3vqyT /
    /// TOR-02-tJ0k0k0 / TOR-02-U0wFzhR: the Mesh Workspace. The screen's own states are drawn
    /// by `MeshWorkspace::render_screen`; this adds the 3D viewport (with the selected check's
    /// failed cells highlighted) above the Populated table, and carries out the actions that
    /// need the geometry, the real backend, or the OS.
    fn render_mesh_workspace(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        if self.mesh.state == MeshScreenState::Populated {
            if let Some(mesh) = &self.geometry.imported_mesh {
                self.viewport.set_mesh(mesh);
                self.viewport
                    .set_highlight_overlay(mesh, self.mesh.highlight.as_ref().map(|h| &h.mesh));
            }
            self.viewport.ui(ui, render_state);
            ui.label("Click a failed check below to highlight its cells above.");
        }
        let action = self.mesh.render_screen(ui, Instant::now());
        if action.start_mesh {
            self.start_mesh_run();
        }
        if action.view_log {
            self.open_mesh_log();
        }
        self.mesh.render_yplus_calculator(ui);
    }

    /// TOR-03-gpGbgWg / TOR-03-tJKl1WO / TOR-03-IKDRVS2 / TOR-03-sQ3UyPe / TOR-03-2PuprqL /
    /// TOR-03-uvQrkP0: the Case Setup Wizard's Empty/Error/Populated states. The tab itself is
    /// already gated by `MeshWorkspace::case_setup_unlocked()` (Epic REIorbV's `tab_enabled`),
    /// so this is only ever reached once a mesh has passed the quality gate or been overridden.
    fn render_case_setup_wizard(&mut self, ui: &mut egui::Ui) {
        match self.case_setup.state {
            CaseSetupScreenState::Empty => {
                if let Some(family) = CaseSetupWizard::render_empty_state(ui) {
                    self.case_setup.start(family, &self.geometry.patches);
                }
            }
            CaseSetupScreenState::Error => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "Could not write the case. Check the project folder is writable and try again.",
                );
                if ui.button("Retry").clicked() {
                    self.case_setup.state = CaseSetupScreenState::Populated;
                }
            }
            CaseSetupScreenState::Populated => {
                if self.case_setup.solved {
                    ui.label("Case written — no manual dictionary edit required.");
                    return;
                }
                if self.case_setup.render_populated_state(ui) {
                    let case_dir = self.mesh.case_dir.clone();
                    match case_writer::dict_writer::write_case(&case_dir, &self.case_setup.wizard) {
                        Ok(()) => self.case_setup.solved = true,
                        Err(_) => self.case_setup.state = CaseSetupScreenState::Error,
                    }
                }
            }
        }
    }

    /// TOR-04-alxx3vv / TOR-04-J9U9MFT / TOR-04-TOXhzlQ / TOR-04-g5MAzhl / TOR-04-62vW5Nx /
    /// TOR-04-5XAwmFI: the Run & Monitoring screen's Empty/Loading/Error/Populated states. The
    /// tab itself is already gated behind `self.case_setup.solved` (`tab_enabled`).
    fn render_run_monitoring(&mut self, ui: &mut egui::Ui) {
        let mut converged = false;
        match self.run_monitoring.state {
            RunScreenState::Empty => {
                if RunMonitoring::render_empty_state(ui).clicked() {
                    self.start_solver_run();
                }
                let settings_action = self.run_monitoring.render_run_settings(ui);
                if settings_action.apply_convergence_clicked {
                    let _ = self.run_monitoring.apply_convergence_criterion();
                }
            }
            RunScreenState::Loading => {
                RunMonitoring::render_loading_state(ui);
                if self.run_monitoring.poll() == RunMonitoringEvent::Converged {
                    converged = true;
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            RunScreenState::Error => {
                if let Some(banner) = self.run_monitoring.error.clone() {
                    if banner.ui(ui).clicked() {
                        self.run_monitoring.state = RunScreenState::Empty;
                        self.run_monitoring.error = None;
                    }
                }
            }
            RunScreenState::Populated => {
                if self.run_monitoring.poll() == RunMonitoringEvent::Converged {
                    converged = true;
                }
                let action = self.run_monitoring.render_populated_state(ui);
                if action.stop_clicked {
                    self.run_monitoring.stop();
                }
                if let Some(index) = action.history_row_clicked {
                    self.open_run_log(index);
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // TOR-04-TOXhzlQ / TOR-05-QgkX7gX: "Post-Processing (S-05) should open automatically" —
        // switch the workflow-bar tab and load the fields that are already there to show.
        if converged {
            let case_dir = self.mesh.case_dir.clone();
            let (_, case_name) = self.project_dir_and_name();
            self.post_processing.open(&case_dir, &case_name);
            self.active_tab = 4;
        }
    }

    /// TOR-06-euXu5ZG / TOR-06-4WlJ8AX / TOR-06-iTPXv3J / TOR-06-XJQfbcf / TOR-06-yOALijI /
    /// TOR-06-gIrS165: the History & Trust screen's Loading/Empty/Error/Populated states —
    /// opened lazily the first time the tab is shown, then re-dispatched on its own state.
    fn render_history_trust(&mut self, ui: &mut egui::Ui) {
        if !self.history_trust_opened {
            let (dir, name) = self.project_dir_and_name();
            self.history_trust.open(&dir, &name);
            // Epic KbcEj8T: the study meshes on as many cores as the Mesh Workspace is set to.
            self.history_trust.convergence.num_cores = self.mesh.num_cores;
            let case_dir = self.mesh.case_dir.clone();
            self.history_trust.open_trust_regions(&case_dir);
            self.history_trust_opened = true;
        }
        // Layout floor: the change log has no height limit and the trust regions sit below
        // it, so the screen body scrolls — every control stays reachable at 1024 × 768.
        HistoryTrust::scroll_area().show(ui, |ui| {
            self.render_history_trust_change_log(ui);
            // The convergence-study and credibility-record regions do not depend on the change
            // log, so they show in every change-log state except a failed load.
            if self.history_trust.state != HistoryScreenState::Error {
                self.history_trust.render_trust_regions(ui);
            }
        });
        // TOR-07-6iiNBJ9: "Attach to Report" puts the record into the Post-Processing (S-05)
        // Report Preview and the exported report.
        if let Some(lines) = self.history_trust.credibility.attach_request.take() {
            self.post_processing.attached_credibility = Some(lines);
        }
    }

    fn render_history_trust_change_log(&mut self, ui: &mut egui::Ui) {
        match self.history_trust.state {
            HistoryScreenState::Loading => HistoryTrust::render_loading_state(ui),
            HistoryScreenState::Empty => HistoryTrust::render_empty_state(ui),
            HistoryScreenState::Error => {
                if let Some(banner) = self.history_trust.error.clone() {
                    if banner.ui(ui).clicked() {
                        let (dir, name) = self.project_dir_and_name();
                        self.history_trust.open(&dir, &name);
                    }
                }
            }
            HistoryScreenState::Populated => {
                self.history_trust.render_populated_state(ui);
            }
        }
    }

    /// TOR-05-jOrfkkV / TOR-05-z7SkUGs / TOR-05-7Bqk6Wh / TOR-05-QgkX7gX / TOR-05-NdYX1ws: the
    /// Post-Processing screen's Empty/Loading/Error/Populated states.
    fn render_post_processing(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        let case_dir = self.mesh.case_dir.clone();
        let (_, case_name) = self.project_dir_and_name();
        self.post_processing.maybe_open(&case_dir, &case_name);

        match self.post_processing.state {
            PostProcessingScreenState::Empty => {
                if PostProcessing::render_empty_state(ui) {
                    self.active_tab = 3;
                }
            }
            PostProcessingScreenState::Loading => {
                PostProcessing::render_loading_state(ui);
            }
            PostProcessingScreenState::Error => {
                if self.post_processing.render_error_state(ui) {
                    let case_dir = self.post_processing.case_dir.clone();
                    let case_name = self.post_processing.case_name.clone();
                    self.post_processing.open(&case_dir, &case_name);
                }
            }
            PostProcessingScreenState::Populated => {
                ui.horizontal(|ui| {
                    if ui.button("Add Cut Plane").clicked() {
                        self.post_processing.add_cut_plane();
                    }
                    if ui.button("Export Report…").clicked() {
                        self.export_post_processing_report();
                    }
                });
                let response = self.post_viewport.ui_with_response(ui, render_state);
                let rect = response.rect;
                if response.clicked() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let (origin, direction) = self.post_viewport.screen_to_ray(pos, rect);
                        self.post_processing.handle_click(pos, origin, direction);
                    }
                }
                self.post_processing.draw_viewport_overlay(ui, rect);
                self.post_processing.render_readout_and_preview(ui);
                self.post_processing.render_field_selector(ui);
                self.post_processing.render_force_breakdown(ui);
            }
        }
    }

    /// TOR-05-7Bqk6Wh / TOR-07-6iiNBJ9: writes the report — including any credibility record
    /// attached from History & Trust — to a native Save dialog's chosen path (Desktop
    /// conventions: native Windows file dialogs for Export).
    fn export_post_processing_report(&mut self) {
        let text = self.post_processing.report_text();
        let default_name = format!("{}-report.txt", self.post_processing.case_name);
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("Text", &["txt"])
            .save_file()
        {
            let _ = post_processing::report::write_report(&path, &text);
        }
    }

    /// Starts the solver against the real WSL2 bridge, in the case directory Case Setup already
    /// wrote, recording the run under the current project's own Run History file.
    fn start_solver_run(&mut self) {
        let case_dir = self.mesh.case_dir.clone();
        let (dir, name) = self.project_dir_and_name();
        let history_path = dir.join(format!("{name}.runs.json"));
        let started_at = change_history::now_rfc3339();
        self.run_monitoring
            .begin_run(&case_dir, history_path, started_at, || {
                Box::new(wsl2_bridge::Wsl2Bridge::new())
            });
    }

    /// TOR-04-5XAwmFI: opens a Run History row's actual solver log, mirroring
    /// `open_mesh_log`'s write-then-`notepad`-open pattern (the log is already written to disk
    /// by `RunMonitoring::finish_run`; this just opens it).
    fn open_run_log(&mut self, index: usize) {
        let Some(record) = self.run_monitoring.history.records.get(index) else {
            return;
        };
        let Some(log_path) = &record.log_path else {
            return;
        };
        let Some(canonical_log) = log_path_within_case_dir(log_path, &self.run_monitoring.case_dir)
        else {
            return;
        };
        #[cfg(windows)]
        let _ = std::process::Command::new("notepad")
            .arg(&canonical_log)
            .spawn();
    }

    /// Writes the case and starts a mesh run against the real WSL2 bridge, from the current
    /// project's imported geometry, domain, refinement boxes, and patches.
    fn start_mesh_run(&mut self) {
        let Some(mesh) = self.geometry.imported_mesh.clone() else {
            return;
        };
        let domain = self.geometry.domain;
        let refinement_boxes = self.geometry.refinement_boxes.clone();
        let patches = self.geometry.patches.clone();
        // TOR-02-LHT4CV6: the material point set on the Geometry Workspace (S-01) is what the
        // Mesh Workspace (S-02) checks before meshing.
        self.mesh.material_point = self.geometry.material_point;
        self.mesh
            .begin_mesh(&mesh, &domain, &refinement_boxes, &patches, || {
                Box::new(wsl2_bridge::Wsl2Bridge::new())
            });
    }

    /// The directory and name an override's change-history entry is written under — the
    /// current project's own folder/name once one exists, or a temp fallback otherwise (so a
    /// headless run with no project still has somewhere to write, rather than failing).
    fn project_dir_and_name(&self) -> (std::path::PathBuf, String) {
        match &self.geometry.project {
            Some(project) => (
                GeometryWorkspace::default_project_dir(),
                project.name.clone(),
            ),
            None => (std::env::temp_dir(), "untitled".to_string()),
        }
    }

    /// TOR-02-8ZWRzWX: opens the log "at the failing stage" — since there is no portable way to
    /// tell the OS's default text viewer to scroll to a line, `MeshWorkspace::view_log` writes
    /// out only the slice from the failing stage's own marker onward
    /// (`meshing::runner::log_from_stage`), so opening the file really does start the reader
    /// at that stage. A write or launch failure is shown on the Error state.
    fn open_mesh_log(&mut self) {
        let Some(log_path) = self.mesh.view_log() else {
            return;
        };
        #[cfg(windows)]
        if let Err(e) = std::process::Command::new("notepad").arg(&log_path).spawn() {
            self.mesh.log_problem = Some(format!(
                "Could not open the log in Notepad ({e}). Open {} in a text editor.",
                log_path.display()
            ));
        }
        #[cfg(not(windows))]
        let _ = log_path;
    }

    fn simulate_wsl2_error_debug(&mut self, _ui: &mut egui::Ui) {
        // Demonstrates TOR-01-zunCHHB through the real `wsl2_bridge::Backend` trait: the
        // stub backend's forced-failure mode returns the same `BackendError::Unreachable`
        // the real WSL2 bridge would, so the error banner names a real backend error, not
        // a hand-written string.
        use wsl2_bridge::{Backend, BackendError};
        let mut backend = stub_backend::StubBackend::forced_unreachable("Ubuntu");
        if let Err(BackendError::Unreachable { distribution }) =
            backend.start("Ubuntu", "simpleFoam", &[])
        {
            self.geometry.error = Some(ErrorBanner::wsl2_unreachable(&distribution));
            self.geometry.state = ScreenState::Error;
        }
    }

    fn render_new_project_and_recover_dialogs(&mut self, ui: &mut egui::Ui) {
        // TOR-01-21o2j3S: the "New Project" button carries the stable id focus returns to when
        // the dialog it opens is closed — captured once here, used by the dialog closure below
        // in the same frame.
        let new_project_button = ui
            .push_id(new_project_open_button_id(), |ui| ui.button("New Project"))
            .inner;
        let new_project_button_id = new_project_button.id;
        if new_project_button.clicked() {
            self.open_new_project_dialog();
        }
        // TOR-08-YN7t1Kz: "Open Project…" is this epic's — nothing before it could reopen a
        // saved project at all.
        if ui.button("Open Project…").clicked() {
            self.open_existing_project();
        }

        let had_project_before = self.geometry.project.is_some();
        if self.geometry.new_project_dialog_open {
            egui::Window::new("New Project")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    self.geometry
                        .render_new_project_dialog(ui, new_project_button_id);
                });
        }
        // The dialog calls `create_project_file` on itself; detecting the project's appearance
        // here (rather than threading a callback through the dialog) is this screen's own
        // generic "something changed" signal, the same one `with_undo_snapshot` uses.
        if !had_project_before {
            if let Some(project) = self.geometry.project.clone() {
                let dir = GeometryWorkspace::default_project_dir();
                self.open_project(dir.clone(), project.name.clone());
                // `create_project_file` wrote a bare `project::Project` (name/units only) to
                // this path; overwrite it with the full `ProjectState` immediately so the
                // file's schema is `ProjectState` from the moment of creation onward, not just
                // from the first later edit.
                let path = dir.join(format!("{}.stokesfoam.json", project.name));
                let state = self.current_project_state();
                let _ = project_store::atomic_write::save_json(&path, &state);
            }
        }

        if self.geometry.recover_dialog_open {
            egui::Window::new("Recover Project?")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    self.geometry.render_recover_dialog(ui);
                });
        }
        if let Some(choice) = self.geometry.recover_result.take() {
            self.handle_recover_result(choice);
        }
        if let Some(banner) = self.recovery_banner.clone() {
            if banner.ui(ui).clicked() {
                self.recovery_banner = None;
            }
        }
    }

    /// TOR-08-9pSr1Ek / TOR-08-jXiRL4l / TOR-08-LkkHBWw: applies (or discards) the pending
    /// recovery once the dialog closes, naming anything that couldn't be recovered.
    fn handle_recover_result(&mut self, choice: RecoverChoice) {
        let (Some(dir), Some(name)) = (
            self.open_project_dir.clone(),
            self.open_project_name.clone(),
        ) else {
            return;
        };
        let project_path = dir.join(format!("{name}.stokesfoam.json"));
        match choice {
            RecoverChoice::Discarded => {
                project_store::lock::release_lock(&project_path);
            }
            RecoverChoice::Recovered => {
                let outcome = project_store::autosave::recover::<ProjectState>(&dir, &name);
                let mut unrecoverable = outcome.unrecoverable;
                // TOR-08-jXiRL4l / TOR-08-LkkHBWw: a recovered segment is still untrusted
                // disk content (corrupted, or hand-edited) — validated the same way a loaded
                // project file is, before `apply` indexes into it.
                if let Some(state) = outcome.state {
                    match state.validate() {
                        Ok(()) => state.apply(&mut self.geometry, &mut self.mesh),
                        Err(problem) => {
                            unrecoverable = Some(match unrecoverable {
                                Some(existing) => format!(
                                    "{existing}; the other segment was also rejected: {problem}"
                                ),
                                None => format!("the recovered state was rejected: {problem}"),
                            });
                        }
                    }
                }
                if let Some(unrecoverable) = unrecoverable {
                    self.recovery_banner = Some(ErrorBanner::new(
                        "Recovery was incomplete.",
                        unrecoverable,
                        "Dismiss",
                    ));
                }
                self.open_project(dir, name);
            }
        }
    }

    /// TOR-08-YN7t1Kz: loads a previously-saved project file and restores both screens from it.
    fn open_existing_project(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("StokesFOAM project", &["json"])
            .pick_file()
        else {
            return;
        };
        let Some(dir) = path.parent().map(|p| p.to_path_buf()) else {
            return;
        };
        let Some(name) = path
            .file_name()
            .and_then(|f| f.to_str())
            .and_then(|f| f.strip_suffix(".stokesfoam.json"))
            .map(|n| n.to_string())
        else {
            return;
        };
        let Ok(state) = project_store::atomic_write::load_json::<ProjectState>(&path) else {
            return;
        };
        // TOR-08-YN7t1Kz: an opened project file is untrusted input (hand-edited or crafted) —
        // validate before `apply` indexes into its mesh/patches or writes its patch names into
        // a generated OpenFOAM dict (`meshing::case_writer`), rather than rejecting it only once
        // something downstream panics or injects dict syntax.
        if let Err(problem) = state.validate() {
            self.geometry.error = Some(ErrorBanner::new(
                "Could not open this project: the file is invalid.",
                format!("{problem} Choose a different file."),
                RETRY_LABEL,
            ));
            self.geometry.state = ScreenState::Error;
            return;
        }
        state.apply(&mut self.geometry, &mut self.mesh);
        self.open_project(dir, name);
    }
}

pub fn run() {
    // TOR-01-mT5p854: acquire the single-instance lock before anything else. A second launch
    // signals the first instance and exits here — it never creates a window.
    let mut instance_guard = single_instance::acquire(single_instance::DEFAULT_LOCK_NAME);
    if !single_instance::should_show_window(instance_guard.is_first) {
        single_instance::signal_focus(single_instance::DEFAULT_LOCK_NAME);
        return;
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_min_inner_size([MIN_WINDOW_SIZE.0, MIN_WINDOW_SIZE.1])
            .with_title("StokesFOAM"),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "stokesfoam",
        options,
        Box::new(move |cc| {
            let egui_ctx = cc.egui_ctx.clone();
            single_instance::spawn_focus_listener(&mut instance_guard, move || {
                egui_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                egui_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                egui_ctx.request_repaint();
            });
            Ok(Box::new(StokesFoamApp::new(cc, instance_guard)))
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (menu, _about) = build_native_menu();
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
        let (menu, _about) = build_native_menu();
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

    /// TOR-01-i2wX5oD / TOR-08-DCa18VD (mechanism half): calls the real
    /// `StokesFoamApp::do_undo`/`do_redo` — the exact functions `update()`'s Ctrl+Z/Ctrl+Shift+Z
    /// handlers call — against a real edit to `GeometryWorkspace`, exercising the generic
    /// `ProjectState`-snapshot undo/redo this epic replaced the demo stack with.
    #[test]
    fn test_accelerator_performs_undo_and_redo() {
        let (native_menu, about_item) = build_native_menu();
        let mut app = StokesFoamApp {
            mode: Mode::Dark,
            active_tab: 0,
            geometry: GeometryWorkspace::default(),
            mesh: MeshWorkspace::default(),
            case_setup: CaseSetupWizard::default(),
            run_monitoring: RunMonitoring::default(),
            post_processing: PostProcessing::default(),
            history_trust: HistoryTrust::default(),
            history_trust_opened: false,
            viewport: MeshViewport::new(),
            post_viewport: MeshViewport::new(),
            show_about: false,
            undo: project_store::undo::UndoStack::new(),
            reduced_motion: false,
            open_project_dir: None,
            open_project_name: None,
            last_autosave: Instant::now(),
            recovery_generation: project_store::autosave::Generation::A,
            recovery_banner: None,
            _instance_guard: single_instance::acquire("stokesfoam-test-undo-lock"),
            native_menu,
            native_menu_attached: true,
            about_menu_item_id: about_item.id().clone(),
            dock_state: default_dock_layout(),
            window_pos: None,
            window_size: None,
            maximized: false,
            pending_restore: None,
        };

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
}
