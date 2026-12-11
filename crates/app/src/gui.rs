//! The application shell: window chrome, native menu bar, workflow bar, docking layout, and
//! window-state persistence. Composes the Geometry Workspace (S-01) reference screen.
//!
//! Reliability (Epic l44GpCB): every edit is detected once per frame from a cheap fingerprint
//! of the project state, pushed onto the undo stack, and saved; a 30-second autosave writes
//! rotating recovery segments. Both kinds of save are handed to one background writer thread,
//! so the UI thread never serializes or writes a project file. An unclean shutdown is detected
//! on relaunch and offered for recovery in a modal dialog drawn over whichever tab is active.

use crate::project_state::{run_history_file_name, ProjectState, Screens, ScreensMut};
use crate::screens::case_setup_wizard::CaseSetupWizard;
use crate::screens::general_settings::{GeneralSettings, GeneralSettingsScreen};
use crate::screens::geometry_workspace::{
    new_project_open_button_id, GeometryWorkspace, RecoverChoice, ScreenState, MIN_WINDOW_SIZE,
    RETRY_LABEL,
};
use crate::screens::history_trust::{HistoryTrust, ScreenState as HistoryScreenState};
use crate::screens::mesh_workspace::{MeshWorkspace, ScreenState as MeshScreenState};
use crate::screens::openfoam_settings::{DetectionState, OpenFoamChoice, OpenFoamSettings};
use crate::screens::post_processing::{
    PostProcessing, RunSignal, ScreenState as PostProcessingScreenState,
};
use crate::screens::run_monitoring::{
    RunMonitoring, RunMonitoringEvent, ScreenState as RunScreenState,
};
use crate::single_instance;
use crate::state_file::{StateFile, StateSaver};
use crate::theme::{self, Mode};
use crate::viewport::MeshViewport;
use crate::widgets::error_banner::{take_open_settings_request, ErrorBanner};
use crate::window_placement;
use crate::workspace::{self, detached, dock as wdock, layouts, responsive, scaling, tools};
use egui_dock::{DockArea, DockState, NodeIndex, TabViewer};
use muda::accelerator::{Accelerator, Code, Modifiers};
use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use project_store::autosave::{BackgroundWriter, WriteTarget};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Desktop conventions: File > Open Project… and its standard Windows shortcut.
const OPEN_PROJECT_MENU_TEXT: &str = "Open Project…";
const OPEN_PROJECT_ACCELERATOR: (Modifiers, Code) = (Modifiers::CONTROL, Code::KeyO);

/// Desktop conventions / TOR-05-7Bqk6Wh: File > Export Report… (Ctrl+E) — the same action as
/// Post-Processing's "Export Report…" button.
const EXPORT_REPORT_MENU_TEXT: &str = "Export Report…";
const EXPORT_REPORT_ACCELERATOR: (Modifiers, Code) = (Modifiers::CONTROL, Code::KeyE);

/// Desktop conventions: Run > Run (F5) and Run > Stop (Shift+F5) — the standard Windows
/// start/stop-debugging keys, for starting and stopping the solver.
const RUN_MENU_TEXT: &str = "Run";
const STOP_MENU_TEXT: &str = "Stop";
const RUN_ACCELERATOR: (Option<Modifiers>, Code) = (None, Code::F5);
const STOP_ACCELERATOR: (Option<Modifiers>, Code) = (Some(Modifiers::SHIFT), Code::F5);

/// Issue #199: Edit > Undo (Ctrl+Z; Cmd+Z on macOS) and Edit > Redo (Ctrl+Y, the Windows
/// standard). Ctrl+Shift+Z also redoes, but a menu item shows one accelerator, so only Ctrl+Y
/// is displayed. They are plain items the app routes to the change history itself, not muda's
/// predefined roles, which act on the focused control and never reach `do_undo`/`do_redo`.
const UNDO_MENU_TEXT: &str = "Undo";
const REDO_MENU_TEXT: &str = "Redo";
const UNDO_ACCELERATOR: (Modifiers, Code) = (muda::accelerator::CMD_OR_CTRL, Code::KeyZ);
const REDO_ACCELERATOR: (Modifiers, Code) = (Modifiers::CONTROL, Code::KeyY);

/// TOR-01-pjmjYL8: File > Quit.
const QUIT_MENU_TEXT: &str = "Quit";

/// TOR-04-tELvvgt: File > Settings… — no accelerator (Windows has no standard one for
/// Settings).
const SETTINGS_MENU_TEXT: &str = "Settings…";

/// The native menu bar plus the ids of its custom (non-predefined) items, whose clicks
/// `MenuRouter` routes.
struct NativeMenu {
    /// Destroyed only in `Drop`, under the test lock (see `lock_native_menus`).
    menu: std::mem::ManuallyDrop<Menu>,
    about_id: muda::MenuId,
    /// Help > Help Topics (F1): the help panel at the current screen's topic.
    help_topics_id: muda::MenuId,
    open_project_id: muda::MenuId,
    export_report_id: muda::MenuId,
    settings_id: muda::MenuId,
    run_id: muda::MenuId,
    stop_id: muda::MenuId,
    quit_id: muda::MenuId,
    /// Issue #199: Edit > Undo and Edit > Redo.
    undo_id: muda::MenuId,
    redo_id: muda::MenuId,
    /// Issue #53: View > Reset Layout.
    reset_layout_id: muda::MenuId,
    /// View > Full Screen, Zoom In / Zoom Out / Actual Size, Layouts…, Dock All Windows, the
    /// workspace presets and View > Tools (BAS-15, UIX-26).
    full_screen_id: muda::MenuId,
    zoom_in_id: muda::MenuId,
    zoom_out_id: muda::MenuId,
    zoom_reset_id: muda::MenuId,
    layouts_id: muda::MenuId,
    dock_all_id: muda::MenuId,
    preset_ids: Vec<muda::MenuId>,
    tool_ids: Vec<(muda::MenuId, &'static str)>,
    /// View > Open in ParaView (Ctrl+Shift+O) and File > ParaView Settings….
    paraview_open_id: muda::MenuId,
    paraview_settings_id: muda::MenuId,
}

/// Help > Help Topics (F1) and its palette entry: the help panel at the current screen's topic.
const HELP_TOPICS_MENU_TEXT: &str = "Help Topics";

/// Issue #53: View > Reset Layout — puts every dock panel back where it starts.
const RESET_LAYOUT_MENU_TEXT: &str = "Reset Layout";

/// BAS-15: View > Full Screen (F11) and the UI zoom (Ctrl+= / Ctrl+- / Ctrl+0).
const FULL_SCREEN_MENU_TEXT: &str = "Full Screen";
const ZOOM_IN_MENU_TEXT: &str = "Zoom In";
const ZOOM_OUT_MENU_TEXT: &str = "Zoom Out";
const ZOOM_RESET_MENU_TEXT: &str = "Actual Size";
/// UIX-26: View > Workspace (the presets), View > Layouts… (named layouts), View > Tools and
/// View > Dock All Windows.
const WORKSPACE_MENU_TEXT: &str = "Workspace";
const LAYOUTS_MENU_TEXT: &str = "Layouts…";
const TOOLS_MENU_TEXT: &str = "Tools";
const DOCK_ALL_MENU_TEXT: &str = "Dock All Windows";

impl Drop for NativeMenu {
    fn drop(&mut self) {
        #[cfg(test)]
        let _guard = lock_native_menus();
        // SAFETY: `menu` is dropped exactly once, here, and never used afterwards.
        unsafe { std::mem::ManuallyDrop::drop(&mut self.menu) };
    }
}

/// TOR-01-pjmjYL8 / TOR-01-i2wX5oD: a real native Windows menu bar with standard roles and
/// accelerators — `egui` alone has no OS menu bar, hence `muda`. Predefined items like Cut and Copy are
/// OS-handled and never need routing; Undo and Redo are routed (issue #199).
fn build_native_menu() -> NativeMenu {
    // Unit tests build, inspect, and destroy native menus on parallel threads; the Win32 menu
    // calls behind `muda` are not safe to interleave, so tests serialize every one of them on
    // one lock.
    #[cfg(test)]
    let _guard = lock_native_menus();
    build_native_menu_unlocked()
}

/// Serializes native-menu construction, inspection, and destruction in unit tests.
#[cfg(test)]
static NATIVE_MENU_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
thread_local! {
    /// `true` while this thread holds `NATIVE_MENU_LOCK`, so a menu dropped inside a test's
    /// own locked section does not deadlock re-taking it.
    static HOLDS_NATIVE_MENU_LOCK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Holds `NATIVE_MENU_LOCK` for this thread until dropped.
#[cfg(test)]
pub(crate) struct NativeMenuLock {
    _guard: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl Drop for NativeMenuLock {
    fn drop(&mut self) {
        HOLDS_NATIVE_MENU_LOCK.with(|h| h.set(false));
    }
}

/// Takes `NATIVE_MENU_LOCK` unless this thread already holds it (then `None`: the outer holder
/// still covers this call).
#[cfg(test)]
pub(crate) fn lock_native_menus() -> Option<NativeMenuLock> {
    if HOLDS_NATIVE_MENU_LOCK.with(|h| h.get()) {
        return None;
    }
    let guard = NATIVE_MENU_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    HOLDS_NATIVE_MENU_LOCK.with(|h| h.set(true));
    Some(NativeMenuLock { _guard: guard })
}

/// Issue #50: routes each native-menu click the moment the window's menu handler receives it.
/// `muda` handles menu clicks itself, outside `winit`, so a click alone never wakes the event
/// loop: without this, a click waits unread until something else repaints the window.
///
/// Quit (TOR-01-pjmjYL8) posts WM_CLOSE straight to the window — exactly what File > Close
/// sends — so it takes the same clean exit (eframe's `save()`, then `on_exit()`), needs no
/// frame to run, and works even while the window is minimized, when eframe skips repaints.
/// Every other item is queued for `ui_frame` and the UI is woken to handle it.
struct MenuRouter {
    quit_id: muda::MenuId,
    events: std::sync::mpsc::Sender<muda::MenuEvent>,
    wake: Box<dyn Fn() + Send + Sync>,
    close_window: Box<dyn Fn() + Send + Sync>,
}

impl MenuRouter {
    fn route(&self, event: muda::MenuEvent) {
        if event.id == self.quit_id {
            (self.close_window)();
            return;
        }
        let _ = self.events.send(event);
        (self.wake)();
    }
}

/// Asks `hwnd` to close, as File > Close (muda's predefined Close Window) does. A minimized
/// window is handled by the close hook every close goes through
/// (`window_close::restore_minimized_on_close`, issue #66).
#[cfg(windows)]
fn post_close_message(hwnd: isize) {
    crate::window_close::post_close(hwnd);
}

fn build_native_menu_unlocked() -> NativeMenu {
    let menu = Menu::new();

    let file_menu = Submenu::new("File", true);
    let (modifiers, code) = OPEN_PROJECT_ACCELERATOR;
    let open_project_item = MenuItem::new(
        OPEN_PROJECT_MENU_TEXT,
        true,
        Some(Accelerator::new(Some(modifiers), code)),
    );
    let _ = file_menu.append(&open_project_item);
    let (modifiers, code) = EXPORT_REPORT_ACCELERATOR;
    let export_report_item = MenuItem::new(
        EXPORT_REPORT_MENU_TEXT,
        true,
        Some(Accelerator::new(Some(modifiers), code)),
    );
    let _ = file_menu.append(&export_report_item);
    let settings_item = MenuItem::new(SETTINGS_MENU_TEXT, true, None::<Accelerator>);
    let _ = file_menu.append(&settings_item);
    let paraview_settings_item =
        MenuItem::new(paraview::SETTINGS_MENU_TEXT, true, None::<Accelerator>);
    let _ = file_menu.append(&paraview_settings_item);
    let _ = file_menu.append(&PredefinedMenuItem::separator());
    let _ = file_menu.append(&PredefinedMenuItem::close_window(Some("Close")));
    // Issue #50: not `PredefinedMenuItem::quit` — on Windows that only posts WM_QUIT, which
    // winit's event loop ignores, so the app kept running. A plain item, routed by
    // `handle_menu_event` to the same clean-exit path as File > Close.
    let quit_item = MenuItem::new(QUIT_MENU_TEXT, true, None::<Accelerator>);
    let _ = file_menu.append(&quit_item);

    let edit_menu = Submenu::new("Edit", true);
    let undo_item = MenuItem::new(
        UNDO_MENU_TEXT,
        true,
        Some(Accelerator::new(
            Some(UNDO_ACCELERATOR.0),
            UNDO_ACCELERATOR.1,
        )),
    );
    let redo_item = MenuItem::new(
        REDO_MENU_TEXT,
        true,
        Some(Accelerator::new(
            Some(REDO_ACCELERATOR.0),
            REDO_ACCELERATOR.1,
        )),
    );
    let _ = edit_menu.append(&undo_item);
    let _ = edit_menu.append(&redo_item);
    let _ = edit_menu.append(&PredefinedMenuItem::separator());
    let _ = edit_menu.append(&PredefinedMenuItem::cut(Some("Cut")));
    let _ = edit_menu.append(&PredefinedMenuItem::copy(Some("Copy")));
    let _ = edit_menu.append(&PredefinedMenuItem::paste(Some("Paste")));
    let _ = edit_menu.append(&PredefinedMenuItem::select_all(Some("Select All")));

    let view_menu = Submenu::new("View", true);
    let full_screen_item = MenuItem::new(
        FULL_SCREEN_MENU_TEXT,
        true,
        Some(Accelerator::new(None, Code::F11)),
    );
    let zoom_in_item = MenuItem::new(
        ZOOM_IN_MENU_TEXT,
        true,
        Some(Accelerator::new(Some(Modifiers::CONTROL), Code::Equal)),
    );
    let zoom_out_item = MenuItem::new(
        ZOOM_OUT_MENU_TEXT,
        true,
        Some(Accelerator::new(Some(Modifiers::CONTROL), Code::Minus)),
    );
    let zoom_reset_item = MenuItem::new(
        ZOOM_RESET_MENU_TEXT,
        true,
        Some(Accelerator::new(Some(Modifiers::CONTROL), Code::Digit0)),
    );
    let workspace_menu = Submenu::new(WORKSPACE_MENU_TEXT, true);
    let preset_items: Vec<MenuItem> = layouts::PRESETS
        .iter()
        .map(|p| MenuItem::new(p.name, true, None::<Accelerator>))
        .collect();
    for item in &preset_items {
        let _ = workspace_menu.append(item);
    }
    let layouts_item = MenuItem::new(LAYOUTS_MENU_TEXT, true, None::<Accelerator>);
    let tools_menu = Submenu::new(TOOLS_MENU_TEXT, true);
    let tool_items: Vec<(MenuItem, &'static str)> = tools::OPENABLE
        .iter()
        .map(|t| (MenuItem::new(*t, true, None::<Accelerator>), *t))
        .collect();
    for (item, _) in &tool_items {
        let _ = tools_menu.append(item);
    }
    let dock_all_item = MenuItem::new(DOCK_ALL_MENU_TEXT, true, None::<Accelerator>);
    let reset_layout_item = MenuItem::new(RESET_LAYOUT_MENU_TEXT, true, None::<Accelerator>);
    let _ = view_menu.append(&full_screen_item);
    let _ = view_menu.append(&zoom_in_item);
    let _ = view_menu.append(&zoom_out_item);
    let _ = view_menu.append(&zoom_reset_item);
    let _ = view_menu.append(&PredefinedMenuItem::separator());
    let _ = view_menu.append(&workspace_menu);
    let _ = view_menu.append(&layouts_item);
    let _ = view_menu.append(&tools_menu);
    let _ = view_menu.append(&dock_all_item);
    let _ = view_menu.append(&PredefinedMenuItem::separator());
    let _ = view_menu.append(&reset_layout_item);
    let (modifiers, code) = paraview::OPEN_ACCELERATOR;
    let paraview_open_item = MenuItem::new(
        paraview::OPEN_MENU_TEXT,
        true,
        Some(Accelerator::new(Some(modifiers), code)),
    );
    let _ = view_menu.append(&paraview_open_item);

    let run_menu = Submenu::new("Run", true);
    let run_item = MenuItem::new(
        RUN_MENU_TEXT,
        true,
        Some(Accelerator::new(RUN_ACCELERATOR.0, RUN_ACCELERATOR.1)),
    );
    let stop_item = MenuItem::new(
        STOP_MENU_TEXT,
        true,
        Some(Accelerator::new(STOP_ACCELERATOR.0, STOP_ACCELERATOR.1)),
    );
    let _ = run_menu.append(&run_item);
    let _ = run_menu.append(&stop_item);

    let window_menu = Submenu::new("Window", true);
    let _ = window_menu.append(&PredefinedMenuItem::minimize(Some("Minimize")));

    let help_menu = Submenu::new("Help", true);
    let help_topics_item = MenuItem::new(
        HELP_TOPICS_MENU_TEXT,
        true,
        Some(Accelerator::new(None, Code::F1)),
    );
    let about_item = MenuItem::new("About StokesFOAM", true, None::<Accelerator>);
    let _ = help_menu.append(&help_topics_item);
    let _ = help_menu.append(&about_item);

    let _ = menu.append(&file_menu);
    let _ = menu.append(&edit_menu);
    let _ = menu.append(&view_menu);
    let _ = menu.append(&run_menu);
    let _ = menu.append(&window_menu);
    let _ = menu.append(&help_menu);

    NativeMenu {
        menu: std::mem::ManuallyDrop::new(menu),
        about_id: about_item.id().clone(),
        help_topics_id: help_topics_item.id().clone(),
        open_project_id: open_project_item.id().clone(),
        export_report_id: export_report_item.id().clone(),
        settings_id: settings_item.id().clone(),
        run_id: run_item.id().clone(),
        stop_id: stop_item.id().clone(),
        quit_id: quit_item.id().clone(),
        undo_id: undo_item.id().clone(),
        redo_id: redo_item.id().clone(),
        reset_layout_id: reset_layout_item.id().clone(),
        full_screen_id: full_screen_item.id().clone(),
        zoom_in_id: zoom_in_item.id().clone(),
        zoom_out_id: zoom_out_item.id().clone(),
        zoom_reset_id: zoom_reset_item.id().clone(),
        layouts_id: layouts_item.id().clone(),
        dock_all_id: dock_all_item.id().clone(),
        preset_ids: preset_items.iter().map(|i| i.id().clone()).collect(),
        tool_ids: tool_items
            .iter()
            .map(|(i, t)| (i.id().clone(), *t))
            .collect(),
        paraview_open_id: paraview_open_item.id().clone(),
        paraview_settings_id: paraview_settings_item.id().clone(),
    }
}

/// Desktop conventions: Ctrl+O opens a project. `muda` only displays the accelerator — winit's
/// message loop does not translate menu accelerators — so the shortcut itself is read from
/// egui's input, the same way Ctrl+Z is.
fn open_project_shortcut_pressed(input: &egui::InputState) -> bool {
    input.key_pressed(egui::Key::O) && input.modifiers.command && !input.modifiers.shift
}

/// Desktop conventions: Ctrl+E exports the Post-Processing report (File > Export Report…),
/// read from egui's input like Ctrl+O.
fn export_report_shortcut_pressed(input: &egui::InputState) -> bool {
    input.key_pressed(egui::Key::E) && input.modifiers.command && !input.modifiers.shift
}

/// Issue #199: Ctrl+Z undoes. Not with Shift (that is redo).
fn undo_shortcut_pressed(input: &egui::InputState) -> bool {
    input.key_pressed(egui::Key::Z) && input.modifiers.command && !input.modifiers.shift
}

/// Issue #199: Ctrl+Y and Ctrl+Shift+Z both redo.
fn redo_shortcut_pressed(input: &egui::InputState) -> bool {
    let command = input.modifiers.command;
    command
        && ((input.key_pressed(egui::Key::Y) && !input.modifiers.shift)
            || (input.key_pressed(egui::Key::Z) && input.modifiers.shift))
}

/// Desktop conventions: F5 starts the solver (Run > Run), read from egui's input like Ctrl+O.
fn run_shortcut_pressed(input: &egui::InputState) -> bool {
    f5_pressed_with(input, egui::Modifiers::NONE)
}

/// Desktop conventions: Shift+F5 stops the solver (Run > Stop).
fn stop_shortcut_pressed(input: &egui::InputState) -> bool {
    f5_pressed_with(input, egui::Modifiers::SHIFT)
}

/// Issue #57 review: what StokesFOAM is doing with the case. When it changes, StokesFOAM may
/// have written the Case Setup files, so `case_files_as_written` is read again.
#[derive(Clone, Debug, PartialEq)]
struct CaseActivity {
    case_dir: PathBuf,
    meshing: bool,
    mesh_stamp: Option<u64>,
    written_stamp: Option<u64>,
    solved: bool,
    running: bool,
    run_state: String,
}

/// Issue #57: which way an undo-stack step goes — names the action and its shortcut in a
/// refusal.
#[derive(Clone, Copy)]
enum UndoDirection {
    Undo,
    Redo,
}

impl UndoDirection {
    fn verb(self) -> &'static str {
        match self {
            Self::Undo => "undo",
            Self::Redo => "redo",
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::Undo => "Ctrl+Z",
            Self::Redo => "Ctrl+Y",
        }
    }
}

/// Whether F5 was pressed this frame with exactly `modifiers` held (read from the key event
/// itself, so F5 and Shift+F5 are never confused).
fn f5_pressed_with(input: &egui::InputState, modifiers: egui::Modifiers) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::F5,
                pressed: true,
                modifiers: m,
                ..
            } if m.matches_exact(modifiers)
        )
    })
}

const WORKFLOW_TABS: [&str; 6] = [
    "Geometry",
    "Mesh",
    "Case Setup",
    "Run & Monitor",
    "Post-Processing",
    "History & Trust",
];

/// Persisted across relaunches in the app's own crash-safe state file (`state_file`,
/// TOR-01-vMMxqON): window size, position, maximized state, the active workflow tab, and the
/// last project.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
struct PersistedState {
    /// The window's normal rectangle and maximized state, as Windows reports them.
    window: Option<window_placement::Placement>,
    active_tab: usize,
    /// TOR-08-9pSr1Ek / TOR-08-YN7t1Kz: the project directory/name open at last exit —
    /// relaunch reopens it, or (if its lock file is still present) offers to recover it.
    last_project_dir: Option<PathBuf>,
    last_project_name: Option<String>,
    /// TOR-04-WjjeUwT: the OpenFOAM installation chosen in Settings > OpenFOAM, and the ones
    /// added there with Browse… (also read by `run-script --headless`).
    #[serde(default)]
    openfoam: OpenFoamChoice,
    /// Issue #124 (BAS-14, UIX-26, TOR-01-2br2JLj): how the Geometry Workspace's panels are
    /// docked, resized and tabbed — `egui_dock`'s own state as JSON (a `Value`, so the state
    /// file can tell a changed layout from an unchanged one) — restored on the next start.
    #[serde(default)]
    layout: Option<serde_json::Value>,
    /// Issue #73 (BAS-12): the theme, the default unit for new projects, and the autosave
    /// interval, set in Settings > General.
    #[serde(default)]
    general: GeneralSettings,
    /// Issue #149 review: see `UnrecordedHistory`.
    #[serde(default)]
    unrecorded_history: Vec<UnrecordedHistory>,
    /// BAS-14 / BAS-15 / UIX-26: every other workflow stage's dock, the detached tool windows
    /// (monitor, position, size, maximized), hidden panels, the UI zoom, full screen, and the
    /// named layouts (`workspace::WorkspaceState`).
    #[serde(default)]
    workspace: workspace::WorkspaceState,
}

/// The dock layout as the state file keeps it: split fractions, tabs, active tabs and floating
/// windows only (`workspace::dock::to_json`: what egui_dock measured last frame is blanked, so a
/// resize does not look like a changed layout). `None` when the layout is the default one
/// (nothing to keep) or cannot be serialised.
fn layout_to_json(layout: &DockState<String>) -> Option<serde_json::Value> {
    let json = wdock::to_json(layout)?;
    let default = wdock::to_json(&default_dock_layout());
    if default.as_ref() == Some(&json) {
        None
    } else {
        Some(json)
    }
}

/// The layout saved by the last run, or — with none saved, or a saved one that cannot be used
/// (unreadable, or not holding each panel exactly once: a file from another version, a hand
/// edit) — the default layout. A saved layout that is refused is said so in the log.
#[cfg(test)]
fn restored_layout(saved: Option<&serde_json::Value>) -> DockState<String> {
    restored_layout_with(saved, &[])
}

/// `restored_layout`, with `elsewhere` the core panels that are not in the dock on purpose
/// (detached into windows of their own, or hidden): those count as present. They are taken out
/// of the default layout too.
fn restored_layout_with(
    saved: Option<&serde_json::Value>,
    elsewhere: &[String],
) -> DockState<String> {
    let fallback = || {
        let mut layout = default_dock_layout();
        for tool in elsewhere {
            wdock::remove_tool(&mut layout, tool);
        }
        layout
    };
    let Some(saved) = saved else {
        return fallback();
    };
    match wdock::from_json(saved) {
        Ok(layout) if wdock::usable_geometry_dock(&layout, elsewhere) => layout,
        Ok(_) => {
            tracing::warn!(
                "the saved dock layout does not hold each panel exactly once; using the default \
                 layout"
            );
            fallback()
        }
        Err(e) => {
            tracing::warn!(
                "the saved dock layout could not be read ({e}); using the default layout"
            );
            fallback()
        }
    }
}

#[cfg(test)]
fn layout_has_each_panel_once(layout: &DockState<String>) -> bool {
    wdock::usable_geometry_dock(layout, &[])
}

/// How installations are found: `wsl.exe` in the app. Unit tests never touch the machine's
/// WSL2 — they get the fixture probe (v2406 and 11 in "Ubuntu"), and swap in others.
#[cfg(not(test))]
fn default_installation_probe() -> std::sync::Arc<dyn wsl2_bridge::installation::InstallationProbe>
{
    std::sync::Arc::new(wsl2_bridge::installation::WslProbe)
}

#[cfg(test)]
fn default_installation_probe() -> std::sync::Arc<dyn wsl2_bridge::installation::InstallationProbe>
{
    std::sync::Arc::new(stub_backend::FixtureProbe::reference())
}

