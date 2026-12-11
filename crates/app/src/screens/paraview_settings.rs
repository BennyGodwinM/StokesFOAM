//! Settings > ParaView: finds the user's own ParaView (Windows Program Files, the registry's
//! App Paths and Uninstall keys, `PATH`, and every WSL2 distribution — `paraview`, `pvpython`,
//! `pvbatch` and OpenFOAM's `paraFoam` with the chosen OpenFOAM environment loaded), lets the
//! user choose one (or add one with "Browse…"), re-checks it with "Verify", and keeps that
//! choice. Mirrors Settings > OpenFOAM: detection and checks run on a background thread, the
//! screen is a modal dialog (focus inside, Tab kept inside, Escape closes, focus returns to the
//! control that opened it).
//!
//! ParaView is BSD-3-Clause licensed and is never bundled or linked: with none installed the
//! screen says so and shows where to get it (the download page is opened only when the user
//! clicks, so nothing reaches the network unasked — INT-22).
//!
//! The choice lives in its own small file next to the app's state file
//! (`paraview-settings.json`), written the same crash-safe way (`state_file`).

use crate::state_file::{StateFile, StateSaver};
use crate::widgets::modal::{self, ModalFocus};
#[cfg(not(test))]
use paraview_bridge::discovery::SystemProbe;
use paraview_bridge::discovery::{self, Detection, ParaViewProbe, PickError};
use paraview_bridge::ParaViewInstall;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

/// The window title and the screen's one heading.
pub const SETTINGS_TITLE: &str = "Settings > ParaView";
pub const BROWSE_LABEL: &str = "Browse…";
pub const REFRESH_LABEL: &str = "Refresh";
pub const VERIFY_LABEL: &str = "Verify";
pub const SAVE_LABEL: &str = "Save";
pub const CLOSE_LABEL: &str = "Close";
pub const DOWNLOAD_LABEL: &str = "Open the ParaView download page";
pub const LOADING_TEXT: &str =
    "Looking for ParaView on this computer and in the WSL2 distributions…";
/// The file the choice is kept in, beside `app-state.json`.
pub const SETTINGS_FILE_NAME: &str = "paraview-settings.json";

/// What Settings > ParaView keeps across restarts.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq, Debug)]
pub struct ParaViewChoice {
    /// The ParaView every "Open in ParaView", export and render uses. `None`: the newest one
    /// found (Windows first).
    #[serde(default)]
    pub chosen: Option<ParaViewInstall>,
    /// Installations added with "Browse…".
    #[serde(default)]
    pub added: Vec<ParaViewInstall>,
}

/// The background detection's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetectionState {
    NotStarted,
    Detecting,
    Done(Detection),
}

enum WorkerResult {
    Detection(Detection, Vec<ParaViewInstall>),
    Picked(Result<ParaViewInstall, PickError>),
    Verified(Result<ParaViewInstall, String>),
}

/// Asks where ParaView is (the native file dialog in the app).
pub type PathPicker = Box<dyn FnMut() -> Option<PathBuf>>;
/// Opens the download page (the default browser in the app; tests record the call).
pub type UrlOpener = Box<dyn FnMut(&str) -> std::io::Result<()>>;

/// The native dialog: pick `paraview.exe` (or, under `\\wsl.localhost\…`, the `paraview`
/// program) — a folder that contains `bin` works too.
pub fn native_picker() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Choose paraview.exe (or the ParaView folder that contains bin)")
        .add_filter("ParaView", &["exe"])
        .add_filter("Any program", &["*"])
        .pick_file()
}

/// Opens `url` in the default browser — only ever on the user's click.
pub fn open_url(url: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // `explorer.exe <url>` hands it to the default browser; no shell parses the text.
        std::process::Command::new("explorer.exe")
            .arg(url)
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
    }
}

/// What the screen did this frame that the shell acts on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsAction {
    pub choice_changed: bool,
}