/// Whether the debug-only controls (debug builds only) are drawn: not while the screenshot mode
/// (`--capture-screens`) is taking the User Guide's pictures, which show what a release build shows.
fn debug_controls_shown() -> bool {
    #[cfg(debug_assertions)]
    {
        !capture::is_active()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// The `eframe` app name.
const APP_ID: &str = "stokesfoam";

fn project_file_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.stokesfoam.json"))
}

/// The Mesh Workspace viewport's inputs by identity: the mesh's revision and buffers, the
/// selected check, and the highlight's buffers. Meshes and highlights are replaced, never edited
/// in place (`GeometryWorkspace::mesh_revision` moves with every replacement).
fn mesh_viewport_key(
    mesh_revision: u64,
    mesh: &geometry::mesh::TriangleMesh,
    highlighted_check: Option<usize>,
    highlight: Option<&geometry::mesh::TriangleMesh>,
) -> [usize; 8] {
    let buffers = |m: &geometry::mesh::TriangleMesh| {
        [
            m.vertices.as_ptr() as usize,
            m.vertices.len(),
            m.triangles.as_ptr() as usize ^ m.triangles.len().rotate_left(32),
        ]
    };
    let [a, b, c] = buffers(mesh);
    let [d, e, f] = highlight.map_or([0; 3], buffers);
    [
        mesh_revision as usize,
        a,
        b,
        c,
        highlighted_check.map_or(0, |i| i + 1),
        d,
        e,
        f,
    ]
}

/// Epic czhzI0d: what a history action running on its background thread hands back — the
/// snapshotter it borrowed, and what it did.
struct HistoryJobDone {
    snapshotter: crate::case_snapshots::Snapshotter,
    result: Result<crate::history_actions::Applied, ErrorBanner>,
}

/// Epic czhzI0d: a roll-back or suppression being carried out off the UI thread. The window is
/// disabled behind it (`any_modal_open`), so nothing changes the case until it has finished.
struct HistoryJob {
    handle: std::thread::JoinHandle<HistoryJobDone>,
    /// The case as it was, for the undo stack.
    before: ProjectState,
    request: crate::history_requests::HistoryRequest,
}

struct StokesFoamApp {
    mode: Mode,
    /// Issue #73: the colours last applied to the window (`None` until the first frame).
    applied_mode: Option<Mode>,
    /// What Windows is set to: read once at startup (`Mode::follow_system`), then whatever eframe
    /// last reported (`note_system_theme`) — Windows tells winit when the setting changes, and
    /// the window wakes for it, so nothing polls.
    system_seen: Mode,
    active_tab: usize,
    geometry: GeometryWorkspace,
    mesh: MeshWorkspace,
    case_setup: CaseSetupWizard,
    run_monitoring: RunMonitoring,
    post_processing: PostProcessing,
    history_trust: HistoryTrust,
    /// `true` once `history_trust.open()` has run since the History & Trust tab was last
    /// entered (or the project changed) — the log is re-read every time the tab is entered, so
    /// edits made on other screens since then appear, but not on every frame.
    history_trust_opened: bool,
    /// The workflow tab rendered on the previous frame (detects entering History & Trust).
    previous_tab: Option<usize>,
    viewport: MeshViewport,
    /// What the Mesh Workspace's viewport was last handed (`mesh_viewport_key`): it is handed
    /// the mesh and highlight again only when this changes, not every frame.
    mesh_viewport_key: Option<[usize; 8]>,
    /// Tests: how many times the Mesh Workspace's viewport was handed a mesh.
    #[cfg(test)]
    mesh_viewport_syncs: usize,
    post_viewport: MeshViewport,
    show_about: bool,
    /// The About dialog has had its first frame (it takes focus once, when it opens).
    about_focused: bool,
    /// TOR-08-DCa18VD: the real undo/redo stack — every state-changing action pushes a
    /// `ProjectState` snapshot.
    undo: project_store::undo::UndoStack<ProjectState>,
    /// The project state as of the last detected edit, and its fingerprint — per-frame edit
    /// detection compares fingerprints only, and clones the state only when it changed.
    last_snapshot: ProjectState,
    last_fingerprint: u64,
    /// Performance audit: the revision counters (`edit_revision_key`) as of the last edit
    /// check, the frames after an input that are still checked (an action can land a frame
    /// late), and when the next periodic check is due. A frame with none of these computes no
    /// fingerprint at all.
    last_revision_key: [u64; 3],
    edit_check_frames: u8,
    next_edit_check: Instant,
    /// Bumped by changes to the project state that arrive without input on the frame they
    /// land: undo/redo and loads (`apply_state`), history actions, native menu commands, mesh
    /// currency marks, core-count detection.
    state_revision: u64,
    reduced_motion: bool,
    /// Issue #146: whether the "first frame drawn" log line has been written.
    first_frame_logged: bool,
    /// TOR-08-EV9wIAO / TOR-08-9pSr1Ek: the open project's directory/name (the dir doubles as
    /// where the lock file, recovery segments, and `<name>.stokesfoam.json` all live), and when
    /// autosave last ran.
    open_project_dir: Option<PathBuf>,
    /// Issue #149: the exclusive lock on the open project (`project_store::lock`), held until the
    /// project is left or the app exits cleanly; the OS drops it with the process however that ends.
    project_lock: Option<project_store::lock::ProjectLock>,
    /// Issue #149: the window's repaint handle (`wake_on_write_failure`), for failures noticed on
    /// the UI thread itself.
    wake_ctx: Option<egui::Context>,
    open_project_name: Option<String>,
    /// TOR-08-9pSr1Ek: the project an unclean shutdown left behind, while the "Recover
    /// Project?" dialog decides its fate. Nothing is saved or autosaved meanwhile.
    pending_recovery: Option<(PathBuf, String)>,
    last_autosave: Instant,
    recovery_generation: project_store::autosave::Generation,
    /// TOR-08-EV9wIAO: the one thread every project save and autosave is written on.
    writer: BackgroundWriter,
    /// TOR-08-LkkHBWw: what recovery could not restore, and what to do next.
    recovery_banner: Option<ErrorBanner>,
    /// A failed open/save/autosave/lock: the problem and the next action.
    project_banner: Option<ErrorBanner>,
    /// Issue #49 / TOR-06-euXu5ZG: edits outside Case Setup not yet written to the change
    /// history, and when the last one was made (they are written once edits pause).
    pending_state_edits: crate::state_history::PendingEdits,
    /// Epic czhzI0d: the case before the first of the queued edits and after the latest one — what
    /// their snapshots are made from when they are written (`assign_state_snapshots`).
    pending_state_before: Option<ProjectState>,
    pending_state_after: Option<ProjectState>,
    /// Epic czhzI0d: records and applies the snapshots of the open project; `None` with no project
    /// open, or while a history action holds it on its background thread.
    snapshotter: Option<crate::case_snapshots::Snapshotter>,
    /// Epic czhzI0d: a roll-back or suppression being carried out on its background thread.
    history_job: Option<HistoryJob>,
    /// Epic czhzI0d: the snapshot count and size last read from the store, and when.
    snapshot_stats: Option<(Instant, usize, f64)>,
    last_state_edit_at: Option<Instant>,
    /// Issue #49 review: a mouse button is down or a text field has focus — an edit may still
    /// be going on (a drag, a typed value), so its history entry and its project-file save are
    /// held back and written together when it ends (`flush_settled_state_history`).
    interaction_active: bool,
    /// The project state whose save waits for its change-history entries (see above): history
    /// and state are always written together, so after a crash they agree.
    deferred_save: Option<ProjectState>,
    /// Issue #149: the change history cannot be written, so the project save is held (its file
    /// never gets ahead of its history) until it can, or the user saves anyway.
    history_hold: bool,
    /// Issue #149: the project was saved ahead of its history (save anyway); the marker file
    /// naming what the history is missing is on disk until the history catches up.
    history_behind: bool,
    /// Issue #149 review: why the history cannot be written (shown on the hold strip).
    history_hold_reason: String,
    /// The number of entries in the open project's history, kept as it grows, so numbering a
    /// batch of edits does not read the whole file on the UI thread.
    history_lines: change_history::HistoryLineCount,
    /// Issue #149: a flush of the change history to disk failed on the background writer
    /// (`WriteTarget::History`), so it holds project saves back. Each save queues a new flush
    /// first until one passes.
    history_sync_failed: bool,
    /// Issue #149 review: the marker on disk also holds edits of an earlier session that could
    /// not be added to the history when the project was opened.
    marker_from_earlier_session: bool,
    /// Issue #149 review: see `UnrecordedHistory`.
    unrecorded_history: Vec<UnrecordedHistory>,
    /// Issue #149 round 4: the strip is folded to its title (this run only; nothing is cleared),
    /// and the "Discard this record?" confirmation is open, still to take focus.
    unrecorded_collapsed: bool,
    unrecorded_confirm_open: bool,
    unrecorded_confirm_needs_focus: bool,
    /// Issue #177: Tab stays inside the "Discard this record?" confirmation while it is open.
    unrecorded_confirm_focus: crate::widgets::modal::ModalFocus,
    /// UX Baseline: the control that opened the discard confirmation, focused again on Cancel.
    unrecorded_confirm_return: Option<egui::Id>,
    /// Issue #183: the workflow bar's open tab takes focus next frame (the control that had it
    /// went away).
    focus_active_tab: bool,
    /// Contextual help: the F1 side panel, the Expert switch, the dictionary previews and the
    /// preset library (`crate::help`, `crate::presets`).
    help: crate::help::panel::HelpState,
    /// Issue #149: set while the user-confirmed "save anyway and switch" runs.
    force_switch: bool,
    /// Issue #149: what the project banner's action does, kept with the banner it belongs to —
    /// a click acts only while that same banner is still the one showing.
    banner_action: Option<(ErrorBanner, BannerAction)>,
    /// Issue #149: the open "Save anyway and switch?" confirmation (Cancel is the default,
    /// Escape cancels), and whether it still has to take focus.
    switch_confirm: Option<SwitchTarget>,
    switch_confirm_needs_focus: bool,
    /// Issue #177: Tab stays inside the "Save anyway and switch?" confirmation while it is open.
    switch_confirm_focus: crate::widgets::modal::ModalFocus,
    /// The refusal banner and action that opened the switch confirmation, restored on Cancel.
    switch_confirm_banner: Option<(ErrorBanner, BannerAction)>,
    /// Set when the switch confirmation is cancelled: the restored banner's action takes focus.
    refocus_project_banner: bool,
    /// Issue #57: the last Undo/Redo refusal put in `project_banner`, so the next successful
    /// step clears it (and nothing else).
    undo_refusal: Option<ErrorBanner>,
    /// Issue #57 review: the Case Setup files as StokesFOAM last left them, and what it was
    /// doing then (`track_case_file_writes`).
    case_files_as_written: Option<crate::case_files::SetupFileStamps>,
    case_activity: Option<CaseActivity>,
    _instance_guard: Option<single_instance::InstanceGuard>,
    native_menu: NativeMenu,
    native_menu_attached: bool,
    /// Issue #50: native-menu clicks `MenuRouter` queued for `ui_frame`, and the sending end
    /// the router is given once the menu is attached to the real window.
    menu_events: std::sync::mpsc::Receiver<muda::MenuEvent>,
    menu_event_sender: std::sync::mpsc::Sender<muda::MenuEvent>,
    /// The title last sent to the window — a title command is sent only when it changes, so an
    /// idle window does not repaint every frame.
    last_title: String,
    dock_state: DockState<String>,
    /// BAS-14 / BAS-15 / UIX-26: every other stage's dock, detached tool windows, zoom, full
    /// screen and named layouts (`crate::workspace`).
    workspace: workspace::Workspace,
    /// TOR-01-vMMxqON: the window's live placement, read from the real window each frame once
    /// the saved one has been restored — `save()` persists this, not placeholders.
    window: Option<window_placement::Placement>,
    /// The real window, once it exists (the first frame); `None` in tests.
    hwnd: Option<isize>,
    /// Set once from `PersistedState` on startup; applied to the real window on the first
    /// frame, then cleared.
    pending_restore: Option<PersistedState>,
    /// Saves the state to the state file (`None` in most tests: nothing is saved).
    state_saver: Option<StateSaver>,
    /// The state last handed to `state_saver` — nothing is re-saved until it changes.
    last_saved_state: Option<PersistedState>,
    /// How many state saves have been queued (a test reads it: the file is written off-thread).
    #[cfg(test)]
    saves_queued: usize,
    /// Makes the backend each solver run is driven through — the real WSL2 bridge; tests
    /// substitute the stub backend here and drive the very same screen code.
    solver_backend: SolverBackendFactory,
    /// TOR-02-beIdTso: makes the backend each mesh run is driven through — the real WSL2
    /// bridge; tests substitute the stub backend here and drive the very same screen code.
    mesh_backend: SolverBackendFactory,
    /// Epic 5VCJdAl: Settings > OpenFOAM (S-07) — the chosen installation every mesh, run and
    /// study uses.
    openfoam: OpenFoamSettings,
    /// Issue #73: Settings > General (S-08) — theme, default unit, autosave interval.
    general: GeneralSettingsScreen,
    /// Settings > ParaView and "Open in ParaView" (S-02, S-04, S-05).
    paraview: paraview::ParaViewIntegration,
    /// TOR-02-beIdTso / TOR-04-RGQuJRC: the project core count both screens last agreed on.
    project_cores: crate::widgets::core_count::CoreCountField,
    /// Opens a run's solver log in the OS text viewer (Notepad); tests record the path instead.
    log_opener: LogOpener,
    /// Added to `Instant::now()` for every elapsed-time decision (S-04's Cancel-after-10-s);
    /// zero in the app, advanced by tests instead of sleeping.
    clock_offset: std::time::Duration,
    /// The instant `now()` counts from: `None` in the app (the system clock); tests pin it so an
    /// elapsed-time decision (the autosave interval) does not depend on how fast the machine
    /// runs the frames in between.
    clock_base: Option<Instant>,
    /// `true` for the frame the Post-Processing tab is entered — S-05 then re-checks the case
    /// folder for results from a run made outside the application.
    post_processing_entered: bool,
    /// Issue #138: the state every screen has at launch with no project open (the detected core
    /// count included) — what a project created while another is open starts from.
    new_project_state: ProjectState,
    /// Asks where to save the Post-Processing report (a native Save dialog in the app; tests
    /// return a path directly). Gets the suggested file name.
    report_save_dialog: ReportPathPicker,
}

/// Makes a backend for the chosen OpenFOAM installation (Epic 5VCJdAl).
type SolverBackendFactory =
    Box<dyn Fn(&wsl2_bridge::OpenFoamInstallation) -> Box<dyn wsl2_bridge::Backend + Send>>;
type LogOpener = Box<dyn FnMut(&Path) -> std::io::Result<()>>;
type ReportPathPicker = Box<dyn FnMut(&str) -> Option<PathBuf>>;

/// Opens `path` in Notepad (Windows' always-present text viewer).
fn open_in_notepad(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("notepad")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "opening a log needs Windows",
        ))
    }
}

/// TOR-05-7Bqk6Wh / Desktop conventions: the native Save dialog for the report, filtered to
/// text files.
fn save_report_dialog(default_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_file_name(default_name)
        .add_filter("Text report", &["txt"])
        .save_file()
}

/// TOR-01-vMMxqON (docking half): the model tree / 3D viewport / properties / log panel
/// arrangement every later UI epic's screen composes into, via `egui_dock`.
/// The gutter between docked panels, in points: wide enough to grab without a grab zone that
/// reaches into the panels (issue #123).
const DOCK_SEPARATOR_WIDTH: f32 = 5.0;

/// The dock's style (issue #123). A separator's grab zone is the gutter itself and never reaches
/// into a panel beside it. egui_dock rounds the panel edges to whole physical pixels but not the
/// grab zone, so the zone can poke up to half a pixel into a panel; shrinking it by one physical
/// pixel (a negative `extra_interact_width`, which egui_dock applies as `expand2`) keeps it inside
/// the rounded gutter at every scale (the rounded edge is never more than half a physical pixel
/// from the exact one, so the zone, trimmed by half a pixel a side, always lies inside it). The
/// gutter is 5 points, so the zone stays about 4 points wide. The other half of "does not reach
/// into the panels" is `set_interact_radius`: egui snaps a press within 5 points of a small
/// click-and-drag widget (the separator) over the panel background under the pointer.
fn dock_style(
    ui_style: &egui::Style,
    pixels_per_point: f32,
    focus_color: egui::Color32,
) -> egui_dock::Style {
    let mut dock_style = egui_dock::Style::from_egui(ui_style);
    dock_style.separator.width = DOCK_SEPARATOR_WIDTH;
    dock_style.separator.extra_interact_width = -1.0 / pixels_per_point;
    // Issue #177: egui_dock draws a focused gutter in its "hovered" colour; it is the theme's
    // focus colour (`theme::gutter_focus_color`), so keyboard focus on a gutter is visible.
    dock_style.separator.color_hovered = focus_color;
    dock_style.separator.color_dragged = focus_color;
    dock_style
}

/// UIX-29: the default layout (`workspace::layouts::geometry_default`): model tree left, 3D
/// view centre (at least half of a 1920 x 1080 window), properties right, log below.
fn default_dock_layout() -> DockState<String> {
    layouts::geometry_default()
}

/// Draws one workflow stage's dock: each tab is a tool (`workspace::tools`), drawn by
/// `StokesFoamApp::render_tool`; its context menu detaches, collapses or opens tools, and what it
/// asks for is queued on the workspace (`workspace::Action`) and carried out after the dock.
struct WorkspaceTabViewer<'a> {
    app: &'a mut StokesFoamApp,
    stage: usize,
    render_state: Option<&'a egui_wgpu::RenderState>,
}

/// The smallest size (points) a torn-off tool's window opens at.
const TORN_OFF_MIN: egui::Vec2 = egui::vec2(420.0, 300.0);

/// Where a tool torn off at `pointer` (main-window points, possibly outside it) opens: its
/// preferred size, with the pointer just inside its top-left corner, in physical pixels.
fn tear_off_placement(
    ctx: &egui::Context,
    tool: &str,
    pointer: egui::Pos2,
) -> workspace::WindowPlacementPx {
    let (origin, native) = ctx.input(|i| {
        let v = i.viewport();
        (
            v.inner_rect.map_or(egui::Pos2::ZERO, |r| r.min),
            v.native_pixels_per_point.unwrap_or(1.0),
        )
    });
    let zoom = ctx.zoom_factor();
    // egui-winit reports the viewport's rectangles in the same (zoomed) points as the pointer.
    let corner_px = |origin: f32, pointer: f32, grab: f32| {
        scaling::points_to_px(origin + pointer - grab, native, zoom)
    };
    // At least wide enough for the window's header on one line.
    let size = tools::spec_of(tool)
        .map_or(egui::vec2(480.0, 360.0), |t| t.preferred)
        .max(TORN_OFF_MIN);
    workspace::WindowPlacementPx {
        outer_pos: [
            corner_px(origin.x, pointer.x, 24.0),
            corner_px(origin.y, pointer.y, 12.0),
        ],
        inner_size: [
            scaling::points_to_px(size.x, native, zoom),
            scaling::points_to_px(size.y, native, zoom),
        ],
        scale: native,
        maximized: false,
    }
}

/// Where a tool detached without a drag ("Detach to New Window") opens: its preferred size,
/// centred on the main window and cascaded down-right by `index` steps (so several detached
/// tools do not stack exactly), in physical pixels. `Detached::new` then clamps it onto a
/// visible display.
fn detach_placement(ctx: &egui::Context, tool: &str, index: usize) -> workspace::WindowPlacementPx {
    let screen = ctx.screen_rect();
    let (main, native) = ctx.input(|i| {
        let v = i.viewport();
        (
            v.inner_rect.unwrap_or(screen),
            v.native_pixels_per_point.unwrap_or(1.0),
        )
    });
    let zoom = ctx.zoom_factor();
    let size = tools::spec_of(tool)
        .map_or(egui::vec2(480.0, 360.0), |t| t.preferred)
        .max(TORN_OFF_MIN);
    let corner = main.center() - size / 2.0 + detached::cascade_offset(index);
    workspace::WindowPlacementPx {
        outer_pos: [
            scaling::points_to_px(corner.x, native, zoom),
            scaling::points_to_px(corner.y, native, zoom),
        ],
        inner_size: [
            scaling::points_to_px(size.x, native, zoom),
            scaling::points_to_px(size.y, native, zoom),
        ],
        scale: native,
        maximized: false,
    }
}

impl<'a> TabViewer for WorkspaceTabViewer<'a> {
    type Tab = String;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.clone().into()
    }

    /// A detachable tab pressed (a drag may follow): followed so a release outside the main window tears it
    /// off (`tear_off_dropped_windows`).
    fn on_tab_button(&mut self, tab: &mut Self::Tab, response: &egui::Response) {
        // The press on the tab: egui_dock swaps in another response once the drag is decided.
        if response.is_pointer_button_down_on()
            && self.app.workspace.tab_drag.is_none()
            && tools::detachable(tab)
        {
            self.app.workspace.tab_drag = Some((self.stage, tab.clone(), None));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        // Layout floor: a side panel squeezed narrower than it is useful is drawn as a rail that
        // expands it again (BAS-15: nothing clips at 1024 x 768).
        if responsive::shows_as_rail(tab, ui.available_size()) {
            if workspace::views::rail(ui, tab) {
                self.app.workspace.actions.push(workspace::Action::Expand {
                    stage: self.stage,
                    tool: tab.clone(),
                });
            }
            return;
        }
        self.app.render_tool(ui, tab, self.render_state);
    }

    fn context_menu(
        &mut self,
        ui: &mut egui::Ui,
        tab: &mut Self::Tab,
        surface: egui_dock::SurfaceIndex,
        _node: NodeIndex,
    ) {
        let stage = self.stage;
        let actions = &mut self.app.workspace.actions;
        if tools::detachable(tab) && ui.button("Detach to New Window").clicked() {
            actions.push(workspace::Action::Detach {
                stage,
                tool: tab.clone(),
                at: None,
            });
            ui.close_menu();
        }
        let side = tools::spec_of(tab).is_some_and(|t| t.edge != tools::Edge::Centre);
        if side && surface.is_main() {
            if ui.button("Collapse to Rail").clicked() {
                actions.push(workspace::Action::Collapse {
                    stage,
                    tool: tab.clone(),
                });
                ui.close_menu();
            }
            if ui.button("Expand").clicked() {
                actions.push(workspace::Action::Expand {
                    stage,
                    tool: tab.clone(),
                });
                ui.close_menu();
            }
        }
        ui.menu_button("Open Tool", |ui| {
            for tool in tools::OPENABLE {
                if tools::allowed_in_stage(tool, stage) && ui.button(tool).clicked() {
                    actions.push(workspace::Action::OpenTool(tool.to_string()));
                    ui.close_menu();
                }
            }
        });
        if ui.button("Layouts…").clicked() {
            actions.push(workspace::Action::OpenLayouts);
            ui.close_menu();
        }
        ui.separator();
    }

    /// A stage's screen is the page itself: it cannot be hidden or torn off.
    fn closeable(&mut self, tab: &mut Self::Tab) -> bool {
        tools::detachable(tab)
    }

    fn on_close(&mut self, tab: &mut Self::Tab) -> bool {
        self.app
            .workspace
            .actions
            .push(workspace::Action::Hidden(tab.clone()));
        true
    }

    fn allowed_in_windows(&self, tab: &mut Self::Tab) -> bool {
        tools::detachable(tab)
    }

    /// The screens, the plots and the 3D views scroll (or fill) on their own.
    fn scroll_bars(&self, tab: &Self::Tab) -> [bool; 2] {
        match tools::spec_of(tab).map(|t| t.kind) {
            Some(tools::ToolKind::Core) => [true, true],
            _ => [false, false],
        }
    }
}

impl StokesFoamApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        instance_guard: single_instance::InstanceGuard,
        state_file: Option<StateFile>,
    ) -> Self {
        let mode = Mode::follow_system();
        cc.egui_ctx
            .set_visuals(theme::egui_visuals(mode.tokens(), mode));

        Self::from_state_file(
            state_file,
            mode,
            detect_reduced_motion(),
            Some(instance_guard),
        )
    }

    /// Everything `new` does with the state file: reads the state the previous run saved
    /// (TOR-01-vMMxqON, TOR-08-9pSr1Ek), builds the app from it, and saves every later change
    /// back to the same file. `None`: nothing is restored or saved.
    fn from_state_file(
        file: Option<StateFile>,
        mode: Mode,
        reduced_motion: bool,
        instance_guard: Option<single_instance::InstanceGuard>,
    ) -> Self {
        let persisted: PersistedState = file.as_ref().and_then(|f| f.load()).unwrap_or_default();
        let mut app = Self::from_persisted(persisted, mode, reduced_motion, instance_guard);
        // The Expert switch and the user's presets live beside the state file.
        if let Some(dir) = file.as_ref().and_then(|f| f.path().parent()) {
            app.help = crate::help::panel::HelpState::beside(dir);
        }
        if let Some(f) = &file {
            app.paraview.settings = crate::screens::paraview_settings::ParaViewSettings::with_file(
                crate::screens::paraview_settings::default_probe(),
                Some(crate::screens::paraview_settings::ParaViewSettings::file_beside(f.path())),
            );
        }
        app.state_saver = file.and_then(|f| match StateSaver::new(f) {
            Ok(saver) => Some(saver),
            Err(err) => {
                tracing::warn!("could not start the state saver ({err}); state will not be saved");
                None
            }
        });
        app
    }

    /// TOR-01-vMMxqON / TOR-08-9pSr1Ek: queues the state for saving whenever it changes — the
    /// project just opened, the window just moved — so a crash a moment later still leaves it
    /// recorded. The write itself happens off the UI thread.
    fn save_state_if_changed(&mut self) {
        let state = self.persisted_state();
        if self.last_saved_state.as_ref() == Some(&state) {
            return;
        }
        if let Some(saver) = &self.state_saver {
            match serde_json::to_vec_pretty(&state) {
                Ok(bytes) => {
                    #[cfg(test)]
                    {
                        self.saves_queued += 1;
                    }
                    saver.save(bytes)
                }
                Err(err) => tracing::warn!("could not encode the app state ({err})"),
            }
        }
        self.last_saved_state = Some(state);
    }

    /// Builds the app exactly as a launch does from the state the previous run persisted —
    /// what `new` calls, and what relaunch tests construct directly.
    ///
    /// TOR-08-9pSr1Ek: if the last project's lock file is still present, the previous run never
    /// reached a clean `on_exit` (force-kill, crash, power cut), so the "Recover Project?"
    /// dialog opens and nothing is loaded or saved until the user chooses. TOR-08-YN7t1Kz:
    /// otherwise the last project is loaded and its lock re-taken — restoring only its name
    /// without loading it would let the first edit overwrite the file with an empty project.
    fn from_persisted(
        persisted: PersistedState,
        mode: Mode,
        reduced_motion: bool,
        instance_guard: Option<single_instance::InstanceGuard>,
    ) -> Self {
        let workspace = workspace::Workspace::from_state(
            &persisted.workspace,
            workspace::displays::system_displays().as_deref(),
        );
        let dock_state = restored_layout_with(persisted.layout.as_ref(), &workspace.elsewhere());
        let mut last_saved = persisted.clone();
        last_saved.layout = layout_to_json(&dock_state);
        last_saved.workspace = workspace.to_state();
        let geometry = GeometryWorkspace::default();
        let mesh = MeshWorkspace::default();
        let case_setup = CaseSetupWizard::default();
        let run_monitoring = RunMonitoring::default();
        let last_snapshot = ProjectState::capture(Screens {
            geometry: &geometry,
            mesh: &mesh,
            case_setup: &case_setup,
            run: &run_monitoring,
        });
        let writer = BackgroundWriter::new()
            .expect("could not start the project writer thread (the OS refused a new thread)");
        let (menu_event_sender, menu_events) = std::sync::mpsc::channel();

        let mut app = Self {
            mode,
            active_tab: persisted.active_tab.min(WORKFLOW_TABS.len() - 1),
            geometry,
            mesh,
            case_setup,
            run_monitoring,
            post_processing: PostProcessing::default(),
            history_trust: HistoryTrust::default(),
            history_trust_opened: false,
            previous_tab: None,
            viewport: MeshViewport::new(),
            mesh_viewport_key: None,
            #[cfg(test)]
            mesh_viewport_syncs: 0,
            post_viewport: MeshViewport::new(),
            show_about: false,
            about_focused: false,
            undo: project_store::undo::UndoStack::new(),
            last_snapshot,
            last_fingerprint: 0,
            last_revision_key: [0; 3],
            edit_check_frames: 0,
            next_edit_check: Instant::now(),
            state_revision: 0,
            reduced_motion,
            first_frame_logged: false,
            open_project_dir: None,
            project_lock: None,
            wake_ctx: None,
            open_project_name: None,
            pending_recovery: None,
            last_autosave: Instant::now(),
            recovery_generation: project_store::autosave::Generation::A,
            writer,
            recovery_banner: None,
            project_banner: None,
            pending_state_edits: Default::default(),
            pending_state_before: None,
            pending_state_after: None,
            snapshotter: None,
            history_job: None,
            snapshot_stats: None,
            last_state_edit_at: None,
            interaction_active: false,
            deferred_save: None,
            history_hold: false,
            history_behind: false,
            history_hold_reason: String::new(),
            history_lines: change_history::HistoryLineCount::default(),
            history_sync_failed: false,
            marker_from_earlier_session: false,
            unrecorded_history: Vec::new(),
            unrecorded_collapsed: false,
            unrecorded_confirm_open: false,
            unrecorded_confirm_needs_focus: false,
            unrecorded_confirm_focus: crate::widgets::modal::ModalFocus::default(),
            unrecorded_confirm_return: None,
            focus_active_tab: false,
            help: crate::help::panel::HelpState::default(),
            force_switch: false,
            banner_action: None,
            switch_confirm: None,
            switch_confirm_needs_focus: false,
            switch_confirm_focus: crate::widgets::modal::ModalFocus::default(),
            switch_confirm_banner: None,
            refocus_project_banner: false,
            undo_refusal: None,
            case_files_as_written: None,
            case_activity: None,
            _instance_guard: instance_guard,
            native_menu: build_native_menu(),
            native_menu_attached: false,
            menu_events,
            menu_event_sender,
            last_title: String::new(),
            dock_state,
            workspace,
            window: persisted.window,
            hwnd: None,
            pending_restore: None,
            state_saver: None,
            last_saved_state: Some(last_saved),
            #[cfg(test)]
            saves_queued: 0,
            solver_backend: Box::new(|installation| {
                Box::new(wsl2_bridge::Wsl2Bridge::for_installation(installation))
            }),
            mesh_backend: Box::new(|installation| {
                Box::new(wsl2_bridge::Wsl2Bridge::for_installation(installation))
            }),
            openfoam: OpenFoamSettings::new(
                default_installation_probe(),
                persisted.openfoam.clone(),
            ),
            general: GeneralSettingsScreen::new(persisted.general),
            paraview: paraview::ParaViewIntegration::new(Default::default()),
            // The system theme as of startup is the `mode` this is built with (`new` reads
            // Windows); eframe's reports replace it (`note_system_theme`).
            system_seen: mode,
            applied_mode: None,
            project_cores: crate::widgets::core_count::CoreCountField::detect(),
            log_opener: Box::new(open_in_notepad),
            clock_offset: std::time::Duration::ZERO,
            clock_base: None,
            post_processing_entered: false,
            report_save_dialog: Box::new(save_report_dialog),
            new_project_state: ProjectState::default(),
        };
        // TOR-04-RGQuJRC: the project core count defaults to this machine's physical cores − 1.
        app.set_detected_physical_cores(crate::widgets::core_count::detected_physical_cores());
        app.new_project_state = app.current_project_state();
        app.last_fingerprint = app.fingerprint();

        if let (Some(dir), Some(name)) = (&persisted.last_project_dir, &persisted.last_project_name)
        {
            if crate::project::name_problem(name).is_none() {
                match project_store::lock::was_unclean_shutdown(&project_file_path(dir, name)) {
                    Ok(true) => {
                        tracing::warn!("unclean shutdown detected; offering recovery");
                        app.pending_recovery = Some((dir.clone(), name.clone()));
                        app.geometry.recover_dialog_open = true;
                        app.geometry.recover_needs_initial_focus = true;
                    }
                    Ok(false) => {
                        if let Err(banner) = app.load_project(dir, name) {
                            app.project_banner = Some(banner);
                        }
                    }
                    // Issue #149: a lock that cannot be examined is not "free": the project is
                    // not opened on a guess.
                    Err(e) => app.project_banner = Some(lock_unreadable_banner(name, &e)),
                }
            }
        }
        app.carry_unrecorded_history(&persisted.unrecorded_history);
        app.pending_restore = Some(persisted);
        app
    }

    /// Issue #149 review: edits an earlier session saved in a project but could neither add to its
    /// change history nor record in a marker file. They are carried — written back to the state
    /// file with everything else — and shown on a strip until the user has seen them, so opening
    /// or recovering a project (which have banners of their own) never loses them.
    fn carry_unrecorded_history(&mut self, unrecorded: &[UnrecordedHistory]) {
        for u in unrecorded {
            tracing::warn!(
                "'{}' was saved with edits missing from its change history: {}",
                u.project_name,
                u.edits.join("; ")
            );
        }
        self.unrecorded_history = unrecorded
            .iter()
            .cloned()
            .map(|mut u| {
                u.earlier_session = true;
                u
            })
            .collect();
    }

    /// The state `save()` persists. TOR-08-9pSr1Ek: while the Recover Project? prompt is
    /// waiting, the project awaiting recovery is recorded as the last project — so a second crash
    /// before the user answers still leaves it to recover.
    fn persisted_state(&self) -> PersistedState {
        let (last_project_dir, last_project_name) = match &self.pending_recovery {
            Some((dir, name)) => (Some(dir.clone()), Some(name.clone())),
            None => (
                self.open_project_dir.clone(),
                self.open_project_name.clone(),
            ),
        };
        PersistedState {
            window: self.window,
            active_tab: self.active_tab,
            last_project_dir,
            last_project_name,
            openfoam: self.openfoam.choice.clone(),
            layout: layout_to_json(&self.workspace.settled(&self.dock_state, 0)),
            general: self.general.saved,
            unrecorded_history: self.unrecorded_history.clone(),
            workspace: self.workspace.to_state(),
        }
    }

    /// TOR-01-vMMxqON: on the first frame with a real window, restores the saved placement
    /// (normal rectangle clamped onto a visible display, then maximized if it was), and from
    /// then on records the window's live placement every frame. Nothing is recorded before
    /// the restore, so the default creation rectangle can never overwrite the saved one.
    fn sync_window_placement(&mut self) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        if let Some(persisted) = self.pending_restore.take() {
            if let Some(placement) = persisted.window {
                // Never below the layout floor (UX Baseline): the same minimum the window has.
                if !window_placement::apply(hwnd, placement, MIN_WINDOW_SIZE) {
                    tracing::warn!("could not restore the window's last size and position");
                }
            }
        }
        // BAS-15: in full screen the window covers its monitor; the placement kept is the one it
        // leaves full screen to.
        if self.workspace.fullscreen {
            return;
        }
        if let Some(placement) = window_placement::read(hwnd) {
            self.window = Some(placement);
        }
    }

    /// Attaches the native menu bar to the real window HWND once it exists, and from then on
    /// routes its clicks through `MenuRouter` (issue #50). `eframe`/`winit` only exposes the
    /// handle after the window is created, so this runs on the first frame rather than in
    /// `new()` — and no menu click is possible before it.
    #[cfg(windows)]
    fn attach_native_menu_if_needed(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.native_menu_attached {
            return;
        }
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = frame.window_handle() {
            if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                let hwnd: isize = win32.hwnd.into();
                let _ = self.native_menu.menu.init_for_hwnd(hwnd);
                self.native_menu_attached = true;
                self.hwnd = Some(hwnd);
                // Issue #70 / TOR-01-4yTl4vG: the menu bar just took its height out of the client
                // area — restore the 1024 x 768 minimum, and enforce it (menu bar included) on
                // every user resize from now on.
                crate::window_min_size::enforce_min_client(hwnd, MIN_WINDOW_SIZE);
                crate::window_min_size::grow_to_min_client(hwnd, MIN_WINDOW_SIZE);
                // Issue #66: taskbar Close / Alt+F4 / any WM_CLOSE works while minimized.
                crate::window_close::restore_minimized_on_close(hwnd);
                let router = self.menu_router(ctx, Box::new(move || post_close_message(hwnd)));
                muda::MenuEvent::set_event_handler(Some(move |event| router.route(event)));
                self.wake_on_write_failure(ctx);
            }
        }
    }

    #[cfg(not(windows))]
    fn attach_native_menu_if_needed(&mut self, ctx: &egui::Context, _frame: &eframe::Frame) {
        if !self.native_menu_attached {
            self.native_menu_attached = true;
            self.wake_on_write_failure(ctx);
        }
    }

    /// A failed project save or autosave wakes the UI at once, so its banner
    /// (`report_write_failures`) shows without waiting for other input — an idle window no
    /// longer repaints on its own (issue #50).
    fn wake_on_write_failure(&mut self, ctx: &egui::Context) {
        // Issue #149: also kept, so a change-history write that fails on the UI thread (where the
        // project save then waits for it) wakes an idle window the same way.
        self.wake_ctx = Some(ctx.clone());
        let ctx = ctx.clone();
        self.writer.on_failure(move || ctx.request_repaint());
    }

    /// The router for this app's native menu: queues clicks for `ui_frame` and wakes `ctx`;
    /// Quit runs `close_window`.
    fn menu_router(
        &self,
        ctx: &egui::Context,
        close_window: Box<dyn Fn() + Send + Sync>,
    ) -> MenuRouter {
        let ctx = ctx.clone();
        MenuRouter {
            quit_id: self.native_menu.quit_id.clone(),
            events: self.menu_event_sender.clone(),
            wake: Box::new(move || ctx.request_repaint()),
            close_window,
        }
    }

    fn screens(&self) -> Screens<'_> {
        Screens {
            geometry: &self.geometry,
            mesh: &self.mesh,
            case_setup: &self.case_setup,
            run: &self.run_monitoring,
        }
    }

    fn apply_state(&mut self, state: &ProjectState) {
        self.state_revision += 1;
        state.apply(ScreensMut {
            geometry: &mut self.geometry,
            mesh: &mut self.mesh,
            case_setup: &mut self.case_setup,
            run: &mut self.run_monitoring,
        });
        // One project core count: the restored value is the one both screens and the project show.
        self.project_cores = self.mesh.cores.clone();
        self.run_monitoring.cores = self.mesh.cores.clone();
    }

    /// TOR-08-DCa18VD: the live state every screen currently shows, as a single comparable,
    /// restorable snapshot.
    fn current_project_state(&self) -> ProjectState {
        let mut state = ProjectState::capture(self.screens());
        // TOR-02-beIdTso / TOR-04-RGQuJRC: there is one project core count. An edit to either
        // screen's field reaches the other only at the next frame's `sync_project_core_count`,
        // so a snapshot taken in between (autosave, undo, save) resolves it the same way here
        // rather than recording two different counts.
        let shared = self.shared_core_count();
        state.mesh.num_cores = shared;
        state.run.num_cores = shared;
        state
    }

    /// The value `sync_project_core_count` will give both screens: whichever screen's field
    /// differs from the project count is the one the user just changed.
    fn shared_core_count(&self) -> Option<u32> {
        if self.mesh.cores != self.project_cores {
            self.mesh.cores.value
        } else if self.run_monitoring.cores != self.project_cores {
            self.run_monitoring.cores.value
        } else {
            self.project_cores.value
        }
    }

    fn fingerprint(&self) -> u64 {
        crate::project_state::fingerprint(self.screens())
    }

    /// TOR-08-YN7t1Kz: the project state plus its change history and run history, as the
    /// open project's own files hold them.
    #[cfg(test)]
    fn full_project_state(&self) -> crate::project_state::FullProjectState {
        let change_history = match (&self.open_project_dir, &self.open_project_name) {
            (Some(dir), Some(name)) => change_history::ChangeLog::load(dir, name)
                .map(|log| log.entries().to_vec())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        crate::project_state::FullProjectState {
            state: self.current_project_state(),
            change_history,
            run_history: self.run_monitoring.history.clone(),
        }
    }

    /// Re-baselines edit detection on the current state — after a change that must not itself
    /// count as an edit (undo/redo, project load, recovery).
    fn resync_snapshot(&mut self) {
        self.last_snapshot = self.current_project_state();
        self.last_fingerprint = self.fingerprint();
    }

    /// Generic edit-detection: runs `render`, then — if the state's fingerprint changed since
    /// the last detected edit — pushes the *pre*-edit snapshot onto the undo stack and saves
    /// the new state. This covers every mutating action on every screen (patch naming,
    /// domain/refinement edits, a completed mesh run, an override, a case-setup field, …) with
    /// no per-action special-casing, since every one of them is reflected in `ProjectState`.
    /// A frame with no edit costs one fingerprint, never a clone of the project.
    /// The frame loop runs the same check through the input-gated path; this wrapper is for
    /// tests and the debug-only capture mode.
    #[cfg(any(test, debug_assertions))]
    fn with_undo_snapshot(&mut self, render: impl FnOnce(&mut Self)) {
        render(self);
        self.sync_project_core_count();
        self.detect_edit();
    }

    /// `with_undo_snapshot` as each frame runs it (performance audit): the edit check runs only
    /// when the frame had input (and for the two frames after it), when a revision counter
    /// moved (a background result landed: `edit_revision_key`), or once a second as a backstop
    /// for anything else — so an idle frame, or a frame of a solver run being watched, neither
    /// serialises nor hashes the project. Whatever a skipped frame changed is caught by the
    /// next check, against the same last snapshot.
    fn with_frame_undo_snapshot(&mut self, had_input: bool, render: impl FnOnce(&mut Self)) {
        render(self);
        self.sync_project_core_count();
        if self.edit_check_due(had_input) {
            self.detect_edit();
        }
    }

    /// The frames after an input that are still checked for an edit.
    const EDIT_CHECK_SETTLE_FRAMES: u8 = 3;
    /// The backstop: the longest a change can go undetected on a window with no input.
    const EDIT_CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

    fn edit_revision_key(&self) -> [u64; 3] {
        let [geometry, mesh] = crate::project_state::revision_key(self.screens());
        [geometry, mesh, self.state_revision]
    }

    fn edit_check_due(&mut self, had_input: bool) -> bool {
        if had_input {
            self.edit_check_frames = Self::EDIT_CHECK_SETTLE_FRAMES;
        }
        let key = self.edit_revision_key();
        let now = self.now();
        if self.edit_check_frames == 0
            && key == self.last_revision_key
            && now < self.next_edit_check
        {
            return false;
        }
        self.edit_check_frames = self.edit_check_frames.saturating_sub(1);
        self.last_revision_key = key;
        self.next_edit_check = now + Self::EDIT_CHECK_INTERVAL;
        true
    }

    /// Compares the state's fingerprint with the last detected edit's; on a change, records the
    /// edit (see `with_undo_snapshot`).
    fn detect_edit(&mut self) {
        let fingerprint = self.fingerprint();
        if fingerprint == self.last_fingerprint {
            return;
        }
        let after = self.current_project_state();
        let before = std::mem::replace(&mut self.last_snapshot, after.clone());
        self.last_fingerprint = fingerprint;
        // Issue #49 / TOR-06-euXu5ZG: the edit's fields, old and new, for the change history.
        self.record_state_edits(&before, &after);
        self.undo.push(before);
        // TOR-08-YN7t1Kz: every edit is saved, not just autosave's 30-second tick. While a drag
        // or a typed value is still going on, the save waits for the edit's history entry (one
        // per edit, written when it ends) so the saved project and its history agree after a
        // crash (issue #49 review); anything else is saved at once, after earlier entries.
        if self.interaction_active && !self.pending_state_edits.is_empty() {
            self.deferred_save = Some(after);
        } else {
            self.deferred_save = None;
            self.last_state_edit_at = None;
            // A failed write is reported by the next frame's flush, not mid-edit. Issue #149:
            // history first, and the save only once it is written — the saved project is never
            // ahead of its change history. A failed write holds the save for the retry.
            if self.append_pending_state_history(false) {
                self.save_project_file(after);
            } else {
                self.deferred_save = Some(after);
            }
        }
    }

    /// Queues an atomic save of `state` to the open project's file on the background writer.
    /// A no-op with no project open (or while a recovery decision is pending).
    fn save_project_file(&mut self, state: ProjectState) {
        if self.pending_recovery.is_some() {
            return;
        }
        if let (Some(dir), Some(name)) = (&self.open_project_dir, &self.open_project_name) {
            // Issue #149: while the last flush of the history to disk failed, the writer holds
            // saves back; a new flush ahead of this save lets it through once the disk is back.
            if self.history_sync_failed {
                self.queue_history_sync(dir.clone(), name.clone());
            }
            self.writer.save(
                WriteTarget::ProjectFile,
                project_file_path(dir, name),
                state,
            );
        }
    }

    /// Issue #149: queues the flush of `name`'s change history to disk on the background writer,
    /// ahead of the project save that follows its entries; the writer holds that save back if the
    /// flush fails. The entries themselves were written on the UI thread (a failure to write them
    /// is known at once), without waiting for the disk (`append_entries_unsynced`).
    fn queue_history_sync(&self, dir: PathBuf, name: String) {
        self.writer
            .sync_before_saves(move || change_history::sync_history(&dir, &name));
    }

    /// Appends `entries` to the open project's change history from the UI thread: written at
    /// once (all or nothing, so a failure is known on this frame), flushed to disk on the
    /// background writer ahead of the project save that follows.
    fn append_history(
        &mut self,
        dir: &Path,
        name: &str,
        entries: &[change_history::ChangeEntry],
    ) -> std::io::Result<()> {
        change_history::append_entries_unsynced(dir, name, entries)?;
        self.queue_history_sync(dir.to_path_buf(), name.to_string());
        Ok(())
    }

    fn do_undo(&mut self) {
        if self.history_job.is_some() {
            return;
        }
        self.sync_project_core_count();
        let current = self.current_project_state();
        if let Some(previous) = self.undo.undo(current) {
            if let Err(previous) = self.restore_step(previous, UndoDirection::Undo) {
                // Refused: put the stacks back exactly as they were (the current state returns
                // to the redo stack's top and comes back off it).
                let _ = self.undo.redo(*previous);
            }
        }
    }

    fn do_redo(&mut self) {
        if self.history_job.is_some() {
            return;
        }
        self.sync_project_core_count();
        let current = self.current_project_state();
        if let Some(next) = self.undo.redo(current) {
            if let Err(next) = self.restore_step(next, UndoDirection::Redo) {
                let _ = self.undo.undo(*next);
            }
        }
    }

    /// Issue #57 (TOR-08-DCa18VD, TOR-04-alxx3vv's "a validated case ready to solve"): restores
    /// an undo/redo state only when the case files on disk can match it. Otherwise it changes
    /// nothing, names the reason in the project banner, and hands `target` back (boxed: it is large).
    ///
    /// - The mesh: a state that describes a mesh run whose files have since been replaced (a
    ///   later re-mesh) is refused, because undo cannot bring back an earlier mesh.
    /// - The Case Setup files: when `target` says the case was written ("Solve") but the files
    ///   on disk differ (a re-mesh replaced controlDict, fvSchemes, and fvSolution with their
    ///   meshing versions), they are written again from `target`'s Case Setup values — exactly
    ///   what "Solve" writes — so Run starts a case that matches the screen.
    fn restore_step(
        &mut self,
        target: ProjectState,
        direction: UndoDirection,
    ) -> Result<(), Box<ProjectState>> {
        let setup_before = crate::case_files::setup_stamp(&self.mesh.case_dir);
        let before = self.current_project_state();
        match self.reconcile_case_files(target.clone(), direction) {
            Ok(target) => {
                // A refusal shown by an earlier step no longer holds once a step succeeds.
                if self.project_banner.is_some() && self.project_banner == self.undo_refusal {
                    self.project_banner = None;
                }
                self.undo_refusal = None;
                self.apply_state(&target);
                // Issue #57 review: the step changed what the screens say about the case, which
                // is not StokesFOAM writing its files; only a rewrite it just did is.
                if crate::case_files::setup_stamp(&self.mesh.case_dir) != setup_before {
                    self.case_files_as_written = Some(crate::case_files::SetupFileStamps::read(
                        &self.mesh.case_dir,
                    ));
                }
                self.case_activity = Some(self.case_activity_now());
                // An undone Case Setup value is still an edit to the case: recorded like any
                // other.
                self.case_setup.commit_edits();
                // Issue #49: so is an undone geometry, mesh-setting or core-count value; it is
                // written at once, as its own step, after anything made before it. Only a step
                // that was applied is recorded (a refused one changed nothing).
                self.flush_state_history();
                self.record_state_edits(&before, &target);
                self.flush_state_history();
                self.resync_snapshot();
                self.save_project_file(target);
                Ok(())
            }
            Err(banner) => {
                tracing::warn!("{}: refused — {}", direction.verb(), banner.problem);
                self.undo_refusal = Some(banner.clone());
                self.project_banner = Some(banner);
                Err(Box::new(target))
            }
        }
    }

    /// Issue #57: checks (and, for the Case Setup files, writes) the case directory so it
    /// matches `target`. Returns `target` with its stamps updated, or the refusal.
    fn reconcile_case_files(
        &self,
        mut target: ProjectState,
        direction: UndoDirection,
    ) -> Result<ProjectState, ErrorBanner> {
        let case_dir = self.mesh.case_dir.clone();
        let verb = direction.verb();
        let shortcut = direction.shortcut();
        let busy = if self.mesh.state == MeshScreenState::Loading {
            Some("meshing is running")
        } else if self.run_monitoring.is_running() {
            Some("the solver is running")
        } else {
            None
        };
        let refuse_busy = |busy: &str| {
            ErrorBanner::new(
                format!(
                    "Cannot {verb} while {busy}: this step depends on the case files, and the \
                     run is using them."
                ),
                format!("Wait for it to finish or stop it, then press {shortcut} again."),
                "Dismiss",
            )
        };
        // The mesh check reads constant/polyMesh: never while a mesher may be half-way through
        // writing it. A state from before the stamps were recorded (`disk_stamp: None`, a
        // project saved before issue #57) has no mesh to check, so the check is skipped.
        let checks_mesh = target.mesh.last_outcome.is_some() && target.mesh.disk_stamp.is_some();
        if checks_mesh && self.mesh.state == MeshScreenState::Loading {
            return Err(refuse_busy("meshing is running"));
        }
        if checks_mesh {
            if let Some(stamp) = target.mesh.disk_stamp {
                if crate::case_files::mesh_stamp(&case_dir) != stamp {
                    return Err(ErrorBanner::new(
                        format!(
                            "Cannot {verb}: the mesh on disk is from a different mesh run than \
                             the one this step shows, and {verb} cannot bring a mesh back."
                        ),
                        "To use other mesh settings, change them on the Mesh Workspace (S-02) \
                         and click Re-mesh.",
                        "Dismiss",
                    ));
                }
            }
        }
        let needs_write = target.case_setup.solved
            && target.case_setup.written_stamp != Some(crate::case_files::setup_stamp(&case_dir));
        if !needs_write {
            return Ok(target);
        }
        if let Some(busy) = busy {
            return Err(refuse_busy(busy));
        }
        // Never overwrite a hand edit silently: a Case Setup file that differs from what
        // StokesFOAM last left on disk was changed by someone else, and stays as it is.
        let edited: Vec<&str> = match &self.case_files_as_written {
            Some(written) => written.changed_on_disk(&case_dir),
            None => crate::case_files::SETUP_FILES.to_vec(),
        };
        if !edited.is_empty() {
            return Err(ErrorBanner::new(
                format!(
                    "Cannot {verb}: this step needs the Case Setup files written again, and {} \
                     changed outside StokesFOAM since it last wrote {}.",
                    edited.join(", "),
                    if edited.len() == 1 { "it" } else { "them" }
                ),
                "To keep that edit, leave the case as it is. To replace it with the Case Setup \
                 values, click Solve on Case Setup (S-03).",
                "Dismiss",
            ));
        }
        // All-or-nothing: `write_case` writes the files one by one, so a failure part-way puts
        // every file back as it was.
        let backup = crate::case_files::SetupBackup::take(&case_dir);
        match case_writer::dict_writer::write_case(
            &case_dir,
            &target.case_setup.wizard,
            self.case_setup.length_unit,
        ) {
            Ok(()) => {
                tracing::info!("{verb}: Case Setup files written again to match the case");
                target.case_setup.written_stamp = Some(crate::case_files::setup_stamp(&case_dir));
                Ok(target)
            }
            Err(errors) => {
                let not_restored = backup.restore();
                let reason = errors
                    .into_iter()
                    .next()
                    .map(|e| e.message)
                    .unwrap_or_else(|| "the case could not be written".to_string());
                let restored = if not_restored.is_empty() {
                    "Every file was put back as it was.".to_string()
                } else {
                    tracing::error!(
                        "{verb}: {} file(s) could not be put back",
                        not_restored.len()
                    );
                    format!(
                        "{} could not be put back: click Solve on Case Setup (S-03) to write \
                         the case again.",
                        not_restored.len()
                    )
                };
                Err(ErrorBanner::new(
                    format!(
                        "Cannot {verb}: the case files for that step could not be written again \
                         ({reason}). {restored}"
                    ),
                    format!(
                        "Fix the problem named above, then press {shortcut} again; or click \
                         Solve on Case Setup (S-03)."
                    ),
                    "Dismiss",
                ))
            }
        }
    }

    /// Issue #57 review: keeps `case_files_as_written` — the Case Setup files as StokesFOAM
    /// last left them — up to date. Whenever something StokesFOAM does may have written them
    /// (a project opened, a mesh run starting or ending, Solve, a History rebuild, a run
    /// starting or stopping, an undo/redo rewrite), they are read again; between those, a
    /// change on disk is someone else's.
    fn track_case_file_writes(&mut self) {
        let activity = self.case_activity_now();
        if self.case_activity.as_ref() != Some(&activity) {
            self.case_files_as_written = Some(crate::case_files::SetupFileStamps::read(
                &self.mesh.case_dir,
            ));
            self.case_activity = Some(activity);
        }
    }

    fn case_activity_now(&self) -> CaseActivity {
        CaseActivity {
            case_dir: self.mesh.case_dir.clone(),
            meshing: self.mesh.state == MeshScreenState::Loading,
            mesh_stamp: self.mesh.disk_stamp,
            written_stamp: self.case_setup.written_stamp,
            solved: self.case_setup.solved,
            running: self.run_monitoring.is_running(),
            run_state: format!("{:?}", self.run_monitoring.state),
        }
    }

    /// Issue #49 / TOR-06-euXu5ZG: queues the change-history entries for going from `before` to
    /// `after` (geometry, patches, domain, refinement boxes, material point, mesh settings, core
    /// count). Only an open project has a change history to record them in.
    fn record_state_edits(&mut self, before: &ProjectState, after: &ProjectState) {
        if self.open_project_dir.is_none() {
            return;
        }
        let entries = crate::state_history::changes(before, after, &change_history::now_rfc3339());
        if !entries.is_empty() {
            self.pending_state_edits.push(entries);
            // Epic czhzI0d: the snapshots of these edits are made from the case before the first
            // and after the latest. A new surface starts being stored now, off the UI thread, so
            // it is ready when the edit is written.
            if self.pending_state_before.is_none() {
                self.pending_state_before = Some(before.clone());
            }
            self.pending_state_after = Some(after.clone());
            if let Some(snapshotter) = self.snapshotter.as_mut() {
                if let Err(e) = snapshotter.is_ready(after) {
                    tracing::warn!("snapshot: the geometry could not be stored ahead of time: {e}");
                }
            }
            self.last_state_edit_at = Some(self.now());
        }
    }

    /// The fallback for an interaction that stays open without editing (a text field left
    /// focused, a button held): its queued edit is written after this long with no further edit.
    /// The normal end of an edit is the mouse release or the field losing focus.
    const STATE_EDIT_FALLBACK: std::time::Duration = std::time::Duration::from_secs(5);

    /// Whether an edit may still be going on: a mouse button is down (a drag) or a text field
    /// has focus (a value being typed). A focused `TextEdit` publishes where its caret is
    /// (`PlatformOutput::ime`) in the frame it is drawn; a focused button does not — it is not
    /// a value being typed — so `Context::wants_keyboard_input`, true for either, is not used.
    /// Read after the frame's widgets ran.
    fn interaction_in_progress(ctx: &egui::Context) -> bool {
        ctx.input(|i| i.pointer.any_down()) || ctx.output(|o| o.ime.is_some())
    }

    /// Writes the queued edits (and the saved state waiting for them) when the interaction that
    /// made them ends — the mouse released, the field no longer focused — so a slow drag or slow
    /// typing is one entry; after `STATE_EDIT_FALLBACK` otherwise. Keeps frames coming until
    /// then (an idle window does not repaint by itself).
    fn flush_settled_state_history(&mut self, ctx: &egui::Context) {
        let Some(at) = self.last_state_edit_at else {
            return;
        };
        let waited = self.now().saturating_duration_since(at);
        if !Self::interaction_in_progress(ctx) || waited >= Self::STATE_EDIT_FALLBACK {
            self.flush_state_history();
        } else {
            ctx.request_repaint_after(Self::STATE_EDIT_FALLBACK - waited);
        }
    }

    /// Issue #49: appends the queued edits to the change history (one all-or-nothing append),
    /// as `flush_case_history` does for Case Setup's: a failed write is shown with the next
    /// action, and the edits are written ahead of the next ones.
    fn flush_state_history(&mut self) {
        self.last_state_edit_at = None;
        let written = self.append_pending_state_history(true);
        // The state whose save waited for these entries goes to disk right after them, so a
        // crash never leaves the saved project ahead of its change history. Issue #149: if they
        // could not be written, the save keeps waiting — for the next flush (the next edit, or
        // the exit) — rather than going ahead of them.
        if written {
            if let Some(state) = self.deferred_save.take() {
                self.save_project_file(state);
            }
        }
    }

    /// Appends the queued state edits to the change history file (see `flush_state_history`).
    /// A failed write keeps the entries queued; `report` shows the banner now, otherwise the
    /// next frame's flush retries and shows it. Returns whether nothing is left waiting — the
    /// edits were written (or there were none).
    fn append_pending_state_history(&mut self, report: bool) -> bool {
        if self.pending_state_edits.is_empty() {
            self.clear_pending_state_snapshots();
            return true;
        }
        let original = self.pending_state_edits.take();
        let (Some(dir), Some(name)) = (
            self.open_project_dir.clone(),
            self.open_project_name.clone(),
        ) else {
            return true;
        };
        // Epic czhzI0d: each entry gets the snapshot of the case right after it. A large surface
        // still being stored on its background thread holds the entry back (never the frame).
        let mut entries = original.clone();
        match self.assign_state_snapshots(&mut entries, &dir, &name, false) {
            Ok(true) => {}
            Ok(false) => {
                self.pending_state_edits.requeue(original);
                self.last_state_edit_at = Some(self.now());
                if let Some(ctx) = &self.wake_ctx {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                return false;
            }
            Err(e) => {
                entries = original.clone();
                self.snapshots_not_kept(&e);
            }
        }
        match self.append_history(&dir, &name, &entries) {
            Ok(()) => {
                tracing::info!("change history: {} edit(s) recorded", entries.len());
                self.clear_pending_state_snapshots();
                self.history_caught_up();
                true
            }
            Err(e) => {
                tracing::error!("change history: edits could not be recorded: {e}");
                self.hold_project_save(&e);
                if !report {
                    self.last_state_edit_at = Some(self.now());
                    // The save waits for this entry: nothing is queued on the writer thread to
                    // fail and wake an idle window, so the retry frame is asked for here.
                    if let Some(ctx) = &self.wake_ctx {
                        ctx.request_repaint();
                    }
                }
                // Without the snapshot data given above: they are made again on the retry.
                self.pending_state_edits.requeue(original);
                false
            }
        }
    }

    fn clear_pending_state_snapshots(&mut self) {
        self.pending_state_before = None;
        self.pending_state_after = None;
    }

    /// Epic czhzI0d (TOR-06-xNpQNiR): gives `entries` (the queued edits, about to be appended to
    /// the history of `dir`/`name`) their category and a snapshot of the case after each, numbered
    /// like the entry. `Ok(false)` while a large surface is still being stored (`wait` is false);
    /// with `wait` the call blocks for it. With no snapshotter the entries are left as they are.
    fn assign_state_snapshots(
        &mut self,
        entries: &mut [change_history::ChangeEntry],
        dir: &Path,
        name: &str,
        wait: bool,
    ) -> std::io::Result<bool> {
        let (Some(snapshotter), Some(before), Some(after)) = (
            self.snapshotter.as_mut(),
            self.pending_state_before.as_ref(),
            self.pending_state_after.as_ref(),
        ) else {
            return Ok(true);
        };
        if !wait && !(snapshotter.is_ready(before)? && snapshotter.is_ready(after)?) {
            return Ok(false);
        }
        // A history that cannot even be counted cannot be appended to either: that failure is
        // reported by the append, not as a snapshot problem.
        let Ok(lines) = self.history_lines.count(dir, name) else {
            return Ok(true);
        };
        snapshotter.assign_project_edits(lines as u64 + 1, before, after, entries)?;
        Ok(true)
    }

    /// Epic czhzI0d: the snapshot of the case after each of `entries` (Case Setup's committed
    /// edits), numbered like the entries; see `assign_state_snapshots`.
    fn assign_case_snapshots(
        &mut self,
        entries: &mut [change_history::ChangeEntry],
        dir: &Path,
        name: &str,
    ) -> std::io::Result<()> {
        if self.snapshotter.is_none() || self.open_project_dir.is_none() {
            return Ok(());
        }
        let state = self.current_project_state();
        let Ok(lines) = self.history_lines.count(dir, name) else {
            return Ok(());
        };
        match self.snapshotter.as_mut() {
            Some(snapshotter) => snapshotter.assign_current(lines as u64 + 1, &state, entries),
            None => Ok(()),
        }
    }

    /// Epic czhzI0d: lends the History & Trust screen the snapshot store and the project as it
    /// stands, for the entries its Case Setup suppress, restore and resolve record (they are
    /// applied by the screen, so their snapshot is taken there). Not while a roll-back runs.
    fn lend_legacy_snapshots(&mut self) {
        if self.history_job.is_some() || self.history_trust.legacy_snapshots.is_some() {
            return;
        }
        if let Some(snapshotter) = self.snapshotter.take() {
            let base = self.current_project_state();
            self.history_trust.legacy_snapshots =
                Some(crate::screens::history_trust::LegacySnapshots { snapshotter, base });
        }
    }

    fn take_back_legacy_snapshots(&mut self) {
        if let Some(lent) = self.history_trust.legacy_snapshots.take() {
            self.snapshotter = Some(lent.snapshotter);
        }
    }

    /// Epic czhzI0d: snapshots could not be kept for edits being recorded; the edits are recorded
    /// without them, and cannot be rolled back to or suppressed.
    fn snapshots_not_kept(&mut self, error: &std::io::Error) {
        tracing::error!("snapshots could not be kept: {error}");
        self.project_banner = Some(ErrorBanner::new(
            format!(
                "The change history was written, but a snapshot of the case could not be kept                  ({error}), so the newest change cannot be rolled back to or suppressed."
            ),
            "Check the project folder is writable and the disk is not full; later changes keep              their snapshots once it is.",
            "Dismiss",
        ));
    }

    /// Issue #149: the change history cannot be written, so the project save waits for it (the
    /// saved project is never ahead of its history). The window shows a strip, drawn from this
    /// flag and not from the banner slot (which any other message can overwrite), until the
    /// history catches up or the user saves anyway; recovery copies keep being written meanwhile.
    fn hold_project_save(&mut self, error: &std::io::Error) {
        self.history_hold = true;
        self.history_hold_reason = error.to_string();
    }

    /// Issue #149: the background writer could not flush the change history to disk, so it held
    /// back the project saves queued after the flush. The hold is shown as for a failed write,
    /// and the project as it now stands waits to be saved: the next save (the next edit, the
    /// exit) queues a new flush ahead of it (`save_project_file`).
    fn history_sync_failed_with(&mut self, error: &str) {
        tracing::error!("change history: could not be flushed to disk: {error}");
        self.history_sync_failed = true;
        self.hold_project_save(&std::io::Error::other(error.to_string()));
        if self.deferred_save.is_none() {
            self.deferred_save = Some(self.current_project_state());
        }
    }

    /// A flush of the change history to disk passed: after a failed one, the writer lets saves
    /// through again, and the hold lifts unless edits are still waiting to be written.
    fn history_synced(&mut self) {
        if !std::mem::take(&mut self.history_sync_failed) {
            return;
        }
        if self.unwritten_history().is_empty() {
            self.history_caught_up();
        }
    }

    /// Issue #149: the change history was written: lifts the hold, and — when the project had
    /// been saved ahead of it — settles the marker once nothing is left unwritten: removed when
    /// this session's edits were all it held, applied first when it also holds edits of an
    /// earlier session that could not be added when the project was opened.
    fn history_caught_up(&mut self) {
        self.history_hold = false;
        if !self.history_behind || !self.unwritten_history().is_empty() {
            return;
        }
        let (Some(dir), Some(name)) = (
            self.open_project_dir.clone(),
            self.open_project_name.clone(),
        ) else {
            return;
        };
        let settled = if self.marker_from_earlier_session {
            change_history::reconcile_behind_marker(&dir, &name).map(|_| ())
        } else {
            change_history::clear_behind_marker(&dir, &name)
        };
        match settled {
            Ok(()) => {
                self.history_behind = false;
                self.marker_from_earlier_session = false;
                // Only what this run recorded: an earlier session's list is the user's to
                // acknowledge.
                self.unrecorded_history.retain(|u| {
                    u.earlier_session || !(u.project_dir == dir && u.project_name == name)
                });
            }
            Err(e) => tracing::warn!("history marker could not be settled: {e}"),
        }
    }

    /// Every change-history entry queued for the open project and not yet written, without
    /// taking them.
    fn unwritten_history(&mut self) -> Vec<change_history::ChangeEntry> {
        let mut entries = self.pending_state_edits.take();
        self.pending_state_edits.requeue(entries.clone());
        let case = self.case_setup.take_all_history();
        self.case_setup.requeue_pending_history(case.clone());
        entries.extend(case);
        entries
    }

    /// Issue #149: saves the project although its change history could not be written, so work
    /// is never lost to a history that cannot be. What the history is missing is added to a
    /// marker file beside the project (read, applied and removed the next time it is opened, or
    /// settled once the history catches up) — after the writer has put the project on disk, so a
    /// crash in between never leaves a marker saying edits are in a project that lacks them.
    /// A project that could not be saved is an error and nothing else changes. The project is
    /// saved even when the marker cannot be written; that failure is returned and shown, and
    /// kept in the app's state file for the next launch.
    fn save_project_anyway(&mut self) -> std::io::Result<()> {
        let (Some(dir), Some(name)) = (
            self.open_project_dir.clone(),
            self.open_project_name.clone(),
        ) else {
            return Ok(());
        };
        let entries = self.unwritten_history();
        let state = self
            .deferred_save
            .take()
            .unwrap_or_else(|| self.current_project_state());
        // Anything the writer still holds from before — and any failure it already reported —
        // is shown for what it is and set apart, so only this save's result counts below.
        self.writer.flush();
        let earlier = self.writer.drain_reports();
        self.show_write_reports(earlier);
        // Saved ahead of the history on purpose: past a failed flush of it too.
        self.writer.release_saves();
        self.history_sync_failed = false;
        self.save_project_file(state.clone());
        self.writer.flush();
        let reports = self.writer.drain_reports();
        let save_failed = reports
            .iter()
            .any(|r| r.target == WriteTarget::ProjectFile && r.error.is_some());
        self.show_write_reports(reports);
        if save_failed {
            self.deferred_save = Some(state);
            return Err(std::io::Error::other("the project could not be saved"));
        }
        self.history_hold = false;
        let marker = if entries.is_empty() {
            Ok(None)
        } else {
            change_history::write_behind_marker(&dir, &name, &entries)
        };
        match &marker {
            Ok(None) if entries.is_empty() => {}
            Ok(set_aside) => {
                let aside_name = set_aside
                    .as_ref()
                    .and_then(|path| path.file_name().map(|f| f.to_string_lossy().into_owned()));
                let unreadable_note = aside_name
                    .map(|file| {
                        format!(
                            " An earlier marker of missing edits could not be read; it was set \
                             aside as '{file}' in the project folder."
                        )
                    })
                    .unwrap_or_default();
                self.history_behind = true;
                tracing::warn!(
                    "project saved ahead of its change history ({} edit(s) pending)",
                    entries.len()
                );
                self.project_banner = Some(ErrorBanner::new(
                    format!(
                        "The project was saved, but {} not in its change history yet.",
                        if entries.len() == 1 {
                            "1 edit is".to_string()
                        } else {
                            format!("{} edits are", entries.len())
                        }
                    ),
                    format!(
                        "They are kept beside the project and added to the history as soon as it \
                         can be written, or when the project is next opened.{unreadable_note}"
                    ),
                    "Dismiss",
                ));
            }
            Err(e) => {
                tracing::error!("history marker could not be written: {e}");
                self.unrecorded_history.retain(|u| {
                    u.earlier_session || !(u.project_dir == dir && u.project_name == name)
                });
                self.unrecorded_history.push(UnrecordedHistory {
                    earlier_session: false,
                    project_dir: dir.clone(),
                    project_name: name.clone(),
                    edits: entries
                        .iter()
                        .take(10)
                        .map(|e| e.description.clone())
                        .collect(),
                    total_edits: entries.len(),
                });
                self.project_banner = Some(ErrorBanner::new(
                    format!(
                        "The project was saved, but its change history is behind and the record \
                         of the missing edits could not be written either ({e})."
                    ),
                    "Make the project folder writable; the missing edits stay queued and are \
                     written as soon as the history can be.",
                    "Dismiss",
                ));
            }
        }
        marker.map(|_| ())
    }

    /// Issue #149: the open project is being left although its change history cannot be written
    /// (the user confirmed): saves it as it is, keeps what the history is missing in its marker
    /// file, and empties the queues so nothing reaches the next project's log. Fails — leaving
    /// everything queued — if the marker cannot be written.
    fn leave_ahead_of_history(&mut self) -> std::io::Result<()> {
        self.save_project_anyway()?;
        let _ = self.pending_state_edits.take();
        self.clear_pending_state_snapshots();
        let _ = self.case_setup.take_all_history();
        self.last_state_edit_at = None;
        self.history_behind = false;
        self.history_hold = false;
        Ok(())
    }

    /// TOR-06-euXu5ZG: appends the Case Setup's committed field edits to the project's change
    /// history (one all-or-nothing append). A failed write is logged and shown with the next
    /// action; the edits stay queued and are written ahead of the next committed edit, never
    /// dropped.
    fn flush_case_history(&mut self) {
        let entries = self.case_setup.take_pending_history();
        if entries.is_empty() {
            return;
        }
        // Issue #49: edits made before these Case Setup ones are written first, in order.
        self.flush_state_history();
        let (dir, name) = self.project_dir_and_name();
        // Epic czhzI0d: with the snapshot of the case after them (the originals are queued again
        // if the write fails, so no half-made snapshot data stays on them).
        let original = entries.clone();
        let mut entries = entries;
        if let Err(e) = self.assign_case_snapshots(&mut entries, &dir, &name) {
            entries = original.clone();
            self.snapshots_not_kept(&e);
        }
        match self.append_history(&dir, &name, &entries) {
            Ok(()) => {
                tracing::info!("change history: {} field edit(s) recorded", entries.len());
                self.history_caught_up();
            }
            Err(e) => {
                tracing::error!("change history: field edits could not be recorded: {e}");
                self.project_banner = Some(ErrorBanner::new(
                    format!("The change history could not be saved ({e})."),
                    "Check the project folder is writable and the disk is not full; the edits \
                     will be saved with your next change.",
                    "Dismiss",
                ));
                self.case_setup.requeue_pending_history(original);
            }
        }
    }

    /// Epic czhzI0d (TOR-06-1nZkFiD): tells the user that the project was put back to how it was
    /// before a roll-back or suppression the last session did not finish.
    fn show_interrupted_history_action(&mut self) {
        let mine = crate::history_actions::interrupted_banner();
        self.recovery_banner = Some(match self.recovery_banner.take() {
            None => mine,
            Some(other) => ErrorBanner::new(
                format!("{} {}", mine.problem, other.problem),
                other.next_action,
                "Dismiss",
            ),
        });
    }

    /// Epic czhzI0d: what the History & Trust screen is told each frame — the mesher or solver
    /// that is running, and the size of the snapshot store (read at most every two seconds).
    fn history_context(&mut self) -> crate::history_requests::HistoryContext {
        let running_job = if self.mesh.state == MeshScreenState::Loading {
            Some("The mesh run".to_string())
        } else if self.run_monitoring.is_running() {
            Some("The solver run".to_string())
        } else {
            None
        };
        let stale = self
            .snapshot_stats
            .is_none_or(|(at, _, _)| self.now().saturating_duration_since(at).as_secs() >= 2);
        if stale && self.active_tab == 5 {
            if let Some(snapshotter) = &self.snapshotter {
                let store = snapshotter.store();
                if let (Ok(count), Ok(bytes)) = (store.entry_count(), store.size_bytes()) {
                    self.snapshot_stats = Some((self.now(), count, bytes as f64 / 1_000_000.0));
                }
            }
        }
        crate::history_requests::HistoryContext {
            running_job,
            snapshot_count: self.snapshot_stats.map(|(_, count, _)| count),
            snapshot_megabytes: self.snapshot_stats.map(|(_, _, mb)| mb),
        }
    }

    /// Epic czhzI0d: once a frame — finishes a roll-back or suppression whose background thread has
    /// ended, hands the screen its context, and starts the request the screen left.
    fn drive_history_requests(&mut self, ctx: &egui::Context) {
        if let Some(job) = self.history_job.take() {
            if job.handle.is_finished() {
                self.finish_history_job(job);
            } else {
                self.history_job = Some(job);
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        self.history_trust.context = self.history_context();
        if self.history_job.is_some() {
            return;
        }
        if let Some(request) = self.history_trust.pending_request.take() {
            self.start_history_request(request, ctx);
        }
    }

    /// Epic czhzI0d: carries `request` out on a background thread (the surface is read, the case
    /// rebuilt and checked, and the files written off the UI thread), after everything queued has
    /// been written, so the history on disk is the history the action works from.
    fn start_history_request(
        &mut self,
        request: crate::history_requests::HistoryRequest,
        ctx: &egui::Context,
    ) {
        let refuse = |app: &mut Self, banner: ErrorBanner| {
            app.history_trust.finish_request(Err(banner));
        };
        let (Some(dir), Some(name)) = (
            self.open_project_dir.clone(),
            self.open_project_name.clone(),
        ) else {
            return refuse(
                self,
                ErrorBanner::new(
                    "Could not change the case from its history: no project is open.",
                    "Open or create a project, then try again.",
                    "Dismiss",
                ),
            );
        };
        if let Some(job) = self.history_context().running_job {
            return refuse(
                self,
                crate::history_actions::refused_while_running(&job, &request),
            );
        }
        // What the user typed or dragged last is part of the case: written first.
        self.case_setup.commit_edits();
        self.flush_case_history();
        self.flush_state_history();
        if self.history_hold || !self.unwritten_history().is_empty() {
            return refuse(
                self,
                ErrorBanner::new(
                    "Could not change the case from its history: the latest changes could not \
                     be written to the change history yet. The case was left unchanged.",
                    "Check the project folder is writable and the disk is not full, then try \
                     again.",
                    "Dismiss",
                ),
            );
        }
        let live = self.current_project_state();
        if !project_file_path(&dir, &name).exists() {
            self.save_project_file(live.clone());
        }
        // No queued save may land after the action's own.
        self.writer.flush();
        let reports = self.writer.drain_reports();
        self.show_write_reports(reports);
        let log = match change_history::ChangeLog::load(&dir, &name) {
            Ok(log) => log,
            Err(e) => {
                return refuse(
                    self,
                    ErrorBanner::new(
                        format!(
                            "Could not change the case from its history: the change history \
                             could not be read ({e}). The case was left unchanged."
                        ),
                        "Check the project folder, then reopen the project.",
                        "Dismiss",
                    ),
                )
            }
        };
        if !crate::history_actions::handles(&log, &request) {
            return refuse(
                self,
                ErrorBanner::new(
                    "This change is a Case Setup value, which is suppressed and restored from its \
                     own row on the History & Trust table.",
                    "Use the button on the change's row.",
                    "Dismiss",
                ),
            );
        }
        let snapshotter = match self.snapshotter.take() {
            Some(snapshotter) => snapshotter,
            None => match crate::case_snapshots::Snapshotter::open(&dir, &name) {
                Ok(snapshotter) => snapshotter,
                Err(e) => {
                    return refuse(
                        self,
                        ErrorBanner::new(
                            format!(
                                "Could not change the case from its history: the snapshots \
                                 could not be opened ({e}). The case was left unchanged."
                            ),
                            "Check the project folder is writable, then reopen the project.",
                            "Dismiss",
                        ),
                    )
                }
            },
        };
        let (before, wake, request_kept) = (live.clone(), ctx.clone(), request.clone());
        let spawned = std::thread::Builder::new()
            .name("stokesfoam-history".to_string())
            .spawn(move || {
                let (mut snapshotter, mut log) = (snapshotter, log);
                let result = crate::history_actions::carry_out(
                    &request,
                    &live,
                    &mut log,
                    &mut snapshotter,
                    &dir,
                    &name,
                    None,
                );
                wake.request_repaint();
                HistoryJobDone {
                    snapshotter,
                    result,
                }
            });
        match spawned {
            Ok(handle) => {
                self.history_job = Some(HistoryJob {
                    handle,
                    before,
                    request: request_kept,
                })
            }
            Err(e) => {
                // The snapshotter went with the closure; the next use opens it again.
                tracing::error!("history action could not start a thread: {e}");
                refuse(
                    self,
                    ErrorBanner::new(
                        "Could not change the case from its history: the operating system \
                         refused a new thread. The case was left unchanged.",
                        "Close other programs, then try again.",
                        "Dismiss",
                    ),
                );
            }
        }
    }

    /// Epic czhzI0d: a roll-back or suppression has finished on its thread: the new case goes on
    /// every screen, without counting as an edit, and the screen is told what happened.
    fn finish_history_job(&mut self, job: HistoryJob) {
        self.state_revision += 1;
        let done = match job.handle.join() {
            Ok(done) => done,
            Err(_) => {
                tracing::error!("a history action stopped unexpectedly");
                if let (Some(dir), Some(name)) = (&self.open_project_dir, &self.open_project_name) {
                    self.snapshotter = crate::case_snapshots::Snapshotter::open(dir, name).ok();
                }
                self.history_trust_opened = false;
                self.history_trust.finish_request(Err(ErrorBanner::new(
                    "The roll-back or suppression stopped unexpectedly. If it had not finished, \
                     it is undone the next time the project is opened.",
                    "Reopen the project, then try again.",
                    "Dismiss",
                )));
                return;
            }
        };
        self.snapshotter = Some(done.snapshotter);
        self.snapshot_stats = None;
        // The table reads the history again the next frame it is shown.
        self.history_trust_opened = false;
        match done.result {
            Ok(applied) => {
                self.apply_state(&applied.state);
                // The new values are the case, not edits to record.
                self.case_setup.rebaseline_history();
                self.undo.push(job.before);
                self.resync_snapshot();
                tracing::info!("history action done: {}", applied.outcome.summary);
                // The mesh-currency check is told after every action: it marks the mesh out of
                // date, or clears the mark when the case equals the state the mesh was built from.
                let how = match job.request {
                    crate::history_requests::HistoryRequest::RollBack { .. }
                    | crate::history_requests::HistoryRequest::UndoRollback { .. } => {
                        crate::mesh_currency::HowChanged::RolledBack
                    }
                    _ => crate::mesh_currency::HowChanged::Suppressed,
                };
                self.note_case_changed(
                    applied.change_id,
                    applied.outcome.summary.clone(),
                    Some(how),
                );
                self.history_trust.finish_request(Ok(applied.outcome));
            }
            Err(banner) => {
                tracing::warn!("history action refused: {}", banner.problem);
                self.history_trust.finish_request(Err(banner));
            }
        }
    }

    /// Issue #149: before the app leaves the open project for another, writes the change-history
    /// edits still queued for it — the state edits, then Case Setup's, committed or left over from
    /// an earlier failed write — to *its own* log, and then the project save that waited for them.
    /// On a failed write it stops with every unwritten entry still queued, so the caller refuses
    /// the switch: nothing is lost, and nothing can be appended to the next project's log.
    fn settle_open_project_history(&mut self) -> std::io::Result<()> {
        match self.settle_queued_history() {
            Err(e) if self.force_switch => {
                tracing::warn!("leaving the open project ahead of its change history: {e}");
                self.leave_ahead_of_history()
            }
            result => result,
        }
    }

    fn settle_queued_history(&mut self) -> std::io::Result<()> {
        let (Some(dir), Some(name)) = (
            self.open_project_dir.clone(),
            self.open_project_name.clone(),
        ) else {
            return Ok(());
        };
        let original_state = self.pending_state_edits.take();
        if !original_state.is_empty() {
            let mut state_edits = original_state.clone();
            if let Err(e) = self.assign_state_snapshots(&mut state_edits, &dir, &name, true) {
                state_edits = original_state.clone();
                self.snapshots_not_kept(&e);
            }
            if let Err(e) = change_history::append_entries(&dir, &name, &state_edits) {
                self.pending_state_edits.requeue(original_state);
                return Err(e);
            }
        }
        self.clear_pending_state_snapshots();
        let original_case = self.case_setup.take_all_history();
        if !original_case.is_empty() {
            let mut case_edits = original_case.clone();
            if let Err(e) = self.assign_case_snapshots(&mut case_edits, &dir, &name) {
                case_edits = original_case.clone();
                self.snapshots_not_kept(&e);
            }
            if let Err(e) = change_history::append_entries(&dir, &name, &case_edits) {
                self.case_setup.requeue_pending_history(original_case);
                return Err(e);
            }
        }
        self.last_state_edit_at = None;
        if let Some(state) = self.deferred_save.take() {
            self.save_project_file(state);
        }
        // Issue #149: the project is being left: its history's flush to disk (queued on the
        // writer by earlier edits) must have passed, or this is refused as a failed write is.
        match self.finish_queued_writes() {
            Some(e) => Err(std::io::Error::other(e)),
            None => Ok(()),
        }
    }

    /// Waits for every queued background write and shows what failed. Returns why the history
    /// could not be flushed to disk, if the last flush failed (the writer then held the project
    /// saves after it back; `history_sync_failed_with` has set the hold).
    fn finish_queued_writes(&mut self) -> Option<String> {
        self.writer.flush();
        let reports = self.writer.drain_reports();
        let sync_error = reports
            .iter()
            .rev()
            .find(|r| r.target == WriteTarget::History)
            .and_then(|r| r.error.clone());
        self.show_write_reports(reports);
        sync_error
    }

    /// Issue #149: a project was opened or recovered from a copy saved at `saved_at_unix_ns`; the
    /// change history may hold edits made after it (the history of an edit is written before the
    /// project is, so a crash in between leaves the log ahead). One recovery note in the log marks
    /// them, so they are not mistaken for part of the project.
    fn note_unsaved_history(&self, dir: &Path, name: &str, saved_at_unix_ns: u64) {
        match change_history::note_unsaved_edits(
            dir,
            name,
            saved_at_unix_ns,
            crate::state_history::PROJECT_EDIT_KIND,
        ) {
            Ok(0) => {}
            Ok(n) => tracing::warn!(
                "change history: {n} edit(s) recorded after the last save are noted as not in the project"
            ),
            Err(e) => tracing::error!("change history: unsaved edits could not be noted: {e}"),
        }
    }

    /// Issue #149 (review): a project saved ahead of its change history (the history could not be
    /// written, and the project was saved anyway, or the app was closed that way) left a marker
    /// naming the edits the history is missing. Opening the project writes them to the log with
    /// a note and says which they were; a marker that cannot be applied stays for the next open,
    /// and is reported.
    fn reconcile_history_marker(&mut self, dir: &Path, name: &str) {
        // What these flags say is about the project just opened.
        self.history_behind = false;
        self.marker_from_earlier_session = false;
        let banner =
            match change_history::reconcile_behind_marker(dir, name) {
                Ok(missing) if missing.is_empty() => return,
                Ok(missing) => {
                    tracing::warn!(
                        "change history: {} edit(s) the last session could not record were added",
                        missing.len()
                    );
                    ErrorBanner::new(
                        format!(
                        "The last session ended with this project's change history unwritable, \
                         so {} saved in the project but not in its history: {}. {} added to the \
                         history now.",
                        if missing.len() == 1 {
                            "1 edit was".to_string()
                        } else {
                            format!("{} edits were", missing.len())
                        },
                        missing.join("; "),
                        if missing.len() == 1 { "It was" } else { "They were" },
                    ),
                        "Check the change history in History & Trust if you need to review them.",
                        "Dismiss",
                    )
                }
                Err(e) => {
                    tracing::error!("change history: the missing edits could not be added: {e}");
                    // The marker stays on disk with the earlier session's edits: this session's
                    // own marker adds to it, and a later write of the history applies it.
                    self.history_behind = true;
                    self.marker_from_earlier_session = true;
                    ErrorBanner::new(
                        format!(
                        "This project was saved while its change history could not be written, \
                         and the edits the history is missing could not be added to it now ({e})."
                    ),
                        "Make the project folder writable and reopen the project; the list of \
                     missing edits is kept next to the project until then.",
                        "Dismiss",
                    )
                }
            };
        self.recovery_banner = Some(banner);
    }

    /// Issue #98: clears S-02/S-04 refusals once a usable installation is chosen and no
    /// detection is running (see the call in `ui_frame`). If Settings > OpenFOAM is open, its
    /// "Open Settings" invoker is about to disappear, so focus goes to the restored Mesh/Run
    /// control when the screen closes instead (UX Baseline "Keyboard & focus").
    fn clear_settled_refusals(&mut self, ctx: &egui::Context) {
        if self.openfoam.is_busy() || self.openfoam.usable().is_err() {
            return;
        }
        let cleared_mesh = self.mesh.clear_refusal();
        let cleared_run = self.run_monitoring.clear_refusal();
        if !(cleared_mesh || cleared_run) {
            return;
        }
        tracing::info!("OpenFOAM installation chosen; Mesh/Run refusal cleared");
        if self.openfoam.open {
            self.openfoam.forget_return_focus();
            // Issue #125: focus goes to the restored control of the screen the user is on (the
            // one Settings was opened over). A flag set on the other screen would only fire
            // later, when that screen is next shown, and pull focus there out of nowhere.
            match self.active_tab {
                1 if cleared_mesh => self.mesh.focus_restored_control(),
                3 if cleared_run => self.run_monitoring.focus_restored_control(),
                _ => {}
            }
        }
        ctx.request_repaint();
    }

    fn open_new_project_dialog(&mut self) {
        self.geometry.new_project_dialog_open = true;
        // Issue #73 (TOR-01-9BmPO3r): the unit set in Settings > General is preselected.
        self.geometry.new_project_units = self.general.saved.default_unit;
        // Issue #53: a fresh dialog — an error from an earlier, cancelled attempt is not shown
        // against a field the user has not touched yet.
        self.geometry.new_project_name_error = None;
    }

    /// TOR-08-EV9wIAO / TOR-08-9pSr1Ek: registers `dir`/`name` as the open project (so saves,
    /// autosave, and the next launch's crash check know where to look), acquires its lock file,
    /// and loads its Run History.
    fn open_project(&mut self, dir: PathBuf, name: String) {
        // Issue #49: edits not yet written belong to the project they were made in.
        self.flush_state_history();
        if let (Some(old_dir), Some(old_name)) = (&self.open_project_dir, &self.open_project_name) {
            if (old_dir, old_name) != (&dir, &name) {
                self.writer.flush();
                if let Some(old_lock) = self.project_lock.take() {
                    old_lock.release();
                }
            }
        }
        // Issue #149: the lock is taken exclusively (and kept until this project is left). A
        // project another window has open is refused before this point, when it is opened
        // (`load_project`); getting here with it held means it was taken meanwhile.
        let project_path = project_file_path(&dir, &name);
        let already_held = self
            .project_lock
            .as_ref()
            .is_some_and(|lock| lock.is_for(&project_path));
        if !already_held {
            match project_store::lock::acquire_lock(&project_path) {
                Ok(lock) => self.project_lock = Some(lock),
                Err(e @ project_store::lock::LockError::HeldElsewhere { .. }) => {
                    tracing::error!("project lock is held by another window: {e}");
                    self.project_banner = Some(ErrorBanner::new(
                        format!(
                            "This project is open in another StokesFOAM window: {e}. Changes made \
                             in both windows would overwrite each other."
                        ),
                        "Close the project in one of the windows.",
                        "Dismiss",
                    ));
                }
                Err(e) => {
                    tracing::error!("project lock could not be written: {e}");
                    self.project_banner = Some(ErrorBanner::new(
                        format!(
                            "Crash protection is off for this project: its lock file could not be \
                             written ({e})."
                        ),
                        "Check the project folder is writable, then reopen the project.",
                        "Dismiss",
                    ));
                }
            }
        }
        if let Err(problem) = self
            .run_monitoring
            .load_history(dir.join(run_history_file_name(&name)))
        {
            tracing::error!("run history could not be loaded: {problem}");
            self.project_banner = Some(ErrorBanner::new(
                format!("The project opened, but {problem}."),
                "Close other programs using the project folder, then reopen the project.",
                "Dismiss",
            ));
        }
        // Epic czhzI0d: the snapshots of this project (kept in a folder beside it).
        self.snapshotter = match crate::case_snapshots::Snapshotter::open(&dir, &name) {
            Ok(snapshotter) => Some(snapshotter),
            Err(e) => {
                tracing::error!("snapshots cannot be kept for this project: {e}");
                self.project_banner = Some(ErrorBanner::new(
                    format!(
                        "Changes to this project cannot be rolled back or suppressed: its \
                         snapshot folder could not be opened ({e})."
                    ),
                    "Check the project folder is writable, then reopen the project.",
                    "Dismiss",
                ));
                None
            }
        };
        self.snapshot_stats = None;
        self.clear_pending_state_snapshots();
        self.open_project_dir = Some(dir);
        self.open_project_name = Some(name);
        self.last_autosave = self.now();
        self.recovery_generation = project_store::autosave::Generation::A;
        // A new/switched project has its own history file — re-open it next time the tab shows.
        self.history_trust_opened = false;
    }

    /// TOR-08-YN7t1Kz: loads `<dir>/<name>.stokesfoam.json`, validates it, restores every
    /// screen from it, and opens the project. On failure nothing is changed and the returned
    /// banner names the problem and the next action.
    fn load_project(&mut self, dir: &Path, name: &str) -> Result<(), ErrorBanner> {
        let path = project_file_path(dir, name);
        // Issue #149: a project another window holds open is not opened here — two windows
        // saving the same file would overwrite each other. (A lock this window holds is its own.)
        let ours = self
            .project_lock
            .as_ref()
            .is_some_and(|lock| lock.is_for(&path));
        if !ours {
            match project_store::lock::is_held(&path) {
                Ok(false) => {}
                Ok(true) => {
                    tracing::warn!("open refused: the project is open in another window");
                    return Err(ErrorBanner::new(
                        format!(
                            "Could not open project '{name}': it is open in another StokesFOAM \
                             window."
                        ),
                        "Close it in that window, or open a different project. Nothing was \
                         changed.",
                        "Dismiss",
                    ));
                }
                Err(e) => return Err(lock_unreadable_banner(name, &e)),
            }
        }
        // Epic czhzI0d (TOR-06-1nZkFiD): a roll-back or suppression the last session did not finish
        // is undone before the project is read.
        let interrupted = crate::history_actions::recover_interrupted(dir, name)?;
        let (state, saved_at) = match project_store::autosave::load_stamped::<ProjectState>(&path) {
            Ok(found) => found,
            Err(e) => {
                tracing::error!("project file could not be read: {e}");
                return Err(ErrorBanner::new(
                    format!("Could not open project '{name}': its project file could not be read ({e})."),
                    "Use File > Open Project… to choose the project file.",
                    "Dismiss",
                ));
            }
        };
        // An opened project file is untrusted input (hand-edited or crafted) — validate before
        // `apply` indexes into its mesh/patches or writes its patch names into a generated
        // OpenFOAM dict (`meshing::case_writer`).
        if let Err(problem) = state.validate() {
            tracing::error!("project file rejected: {problem}");
            return Err(ErrorBanner::new(
                format!("Could not open project '{name}': the file is invalid — {problem}."),
                "Use File > Open Project… to choose a different file.",
                "Dismiss",
            ));
        }
        // Issue #149: leaving another open project: its queued change-history edits go to its
        // own log first, or the open is refused with that project untouched (they would
        // otherwise be written to this project's log with the next flush).
        let leaving_other = self.open_project_dir.is_some()
            && (self.open_project_dir.as_deref() != Some(dir)
                || self.open_project_name.as_deref() != Some(name));
        if leaving_other {
            if let Err(e) = self.settle_open_project_history() {
                let current = self.open_project_name.clone().unwrap_or_default();
                tracing::error!(
                    "open refused: the open project's change history could not be written: {e}"
                );
                let banner = ErrorBanner::new(
                    format!(
                        "Could not open project '{name}': the change history of '{current}' \
                         could not be saved ({e})."
                    ),
                    format!(
                        "Check the project folder is writable and the disk is not full, then open \
                         the project again; or save '{current}' as it is and switch. Nothing was \
                         changed."
                    ),
                    "Save anyway and switch…",
                );
                self.banner_action = Some((
                    banner.clone(),
                    BannerAction::SaveAnywayAndSwitch(SwitchTarget::Open {
                        dir: dir.to_path_buf(),
                        name: name.to_string(),
                    }),
                ));
                return Err(banner);
            }
        }
        self.apply_state(&state);
        self.adopt_mesh_basis_if_missing();
        // A loaded state is the starting point for change recording, not an edit.
        self.case_setup.rebaseline_history();
        self.open_project(dir.to_path_buf(), name.to_string());
        self.undo = project_store::undo::UndoStack::new();
        self.resync_snapshot();
        // Issue #149: edits the history got but the project never did (a crash between the two).
        self.note_unsaved_history(dir, name, saved_at);
        self.reconcile_history_marker(dir, name);
        if interrupted {
            self.show_interrupted_history_action();
        }
        tracing::info!("project opened");
        Ok(())
    }

    /// Opens a project file the user picked (File > Open Project…, Ctrl+O, or the button).
    fn open_project_file(&mut self, path: &Path) {
        let parsed = path.parent().zip(
            path.file_name()
                .and_then(|f| f.to_str())
                .and_then(|f| f.strip_suffix(".stokesfoam.json")),
        );
        let result = match parsed {
            Some((dir, name)) => {
                let (dir, name) = (dir.to_path_buf(), name.to_string());
                self.load_project(&dir, &name)
            }
            None => Err(ErrorBanner::new(
                "Could not open this file: it is not a StokesFOAM project file.",
                "Choose a file whose name ends in .stokesfoam.json.",
                "Dismiss",
            )),
        };
        self.project_banner = result.err();
    }

    /// TOR-08-EV9wIAO: hands the current state to the background writer for one of the two
    /// rotating recovery segments once 30 seconds have elapsed since the last autosave —
    /// called once a frame with the frame's clock; a no-op with no project open, before the
    /// interval elapses, or while the "Recover Project?" dialog is deciding what the project's
    /// state even is (TOR-08-jXiRL4l: autosaving then would overwrite the recoverable state
    /// with an empty one). Only a snapshot is taken here; serializing and writing happen on
    /// the writer thread, so the frame never waits on the disk.
    fn maybe_autosave_at(&mut self, now: Instant) {
        if !self.autosave_active() {
            return;
        }
        // An edit still going on has not reached the change history: a recovery segment now
        // would put the recovered project ahead of its history. It is autosaved a moment later.
        // Issue #149: not while the history cannot be written at all — recovery copies must keep
        // being written then (a crash would otherwise lose everything since the last project
        // save); the note a recovery adds names the edits the history never got.
        if self.deferred_save.is_some() && !self.history_hold {
            return;
        }
        let (Some(dir), Some(name)) = (&self.open_project_dir, &self.open_project_name) else {
            return;
        };
        // Issue #73 (TOR-08-UzI6Vgm): the interval is the one set in Settings > General.
        if now.saturating_duration_since(self.last_autosave)
            < self.general.saved.autosave_interval()
        {
            return;
        }
        self.last_autosave = now;
        let state = self.current_project_state();
        // Writes only the current generation, then flips — the other generation keeps last
        // tick's state, the older-but-valid fallback TOR-08-LkkHBWw's recovery needs if this
        // tick's write is itself the damaged one.
        self.writer
            .write_recovery_segment(dir, name, state, self.recovery_generation);
        self.recovery_generation = self.recovery_generation.next();
    }

    /// The one condition both autosaving and scheduling the next autosave use: a project is open
    /// and no Recover Project? decision is pending. Were the two to differ, a frame could be
    /// scheduled for an autosave that never runs — and, overdue forever, repaint nonstop.
    fn autosave_active(&self) -> bool {
        self.open_project_dir.is_some()
            && self.open_project_name.is_some()
            && self.pending_recovery.is_none()
            && !self.geometry.recover_dialog_open
    }

    /// TOR-08-EV9wIAO / TOR-08-jXiRL4l: with a project open, wakes the UI when the next autosave
    /// is due. Autosave runs inside a frame, and an idle window no longer repaints on its own
    /// (issue #50) — without this, edits followed by inactivity would never be autosaved.
    fn schedule_next_autosave(&self, ctx: &egui::Context) {
        if !self.autosave_active() {
            return;
        }
        let due = self
            .general
            .saved
            .autosave_interval()
            .saturating_sub(self.now().saturating_duration_since(self.last_autosave));
        ctx.request_repaint_after(due);
    }

    /// Surfaces failed background writes: logged (no paths) and shown on the project banner.
    fn report_write_failures(&mut self) {
        let reports = self.writer.drain_reports();
        self.show_write_reports(reports);
    }

    /// Names each failed background write on the project banner.
    fn show_write_reports(&mut self, reports: Vec<project_store::autosave::WriteReport>) {
        for report in reports {
            if report.target == WriteTarget::History && report.error.is_none() {
                self.history_synced();
            }
            let Some(error) = report.error else {
                continue;
            };
            let what = match report.target {
                WriteTarget::ProjectFile => "The project could not be saved",
                WriteTarget::RecoverySegment => "The autosave could not be written",
                WriteTarget::History => {
                    self.history_sync_failed_with(&error);
                    continue;
                }
            };
            tracing::error!("{what}: {error}");
            self.project_banner = Some(ErrorBanner::new(
                format!("{what}: {error}."),
                "Check the project folder is writable and the disk is not full; your next edit \
                 will save again.",
                "Dismiss",
            ));
        }
    }

    /// Issue #73 (TOR-01-6l9iSS9, TOR-01-gyEHbsC; BAS-12, UIX-23): draws with the colours the
    /// theme setting asks for — Dark, Light, or, following the system, what Windows is set to.
    ///
    /// Event-driven, no polling (so an idle window sleeps): Windows reports a change of its
    /// dark/light setting to winit (`WM_SETTINGCHANGE` → `ThemeChanged`), which wakes the window
    /// and which eframe stores in `frame.info().system_theme` (`note_system_theme`) — and answers
    /// by resetting the visuals to plain egui's, whatever the theme setting. So the colours are
    /// applied again whenever the wanted ones change *or* the visuals on the context are no
    /// longer ours (`visuals_are_ours`).
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let wanted = self.general.saved.theme.mode(self.system_seen);
        if self.applied_mode != Some(wanted) || !visuals_are_ours(ctx, wanted) {
            ctx.set_visuals(theme::egui_visuals(wanted.tokens(), wanted));
            self.mode = wanted;
            self.applied_mode = Some(wanted);
        }
    }

    /// What eframe knows of the system theme this frame (`frame.info().system_theme`, set at
    /// startup and on every `ThemeChanged`); `None` leaves what was seen before.
    fn note_system_theme(&mut self, reported: Option<eframe::Theme>) {
        if let Some(theme) = reported {
            self.system_seen = mode_from_theme(theme);
        }
    }

    /// Keyboard & focus: any modal dialog open disables every other control.
    fn any_modal_open(&self) -> bool {
        self.openfoam.open
            || self.general.open
            || self.paraview.settings.open
            || self.mesh.modal_open()
            || self.geometry.recover_dialog_open
            || self.switch_confirm.is_some()
            || self.unrecorded_confirm_open
            || self.run_monitoring.modal_open()
            || self.history_trust.modal_open()
            || self.history_trust.convergence.modal_open()
            || self.history_job.is_some()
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

    /// One frame of the whole window — everything `update()` does once the native menu is
    /// attached, so tests drive exactly this with synthetic input.
    fn ui_frame(
        &mut self,
        ctx: &egui::Context,
        wgpu_render_state: Option<&egui_wgpu::RenderState>,
    ) {
        // TOR-01-vMMxqON: restore the saved window placement, then track the live one.
        self.sync_window_placement();
        // Issue #121: the Geometry view draws through the GPU renderer too.
        self.geometry.render_state = wgpu_render_state.cloned();

        // Issue #50: only when the title changes — a viewport command requests a repaint, so
        // sending it every frame kept an idle window repainting (and burning CPU) forever.
        let title = self.window_title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        let modal_open = self.any_modal_open() || crate::presets::ui::dialog_open(ctx);
        // F1 and the info icons' requests (held while a dialog is open).
        self.help.begin_frame(ctx, self.active_tab, modal_open);
        while let Ok(event) = self.menu_events.try_recv() {
            self.handle_menu_event(&event.id, modal_open);
        }

        apply_reduced_motion(ctx, self.reduced_motion || self.general.saved.reduce_motion);
        self.apply_theme(ctx);

        // Issue #98: a Mesh/Run refusal stops holding the moment a usable installation is chosen
        // (Save in S-07, the automatic choice, Refresh) — clear it so S-02/S-04 offer Mesh/Run
        // again without a relaunch. Never while a detection runs: until it settles, a chosen
        // installation that is in fact missing still reads as usable (`chosen_missing` needs a
        // finished listing), and a ChosenMissing refusal must not vanish on Open Settings or
        // Refresh. It is decided again on the first frame after the detection settles.
        self.clear_settled_refusals(ctx);
        // Issue #125: S-02's "Cannot mesh" banner for an invalid S-01 value goes once every S-01
        // value is valid again (after the user fixes the field on S-01), not only on dismissal.
        if self.mesh.showing_s01_field_banner()
            && crate::screens::geometry_workspace::first_invalid_s01_field(
                &self.geometry.domain,
                &self.geometry.refinement_boxes,
            )
            .is_none()
            && self.mesh.clear_s01_field_banner()
        {
            ctx.request_repaint();
        }

        if !modal_open && ctx.input(|i| i.key_pressed(egui::Key::K) && i.modifiers.command) {
            chrome::open_palette(ctx);
        }
        // BAS-15: the UI zoom (Ctrl+= / Ctrl+- / Ctrl+0) and full screen (F11).
        self.apply_zoom(ctx);
        let toggle_fullscreen = ctx.input(scaling::fullscreen_toggle_pressed);
        self.sync_fullscreen(ctx, toggle_fullscreen);
        let shortcuts = ctx.input(Shortcuts::read);
        self.apply_shortcuts(shortcuts, modal_open);

        // TOR-04-pSBKRkN / TOR-04-bUeOlDv: the installations are looked for once at startup (on a
        // background thread), so the single one is chosen without opening Settings > OpenFOAM.
        if self.openfoam.detection == DetectionState::NotStarted {
            let wake_ctx = ctx.clone();
            self.openfoam
                .set_wake(std::sync::Arc::new(move || wake_ctx.request_repaint()));
            self.openfoam.start_detection();
        }
        // TOR-04-YpbpMsh: the convergence study uses the chosen installation too.
        self.history_trust.convergence.installation =
            self.openfoam.usable().map_err(|refusal| refusal.banner());

        self.report_write_failures();
        self.maybe_autosave_at(self.now());
        self.schedule_next_autosave(ctx);

        // TOR-04-alxx3vv / TOR-04-TOXhzlQ: the active run is polled every frame whichever tab
        // is showing, so its plot, history record, and convergence never wait on S-04 being
        // open — and a convergence opens Post-Processing from wherever the user is.
        self.poll_active_run(ctx);

        // Keyboard & focus: a modal dialog disables every other control so Tab can only move
        // between the dialog's own controls.
        let modal_open = self.any_modal_open();
        self.geometry.modal_open = modal_open;
        let tab_specs = self.workflow_tab_specs();
        let mut bar_result = None;
        egui::TopBottomPanel::top("workflow_bar")
            .frame(chrome::bar_frame(ctx))
            .show(ctx, |ui| {
                // TOR-01-4yTl4vG: the bar wraps (and drops the inactive tabs' icons) at the
                // 1024px minimum width instead of clipping.
                crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, |ui| {
                    // TOR-01-x9cOO3y: the brand mark is chrome, not a document heading — the
                    // page has exactly one `ui.heading`, rendered in the central panel below.
                    let version = format!("StokesFOAM v{}", env!("CARGO_PKG_VERSION"));
                    bar_result = Some(chrome::workflow_bar(
                        ui,
                        &tab_specs,
                        self.active_tab,
                        &version,
                    ));
                });
            });
        if let Some(bar) = bar_result {
            for (i, tab_response) in bar.tabs.iter().enumerate() {
                let Some(tab_response) = tab_response else {
                    continue;
                };
                // Issue #183: the discard confirmation removed the button that opened it, so
                // focus goes to the nearest control that remains: the open screen's tab.
                if self.active_tab == i && std::mem::take(&mut self.focus_active_tab) {
                    tab_response.request_focus();
                }
                if tab_response.clicked() {
                    self.active_tab = i;
                }
            }
            if bar.version_clicked {
                self.show_about = true;
            }
            if bar.palette_clicked && !modal_open {
                chrome::open_palette(ctx);
            }
        }
        self.render_status_bar(ctx);

        // Issue #149 review: the held project save is shown for as long as it is held, drawn
        // from the flag itself — a later message on the banner slot cannot hide it.
        if self.history_hold {
            egui::TopBottomPanel::top("history_hold_strip")
                .default_height(120.0)
                .show(ctx, |ui| {
                    crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, |ui| {
                        ui.add_space(crate::theme::space::XS);
                        let detail = format!(
                            "The change history cannot be written ({}). Your edits are kept in \
                             memory and recovery copies are still written; the project file is \
                             not updated until the history can be, so it never gets ahead of it.",
                            self.history_hold_reason
                        );
                        let save_anyway = crate::widgets::kit::banner(
                            ui,
                            crate::theme::Status::Error,
                            HISTORY_HOLD_TITLE,
                            Some(&detail),
                            |ui| crate::widgets::kit::secondary_button(ui, SAVE_ANYWAY_LABEL),
                        );
                        if save_anyway.clicked() {
                            let _ = self.save_project_anyway();
                        }
                    });
                });
        }

        // Issue #149 review: edits that no history and no marker records, kept until seen. Its own
        // strip: opening or recovering a project cannot overwrite it.
        if !self.unrecorded_history.is_empty() {
            egui::TopBottomPanel::top("unrecorded_history_strip")
                .default_height(if self.unrecorded_collapsed {
                    72.0
                } else {
                    140.0
                })
                .show(ctx, |ui| {
                    crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, |ui| {
                        ui.add_space(crate::theme::space::XS);
                        if self.unrecorded_collapsed {
                            // Out of the way, but kept: the record is not cleared by hiding it.
                            let show = crate::widgets::kit::banner(
                                ui,
                                crate::theme::Status::Warn,
                                UNRECORDED_TITLE,
                                None,
                                |ui| {
                                    crate::widgets::kit::tertiary_button(ui, UNRECORDED_SHOW_LABEL)
                                },
                            );
                            if show.clicked() {
                                self.unrecorded_collapsed = false;
                            }
                            return;
                        }
                        let lines: Vec<String> = self
                            .unrecorded_history
                            .iter()
                            .map(|u| {
                                format!(
                                    "'{}' was saved with {} its change history does not have: \
                                     {}.",
                                    u.project_name,
                                    if u.edit_count() == 1 {
                                        "1 edit".to_string()
                                    } else {
                                        format!("{} edits", u.edit_count())
                                    },
                                    u.described()
                                )
                            })
                            .collect();
                        let (hide, discard) = crate::widgets::kit::banner(
                            ui,
                            crate::theme::Status::Warn,
                            UNRECORDED_TITLE,
                            None,
                            |ui| {
                                for line in &lines {
                                    ui.add(egui::Label::new(line.as_str()).wrap());
                                }
                                ui.add(
                                    egui::Label::new(
                                        "The history could not be written and neither could \
                                         the record of what it is missing. Check the History & \
                                         Trust screen and add what you need by hand.",
                                    )
                                    .wrap(),
                                );
                                ui.add_space(crate::theme::space::XS);
                                ui.horizontal(|ui| {
                                    let hide = crate::widgets::kit::secondary_button(
                                        ui,
                                        UNRECORDED_HIDE_LABEL,
                                    );
                                    let discard = crate::widgets::kit::tertiary_button(
                                        ui,
                                        UNRECORDED_DISCARD_LABEL,
                                    );
                                    (hide, discard)
                                })
                                .inner
                            },
                        );
                        if hide.clicked() {
                            self.unrecorded_collapsed = true;
                        }
                        if discard.clicked() {
                            self.unrecorded_confirm_return = Some(discard.id);
                            self.unrecorded_confirm_open = true;
                            self.unrecorded_confirm_needs_focus = true;
                        }
                    });
                });
        }
        self.render_unrecorded_confirm(ctx);

        // TOR-08-LkkHBWw and failed saves: banners shown above every tab.
        if self.recovery_banner.is_some() || self.project_banner.is_some() {
            // A banner is taller than the 20 px egui gives a panel on its first frame (it clips what
            // overflows), so give it room to paint whole on the frame it appears.
            egui::TopBottomPanel::top("project_banners")
                .default_height(160.0)
                .show(ctx, |ui| {
                    crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, |ui| {
                        if let Some(banner) = self.recovery_banner.clone() {
                            if ui
                                .push_id("recovery_banner", |ui| banner.ui(ui))
                                .inner
                                .clicked()
                            {
                                self.recovery_banner = None;
                            }
                        }
                        if let Some(banner) = self.project_banner.clone() {
                            let response = ui.push_id("project_banner", |ui| banner.ui(ui)).inner;
                            // UX Baseline: a cancelled confirmation returns focus to its invoker.
                            if std::mem::take(&mut self.refocus_project_banner) {
                                response.request_focus();
                            }
                            if response.clicked() {
                                let clicked = self.project_banner.take();
                                // Issue #149: the action belongs to the banner it was made for.
                                if let (Some(clicked), Some((banner, action))) =
                                    (clicked, self.banner_action.take())
                                {
                                    if clicked == banner {
                                        // Kept so Cancel in the confirmation can put it back.
                                        self.switch_confirm_banner =
                                            Some((banner.clone(), action.clone()));
                                        self.run_banner_action(action);
                                    }
                                }
                            }
                        }
                    });
                });
        }

        self.render_switch_confirm(ctx);

        // TOR-08-DCa18VD: a single generic hook catches every mutating action on every screen
        // without per-action special-casing — see `with_undo_snapshot`.
        let active_tab = self.active_tab;
        if self.previous_tab != Some(active_tab) {
            // Leaving Case Setup completes whatever field was still being edited there (its
            // widget is no longer drawn, so it can never report losing focus).
            if self.previous_tab == Some(2) {
                self.case_setup.commit_edits();
            }
            // TOR-06-euXu5ZG: entering History & Trust re-reads the log, so every edit made
            // since it was last shown is listed.
            if active_tab == 5 {
                self.history_trust_opened = false;
            }
            // TOR-05-jOrfkkV: entering Post-Processing re-checks the case folder for results.
            if active_tab == 4 {
                self.post_processing_entered = true;
            }
            // TOR-04-5XAwmFI: opening Run & Monitoring re-reads the project's Run History, so
            // headless runs recorded since it was last shown are listed.
            if active_tab == 3 {
                if let Err(problem) = self.run_monitoring.reload_history() {
                    tracing::error!("run history could not be reloaded");
                    self.run_monitoring.show_history_problem(ErrorBanner::new(
                        format!("The Run History could not be read: {problem}."),
                        "Close other programs using the project folder, then open Run & \
                         Monitor again.",
                        "Dismiss",
                    ));
                }
            }
            self.previous_tab = Some(active_tab);
            // Written before the History & Trust log is re-read below.
            self.flush_state_history();
            self.flush_case_history();
        }
        self.help.show(ctx, modal_open);
        // The mesh run's thread checks and writes the case off the UI thread; apply its report
        // whichever screen is showing, so a rewritten case locks Run & Monitor straight away.
        if self.mesh.is_preparing() {
            self.mesh.poll_mesh();
        }
        self.apply_mesh_rewrites();
        let had_input = ctx.input(|i| {
            !i.raw.events.is_empty()
                || !i.raw.dropped_files.is_empty()
                || !i.raw.hovered_files.is_empty()
        });
        self.with_frame_undo_snapshot(had_input, |app| {
            egui::CentralPanel::default()
                .frame(chrome::page_frame(ctx))
                .show(ctx, |ui| {
                    // Keyboard & focus: while a modal dialog is open, nothing behind it can take
                    // focus or clicks.
                    crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, |ui| {
                        // The page header: label tag, the page's one heading, a one-line subtitle.
                        crate::widgets::kit::page_header(
                            ui,
                            &chrome::page_tag(active_tab),
                            page_heading_for_tab(active_tab),
                            Some(chrome::page_subtitle(active_tab)),
                            // Help (F1) and the Expert switch sit at the header's right.
                            |ui| app.help.chrome(ui, active_tab),
                        );
                        // BAS-14 / UIX-26: the Geometry stage is its dock; another stage is too
                        // once tools sit beside its screen — alone, the screen is drawn as it
                        // always was.
                        let bare = app
                            .workspace
                            .stage_dock(active_tab)
                            .is_some_and(|d| wdock::is_bare(d, active_tab));
                        if active_tab == 0 || !bare {
                            app.show_stage_dock(ui, active_tab, wgpu_render_state);
                            return;
                        }
                        app.render_stage_body(ui, active_tab, wgpu_render_state);
                    });
                });
            // Detached tool windows (and, off a multi-viewport backend, their embedded stand-ins)
            // are drawn here, inside the undo snapshot: an edit in one is an edit like any other.
            app.show_detached_windows(ctx, wgpu_render_state, modal_open);
            if active_tab == 1 {
                let (dir, name) = app.project_dir_and_name();
                app.mesh.render_override_dialog(ctx, &dir, &name);
            }
            app.run_monitoring.render_delete_confirm(ctx);
            if active_tab == 5 {
                app.lend_legacy_snapshots();
                app.history_trust
                    .render_dialogs(ctx, &mut app.case_setup, &app.mesh.case_dir);
                app.take_back_legacy_snapshots();
            }
            app.sync_project_core_count();
            // Issue #49 review: read after this frame's widgets ran, for the next edit's save.
            app.interaction_active = Self::interaction_in_progress(ctx);
        });
        self.flush_case_history();
        self.flush_settled_state_history(ctx);
        self.drive_history_requests(ctx);
        self.track_case_file_writes();

        // UIX-26: View > Layouts…, then whatever the docks, windows, menus and shortcuts asked of
        // the workspace this frame.
        self.show_layouts_dialog(ctx);
        self.process_workspace_actions(ctx);

        // TOR-08-9pSr1Ek: the recovery prompt is drawn from here, over whichever tab is active.
        self.geometry.render_recover_modal(ctx);
        if let Some(choice) = self.geometry.recover_result.take() {
            self.handle_recover_result(choice);
        }

        if self.show_about {
            // UX Baseline "Keyboard & focus": Escape closes the dialog (taken here, so a dialog
            // drawn after it does not close with it), and focus starts on its one button.
            let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let first_frame = !self.about_focused;
            egui::Window::new("About StokesFOAM")
                .collapsible(false)
                .resizable(false)
                // Centred like every other dialog, not over the screen's heading.
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fade_in(true)
                .show(ctx, |ui| {
                    ui.set_max_width(ABOUT_DIALOG_WIDTH);
                    // The name wordmark (Instrument Sans) appears only here (brand.md).
                    let wordmark = crate::theme::font::wordmark(ui.ctx(), "StokesFOAM", 28.0)
                        .color(ui.visuals().text_color());
                    ui.label(wordmark);
                    ui.label(crate::theme::font::mono(about_dialog_version_text()));
                    ui.label(format!("Theme: {}", self.general.saved.theme.label()));
                    ui.add_space(crate::theme::space::XS);
                    // INT-20 / TOR-01-6mzIe5M: the OpenFOAM licence notice.
                    for line in ABOUT_OPENFOAM_NOTICE {
                        ui.add(egui::Label::new(line).wrap());
                    }
                    ui.add_space(crate::theme::space::XS);
                    for line in ABOUT_PARAVIEW_NOTICE {
                        ui.add(egui::Label::new(line).wrap());
                    }
                    ui.add_space(crate::theme::space::S);
                    let close = crate::widgets::kit::primary_button(ui, "Close");
                    if first_frame {
                        close.request_focus();
                    }
                    if close.clicked() {
                        self.show_about = false;
                    }
                });
            self.about_focused = true;
            if escape {
                self.show_about = false;
            }
        } else {
            self.about_focused = false;
        }

        // TOR-04-WPrADCJ: an "Open Settings" action on any banner this frame opens S-07, with
        // focus returning to that action when it closes.
        if let Some(invoker) = take_open_settings_request(ctx) {
            self.openfoam.open_screen(Some(invoker));
        }
        // S-07 is drawn over whichever tab is open. A changed choice is saved below.
        let settings_action = self.openfoam.render(ctx);
        if settings_action.open_general {
            self.general.open_screen(settings_action.invoker);
        }
        // Issue #73: Settings > General (S-08), the page beside Settings > OpenFOAM. Each hands
        // the control that opened the pages to the other, so closing either returns focus to it.
        let general_action = self.general.render(ctx);
        if general_action.open_openfoam {
            self.openfoam.open_screen(general_action.invoker);
        }
        // Settings > ParaView and the ParaView jobs.
        self.paraview_frame(ctx);

        // The command palette (Ctrl+K) and the toasts sit above everything but never take focus
        // from a dialog's own controls.
        if !modal_open || chrome::palette_open(ctx) {
            let entries = self.palette_entries();
            if let Some(command) = chrome::palette(ctx, &entries) {
                self.run_palette_command(command);
            }
        }
        for (status, text) in chrome::take_queued_toasts() {
            crate::widgets::kit::toast(ctx, status, text);
        }
        crate::widgets::kit::show_toasts(ctx);
        workspace::zoom_indicator::show(ctx);

        // Last, so everything this frame changed (a project opened or recovered, the window
        // moved) is what gets saved.
        self.save_state_if_changed();
    }
}