pub struct ParaViewSettings {
    pub choice: ParaViewChoice,
    probe: Arc<dyn ParaViewProbe>,
    pub detection: DetectionState,
    worker: Option<Receiver<WorkerResult>>,
    pub open: bool,
    /// The selection on screen, committed by Save.
    pub pending: Option<ParaViewInstall>,
    pub pending_added: Vec<ParaViewInstall>,
    /// Added installations the last detection found still in place.
    pub added_present: Vec<ParaViewInstall>,
    /// A Browse…/Verify problem, or Verify's confirmation.
    pub notice: Option<Result<String, String>>,
    pub busy_text: Option<&'static str>,
    /// The chosen OpenFOAM environment per distribution (so `paraFoam` is found).
    pub openfoam_bashrc: HashMap<String, String>,
    pub picker: PathPicker,
    pub url_opener: UrlOpener,
    /// File the choice is saved to (none in tests).
    saver: Option<StateSaver>,
    last_saved: ParaViewChoice,
    return_focus: Option<egui::Id>,
    needs_initial_focus: bool,
    modal_focus: ModalFocus,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for ParaViewSettings {
    fn default() -> Self {
        Self::new(default_probe(), ParaViewChoice::default())
    }
}

/// The real probe (Program Files, registry, PATH, `wsl.exe`). Unit tests of the shell get one
/// that finds nothing, so building an app never starts the host's own ParaView.
pub fn default_probe() -> Arc<dyn ParaViewProbe> {
    #[cfg(test)]
    {
        Arc::new(NoParaView)
    }
    #[cfg(not(test))]
    {
        Arc::new(SystemProbe)
    }
}

/// A probe that finds no ParaView (shell unit tests).
#[cfg(test)]
pub struct NoParaView;

#[cfg(test)]
impl ParaViewProbe for NoParaView {
    fn native_candidates(&self) -> Vec<(PathBuf, discovery::InstallSource)> {
        Vec::new()
    }
    fn exists(&self, _: &Path) -> bool {
        false
    }
    fn version_output(&self, _: &Path) -> Option<String> {
        None
    }
    fn wsl_distributions(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn wsl_probe(&self, _: &str, _: Option<&str>, _: Option<&str>) -> Result<String, String> {
        Ok(String::new())
    }
}

impl ParaViewSettings {
    pub fn new(probe: Arc<dyn ParaViewProbe>, choice: ParaViewChoice) -> Self {
        Self {
            pending: choice.chosen.clone(),
            pending_added: choice.added.clone(),
            last_saved: choice.clone(),
            choice,
            probe,
            detection: DetectionState::NotStarted,
            worker: None,
            open: false,
            added_present: Vec::new(),
            notice: None,
            busy_text: None,
            openfoam_bashrc: HashMap::new(),
            picker: Box::new(native_picker),
            url_opener: Box::new(open_url),
            saver: None,
            return_focus: None,
            needs_initial_focus: false,
            modal_focus: ModalFocus::default(),
            wake: None,
        }
    }

    /// Loads the saved choice from `file` (beside the app's state file) and saves every later
    /// change there.
    pub fn with_file(probe: Arc<dyn ParaViewProbe>, file: Option<StateFile>) -> Self {
        let choice: ParaViewChoice = file.as_ref().and_then(|f| f.load()).unwrap_or_default();
        let mut screen = Self::new(probe, choice);
        screen.saver = file.and_then(|f| StateSaver::new(f).ok());
        screen
    }

    /// The file beside `state_file`.
    pub fn file_beside(state_file: &Path) -> StateFile {
        StateFile::at(state_file.with_file_name(SETTINGS_FILE_NAME))
    }

    pub fn set_probe(&mut self, probe: Arc<dyn ParaViewProbe>) {
        self.probe = probe;
    }

    pub fn set_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = Some(wake);
    }

    pub fn is_busy(&self) -> bool {
        self.worker.is_some()
    }