/// TOR-01-3pa5mhK: the filter used on the native "Import Geometry…" file dialog. Pulled out
/// as a pure function so the filter configuration is testable without opening a real dialog
/// (which would block waiting on a human).
fn geometry_import_filter() -> (&'static str, &'static [&'static str]) {
    // Only formats the importer reads. STEP (`step`, `stp`) is deliberately absent: it is
    // refused until STEP import exists, which is planned with the OpenCASCADE interop. Add
    // the extensions back when `geometry::stl::is_supported_extension`'s successor accepts them.
    ("Geometry", &["stl"])
}

/// Desktop conventions: the native "Open Project…" dialog's filter.
fn project_open_filter() -> (&'static str, &'static [&'static str]) {
    ("StokesFOAM project", &["json"])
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

/// TOR-04-5XAwmFI: the solver log a Run History row opens — `record.log_path`, accepted only if
/// it is a `.log` file inside the record's own case directory (a headless run's case variant,
/// or an interactive run's case; `fallback_case_dir` only for records written before runs
/// recorded their case) and that directory really is an OpenFOAM case (has
/// `system/controlDict`). The history file is on disk and so tamperable; anything else is
/// refused with the problem and the next action.
fn resolve_run_log(
    record: &run_control::history::RunRecord,
    fallback_case_dir: &Path,
) -> Result<PathBuf, ErrorBanner> {
    let refuse = |problem: String| {
        Err(ErrorBanner::new(
            problem,
            "Run the case again to write a new log.",
            "Dismiss",
        ))
    };
    let Some(log_path) = &record.log_path else {
        return Err(ErrorBanner::new(
            format!("{} has no solver log yet.", record.id),
            "Its log is written when the run ends; open it again once the run has finished.",
            "Dismiss",
        ));
    };
    let case_dir = record.case_dir.as_deref().unwrap_or(fallback_case_dir);
    let is_log = log_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("log"));
    if !is_log || !case_dir.join("system/controlDict").is_file() {
        return refuse(format!(
            "The solver log of {} is not a log inside its own case folder.",
            record.id
        ));
    }
    match log_path_within_case_dir(log_path, case_dir) {
        Some(path) => Ok(path),
        None => refuse(format!(
            "The solver log of {} was not found in its case folder.",
            record.id
        )),
    }
}

/// Issue #151 review: the banner when a Run History log cannot be opened. It names the log by
/// its path relative to the case, which `resolve_run_log` has checked is inside the case folder.
fn run_log_open_banner(run_id: &str, cause: &str, log_path: &Path) -> ErrorBanner {
    ErrorBanner::new(
        format!("Could not open the solver log of {run_id} ({cause})."),
        format!(
            "Open {} in the case folder in a text editor.",
            post_processing::foam_files::case_relative(log_path)
        ),
        "Dismiss",
    )
}

/// Issue #151 review: the message when Notepad cannot start for the mesh log. It names the file
/// that was written (`mesh-run.log`), taken from the returned path.
#[cfg_attr(not(windows), allow(dead_code))]
fn mesh_log_open_problem(cause: &str, log_path: &Path) -> String {
    format!(
        "Could not open the log in Notepad ({cause}). Open {} in the case folder in a text editor.",
        post_processing::foam_files::case_relative(log_path)
    )
}

/// TOR-01-uC0G9EH: the text shown in the Help > About dialog, naming StokesFOAM's semantic
/// version. Pulled out as a pure function so it's testable with no window required.
fn about_dialog_version_text() -> String {
    format!("StokesFOAM v{}", env!("CARGO_PKG_VERSION"))
}

/// The width the About dialog's text wraps at — inside the 1024 x 768 minimum window.
const ABOUT_DIALOG_WIDTH: f32 = 440.0;

/// INT-20 / TOR-01-6mzIe5M: what the About dialog says about OpenFOAM — its licence (version 3
/// or later), that it runs as a separate program, that StokesFOAM is not endorsed, and whose
/// trademark the name is (CLAUDE.md "Important Reminders").
const ABOUT_OPENFOAM_NOTICE: [&str; 4] = [
    "StokesFOAM runs OpenFOAM, which is licensed under the GNU General Public License, version 3 \
     or later (GPL-3.0-or-later).",
    "OpenFOAM runs as a separate program that StokesFOAM starts; it is not linked into \
     StokesFOAM.",
    "StokesFOAM is not approved or endorsed by OpenCFD Ltd or by the OpenFOAM Foundation.",
    "OpenFOAM® is a registered trademark of OpenCFD Ltd.",
];

/// What the About dialog says about ParaView (View > Open in ParaView): it is the user's own
/// installation, started as a separate program, under its own licence, and not endorsed.
const ABOUT_PARAVIEW_NOTICE: [&str; 2] = [
    "Open in ParaView starts your own ParaView installation as a separate program; ParaView is \
     licensed under the BSD 3-Clause License and is not part of StokesFOAM.",
    "StokesFOAM is not approved or endorsed by Kitware, Inc. ParaView is a trademark of \
     Kitware, Inc.",
];

/// TOR-01-x9cOO3y: the single page heading shown in the central panel for a given workflow-bar
/// tab — the window title (below) contains this same text, and exactly one `ui.heading` call
/// in `update()` renders it, so the title and the page's one H1 always agree.
fn page_heading_for_tab(tab: usize) -> &'static str {
    match tab {
        0 => "Geometry Workspace",
        _ => WORKFLOW_TABS[tab.min(WORKFLOW_TABS.len() - 1)],
    }
}

/// TOR-01-x9cOO3y: the window title for a given workflow-bar tab index.
fn window_title_for_tab(tab: usize) -> String {
    format!("StokesFOAM — {}", page_heading_for_tab(tab))
}

/// TOR-01-xluKxx4: when reduced motion is on, zero out `egui`'s animation time so no transition
/// plays longer than one frame — the exact mutation `update()` applies every frame, and what
/// this crate's test calls directly instead of duplicating.
/// The colours eframe's system theme names.
fn mode_from_theme(theme: eframe::Theme) -> Mode {
    match theme {
        eframe::Theme::Dark => Mode::Dark,
        eframe::Theme::Light => Mode::Light,
    }
}

/// Whether the visuals on `ctx` are the app's own for `mode` (`theme::egui_visuals`): eframe
/// resets them to plain egui's when Windows changes its theme, which this sees (the panel
/// colour is ours, or it is not).
fn visuals_are_ours(ctx: &egui::Context, mode: Mode) -> bool {
    let visuals = ctx.style().visuals.clone();
    visuals.panel_fill == theme::color32(mode.tokens().fill)
        && visuals.error_fg_color == theme::color32(mode.tokens().error)
}

/// Issue #123: egui lets a press within `interact_radius` (5 points) of a small click-and-drag
/// widget go to that widget instead of the big drag background under the pointer. For the dock
/// separator that means a press up to 5 points inside a panel grabs the gutter beside it (and
/// starts no box selection or panel drag). The radius is therefore 0 only where it does harm: a
/// press inside a dock panel's body within `GUTTER_REACH` of a gutter. Everywhere else egui's
/// default stays, so small controls (checkboxes, sliders, tab close buttons) keep their snap.
const GUTTER_REACH: f32 = 5.0;

/// Whether `pos` is inside a panel's body (not its tab bar) and within `GUTTER_REACH` of a gutter,
/// by the rectangles egui_dock laid out last frame.
fn inside_a_panel_beside_a_gutter(dock: &DockState<String>, pos: egui::Pos2) -> bool {
    use egui_dock::Node;
    let mut in_a_body = false;
    let mut beside_a_gutter = false;
    for node in dock.main_surface().iter() {
        match node {
            Node::Leaf { viewport, .. } => in_a_body |= viewport.contains(pos),
            Node::Horizontal { rect, fraction } => {
                let x = rect.min.x + rect.width() * fraction;
                let band = egui::Rect::from_min_max(
                    egui::pos2(x - DOCK_SEPARATOR_WIDTH / 2.0, rect.min.y),
                    egui::pos2(x + DOCK_SEPARATOR_WIDTH / 2.0, rect.max.y),
                );
                beside_a_gutter |= band.distance_to_pos(pos) <= GUTTER_REACH;
            }
            Node::Vertical { rect, fraction } => {
                let y = rect.min.y + rect.height() * fraction;
                let band = egui::Rect::from_min_max(
                    egui::pos2(rect.min.x, y - DOCK_SEPARATOR_WIDTH / 2.0),
                    egui::pos2(rect.max.x, y + DOCK_SEPARATOR_WIDTH / 2.0),
                );
                beside_a_gutter |= band.distance_to_pos(pos) <= GUTTER_REACH;
            }
            Node::Empty => {}
        }
    }
    in_a_body && beside_a_gutter
}

/// Sets egui's snap radius for this frame's hit test (it reads the style as the frame begins, so
/// this runs from `raw_input_hook`): 0 inside a panel beside a gutter, egui's default elsewhere.
/// The position is the press origin while a button is down, else the pointer's latest position.
fn set_interact_radius(
    ctx: &egui::Context,
    dock: &DockState<String>,
    on_dock_tab: bool,
    raw: &egui::RawInput,
) {
    let pointer = raw
        .events
        .iter()
        .rev()
        .find_map(|e| match e {
            egui::Event::PointerMoved(pos) | egui::Event::PointerButton { pos, .. } => Some(*pos),
            _ => None,
        })
        .or_else(|| ctx.input(|i| i.pointer.latest_pos()));
    let position = ctx
        .input(|i| {
            i.pointer
                .any_down()
                .then(|| i.pointer.press_origin())
                .flatten()
        })
        .or(pointer);
    let wanted = if on_dock_tab && position.is_some_and(|p| inside_a_panel_beside_a_gutter(dock, p))
    {
        0.0
    } else {
        egui::Style::default().interaction.interact_radius
    };
    if ctx.style().interaction.interact_radius != wanted {
        ctx.style_mut(|style| style.interaction.interact_radius = wanted);
    }
}

fn apply_reduced_motion(ctx: &egui::Context, reduced_motion: bool) {
    // The OS setting, the app setting and STOKESFOAM_REDUCE_MOTION are folded together by
    // `motion::configure`, which also zeroes egui's own animation time.
    crate::motion::configure(ctx, reduced_motion);
}

/// TOR-01-xluKxx4: honors the Windows "client area animation" setting (`motion::system_reduced`).
fn detect_reduced_motion() -> bool {
    crate::motion::system_reduced()
}

impl eframe::App for StokesFoamApp {
    /// Keyboard & focus: while a modal dialog is open, Tab is handled by the dialog itself so
    /// focus can never leave it.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        set_interact_radius(ctx, &self.dock_state, self.active_tab == 0, raw_input);
        if self.unrecorded_confirm_open {
            self.unrecorded_confirm_focus.filter_input(raw_input);
        }
        if self.switch_confirm.is_some() {
            self.switch_confirm_focus.filter_input(raw_input);
        }
        self.mesh.filter_modal_input(raw_input);
        self.geometry.filter_recover_modal_input(raw_input);
        self.run_monitoring.filter_modal_input(raw_input);
        self.history_trust.filter_modal_input(raw_input);
        self.history_trust.convergence.filter_modal_input(raw_input);
        self.openfoam.filter_modal_input(raw_input);
        self.general.filter_modal_input(raw_input);
        self.paraview.settings.filter_modal_input(raw_input);
    }

    /// TOR-08-9pSr1Ek: called only on a clean shutdown (never on a force-kill or power cut) —
    /// every queued save (project and app state) is finished first, then the lock file is
    /// removed: exactly what lets the *next* launch tell a clean exit apart from an unclean one.
    fn on_exit(&mut self, _gl: Option<&glow::Context>) {
        // Epic czhzI0d: a roll-back or suppression under way is let finish (all or nothing).
        if let Some(job) = self.history_job.take() {
            let _ = job.handle.join();
        }
        self.flush_state_history();
        // The history's flush to disk runs on the writer: its outcome decides the hold below.
        let _ = self.finish_queued_writes();
        // Issue #149: a history that still cannot be written never costs the project's edits:
        // the project is saved as it is, and a marker names what its history is missing.
        if self.history_hold {
            if let Err(e) = self.save_project_anyway() {
                tracing::error!("exiting with the change history behind and no marker: {e}");
            }
        }
        self.writer.flush();
        self.save_state_if_changed();
        if let Some(saver) = &mut self.state_saver {
            saver.flush();
        }
        if let Some(lock) = self.project_lock.take() {
            lock.release();
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Fonts and type/spacing styles (idempotent; the first call requests one repaint so the
        // bundled fonts are live on the next frame).
        crate::theme::install_style(ctx);
        self.attach_native_menu_if_needed(ctx, frame);
        self.note_system_theme(frame.info().system_theme);
        let wgpu_render_state = frame.wgpu_render_state().cloned();
        self.ui_frame(ctx, wgpu_render_state.as_ref());
        // Issue #146: the first completed frame says so, with the window's state, so a system
        // check can tell a process that is drawing from one that is not.
        if !self.first_frame_logged {
            self.first_frame_logged = true;
            tracing::info!("{FIRST_FRAME_DRAWN} ({})", window_note(ctx));
        }
    }
}

/// Issue #149 review: edits saved in a project whose change history could not take them and
/// whose marker file could not be written either. Kept in the app's own state file (another
/// folder), so the next launch can still say that the history is behind, and by what.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct UnrecordedHistory {
    project_dir: PathBuf,
    project_name: String,
    edits: Vec<String>,
    /// How many edits there were in all: `edits` holds only the first few descriptions. 0 in a
    /// state file written before this was kept, meaning `edits.len()`.
    #[serde(default)]
    total_edits: usize,
    /// Read from the state file at launch, not made by this run: such an entry stays until the
    /// user has seen it (the strip's button), however the project is opened or recovered.
    #[serde(default)]
    earlier_session: bool,
}

impl UnrecordedHistory {
    /// How many edits are missing from the project's history, whatever was listed.
    fn edit_count(&self) -> usize {
        self.total_edits.max(self.edits.len())
    }

    /// The edits named, with "and N more" when there were more than were kept.
    fn described(&self) -> String {
        let more = self.edit_count() - self.edits.len();
        if more == 0 {
            self.edits.join("; ")
        } else {
            format!("{}; and {more} more", self.edits.join("; "))
        }
    }
}

/// Issue #149 review: the strip shown while the project save is held.
const HISTORY_HOLD_TITLE: &str = "Project saves are held (change history unwritable)";
const SAVE_ANYWAY_LABEL: &str = "Save project anyway";
/// Issue #149 review: the strip for edits no history and no marker records.
const UNRECORDED_TITLE: &str = "Change history is behind the saved project";
const UNRECORDED_HIDE_LABEL: &str = "Hide for now";
const UNRECORDED_SHOW_LABEL: &str = "Show details";
const UNRECORDED_DISCARD_LABEL: &str = "Discard the record…";
const UNRECORDED_CONFIRM_TITLE: &str = "Discard this record?";
const UNRECORDED_CONFIRM_LABEL: &str = "Discard the record";

/// What a project banner's one action does, when it is more than "Dismiss" (issue #149).
#[derive(Clone, Debug)]
enum BannerAction {
    /// A switch to another project was refused because the open project's change history could
    /// not be written: asks to save the open project as it is and switch.
    SaveAnywayAndSwitch(SwitchTarget),
}

/// The project a refused switch was going to (issue #149).
#[derive(Clone, Debug)]
enum SwitchTarget {
    Open { dir: PathBuf, name: String },
    New { project: crate::project::Project },
}

/// Issue #149: the project's lock file could not be examined, so the project is not opened on a
/// guess about whether another window has it.
fn lock_unreadable_banner(name: &str, error: &std::io::Error) -> ErrorBanner {
    ErrorBanner::new(
        format!(
            "Could not open project '{name}': its lock file could not be checked ({error}), so \
             it cannot be told whether another window has the project open."
        ),
        "Check that the project folder is readable and writable, then open the project again. \
         Nothing was changed.",
        "Dismiss",
    )
}

impl StokesFoamApp {
    /// The workflow bar's tabs: label, icon, the gate state of each.
    fn workflow_tab_specs(&self) -> Vec<chrome::TabSpec> {
        use crate::icons::Icon;
        const ICONS: [Icon; 6] = [
            Icon::Geometry,
            Icon::Mesh,
            Icon::CaseSetup,
            Icon::Run,
            Icon::PostProcessing,
            Icon::History,
        ];
        const LOCKED: [&str; 6] = [
            "",
            "",
            "Locked until the mesh passes its checks on the Mesh screen.",
            "Locked until Case Setup is complete.",
            "",
            "",
        ];
        (0..WORKFLOW_TABS.len())
            .map(|i| chrome::TabSpec {
                label: WORKFLOW_TABS[i],
                icon: ICONS[i],
                locked: !self.tab_enabled(i),
                locked_hint: LOCKED[i],
                busy: i == 3 && self.run_monitoring.is_running(),
            })
            .collect()
    }

    fn render_status_bar(&self, ctx: &egui::Context) {
        chrome::status_bar(
            ctx,
            &chrome::StatusInfo {
                project: self.open_project_name.clone(),
                openfoam_ready: self.openfoam.usable().is_ok(),
                run_active: self.run_monitoring.is_running(),
                history_held: self.history_hold,
                ui_zoom: self.workspace.ui_zoom,
            },
        );
    }

    fn palette_entries(&self) -> Vec<chrome::Entry> {
        use crate::icons::Icon;
        use chrome::{Command, Entry};
        let mut entries: Vec<Entry> = (0..WORKFLOW_TABS.len())
            .map(|i| Entry {
                command: Command::GoTab(i),
                label: format!("Go to {}", WORKFLOW_TABS[i]),
                shortcut: "",
                icon: self.workflow_tab_specs()[i].icon,
                enabled: self.tab_enabled(i),
            })
            .collect();
        let mut add = |command, label: &str, shortcut, icon, enabled| {
            entries.push(Entry {
                command,
                label: label.to_string(),
                shortcut,
                icon,
                enabled,
            })
        };
        add(
            Command::OpenProject,
            OPEN_PROJECT_MENU_TEXT,
            "Ctrl+O",
            Icon::Folder,
            true,
        );
        add(
            Command::ExportReport,
            EXPORT_REPORT_MENU_TEXT,
            "Ctrl+E",
            Icon::Export,
            true,
        );
        add(Command::Run, RUN_MENU_TEXT, "F5", Icon::Play, true);
        add(
            Command::Stop,
            STOP_MENU_TEXT,
            "Shift+F5",
            Icon::Stop,
            self.run_monitoring.is_running(),
        );
        add(Command::Undo, "Undo", "Ctrl+Z", Icon::Undo, true);
        add(Command::Redo, "Redo", "Ctrl+Y", Icon::Redo, true);
        add(
            Command::Settings,
            SETTINGS_MENU_TEXT,
            "",
            Icon::Settings,
            true,
        );
        add(
            Command::OpenInParaView,
            paraview::OPEN_MENU_TEXT,
            "Ctrl+Shift+O",
            Icon::Export,
            matches!(self.active_tab, 1 | 3 | 4),
        );
        add(
            Command::ParaViewSettings,
            paraview::SETTINGS_MENU_TEXT,
            "",
            Icon::Settings,
            true,
        );
        add(
            Command::ResetLayout,
            RESET_LAYOUT_MENU_TEXT,
            "",
            Icon::Geometry,
            true,
        );
        add(
            Command::HelpTopics,
            HELP_TOPICS_MENU_TEXT,
            "F1",
            Icon::Help,
            true,
        );
        add(Command::About, "About StokesFOAM", "", Icon::Info, true);
        entries
    }

    /// Runs a palette choice through the same methods the menu and the shortcuts use.
    fn run_palette_command(&mut self, command: chrome::Command) {
        use chrome::Command;
        match command {
            Command::GoTab(i) if self.tab_enabled(i) => self.active_tab = i,
            Command::GoTab(_) => {}
            Command::OpenProject => self.open_existing_project(),
            Command::ExportReport => self.export_report_command(),
            Command::Settings => self.openfoam.open_screen(None),
            Command::Run => self.run_command(),
            Command::Stop => self.stop_command(),
            Command::Undo => self.do_undo(),
            Command::Redo => self.do_redo(),
            // The same reset as View > Reset Layout: every stage, detached windows docked.
            Command::ResetLayout => self.workspace.actions.push(workspace::Action::Reset),
            Command::OpenInParaView => self.paraview_open_command(),
            Command::ParaViewSettings => self.paraview.settings.open_screen(None),
            Command::HelpTopics => self.help.request_screen_help(),
            Command::About => self.show_about = true,
        }
    }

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
        // While nothing is imported the pane is a call to action plus the project actions;
        // banners above it can leave too little height for all of it, so it scrolls rather
        // than clipping the project buttons off the bottom (layout floor, 1024 x 768).
        if self.geometry.state == ScreenState::Empty {
            egui::ScrollArea::vertical()
                .id_source("s01-empty-state")
                .auto_shrink([false, false])
                .show(ui, |ui| self.render_geometry_workspace_body(ui));
        } else {
            self.render_geometry_workspace_body(ui);
        }
    }

    fn render_geometry_workspace_body(&mut self, ui: &mut egui::Ui) {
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

        self.render_project_buttons_and_new_project_dialog(ui);

        if debug_controls_shown() && ui.button("Simulate WSL2 error (debug)").clicked() {
            self.simulate_wsl2_error_debug(ui);
        }
    }

    /// TOR-02-yyvFKQN / TOR-02-eWkXWt8 / TOR-02-8ZWRzWX / TOR-02-O3QQncJ / TOR-02-Yo3vqyT /
    /// TOR-02-tJ0k0k0 / TOR-02-JUj2d4X: the Mesh Workspace. The screen's own states are drawn
    /// by `MeshWorkspace::render_screen`; this adds the 3D viewport (with the selected check's
    /// failed cells highlighted) above the Populated table, and carries out the actions that
    /// need the geometry, the real backend, or the OS. Issue #55: the resolution fields follow
    /// the current geometry (TOR-02-uCWaKpo), and "Browse…" on a closed-surface zone opens the
    /// native STL dialog (TOR-02-MJCfHfs).
    fn render_mesh_workspace(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        // Issue #55: the resolution fields show lengths in the project's unit (seen on screen:
        // before this, the unit reached the Mesh Workspace only when a run started).
        // Issue #101 review: a mesher that could not be confirmed stopped marks the case; the
        // way back is offered here too (the Run & Monitor tab may not be reachable).
        if crate::widgets::unconfirmed_banner::show(ui, &self.mesh.case_dir) {
            self.run_monitoring.acknowledge_process_gone();
        }
        self.paraview_bar(ui, paraview::Origin::Mesh);
        self.mesh.length_unit = self.geometry.length_units().map(Into::into);
        // Epic czhzI0d (TOR-06-7j3FtMm): the out-of-date-mesh text.
        crate::widgets::out_of_date_notice::show(ui, self.mesh.out_of_date.as_ref());
        if let Some(mesh) = &self.geometry.imported_mesh {
            self.mesh.resolution.sync_cached(
                mesh,
                self.geometry.mesh_revision,
                &self.geometry.domain,
                &self.geometry.patches,
                &self.geometry.refinement_boxes,
            );
        }
        // The summary strip with the primary action on top, the viewport (Populated), then
        // the presets, the checks and the settings.
        let mut action = self.mesh.render_header(ui, Instant::now());
        if self.mesh.state == MeshScreenState::Populated {
            if let Some(mesh) = &self.geometry.imported_mesh {
                // Performance audit: handed over only when the mesh or the highlight changed.
                let highlight = self.mesh.highlight.as_ref().map(|h| &h.mesh);
                let key = mesh_viewport_key(
                    self.geometry.mesh_revision,
                    mesh,
                    self.mesh.highlighted_check,
                    highlight,
                );
                if self.mesh_viewport_key != Some(key) {
                    self.mesh_viewport_key = Some(key);
                    #[cfg(test)]
                    {
                        self.mesh_viewport_syncs += 1;
                    }
                    self.viewport.set_mesh(mesh);
                    self.viewport.set_highlight_overlay(mesh, highlight);
                }
            }
            ui.add_space(crate::theme::space::S);
            self.viewport.ui(ui, render_state);
            crate::widgets::kit::note(
                ui,
                "Click a failed check below to highlight its cells above.",
            );
        }
        ui.add_space(crate::theme::space::S);
        crate::help::hooks::mesh_presets(ui, &mut self.mesh, &self.geometry);
        let body = self.mesh.render_body(ui);
        action.start_mesh |= body.start_mesh;
        action.view_log |= body.view_log;
        action.browse_zone = action.browse_zone.or(body.browse_zone);
        self.apply_mesh_rewrites();
        if action.start_mesh {
            self.start_mesh_run();
        }
        if action.view_log {
            self.open_mesh_log();
        }
        if let Some(zone) = action.browse_zone {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Choose a closed surface for the refinement zone")
                .add_filter("STL", &["stl", "STL"])
                .pick_file()
            {
                self.mesh.resolution.set_zone_source(zone, path);
            }
        }
        self.mesh.render_yplus_calculator(ui);
        crate::help::hooks::mesh_advanced(
            ui,
            &mut self.help.mesh_preview,
            &self.mesh,
            &self.geometry,
        );
    }

    /// TOR-03-gpGbgWg / TOR-03-tJKl1WO / TOR-03-IKDRVS2 / TOR-03-sQ3UyPe / TOR-03-2PuprqL /
    /// TOR-03-uvQrkP0: the Case Setup Wizard's Empty/Error/Populated states. The tab itself is
    /// already gated by `MeshWorkspace::case_setup_unlocked()` (Epic REIorbV's `tab_enabled`),
    /// so this is only ever reached once a mesh has passed the quality gate or been overridden.
    /// The screen owns its whole state machine (including writing the case and showing a
    /// failed write's problem and next action) so its tests drive the exact same code path.
    fn render_case_setup_wizard(&mut self, ui: &mut egui::Ui) {
        // TOR-03-vR41Xtr / TOR-03-M4puXO2: lengths are entered in the project's unit.
        self.case_setup.length_unit = self.geometry.length_units().map(Into::into);
        self.case_setup.render_screen(
            ui,
            &self.mesh.case_dir,
            &self.geometry.patches,
            self.geometry.chord_meters(),
        );
        crate::help::hooks::case_advanced(
            ui,
            &mut self.help.case_preview,
            &self.mesh.case_dir,
            &self.case_setup.wizard,
            self.case_setup.length_unit,
        );
    }

    /// TOR-04-alxx3vv / TOR-04-J9U9MFT / TOR-04-TOXhzlQ / TOR-04-g5MAzhl / TOR-04-62vW5Nx /
    /// TOR-04-5XAwmFI / TOR-08-HqCeiax: the Run & Monitoring screen's Empty/Loading/Error/
    /// Populated states, with the Run History (and its Lock/Re-run/Delete controls) on the
    /// Empty and Populated states. The tab itself is gated behind `self.case_setup.solved`.
    fn render_run_monitoring(&mut self, ui: &mut egui::Ui) {
        let mut history_action = None;
        self.paraview_bar(ui, paraview::Origin::Run);
        // Epic czhzI0d (TOR-06-7j3FtMm / TOR-06-CGM1u0g): the out-of-date-mesh text.
        self.drop_stale_out_of_date_refusal();
        crate::widgets::out_of_date_notice::show(ui, self.mesh.out_of_date.as_ref());
        // Issue #101 review: the way back from an unconfirmed process comes from the marker on
        // disk, so it is offered in every state and after a restart.
        if crate::widgets::unconfirmed_banner::show(ui, &self.mesh.case_dir) {
            self.run_monitoring.acknowledge_process_gone();
        }
        if self.run_monitoring.mark_failed()
            && crate::widgets::unconfirmed_banner::show_unmarked(ui)
        {
            self.run_monitoring.acknowledge_process_gone();
        }
        if let Some(notice) = self.run_monitoring.residual_notice() {
            ui.colored_label(ui.visuals().warn_fg_color, notice);
        }
        if let Some(note) = self.run_monitoring.archive_note() {
            ui.label(note);
        }
        match self.run_monitoring.state {
            RunScreenState::Empty => {
                let run_button = RunMonitoring::render_empty_state(
                    ui,
                    !self.run_monitoring.process_unconfirmed(),
                );
                self.run_monitoring.take_restored_focus(ui, &run_button);
                if run_button.clicked() {
                    self.start_solver_run();
                }
                let settings_action = self.run_monitoring.render_run_settings(ui);
                if settings_action.apply_convergence_clicked {
                    self.run_monitoring.submit_convergence_criterion();
                }
                history_action = Some(self.run_monitoring.render_run_history(ui));
            }
            RunScreenState::Loading => {
                let elapsed = self
                    .run_monitoring
                    .run_started_at
                    .map(|t| self.now().saturating_duration_since(t))
                    .unwrap_or_default();
                if RunMonitoring::render_loading_state(ui, elapsed) {
                    self.run_monitoring.stop();
                }
            }
            RunScreenState::Error => {
                if let Some(banner) = self.run_monitoring.error.clone() {
                    // TOR-04-g5MAzhl: Retry really runs the case again.
                    // An "Open Settings" refusal action opens S-07 instead (TOR-04-WPrADCJ).
                    if banner.ui(ui).clicked() && !banner.opens_settings() {
                        self.run_monitoring.error = None;
                        if banner.action_label == currency::GO_TO_MESH_LABEL {
                            self.leave_refused_run_for_mesh_workspace();
                        } else {
                            self.start_solver_run();
                        }
                    }
                }
                // The settings a failed start may name as the fix (e.g. the core count).
                let settings_action = self.run_monitoring.render_run_settings(ui);
                if settings_action.apply_convergence_clicked {
                    self.run_monitoring.submit_convergence_criterion();
                }
                history_action = Some(self.run_monitoring.render_run_history(ui));
            }
            RunScreenState::Populated => {
                let action = self.run_monitoring.render_populated_state(ui);
                if action.stop_clicked {
                    self.run_monitoring.stop();
                }
                if action.kill_now_clicked {
                    self.run_monitoring.kill_now();
                }
                if action.run_clicked && !self.run_monitoring.process_unconfirmed() {
                    self.start_solver_run();
                }
                history_action = Some(self.run_monitoring.render_run_history(ui));
            }
        }
        if let Some(action) = history_action {
            if let Some(index) = action.open_log {
                self.open_run_log(index);
            }
            if action.rerun.is_some() {
                if self.run_monitoring.is_running() {
                    self.run_monitoring.history_refused_action = None;
                    self.run_monitoring.history_message = Some(ErrorBanner::new(
                        "A run is already in progress.",
                        "Stop the current run, then click Re-run.",
                        "Dismiss",
                    ));
                } else {
                    self.start_solver_run();
                }
            }
        }
        crate::help::hooks::run_advanced(
            ui,
            &mut self.help.run_preview,
            &self.mesh.case_dir,
            self.run_monitoring.cores.value,
        );
    }

    /// The clock every elapsed-time decision uses (`clock_base` and `clock_offset` let tests pin
    /// and advance it).
    fn now(&self) -> Instant {
        self.clock_base.unwrap_or_else(Instant::now) + self.clock_offset
    }

    /// TOR-04-alxx3vv / TOR-04-TOXhzlQ: polls the in-flight run once (called every frame,
    /// whichever tab is showing) and keeps frames coming while it runs. On convergence,
    /// Post-Processing (S-05) opens automatically.
    fn poll_active_run(&mut self, ctx: &egui::Context) {
        if !self.run_monitoring.is_running() {
            return;
        }
        if self.run_monitoring.poll() == RunMonitoringEvent::Converged {
            self.open_post_processing_after_convergence();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    /// TOR-04-TOXhzlQ / TOR-05-QgkX7gX: "Post-Processing (S-05) should open automatically" —
    /// switch the workflow-bar tab and load the fields of the case that just converged.
    fn open_post_processing_after_convergence(&mut self) {
        let case_dir = self.run_monitoring.case_dir.clone();
        let (_, case_name) = self.project_dir_and_name();
        let signal = RunSignal::from_history(&self.run_monitoring.history, &case_dir);
        let now = self.now();
        self.post_processing
            .open(&case_dir, &case_name, signal, now);
        self.active_tab = 4;
    }

    /// Desktop conventions: Run > Run / F5 — starts the solver on Run & Monitoring, if the case
    /// is ready to solve (the tab is enabled) and no run is already in flight.
    fn run_command(&mut self) {
        if !self.tab_enabled(3) || self.run_monitoring.is_running() {
            return;
        }
        self.active_tab = 3;
        self.start_solver_run();
    }

    /// Desktop conventions: Run > Stop / Shift+F5 — stops the in-flight run.
    fn stop_command(&mut self) {
        if self.run_monitoring.is_running() {
            self.run_monitoring.stop();
        }
    }

    /// TOR-06-euXu5ZG / TOR-06-4WlJ8AX / TOR-06-iTPXv3J / TOR-06-XJQfbcf / TOR-06-yOALijI /
    /// TOR-06-gIrS165: the History & Trust screen's Loading/Empty/Error/Populated states —
    /// re-read each time the tab is entered, then re-dispatched on its own state. A
    /// suppression/restoration applies its rebuilt values to the live Case Setup (and so to
    /// the project file and the case written next).
    fn render_history_trust(&mut self, ui: &mut egui::Ui) {
        // Epic czhzI0d (TOR-06-7j3FtMm): the credibility record follows the out-of-date mark.
        self.sync_out_of_date_flags();
        if !self.history_trust_opened {
            let (dir, name) = self.project_dir_and_name();
            self.history_trust.open(&dir, &name);
            // Epic KbcEj8T: the study meshes on as many cores as the Mesh Workspace is set to.
            self.history_trust.convergence.num_cores = self.mesh.cores.value;
            // The trust regions are re-read on tab entry too, but never under a study still
            // running in the background — its live progress is in memory, not yet on disk.
            if !self.history_trust.convergence.is_running()
                && !self.history_trust.convergence.preparing
            {
                let case_dir = self.mesh.case_dir.clone();
                self.history_trust.open_trust_regions(&case_dir);
            }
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
                self.history_trust.render_populated_state(
                    ui,
                    &mut self.case_setup,
                    &self.mesh.case_dir,
                );
            }
        }
    }

    /// TOR-05-jOrfkkV / TOR-05-z7SkUGs / TOR-05-7Bqk6Wh / TOR-05-QgkX7gX / TOR-05-NdYX1ws: the
    /// Post-Processing screen's Empty/Loading/Error/Populated states. Whether there is a
    /// converged run to show comes from the project's Run History (the run line and the
    /// Empty state), or — for a case with no recorded run — from its results on disk.
    fn render_post_processing(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        let now = self.now();
        let case_dir = self.mesh.case_dir.clone();
        let (_, case_name) = self.project_dir_and_name();
        let signal = RunSignal::from_history(&self.run_monitoring.history, &case_dir);
        let entered = std::mem::take(&mut self.post_processing_entered);
        self.post_processing
            .sync(&case_dir, &case_name, signal, entered, now);
        self.post_processing.poll();
        self.paraview_bar(ui, paraview::Origin::Post);
        // Epic czhzI0d (TOR-06-7j3FtMm): the out-of-date-results text, and the flag on a credibility
        // record already attached to the report.
        self.sync_out_of_date_flags();
        crate::widgets::out_of_date_notice::show(ui, self.mesh.out_of_date.as_ref());

        match self.post_processing.state {
            PostProcessingScreenState::Empty => {
                if PostProcessing::render_empty_state(ui) {
                    self.active_tab = 3;
                }
            }
            PostProcessingScreenState::Loading => {
                // Progress feedback: keep frames coming so the result (or Cancel, at 10 s)
                // appears without waiting for input.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                if self.post_processing.render_loading_state(ui, now) {
                    self.post_processing.cancel_loading();
                }
            }
            PostProcessingScreenState::Error => {
                if self.post_processing.render_error_state(ui) {
                    self.post_processing.retry(now);
                }
            }
            PostProcessingScreenState::Populated => {
                let action = self.post_processing.render_populated(
                    ui,
                    &mut self.post_viewport,
                    render_state,
                );
                if action.export_report {
                    self.export_post_processing_report();
                }
                if action.reload {
                    self.post_processing.retry(now);
                }
            }
        }
    }

    /// File > Export Report… / Ctrl+E: exports from Post-Processing when it shows a case, and
    /// otherwise says why nothing was exported and what to do.
    fn export_report_command(&mut self) {
        if self.post_processing.state == PostProcessingScreenState::Populated {
            self.active_tab = 4;
            self.export_post_processing_report();
        } else {
            self.project_banner = Some(ErrorBanner::new(
                "Nothing to export yet: Post-Processing has no converged run open.",
                "Open Post-Processing once a run has converged, then choose File > Export \
                 Report… again.",
                "Dismiss",
            ));
        }
    }

    /// TOR-05-7Bqk6Wh: asks where to save (a native Save dialog — Desktop conventions) and
    /// writes the report there; the screen shows the outcome.
    fn export_post_processing_report(&mut self) {
        let default_name = format!("{}-report.txt", self.post_processing.case_name);
        if let Some(path) = (self.report_save_dialog)(&default_name) {
            // The outcome (success line or failure banner) is kept on the screen itself.
            if self.post_processing.export_report_to(&path).is_ok() {
                chrome::queue_toast(crate::theme::Status::Ok, "Report exported");
            }
        }
    }

    /// Starts the solver (through `solver_backend` — the real WSL2 bridge in the app) in the
    /// case directory Case Setup already wrote, recording the run under the current project's
    /// own Run History file. Also how Retry and Resume run the case again: a stopped case's
    /// `controlDict` already says `startFrom latestTime;`.
    fn start_solver_run(&mut self) {
        // TOR-06-CGM1u0g: no solver starts on a mesh a suppression or roll-back made out of
        // date; the message names the change and says to mesh again.
        if let Some(banner) = self.out_of_date_refusal() {
            self.run_monitoring.show_refusal(banner);
            return;
        }
        // The Catalyst include, if turned on, is in controlDict when the solver reads it.
        self.paraview_before_run();
        // Issue #101 review: every entry (Run, Resume, Re-run, F5) refuses while the case has an
        // unconfirmed process — the banner above the buttons has the way back.
        if let Some(reason) = wsl2_bridge::unconfirmed_refusal(&self.mesh.case_dir) {
            self.run_monitoring.show_refusal(ErrorBanner::new(
                reason,
                "Click \"Solver is gone\" once it has been ended.",
                "Dismiss",
            ));
            return;
        }
        // TOR-04-Dlcn7iN / TOR-04-RwbAli4 / TOR-04-GAvLFt0: no solver starts without a usable
        // installation; the screen says why and offers "Open Settings".
        let installation = match self.openfoam.usable() {
            Ok(installation) => installation,
            Err(refusal) => {
                self.run_monitoring.show_refusal(refusal.banner());
                return;
            }
        };
        let case_dir = self.mesh.case_dir.clone();
        let (dir, name) = self.project_dir_and_name();
        let history_path = dir.join(run_history_file_name(&name));
        let started_at = change_history::now_rfc3339();
        let backend = (self.solver_backend)(&installation);
        self.run_monitoring.begin_run(
            &case_dir,
            history_path,
            started_at,
            &installation,
            move || backend,
        );
    }

    /// TOR-04-5XAwmFI: opens a Run History row's actual solver log in the OS text viewer — the
    /// log path the record itself names, checked against that record's own case directory
    /// (`resolve_run_log`). A log that cannot be opened is reported with the next action.
    fn open_run_log(&mut self, index: usize) {
        let Some(record) = self.run_monitoring.history.records.get(index).cloned() else {
            return;
        };
        let result = resolve_run_log(&record, &self.run_monitoring.case_dir).and_then(|path| {
            (self.log_opener)(&path)
                .map_err(|e| run_log_open_banner(&record.id, &e.to_string(), &path))
        });
        if let Err(banner) = result {
            self.run_monitoring.show_history_problem(banner);
        }
    }

    // ---- Epic czhzI0d: mesh currency (TOR-06-7j3FtMm / TOR-06-EA4pCRv) -----------------------
    /// Marks the mesh out of date, naming change `change_id`, or clears the mark when a state
    /// comparison finds the case equal to the state the mesh was built from, without saying how
    /// the case changed. The history actions call `note_case_changed` with the wording.
    #[cfg(test)]
    pub(crate) fn note_case_changed_by_history(&mut self, change_id: u64, description: String) {
        self.note_case_changed(change_id, description, None);
    }

    /// Writes the case and starts a mesh run against the real WSL2 bridge, from the current
    /// project's imported geometry, domain, refinement boxes, and patches.
    fn start_mesh_run(&mut self) {
        // Shared, not copied: the surface's snapshot copy is made once per mesh revision.
        let Some(mesh) = self.geometry.shared_mesh() else {
            return;
        };
        // TOR-04-b66ezBU / TOR-04-oIYjuop / TOR-04-GAvLFt0: no mesher starts without a usable
        // installation; the screen says why and offers "Open Settings".
        let installation = match self.openfoam.usable() {
            Ok(installation) => installation,
            Err(refusal) => {
                self.mesh.show_refusal(refusal.banner());
                return;
            }
        };
        let domain = self.geometry.domain;
        let refinement_boxes = self.geometry.refinement_boxes.clone();
        let patches = self.geometry.patches.clone();
        // TOR-02-LHT4CV6: the material point set on the Geometry Workspace (S-01) is what the
        // Mesh Workspace (S-02) checks before meshing.
        self.mesh.material_point = self.geometry.material_point;
        // Issue #38: the unit those lengths are in, so the case is written in metres.
        self.mesh.length_unit = self.geometry.length_units().map(Into::into);
        // TOR-02-uCWaKpo: the run's resolution is recorded in the open project's history.
        let project = self
            .open_project_dir
            .as_deref()
            .zip(self.open_project_name.as_deref());
        // TOR-02-uCWaKpo: every run's resolution is recorded, so a project with no folder to
        // hold its change history is not meshed (the New Project dialog writes the folder; this
        // guards any path that leaves a project without one).
        if project.is_none() {
            self.mesh.error = Some(crate::widgets::error_banner::ErrorBanner::new(
                "Cannot mesh: the project has no folder, so the run could not be recorded in its \
                 change history.",
                "Create the project with \"New Project\" on the Geometry Workspace (S-01), or \
                 open one with File > Open Project…, then click Mesh.",
                "OK",
            ));
            self.mesh.state = MeshScreenState::Error;
            return;
        }
        let backend = (self.mesh_backend)(&installation);
        self.mesh.begin_mesh_shared(
            mesh,
            Some(self.geometry.mesh_revision),
            &domain,
            &refinement_boxes,
            &patches,
            &installation,
            project,
            move || backend,
        );
        // Epic czhzI0d: the case this run meshes is the mesh's basis if the run succeeds.
        self.record_pending_mesh_basis();
        // Issue #83 review: Mesh was refused for an invalid S-01 domain or refinement-box
        // value. Go to the Geometry Workspace with that field focused, where its message is
        // shown next to it. The S-02 banner stays for when the user comes back.
        if let Some(field) = self.mesh.s01_focus.take() {
            self.geometry.focus_request = Some(field);
            self.active_tab = 0;
        }
    }

    /// Re-meshing replaces Case Setup's controlDict/fvSchemes/fvSolution with the meshing
    /// versions, so the case is no longer solvable as written: Run & Monitor stays disabled
    /// until the user runs Case Setup's "Solve" again (PR #56 review). The run's thread writes
    /// the case and reports it through `poll_mesh`, so this follows each poll.
    fn apply_mesh_rewrites(&mut self) {
        if self.mesh.take_case_rewritten() {
            self.case_setup.solved = false;
        }
    }

    /// TOR-02-beIdTso / TOR-04-RGQuJRC: one project core count — whichever screen's field the
    /// user changed this frame becomes the value both show.
    fn sync_project_core_count(&mut self) {
        if self.mesh.cores != self.project_cores {
            self.project_cores = self.mesh.cores.clone();
            self.run_monitoring.cores = self.mesh.cores.clone();
        } else if self.run_monitoring.cores != self.project_cores {
            self.project_cores = self.run_monitoring.cores.clone();
            self.mesh.cores = self.run_monitoring.cores.clone();
        }
    }

    /// TOR-04-RGQuJRC: applies a physical-core detection result as the project core count's
    /// default (physical − 1, or no value with the reason) — the same path the screens' own
    /// defaults take (`CoreCountField::from_detection`); tests inject a machine's count here.
    pub fn set_detected_physical_cores(&mut self, detected: Result<u32, String>) {
        self.state_revision += 1;
        let field = crate::widgets::core_count::CoreCountField::from_detection(detected);
        self.mesh.cores = field.clone();
        self.run_monitoring.cores = field.clone();
        self.project_cores = field;
    }

    /// The directory and name the project's own files (change history, run history) are
    /// written under — the open project's folder/name once one is open, or a temp fallback
    /// otherwise (so a headless run with no project still has somewhere to write).
    fn project_dir_and_name(&self) -> (std::path::PathBuf, String) {
        if let (Some(dir), Some(name)) = (&self.open_project_dir, &self.open_project_name) {
            return (dir.clone(), name.clone());
        }
        match &self.geometry.project {
            Some(project) => (self.geometry.project_dir.clone(), project.name.clone()),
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
            self.mesh.log_problem = Some(mesh_log_open_problem(&e.to_string(), &log_path));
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

    fn render_project_buttons_and_new_project_dialog(&mut self, ui: &mut egui::Ui) {
        // TOR-01-21o2j3S: the "New Project" button carries the stable id focus returns to when
        // the dialog it opens is closed — captured once here, used by the dialog closure below
        // in the same frame.
        // The project actions sit under the Import call to action (centred, quiet) while
        // nothing is imported, and as a quiet row under a hairline at the foot of the screen
        // once a geometry is.
        let (new_project_button, open_clicked) =
            crate::screens::geometry_workspace::project_actions_row(
                ui,
                self.geometry.state == ScreenState::Empty,
                new_project_open_button_id(),
                OPEN_PROJECT_MENU_TEXT,
            );
        let new_project_button_id = new_project_button.id;
        if new_project_button.clicked() {
            self.open_new_project_dialog();
        }
        // TOR-08-YN7t1Kz: the same action as File > Open Project… (Ctrl+O).
        if open_clicked {
            self.open_existing_project();
        }

        let project_before = self.geometry.project.clone();
        let had_project_before = project_before.is_some();
        if self.geometry.new_project_dialog_open {
            egui::Window::new("New Project")
                .collapsible(false)
                .resizable(false)
                // Centred like every other dialog, not over the screen's heading.
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ui.ctx(), |ui| {
                    self.geometry
                        .render_new_project_dialog(ui, new_project_button_id);
                });
        }
        // The dialog calls `create_project_file` on itself; detecting the project's appearance
        // here (rather than threading a callback through the dialog) is this screen's own
        // generic "something changed" signal, the same one `with_undo_snapshot` uses.
        let created = self.geometry.take_project_created();
        if !had_project_before {
            if let Some(project) = self.geometry.project.clone() {
                let dir = self.geometry.project_dir.clone();
                self.open_project(dir, project.name.clone());
                // `create_project_file` wrote a bare `project::Project` (name/units only);
                // overwrite it with the full `ProjectState` immediately so the file's schema is
                // `ProjectState` from the moment of creation onward.
                let state = self.current_project_state();
                self.save_project_file(state);
            }
        } else if created {
            // Issue #138: a project was already open — switch to the new one as Open does.
            if let Some(project) = self.geometry.project.clone() {
                self.switch_to_new_project(project, project_before);
            }
        }
    }

    /// Issue #138: the "New Project" dialog created `project` while another project was open.
    /// Switches to it the way opening a project does (`load_project`): the open project's pending
    /// field-edit history is written to its own log first, then its queued saves are finished
    /// and its lock released and the new project locked (`open_project`), the screens start from
    /// a fresh project state, and the undo stack starts over — so nothing more is ever saved to
    /// the old project's file, and undo cannot reach back into it.
    fn switch_to_new_project(
        &mut self,
        project: crate::project::Project,
        previous: Option<crate::project::Project>,
    ) {
        // Issue #149: written under the still-open project's name, before anything changes —
        // or the switch is refused, and the open project stays exactly as it was.
        if let Err(e) = self.settle_open_project_history() {
            let current = self.open_project_name.clone().unwrap_or_default();
            // The dialog already made the new project's file and named it on S-01: undo both.
            self.geometry.project = previous;
            // Issue #149 review: a file that cannot be taken back is named, not ignored.
            let leftover = project_file_path(&self.geometry.project_dir, &project.name);
            let removal_failed = std::fs::remove_file(&leftover).err();
            if let Some(remove_error) = &removal_failed {
                tracing::warn!(
                    "the new project's file could not be removed after the switch was refused: \
                     {remove_error}"
                );
            }
            tracing::error!(
                "new project refused: the open project's change history could not be written: {e}"
            );
            let banner = ErrorBanner::new(
                format!(
                    "Could not create project '{}': the change history of '{current}' could not \
                     be saved ({e}).",
                    project.name
                ),
                format!(
                    "Check the project folder is writable and the disk is not full, then create \
                     the project again; or save '{current}' as it is and switch.{}",
                    match &removal_failed {
                        None => " Nothing was changed.".to_string(),
                        Some(remove_error) => format!(
                            " The new project's file '{}.stokesfoam.json' could not be removed \
                             ({remove_error}); delete it by hand before using that name again.",
                            project.name
                        ),
                    }
                ),
                "Save anyway and switch…",
            );
            self.banner_action = Some((
                banner.clone(),
                BannerAction::SaveAnywayAndSwitch(SwitchTarget::New { project }),
            ));
            self.project_banner = Some(banner);
            return;
        }
        let name = project.name.clone();
        let fresh = ProjectState {
            project: Some(project),
            ..self.new_project_state.clone()
        };
        self.apply_state(&fresh);
        self.case_setup.rebaseline_history();
        let dir = self.geometry.project_dir.clone();
        self.open_project(dir, name);
        self.undo = project_store::undo::UndoStack::new();
        self.resync_snapshot();
        // `create_project_file` wrote a bare `project::Project`; overwrite it with the full
        // `ProjectState` at once, as for a first project.
        let state = self.current_project_state();
        self.save_project_file(state);
        tracing::info!("switched to a new project");
    }

    /// Issue #149: carries out a project banner's action.
    fn run_banner_action(&mut self, action: BannerAction) {
        match action {
            BannerAction::SaveAnywayAndSwitch(target) => {
                self.switch_confirm = Some(target);
                self.switch_confirm_needs_focus = true;
            }
        }
    }

    /// Issue #149 round 4: discarding the unrecorded-edits record is destructive — it is the only
    /// record there is — so it asks first: the dialog names each project and how many edits,
    /// Cancel is the default (it takes focus), Escape cancels, and only "Discard the record"
    /// clears the list.
    fn render_unrecorded_confirm(&mut self, ctx: &egui::Context) {
        if !self.unrecorded_confirm_open {
            return;
        }
        if self.unrecorded_history.is_empty() {
            self.unrecorded_confirm_open = false;
            return;
        }
        let mut order = Vec::new();
        let mut confirmed = false;
        let mut cancelled = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new(UNRECORDED_CONFIRM_TITLE)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(
                    "This is the only record of edits that were saved in these projects but are \
                     missing from their change history. Discarding it cannot be undone:",
                );
                for u in &self.unrecorded_history {
                    ui.label(format!(
                        "  '{}': {}",
                        u.project_name,
                        if u.edit_count() == 1 {
                            "1 edit".to_string()
                        } else {
                            format!("{} edits", u.edit_count())
                        }
                    ));
                }
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancel");
                    if self.unrecorded_confirm_needs_focus {
                        cancel.request_focus();
                        self.unrecorded_confirm_needs_focus = false;
                    }
                    if cancel.clicked() {
                        cancelled = true;
                    }
                    let discard = ui.button(UNRECORDED_CONFIRM_LABEL);
                    order = vec![cancel.id, discard.id];
                    if discard.clicked() {
                        confirmed = true;
                    }
                });
            });
        self.unrecorded_confirm_focus.cycle(ctx, &order);
        if confirmed {
            tracing::warn!("the unrecorded-edits record was discarded by the user");
            self.unrecorded_history.clear();
            self.unrecorded_confirm_open = false;
            self.unrecorded_confirm_return = None;
            self.focus_active_tab = true;
        } else if cancelled {
            self.unrecorded_confirm_open = false;
            if let Some(id) = self.unrecorded_confirm_return.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }

    /// Issue #149: the "Save anyway and switch?" confirmation. The safe choice, Cancel, is the
    /// default (it takes focus) and Escape cancels.
    fn render_switch_confirm(&mut self, ctx: &egui::Context) {
        let Some(target) = self.switch_confirm.clone() else {
            return;
        };
        let current = self.open_project_name.clone().unwrap_or_default();
        let mut order = Vec::new();
        let mut confirmed = false;
        let mut cancelled = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new("Save anyway and switch?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!(
                    "The change history of '{current}' cannot be written. Switching now saves \
                     '{current}' as it is and keeps the history edits it is missing in a file \
                     beside it; they are added to its history the next time it is opened. Cancel \
                     keeps '{current}' open and changes nothing."
                ));
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancel");
                    if self.switch_confirm_needs_focus {
                        cancel.request_focus();
                        self.switch_confirm_needs_focus = false;
                    }
                    if cancel.clicked() {
                        cancelled = true;
                    }
                    let save = ui.button("Save anyway and switch");
                    order = vec![cancel.id, save.id];
                    if save.clicked() {
                        confirmed = true;
                    }
                });
            });
        self.switch_confirm_focus.cycle(ctx, &order);
        if confirmed {
            self.switch_confirm = None;
            self.switch_confirm_banner = None;
            self.switch_anyway(target);
        } else if cancelled {
            // Cancel changes nothing: the refusal banner and its "Save anyway and switch…"
            // action (the invoker, used up by the click) come back as they were.
            self.switch_confirm = None;
            if let Some((banner, action)) = self.switch_confirm_banner.take() {
                self.project_banner = Some(banner.clone());
                self.banner_action = Some((banner, action));
                self.refocus_project_banner = true;
            }
        }
    }

    /// Issue #149: the switch the user confirmed, with the open project saved as it is.
    fn switch_anyway(&mut self, target: SwitchTarget) {
        self.force_switch = true;
        match target {
            SwitchTarget::Open { dir, name } => {
                // Only a failure is shown: the "saved, N edits not in the history" notice the
                // switch itself raised stays.
                if let Err(banner) = self.load_project(&dir, &name) {
                    self.project_banner = Some(banner);
                }
            }
            SwitchTarget::New { project } => {
                let dir = self.geometry.project_dir.clone();
                match crate::project::create(&dir, &project.name, project.units) {
                    Ok(_) => {
                        let previous = self.geometry.project.clone();
                        self.geometry.project = Some(project.clone());
                        self.switch_to_new_project(project, previous);
                    }
                    Err(e) => {
                        self.project_banner = Some(ErrorBanner::new(
                            format!("Could not create project '{}' ({e}).", project.name),
                            "Choose New Project again with another name. Nothing was changed.",
                            "Dismiss",
                        ));
                    }
                }
            }
        }
        self.force_switch = false;
    }

    /// Issue #149: removes the stale lock a recovery decision leaves behind; a failure is logged
    /// and named on the project banner, not ignored.
    fn clear_stale_lock_or_report(&mut self, project_path: &Path, name: &str) {
        if let Err(e) = project_store::lock::clear_stale_lock(project_path) {
            tracing::warn!("stale lock of '{name}' could not be removed: {e}");
            self.project_banner = Some(lock_unreadable_banner(name, &e));
        }
    }

    /// TOR-08-9pSr1Ek / TOR-08-jXiRL4l / TOR-08-LkkHBWw: carries out the "Recover Project?"
    /// choice. Recover restores the newest readable save (either autosave segment, or the
    /// project file saved after every edit), reopens the project, and names on a banner
    /// anything that could not be recovered. Discard leaves the project closed and its files
    /// untouched (File > Open Project… still opens its last save).
    fn handle_recover_result(&mut self, choice: RecoverChoice) {
        let Some((dir, name)) = self.pending_recovery.take() else {
            return;
        };
        let project_path = project_file_path(&dir, &name);
        match choice {
            RecoverChoice::Discarded => {
                tracing::info!("recovery discarded");
                self.clear_stale_lock_or_report(&project_path, &name);
            }
            RecoverChoice::Recovered => {
                // Epic czhzI0d: an unfinished roll-back or suppression is undone first.
                let interrupted = match crate::history_actions::recover_interrupted(&dir, &name) {
                    Ok(interrupted) => interrupted,
                    Err(banner) => {
                        self.recovery_banner = Some(banner);
                        return;
                    }
                };
                let outcome =
                    project_store::autosave::recover::<ProjectState>(&dir, &name, &project_path);
                let recovered_at = outcome.recovered_at_unix_ns;
                let mut unrecoverable = outcome.unrecoverable;
                // A recovered save is still untrusted disk content (damaged, or hand-edited) —
                // validated the same way a loaded project file is, before `apply` indexes it.
                let recovered = match outcome.state.map(|s| s.validate().map(|()| s)) {
                    Some(Ok(state)) => Some(state),
                    Some(Err(problem)) => {
                        unrecoverable = Some(format!(
                            "Nothing could be recovered: the newest save was rejected — {problem}."
                        ));
                        None
                    }
                    None => None,
                };
                match recovered {
                    Some(state) => {
                        tracing::info!("project recovered");
                        chrome::queue_toast(crate::theme::Status::Ok, "Project recovered");
                        self.apply_state(&state);
                        self.case_setup.rebaseline_history();
                        // Issue #149: edits the history got but the recovered copy never did.
                        if let Some(saved_at) = recovered_at {
                            self.note_unsaved_history(&dir, &name, saved_at);
                        }
                        self.open_project(dir, name);
                        self.undo = project_store::undo::UndoStack::new();
                        self.resync_snapshot();
                        self.save_project_file(state);
                        if let Some(problem) = unrecoverable {
                            tracing::warn!("recovery incomplete: {problem}");
                            self.recovery_banner = Some(ErrorBanner::new(
                                problem,
                                "Review the recovered project and redo any changes made after \
                                 that time.",
                                "Dismiss",
                            ));
                        }
                        if let (Some(dir), Some(name)) = (
                            self.open_project_dir.clone(),
                            self.open_project_name.clone(),
                        ) {
                            self.reconcile_history_marker(&dir, &name);
                        }
                        if interrupted {
                            self.show_interrupted_history_action();
                        }
                    }
                    None => {
                        let problem = unrecoverable
                            .unwrap_or_else(|| "Nothing could be recovered.".to_string());
                        tracing::error!("recovery failed: {problem}");
                        self.clear_stale_lock_or_report(&project_path, &name);
                        self.recovery_banner = Some(ErrorBanner::new(
                            problem,
                            "Use File > Open Project… to open another project, or click New \
                             Project to start again.",
                            "Dismiss",
                        ));
                    }
                }
            }
        }
    }

    /// TOR-08-YN7t1Kz: File > Open Project… (Ctrl+O) — picks a saved project file in a native
    /// dialog and opens it.
    fn open_existing_project(&mut self) {
        let (filter_name, extensions) = project_open_filter();
        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter_name, extensions)
            .pick_file()
        else {
            return;
        };
        self.open_project_file(&path);
    }

    /// Handles one click on a custom native-menu item that `MenuRouter` queued (Quit never is:
    /// the router closes the window itself). While a modal dialog is open, only About acts.
    fn handle_menu_event(&mut self, id: &muda::MenuId, modal_open: bool) {
        self.state_revision += 1;
        if *id == self.native_menu.about_id {
            self.show_about = true;
        } else if *id == self.native_menu.help_topics_id && !modal_open {
            self.help.request_screen_help();
        } else if *id == self.native_menu.open_project_id && !modal_open {
            self.open_existing_project();
        } else if *id == self.native_menu.export_report_id && !modal_open {
            self.export_report_command();
        } else if *id == self.native_menu.settings_id && !modal_open {
            // TOR-04-tELvvgt: File > Settings… opens Settings > OpenFOAM (S-07).
            self.openfoam.open_screen(None);
        } else if *id == self.native_menu.undo_id && !modal_open {
            self.do_undo();
        } else if *id == self.native_menu.redo_id && !modal_open {
            self.do_redo();
        } else if *id == self.native_menu.run_id && !modal_open {
            self.run_command();
        } else if *id == self.native_menu.stop_id && !modal_open {
            self.stop_command();
        } else if *id == self.native_menu.reset_layout_id && !modal_open {
            self.workspace.actions.push(workspace::Action::Reset);
        } else if *id == self.native_menu.full_screen_id {
            self.workspace
                .actions
                .push(workspace::Action::ToggleFullscreen);
        } else if *id == self.native_menu.zoom_in_id {
            self.workspace
                .actions
                .push(workspace::Action::Zoom(scaling::ZoomCommand::In));
        } else if *id == self.native_menu.zoom_out_id {
            self.workspace
                .actions
                .push(workspace::Action::Zoom(scaling::ZoomCommand::Out));
        } else if *id == self.native_menu.zoom_reset_id {
            self.workspace
                .actions
                .push(workspace::Action::Zoom(scaling::ZoomCommand::Reset));
        } else if *id == self.native_menu.layouts_id && !modal_open {
            self.workspace.actions.push(workspace::Action::OpenLayouts);
        } else if *id == self.native_menu.dock_all_id && !modal_open {
            self.workspace.actions.push(workspace::Action::DockAll);
        } else if let Some(i) = self.native_menu.preset_ids.iter().position(|p| p == id) {
            if !modal_open {
                self.workspace
                    .actions
                    .push(workspace::Action::ApplyPreset(i));
            }
        } else if let Some((_, tool)) = self.native_menu.tool_ids.iter().find(|(t, _)| t == id) {
            if !modal_open {
                self.workspace
                    .actions
                    .push(workspace::Action::OpenTool(tool.to_string()));
            }
        } else if *id == self.native_menu.paraview_open_id && !modal_open {
            self.paraview_open_command();
        } else if *id == self.native_menu.paraview_settings_id && !modal_open {
            self.paraview.settings.open_screen(None);
        }
    }
}