    fn spawn(&mut self, busy: &'static str, work: impl FnOnce() -> WorkerResult + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            if let Some(wake) = wake {
                wake();
            }
        });
        self.worker = Some(rx);
        self.busy_text = Some(busy);
    }

    /// Starts a detection pass (Windows and every WSL2 distribution) on a background thread;
    /// added installations are re-checked where they are.
    pub fn start_detection(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let probe = Arc::clone(&self.probe);
        let bashrc = self.openfoam_bashrc.clone();
        let mut added = self.pending_added.clone();
        added.extend(self.choice.added.iter().cloned());
        added.extend(self.choice.chosen.iter().cloned());
        self.spawn(LOADING_TEXT, move || {
            let detection = discovery::detect(&*probe, &|d| bashrc.get(d).cloned());
            let present = added
                .iter()
                .filter_map(|a| {
                    let env = match &a.location {
                        paraview_bridge::InstallLocation::Wsl { distribution, .. } => {
                            bashrc.get(distribution).cloned()
                        }
                        _ => None,
                    };
                    discovery::verify(&*probe, a, env.as_deref()).ok()
                })
                .collect();
            WorkerResult::Detection(detection, present)
        });
        self.detection = DetectionState::Detecting;
    }

    /// Takes a finished background result, if any.
    pub fn poll(&mut self) -> SettingsAction {
        let Some(rx) = &self.worker else {
            return SettingsAction::default();
        };
        let Ok(result) = rx.try_recv() else {
            return SettingsAction::default();
        };
        self.worker = None;
        self.busy_text = None;
        match result {
            WorkerResult::Detection(detection, present) => {
                tracing::info!(
                    "ParaView detection: {} installation(s) found",
                    detection.installs().len() + present.len()
                );
                self.detection = DetectionState::Done(detection);
                self.added_present = present;
            }
            WorkerResult::Picked(Ok(install)) => {
                self.notice = None;
                if !self.listed().iter().any(|i| i.same_place(&install)) {
                    self.pending_added.push(install.clone());
                    self.added_present.push(install.clone());
                }
                self.pending = Some(install);
            }
            WorkerResult::Picked(Err(e)) => self.notice = Some(Err(e.to_string())),
            WorkerResult::Verified(Ok(install)) => {
                let caps = install.capabilities();
                let mut text = format!("{} works.", install.display()); // path-ok: the ParaView install folder, on the user's own settings screen
                for missing in [caps.batch.err(), caps.open_state.err()]
                    .into_iter()
                    .flatten()
                {
                    text.push(' ');
                    text.push_str(&missing.text());
                }
                self.notice = Some(Ok(text));
                // A changed version (an upgrade in place) is kept.
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.same_place(&install))
                {
                    self.pending = Some(install);
                }
            }
            WorkerResult::Verified(Err(problem)) => self.notice = Some(Err(problem)),
        }
        SettingsAction::default()
    }

    /// Every installation the screen lists: detected ones, then added ones still present.
    pub fn listed(&self) -> Vec<ParaViewInstall> {
        let mut all = match &self.detection {
            DetectionState::Done(d) => d.installs(),
            _ => Vec::new(),
        };
        for a in &self.added_present {
            if !all.iter().any(|i| i.same_place(a)) {
                all.push(a.clone());
            }
        }
        all
    }

    /// The ParaView commands use: the chosen one (unless detection found it gone), else the
    /// default (newest Windows ParaView, else newest WSL one). `Err` names the problem and the
    /// next action.
    pub fn usable(&self) -> Result<ParaViewInstall, (String, String)> {
        let listed = self.listed();
        if let Some(chosen) = &self.choice.chosen {
            return match &self.detection {
                DetectionState::Done(_) => match listed.iter().find(|i| i.same_place(chosen)) {
                    Some(found) => Ok(found.clone()),
                    None => Err((
                        format!("The chosen ParaView ({}) was not found.", chosen.display()), // path-ok: the ParaView install folder, on the user's own settings screen
                        "Open Settings > ParaView to choose another, or reinstall it.".to_string(),
                    )),
                },
                _ => Ok(chosen.clone()),
            };
        }
        match &self.detection {
            DetectionState::Done(d) => d
                .default_choice()
                .or_else(|| listed.first().cloned())
                .ok_or_else(|| {
                    (
                        "ParaView is not installed.".to_string(),
                        format!(
                            "{} Get it from {}, then open Settings > ParaView and choose \
                                 Refresh.",
                            paraview_bridge::INSTALL_PROMPT,
                            paraview_bridge::DOWNLOAD_URL
                        ),
                    )
                }),
            _ => Err((
                "StokesFOAM is still looking for ParaView.".to_string(),
                "Try again in a moment, or open Settings > ParaView.".to_string(),
            )),
        }
    }

    /// The status chip: "ParaView 5.12.0 (Windows)", or why there is none.
    pub fn chip_text(&self) -> String {
        match self.usable() {
            Ok(i) => i.chip(),
            Err(_) if !matches!(self.detection, DetectionState::Done(_)) => {
                "ParaView: looking…".to_string()
            }
            Err(_) => "ParaView: not installed".to_string(),
        }
    }

    pub fn open_screen(&mut self, invoker: Option<egui::Id>) {
        self.open = true;
        self.return_focus = invoker;
        self.needs_initial_focus = true;
        self.pending = self.choice.chosen.clone();
        self.pending_added = self.choice.added.clone();
        self.notice = None;
        if !matches!(self.detection, DetectionState::Detecting) {
            self.start_detection();
        }
    }

    pub fn close_screen(&mut self, ctx: &egui::Context) {
        self.open = false;
        if let Some(id) = self.return_focus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// Commits the selection and the added installations, and saves them.
    pub fn save(&mut self) -> bool {
        let new_choice = ParaViewChoice {
            chosen: self.pending.clone().or_else(|| self.choice.chosen.clone()),
            added: self.pending_added.clone(),
        };
        let changed = new_choice != self.choice;
        self.choice = new_choice;
        self.persist();
        changed
    }

    fn persist(&mut self) {
        if self.choice == self.last_saved {
            return;
        }
        if let Some(saver) = &self.saver {
            match serde_json::to_vec_pretty(&self.choice) {
                Ok(bytes) => saver.save(bytes),
                Err(e) => tracing::warn!("could not encode the ParaView settings ({e})"),
            }
        }
        self.last_saved = self.choice.clone();
    }

    /// Checks what the user picked with Browse… on the background thread.
    pub fn browse(&mut self, picked: PathBuf) {
        self.notice = None;
        let probe = Arc::clone(&self.probe);
        self.spawn("Checking what you picked…", move || {
            WorkerResult::Picked(discovery::check_picked(&*probe, &picked))
        });
    }

    /// Re-checks the selected installation where it is (runs its `--version`).
    pub fn verify_selected(&mut self) {
        let Some(install) = self.pending.clone().or_else(|| self.usable().ok()) else {
            self.notice = Some(Err(
                "Nothing to verify: no ParaView is selected. Choose one in the list, or install \
                 ParaView and choose Refresh."
                    .to_string(),
            ));
            return;
        };
        let probe = Arc::clone(&self.probe);
        let env = match &install.location {
            paraview_bridge::InstallLocation::Wsl { distribution, .. } => {
                self.openfoam_bashrc.get(distribution).cloned()
            }
            _ => None,
        };
        self.spawn("Verifying ParaView…", move || {
            WorkerResult::Verified(discovery::verify(&*probe, &install, env.as_deref()))
        });
    }

    pub fn filter_modal_input(&mut self, raw_input: &mut egui::RawInput) {
        if self.open {
            self.modal_focus.filter_input(raw_input);
        }
    }

    /// Draws the screen (when open) as a modal dialog.
    pub fn render(&mut self, ctx: &egui::Context) -> SettingsAction {
        let mut action = self.poll();
        if !self.open {
            return action;
        }
        if self.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut order: Vec<egui::Id> = Vec::new();
        let (mut browse, mut refresh, mut verify, mut save, mut download) =
            (false, false, false, false, false);
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut close_id = None;
        modal::backdrop(ctx, "paraview_settings_backdrop");
        modal::dialog_window(SETTINGS_TITLE)
            .title_bar(false)
            .show(ctx, |ui| {
                use crate::widgets::kit::{self, ButtonKind};
                ui.set_max_width(760.0);
                // The title shows once: in the dialog's own header, not a window bar as well.
                kit::dialog_header(ui, "Post-processor", SETTINGS_TITLE);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Choose the ParaView that \"Open in ParaView\", VTK/CGNS export and \
                             image rendering use. ParaView is a separate program you install \
                             yourself; StokesFOAM starts it and never includes it.",
                        )
                        .color(crate::theme::color32(
                            crate::theme::tokens_for(ui.visuals()).mid,
                        )),
                    )
                    .wrap(),
                );
                ui.add_space(crate::theme::space::S);
                download = self.render_states(ui, &mut order);
                ui.add_space(crate::theme::space::M);
                kit::hairline(ui);
                ui.add_space(crate::theme::space::S);
                ui.horizontal(|ui| {
                    let busy = self.is_busy();
                    let add = |ui: &mut egui::Ui, kind: ButtonKind, label: &str, tip: &str| {
                        kit::skippable_button(ui, kind, label, !busy).on_hover_text(tip)
                    };
                    let b = add(
                        ui,
                        ButtonKind::Secondary,
                        BROWSE_LABEL,
                        "Add a ParaView that was not found: choose paraview.exe, its bin folder, \
                         or a paraview program under \\\\wsl.localhost\\<distribution>\\.",
                    );
                    let r = add(
                        ui,
                        ButtonKind::Tertiary,
                        REFRESH_LABEL,
                        "Look for ParaView installations again.",
                    );
                    let v = add(
                        ui,
                        ButtonKind::Tertiary,
                        VERIFY_LABEL,
                        "Run the selected ParaView's version check and list what it can do.",
                    );
                    let (c, s) = ui
                        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let s = add(
                                ui,
                                ButtonKind::Primary,
                                SAVE_LABEL,
                                "Use the selected ParaView from now on.",
                            );
                            let c = kit::secondary_button(ui, CLOSE_LABEL)
                                .on_hover_text("Close without changing the choice (Escape).");
                            (c, s)
                        })
                        .inner;
                    for busy_button in [&b, &r, &v, &s] {
                        crate::widgets::skippable::hand_focus_to(busy_button, &c);
                    }
                    order.extend([b.id, r.id, v.id, c.id, s.id]);
                    close_id = Some(c.id);
                    if self.needs_initial_focus {
                        if c.has_focus() {
                            self.needs_initial_focus = false;
                        } else {
                            c.request_focus();
                        }
                    }
                    browse |= b.clicked();
                    refresh |= r.clicked();
                    verify |= v.clicked();
                    save |= s.clicked();
                    close |= c.clicked();
                });
            });
        self.modal_focus.cycle(ctx, &order);
        if let Some(close_id) = close_id {
            if ctx.memory(|m| m.focused()).is_none() {
                ctx.memory_mut(|m| m.request_focus(close_id));
            }
        }
        if download {
            if let Err(e) = (self.url_opener)(paraview_bridge::DOWNLOAD_URL) {
                self.notice = Some(Err(format!(
                    "The download page could not be opened ({e}). Open {} in a browser.",
                    paraview_bridge::DOWNLOAD_URL
                )));
            }
        }
        if browse {
            if let Some(picked) = (self.picker)() {
                self.browse(picked);
            }
        }
        if refresh {
            self.notice = None;
            self.start_detection();
        }
        if verify {
            self.verify_selected();
        }
        if save && self.save() {
            action.choice_changed = true;
        }
        if close {
            self.close_screen(ctx);
        }
        action
    }

    /// Loading / empty / error / populated. Returns whether the download link was clicked.
    fn render_states(&mut self, ui: &mut egui::Ui, order: &mut Vec<egui::Id>) -> bool {
        let error = ui.visuals().error_fg_color;
        let mut download = false;
        match &self.notice {
            Some(Err(problem)) => {
                ui.colored_label(error, problem);
            }
            Some(Ok(note)) => {
                ui.label(note);
            }
            None => {}
        }
        if let Some(busy) = self.busy_text {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(busy);
            });
        }
        let DetectionState::Done(detection) = &self.detection else {
            return false;
        };
        if let Some(problem) = &detection.wsl_problem {
            ui.label(format!(
                "WSL2 was not searched ({problem}). A Windows ParaView still works; to use one \
                 inside WSL2, check 'wsl --list --verbose' in a terminal, then choose Refresh."
            ));
        }
        for w in &detection.wsl {
            if let Err(problem) = &w.install {
                ui.colored_label(
                    error,
                    format!(
                        "Could not look inside WSL2 distribution '{}' ({problem}). Start it with \
                         'wsl -d {}' to see why, then choose Refresh.",
                        w.distribution, w.distribution
                    ),
                );
            }
        }
        let listed = self.listed();
        if listed.is_empty() {
            ui.label(format!(
                "ParaView was not found on this computer or in any WSL2 distribution. {} It is \
                 free (BSD-3-Clause) from {} — install it, then choose Refresh, or choose \
                 Browse… if it is installed somewhere else.",
                paraview_bridge::INSTALL_PROMPT,
                paraview_bridge::DOWNLOAD_URL
            ));
            let link = ui.link(DOWNLOAD_LABEL).on_hover_text(format!(
                "Opens {} in your browser.",
                paraview_bridge::DOWNLOAD_URL
            ));
            order.push(link.id);
            download = link.clicked();
            return download;
        }
        let chosen = self.choice.chosen.clone();
        let default = detection.default_choice();
        for install in listed {
            let selected = self
                .pending
                .as_ref()
                .is_some_and(|p| p.same_place(&install));
            let mark = if chosen.as_ref().is_some_and(|c| c.same_place(&install)) {
                "   (chosen)"
            } else if chosen.is_none() && default.as_ref().is_some_and(|d| d.same_place(&install)) {
                "   (used by default)"
            } else {
                ""
            };
            let text = format!("{}   [{}]{mark}", install.display(), install.source.label()); // path-ok: the ParaView install folder, on the user's own settings screen
            let caps = install.capabilities();
            let mut tip = vec![format!(
                "pvpython: {}  pvbatch: {}{}",
                yes_no(install.has_pvpython),
                yes_no(install.has_pvbatch),
                if install.is_wsl() {
                    format!("  paraFoam: {}", yes_no(install.has_para_foam))
                } else {
                    String::new()
                }
            )];
            for (what, cap) in [
                ("Open in ParaView", &caps.open_state),
                ("Images and CGNS", &caps.batch),
            ] {
                tip.push(match cap {
                    Ok(()) => format!("{what}: available"),
                    Err(u) => format!("{what}: {}", u.text()),
                });
            }
            let row = ui
                .indent(("paraview_install", install.place()), |ui| {
                    crate::widgets::selectable::selectable_label(ui, selected, text)
                })
                .inner
                .on_hover_text(tip.join("\n"));
            order.push(row.id);
            if row.clicked() {
                self.pending = Some(install.clone());
            }
        }
        download
    }
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

#[cfg(test)]
mod tests;