/// The workspace (BAS-14, BAS-15, UIX-26, UIX-29): the stage docks, detached tool windows, UI
/// zoom, full screen and layouts — see `crate::workspace`.
impl StokesFoamApp {
    /// A workflow stage's screen as it is drawn on its own: History & Trust with its own scroll
    /// area, every other screen inside one vertical scroll area (Layout floor: it scrolls
    /// instead of clipping at the 1024 x 768 minimum window size).
    fn render_stage_body(
        &mut self,
        ui: &mut egui::Ui,
        stage: usize,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        if stage == 5 {
            // History & Trust owns its own single vertical scroll area
            // (`HistoryTrust::scroll_area`, Epic KbcEj8T); wrapping it in a second
            // vertical `ScrollArea` would nest two and break its layout.
            self.lend_legacy_snapshots();
            self.render_history_trust(ui);
            self.take_back_legacy_snapshots();
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if stage == 1 {
                    self.render_mesh_workspace(ui, render_state);
                } else if stage == 2 {
                    self.render_case_setup_wizard(ui);
                } else if stage == 3 {
                    self.render_run_monitoring(ui);
                } else if stage == 4 {
                    self.render_post_processing(ui, render_state);
                } else {
                    ui.label("This workflow area is built by a later epic.");
                }
            });
    }

    /// One tool's contents, wherever it is: docked, floating or in a window of its own.
    fn render_tool(
        &mut self,
        ui: &mut egui::Ui,
        tool: &str,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        match tool {
            tools::VIEWPORT => self.render_geometry_workspace(ui),
            tools::MODEL_TREE => self.geometry.render_geometry_tree(ui),
            tools::PROPERTIES => {
                ui.label("No selection.");
            }
            tools::LOG => {
                // Issue #53: the application's own log lines (what it writes to stderr), newest
                // at the bottom.
                // Issue #125: sized by the line count; only the rows on screen are copied.
                let line_count = crate::logging::recent_line_count();
                if line_count == 0 {
                    ui.label("StokesFOAM log output appears here.");
                } else {
                    let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show_rows(ui, row_height, line_count, |ui, rows| {
                            for line in crate::logging::recent_lines_in(rows) {
                                ui.monospace(line);
                            }
                        });
                }
            }
            tools::RESIDUALS => {
                let status = self.run_monitoring.status_text();
                self.run_monitoring.update_plot_series();
                let drawn = self.run_monitoring.residual_series().drawn();
                workspace::views::residuals(ui, drawn, &status);
            }
            tools::MESH_QUALITY => workspace::views::mesh_quality(ui, self.mesh.checks()),
            tools::SECOND_VIEW => self.render_second_view(ui, render_state),
            other => match tools::spec_of(other).map(|t| t.kind) {
                Some(tools::ToolKind::Screen(stage)) => {
                    self.render_stage_body(ui, stage, render_state)
                }
                _ => {
                    ui.label(format!("'{other}' is not a StokesFOAM panel."));
                }
            },
        }
    }

    /// "3D View 2": the imported geometry through a camera of its own — beside the first view,
    /// or on another monitor.
    fn render_second_view(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        let Some(mesh) = &self.geometry.imported_mesh else {
            ui.label(
                "No geometry to show yet. Import one on the Geometry screen and it appears here \
                 too, with a camera of its own.",
            );
            return;
        };
        let ws = &mut self.workspace;
        if ws.second_view_revision != Some(self.geometry.mesh_revision) {
            ws.second_view.set_mesh(mesh);
            ws.second_view_revision = Some(self.geometry.mesh_revision);
        }
        ui.label("Drag to orbit, scroll to zoom. This view has its own camera.");
        ws.second_view.ui(ui, render_state);
    }

    /// Draws workflow stage `stage`'s dock: the layout switch animation, the responsive minimum
    /// sizes (without rewriting the user's layout), the dock itself, and tabs dropped outside
    /// the main window torn off into windows of their own.
    fn show_stage_dock(
        &mut self,
        ui: &mut egui::Ui,
        stage: usize,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        let now = ui.input(|i| i.time);
        let animation_time = ui.style().animation_time;
        let (opacity, animating) =
            self.workspace
                .step_transition(&mut self.dock_state, stage, now, animation_time);
        if animating {
            ui.ctx().request_repaint();
        }
        let slot = if stage == 0 {
            &mut self.dock_state
        } else {
            match self.workspace.stage_dock(stage) {
                Some(d) => d,
                None => return,
            }
        };
        let mut dock_state = std::mem::replace(slot, DockState::new(vec![]));
        // Issue #123: the separator's grab zone stays inside its gutter (see `dock_style`), so a
        // press at a panel's edge goes to the panel.
        let dock_style = dock_style(
            ui.style().as_ref(),
            ui.ctx().pixels_per_point(),
            theme::gutter_focus_color(&self.mode.tokens()),
        );
        let clamped = responsive::clamp_to_minimums(
            &mut dock_state,
            ui.available_rect_before_wrap(),
            DOCK_SEPARATOR_WIDTH,
        );
        let windows_before = wdock::window_surfaces(&dock_state);
        if opacity < 1.0 {
            ui.set_opacity(opacity);
        }
        let mut area = DockArea::new(&mut dock_state).style(dock_style);
        if stage != 0 {
            area = area.id(egui::Id::new(("stokesfoam-stage-dock", stage)));
        }
        area.show_inside(
            ui,
            &mut WorkspaceTabViewer {
                app: self,
                stage,
                render_state,
            },
        );
        responsive::restore_untouched(&mut dock_state, &clamped);
        self.tear_off_dropped_windows(ui.ctx(), &mut dock_state, stage, &windows_before);
        let slot = if stage == 0 {
            &mut self.dock_state
        } else {
            match self.workspace.stage_dock(stage) {
                Some(d) => d,
                None => return,
            }
        };
        *slot = dock_state;
    }

    /// A tab dragged out of the dock and released *outside the main window* becomes a native
    /// window of its own where it was released. egui_dock has no drop target there (it ends
    /// the drag without a change), so the drag is followed here: `on_tab_button` records the
    /// tab whose drag starts, and a release outside the window detaches it. A tab egui_dock floated and the
    /// pointer is outside the window (a drop it did take) is torn off the same way; one
    /// dropped inside stays a floating panel.
    fn tear_off_dropped_windows(
        &mut self,
        ctx: &egui::Context,
        dock_state: &mut DockState<String>,
        stage: usize,
        before: &[egui_dock::SurfaceIndex],
    ) {
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let outside = pointer.filter(|p| !ctx.screen_rect().contains(*p));
        if let Some((from, _, last)) = &mut self.workspace.tab_drag {
            if *from == stage && pointer.is_some() {
                // Where it is outside the window, or `None` back inside (the release frame may
                // have no pointer position: the last one seen counts).
                *last = outside;
            }
        }
        if ctx.input(|i| i.pointer.primary_released()) {
            if let Some((from, tool, Some(last))) = self.workspace.tab_drag.take() {
                if from == stage && wdock::contains(dock_state, &tool) {
                    let at = tear_off_placement(ctx, &tool, last);
                    self.workspace.actions.push(workspace::Action::Detach {
                        stage,
                        tool,
                        at: Some(at),
                    });
                }
            }
        } else if !ctx.input(|i| i.pointer.primary_down()) {
            self.workspace.tab_drag = None;
        }
        let new: Vec<_> = wdock::window_surfaces(dock_state)
            .into_iter()
            .filter(|s| !before.contains(s))
            .collect();
        let Some(pointer) = outside else {
            return;
        };
        for surface in new {
            let tabs: Vec<String> = dock_state
                .get_surface(surface)
                .and_then(|s| s.node_tree())
                .map(|t| t.tabs().cloned().collect())
                .unwrap_or_default();
            dock_state.remove_surface(surface);
            for tool in tabs {
                let at = tear_off_placement(ctx, &tool, pointer);
                self.workspace.actions.push(workspace::Action::Detach {
                    stage,
                    tool,
                    at: Some(at),
                });
            }
        }
    }

    /// Every detached tool's window for this frame; what they ask for (dock back, shortcuts
    /// pressed in them) is acted on as if asked in the main window.
    fn show_detached_windows(
        &mut self,
        ctx: &egui::Context,
        render_state: Option<&egui_wgpu::RenderState>,
        modal_open: bool,
    ) {
        if self.workspace.detached.is_empty() {
            return;
        }
        let zoom = ctx.zoom_factor();
        let main_px = ctx.input(|i| {
            let v = i.viewport();
            v.inner_rect
                .map(|r| detached::rect_to_px(r, v.native_pixels_per_point.unwrap_or(1.0), zoom))
        });
        let mut windows = std::mem::take(&mut self.workspace.detached);
        let mut keys = Vec::new();
        let mut hint = None;
        for window in &mut windows {
            let tool = window.tool().to_string();
            let outcome = detached::show(ctx, window, zoom, main_px, modal_open, |ui| {
                ui.push_id(("detached", tool.as_str()), |ui| {
                    self.render_tool(ui, &tool, render_state)
                });
            });
            if outcome.dock_back {
                self.workspace
                    .actions
                    .push(workspace::Action::DockBack(tool.clone()));
            }
            if outcome.hovering_main {
                hint = Some(tool.clone());
            }
            keys.extend(outcome.keys);
        }
        // Tools detached while these windows were drawn (none today) are kept too.
        windows.append(&mut self.workspace.detached);
        self.workspace.detached = windows;
        if let Some(tool) = &hint {
            // Where the tool will dock, drawn over the main window while its grip is over it.
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("stokesfoam-dock-drop-hint"),
            ));
            let rect = ctx.screen_rect().shrink(6.0);
            let accent = ctx.style().visuals.selection.stroke.color;
            painter.rect_stroke(rect, 6.0, egui::Stroke::new(3.0_f32, accent));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("Release to dock {tool} here"),
                egui::FontId::proportional(20.0),
                accent,
            );
            ctx.request_repaint();
        }
        self.workspace.drop_hint = hint;
        for input in keys {
            let shortcuts = Shortcuts::read(&input);
            self.apply_shortcuts(shortcuts, modal_open);
        }
    }

    /// The shortcuts read from one window's input (the main one's, or a focused detached one's).
    fn apply_shortcuts(&mut self, s: Shortcuts, modal_open: bool) {
        if let Some(command) = s.zoom {
            self.workspace
                .actions
                .push(workspace::Action::Zoom(command));
        }
        if modal_open {
            return;
        }
        if s.paraview_open {
            self.paraview_open_command();
        }
        if s.undo {
            self.do_undo();
        }
        if s.redo {
            self.do_redo();
        }
        if s.open {
            self.open_existing_project();
        }
        if s.export {
            self.export_report_command();
        }
        if s.run {
            self.run_command();
        }
        if s.stop {
            self.stop_command();
        }
    }

    /// BAS-15: hands the UI zoom to egui when it changes (100 % is never forced: until the user
    /// zooms, the zoom is whatever the host has), and turns egui's own zoom keys off — the app's
    /// steps and persistence replace them.
    fn apply_zoom(&mut self, ctx: &egui::Context) {
        let zoom = self.workspace.ui_zoom;
        match self.workspace.zoom_applied {
            Some(applied) if applied == zoom => {}
            None if zoom == 1.0 => {
                ctx.options_mut(|o| o.zoom_with_keyboard = false);
                self.workspace.zoom_applied = Some(zoom);
            }
            _ => {
                ctx.options_mut(|o| o.zoom_with_keyboard = false);
                ctx.set_zoom_factor(zoom);
                self.workspace.zoom_applied = Some(zoom);
            }
        }
    }

    /// BAS-15: true full screen (borderless, on the monitor the window is on) — F11, View > Full
    /// Screen, and restored on relaunch. What the window reports is followed, so leaving full
    /// screen another way is noticed too.
    fn sync_fullscreen(&mut self, ctx: &egui::Context, toggle: bool) {
        let reported = ctx.input(|i| i.viewport().fullscreen);
        if !self.workspace.started {
            self.workspace.started = true;
            if self.workspace.fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                self.workspace.fullscreen_pending = Some((true, 0));
            }
        }
        match self.workspace.fullscreen_pending {
            Some((wanted, frames)) => {
                self.workspace.fullscreen_pending = if reported == Some(wanted) || frames > 30 {
                    None
                } else {
                    Some((wanted, frames + 1))
                };
            }
            None => {
                if let Some(reported) = reported {
                    self.workspace.fullscreen = reported;
                }
            }
        }
        if toggle {
            let wanted = !self.workspace.fullscreen;
            self.workspace.fullscreen = wanted;
            self.workspace.fullscreen_pending = Some((wanted, 0));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(wanted));
        }
    }

    /// Carries out what was asked of the workspace this frame.
    fn process_workspace_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.workspace.actions);
        if actions.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let displays = workspace::displays::system_displays();
        let displays = displays.as_deref();
        for action in actions {
            match action {
                workspace::Action::Detach { stage, tool, at } => {
                    // Torn off: where it was dropped. Otherwise (the tab's "Detach to New
                    // Window"): over the main window, cascaded, never the OS's top-left default.
                    let at = at.or_else(|| {
                        Some(detach_placement(ctx, &tool, self.workspace.detached.len()))
                    });
                    self.workspace
                        .detach(&mut self.dock_state, &tool, stage, at, displays)
                }
                workspace::Action::DockBack(tool) => {
                    self.workspace
                        .dock_back(&mut self.dock_state, &tool, self.active_tab)
                }
                workspace::Action::DockAll => {
                    for tool in self.workspace.detached_tools() {
                        self.workspace
                            .dock_back(&mut self.dock_state, &tool, self.active_tab);
                    }
                }
                workspace::Action::OpenTool(tool) => {
                    if self.workspace.is_detached(&tool) {
                        ctx.send_viewport_cmd_to(
                            detached::viewport_id(&tool),
                            egui::ViewportCommand::Focus,
                        );
                    } else {
                        self.workspace
                            .open_tool(&mut self.dock_state, &tool, self.active_tab);
                    }
                }
                workspace::Action::Hidden(tool) => self.workspace.hide(&self.dock_state, &tool),
                workspace::Action::Expand { stage, tool } => self.resize_panel(stage, &tool, true),
                workspace::Action::Collapse { stage, tool } => {
                    self.resize_panel(stage, &tool, false)
                }
                workspace::Action::Zoom(command) => {
                    self.workspace.ui_zoom = command.apply(self.workspace.ui_zoom);
                    workspace::zoom_indicator::announce(ctx, self.workspace.ui_zoom);
                    ctx.request_repaint();
                }
                workspace::Action::ToggleFullscreen => self.sync_fullscreen(ctx, true),
                workspace::Action::OpenLayouts => self.workspace.dialog.open(),
                workspace::Action::ApplyPreset(i) => self.apply_preset(i, now),
                workspace::Action::Reset => self.workspace.reset(&mut self.dock_state, now),
            }
        }
        ctx.request_repaint();
    }

    /// A rail's Expand (or a tab's Collapse to Rail): the split beside the panel moves so it gets
    /// its preferred size (or a rail's).
    fn resize_panel(&mut self, stage: usize, tool: &str, expand: bool) {
        let Some(dock) = self.workspace.dock_mut(&mut self.dock_state, stage) else {
            return;
        };
        let Some((node, _)) = dock.main_surface().find_tab(&tool.to_string()) else {
            return;
        };
        let tree = dock.main_surface();
        let change = if expand {
            responsive::expanded_fraction(tree, node, tool, DOCK_SEPARATOR_WIDTH)
        } else {
            responsive::collapsed_fraction(tree, node, DOCK_SEPARATOR_WIDTH)
        };
        if let Some((parent, fraction)) = change {
            wdock::set_fraction(dock, parent, fraction);
        }
    }

    /// A built-in workspace preset: its stage's dock (tools detached elsewhere stay detached),
    /// and that stage shown if it can be.
    fn apply_preset(&mut self, index: usize, now: f64) {
        let Some(preset) = layouts::PRESETS.get(index) else {
            return;
        };
        let mut dock = (preset.build)();
        for tool in self.workspace.detached_tools() {
            wdock::remove_tool(&mut dock, &tool);
        }
        if preset.stage == 0 {
            let shown = wdock::tools_in(&dock);
            self.workspace.hidden.retain(|h| !shown.contains(h));
        }
        self.workspace
            .switch_dock(&mut self.dock_state, preset.stage, dock, now);
        if self.tab_enabled(preset.stage) {
            self.active_tab = preset.stage;
        }
    }

    /// View > Layouts… — the window, and what it asks for.
    fn show_layouts_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self
            .workspace
            .dialog
            .show(ctx, &self.workspace.named_layouts)
        else {
            return;
        };
        let now = ctx.input(|i| i.time);
        match action {
            layouts::LayoutAction::ApplyPreset(i) => self.apply_preset(i, now),
            layouts::LayoutAction::ApplyNamed(i) => {
                if let Some(named) = self.workspace.named_layouts.get(i).cloned() {
                    let displays = workspace::displays::system_displays();
                    self.workspace.apply_snapshot(
                        &mut self.dock_state,
                        &named.layout,
                        displays.as_deref(),
                        now,
                    );
                }
            }
            layouts::LayoutAction::SaveAs(name) => {
                let snapshot = self.workspace.snapshot(&self.dock_state);
                match layouts::save_as(&mut self.workspace.named_layouts, &name, snapshot) {
                    Ok(_) => self.workspace.dialog.saved(),
                    Err(e) => self.workspace.dialog.refused(e),
                }
            }
            layouts::LayoutAction::Update(i) => {
                let snapshot = self.workspace.snapshot(&self.dock_state);
                if let Some(named) = self.workspace.named_layouts.get_mut(i) {
                    named.layout = snapshot;
                }
            }
            layouts::LayoutAction::Rename(i, name) => {
                match layouts::rename(&mut self.workspace.named_layouts, i, &name) {
                    Ok(()) => self.workspace.dialog.saved(),
                    Err(e) => self.workspace.dialog.refused(e),
                }
            }
            layouts::LayoutAction::Delete(i) => {
                if i < self.workspace.named_layouts.len() {
                    self.workspace.named_layouts.remove(i);
                }
            }
            layouts::LayoutAction::Reset => self.workspace.reset(&mut self.dock_state, now),
        }
    }
}

/// The app's keyboard shortcuts, as read from one window's input this frame.
#[derive(Clone, Copy, Debug, Default)]
struct Shortcuts {
    undo: bool,
    redo: bool,
    open: bool,
    export: bool,
    run: bool,
    stop: bool,
    zoom: Option<scaling::ZoomCommand>,
    paraview_open: bool,
}

impl Shortcuts {
    fn read(i: &egui::InputState) -> Self {
        Self {
            undo: undo_shortcut_pressed(i),
            // Issue #199: Ctrl+Y and Ctrl+Shift+Z both redo.
            redo: redo_shortcut_pressed(i),
            open: open_project_shortcut_pressed(i),
            export: export_report_shortcut_pressed(i),
            run: run_shortcut_pressed(i),
            stop: stop_shortcut_pressed(i),
            zoom: scaling::zoom_command(i),
            paraview_open: paraview::open_shortcut_pressed(i),
        }
    }
}

/// The main window's options. TOR-01-vMMxqON: the window state is restored by
/// `sync_window_placement` from `PersistedState` alone (with off-screen clamping); eframe is
/// built without its `persistence` feature, so it never saves or restores anything itself.
fn native_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_min_inner_size([MIN_WINDOW_SIZE.0, MIN_WINDOW_SIZE.1])
            .with_title("StokesFOAM"),
        // Issue #73: eframe reports the Windows dark/light setting (and its changes) to the app
        // (`StokesFoamApp::note_system_theme`); the app draws its own colours over eframe's
        // plain reset (`StokesFoamApp::apply_theme`).
        follow_system_theme: true,
        ..Default::default()
    }
}

/// Issue #53: what a launch says (problem, next action) when another StokesFOAM holds the
/// single-instance lock but never answers — instead of exiting silently.
const UNRESPONSIVE_INSTANCE_MESSAGE: (&str, &str) = (
    "StokesFOAM is already running, but its window did not respond.",
    "Close StokesFOAM (end it in Task Manager if no window is open), then start it again.",
);

/// Issue #146: the log line written after the first frame the window draws; the system check
/// requires it, so a process that is up but not drawing cannot pass for one that is.
pub const FIRST_FRAME_DRAWN: &str = "first frame drawn";

/// Issue #146: what the window looks like to the system as a frame is drawn: whether it is
/// minimized and how big it is. A prompt "painted" into a minimized or zero-size window is not
/// visible, so the system check reads this off the log line too.
pub fn window_note(ctx: &egui::Context) -> String {
    ctx.input(|i| {
        let viewport = i.viewport();
        let size = viewport.inner_rect.map_or_else(
            || "unknown size".to_string(),
            |r| format!("{}x{}", r.width(), r.height()),
        );
        format!("window minimized: {:?}, {size}", viewport.minimized)
    })
}

/// Launches the GUI. Issue #146: `app_data` (the `--app-data` flag, listed in `--help` under
/// "Advanced/testing") puts the saved state in that folder and the single-instance lock under a
/// name of its own (one per folder, however the folder is spelled); `None` is a normal launch.
pub fn run(app_data: Option<std::path::PathBuf>) {
    let lock_name = match &app_data {
        Some(dir) => single_instance::lock_name_for(dir).unwrap_or_else(|message| {
            eprintln!("{message}");
            std::process::exit(1);
        }),
        None => single_instance::DEFAULT_LOCK_NAME.to_string(),
    };
    let state_file = match &app_data {
        Some(dir) => Some(StateFile::at(dir.join(crate::state_file::STATE_FILE_NAME))),
        None => StateFile::in_app_data(),
    };
    // TOR-01-mT5p854: acquire the single-instance lock before anything else. A second launch
    // signals the first instance and exits here — it never creates a window. Issue #53: a lock
    // still held by an instance that was just killed is waited out, not taken as a running one.
    let mut instance_guard =
        match single_instance::acquire_or_focus(&lock_name, single_instance::FOCUS_WAIT) {
            single_instance::Launch::First(guard) => guard,
            single_instance::Launch::Focused => return,
            single_instance::Launch::Unresponsive => {
                let (problem, next) = UNRESPONSIVE_INSTANCE_MESSAGE;
                tracing::error!("{problem} {next}");
                rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Error)
                    .set_title("StokesFOAM")
                    .set_description(format!("{problem}\n\n{next}"))
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
                std::process::exit(1);
            }
        };

    let _ = eframe::run_native(
        APP_ID,
        native_options(),
        Box::new(move |cc| {
            let egui_ctx = cc.egui_ctx.clone();
            single_instance::spawn_focus_listener(&mut instance_guard, move || {
                egui_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                egui_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                egui_ctx.request_repaint();
            });
            Ok(Box::new(StokesFoamApp::new(cc, instance_guard, state_file)))
        }),
    );
}

mod currency;
mod paraview;

#[cfg(test)]
mod help_tests;
#[cfg(test)]
mod tests;

mod chrome;

/// The developer-only screenshot mode behind `--capture-screens` (debug builds only).
#[cfg(debug_assertions)]
mod capture;
#[cfg(debug_assertions)]
pub use capture::capture_screens;

/// The schema guard (`project_state::schema_guard_tests`) reads the populated app state from here.
#[cfg(test)]
pub(crate) fn populated_persisted_state_json() -> serde_json::Value {
    tests::populated_persisted_state_json()
}
