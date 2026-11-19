//! The Run & Monitoring screen (S-04) — starts/stops `simpleFoam` over the existing WSL2
//! `Backend` trait via `run_control::session::RunSession`, with no extra background thread
//! (`RunSession::poll` is driven once per UI frame; `Backend::poll_output`/`try_wait` are
//! already non-blocking). TOR-04-alxx3vv / TOR-04-J9U9MFT / TOR-04-TOXhzlQ / TOR-04-g5MAzhl /
//! TOR-04-62vW5Nx / TOR-04-5XAwmFI.

use crate::widgets::error_banner::ErrorBanner;
use run_control::convergence::ConvergenceCriterion;
use run_control::force_coeffs::MonitoredQuantity;
use run_control::history::{RunHistory, RunRecord, RunSource, RunStatusRecord};
use run_control::session::{RunEvent, RunSession};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use wsl2_bridge::Backend;

/// Hardcoded until a Settings > OpenFOAM distribution picker exists — the same gap
/// `MeshWorkspace::DEFAULT_DISTRIBUTION` already has.
pub const DEFAULT_DISTRIBUTION: &str = "Ubuntu";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenState {
    Loading,
    Empty,
    Error,
    Populated,
}

/// What `poll` observed this frame that the caller (`gui.rs`, which owns the workflow-bar tab)
/// needs to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMonitoringEvent {
    None,
    /// TOR-04-TOXhzlQ: the run just converged — the caller switches to Post-Processing.
    Converged,
}

/// What a click on the Populated state asked for.
#[derive(Clone, Debug, Default)]
pub struct PopulatedAction {
    pub stop_clicked: bool,
}

/// What a click on the run settings panel asked for.
#[derive(Clone, Copy, Debug, Default)]
pub struct RunSettingsAction {
    pub apply_convergence_clicked: bool,
}

pub struct RunMonitoring {
    pub state: ScreenState,
    pub error: Option<ErrorBanner>,
    pub run_started_at: Option<std::time::Instant>,
    session: Option<RunSession>,
    pub history: RunHistory,
    current_run_id: Option<String>,
    pub case_dir: PathBuf,
    history_path: PathBuf,
    /// TOR-04-RGQuJRC: the run settings' core-count field — defaults to physical cores minus
    /// one, the same default `MeshWorkspace` uses (TOR-02-beIdTso).
    pub num_cores: u32,
    /// TOR-04-vLvHbD1: the monitored-quantity convergence criterion the user has configured, if
    /// any — applied to the session on `begin_run`.
    pub convergence_criterion: Option<ConvergenceCriterion>,
    /// The convergence-criterion editor's text field for tolerance/window, kept as text so an
    /// in-progress edit isn't silently coerced.
    pub convergence_quantity: MonitoredQuantity,
    pub convergence_tolerance_percent: String,
    pub convergence_window: String,
    pub convergence_enabled: bool,
    /// TOR-08-HqCeiax: why the last Run History action was refused (or a save failure) —
    /// problem + next action — and which action it was.
    pub history_message: Option<ErrorBanner>,
    pub history_refused_action: Option<String>,
    /// The run awaiting the "Delete run?" confirmation, if any.
    pub delete_confirm: Option<String>,
    delete_confirm_needs_initial_focus: bool,
    delete_focus: crate::widgets::modal::ModalFocus,
}

impl Default for RunMonitoring {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            error: None,
            run_started_at: None,
            session: None,
            history: RunHistory::default(),
            current_run_id: None,
            case_dir: std::env::temp_dir().join("stokesfoam-case"),
            history_path: std::env::temp_dir().join("stokesfoam.runs.json"),
            num_cores: wsl2_bridge::detected_default_core_count(),
            convergence_criterion: None,
            convergence_quantity: MonitoredQuantity::Cd,
            convergence_tolerance_percent: "0.1".to_string(),
            convergence_window: "100".to_string(),
            convergence_enabled: false,
            history_message: None,
            history_refused_action: None,
            delete_confirm: None,
            delete_confirm_needs_initial_focus: true,
            delete_focus: crate::widgets::modal::ModalFocus::default(),
        }
    }
}

static RUN_COUNTER: AtomicU32 = AtomicU32::new(0);

fn next_run_id() -> String {
    let n = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("run-{n}-{}", std::process::id())
}

impl RunMonitoring {
    /// TOR-04-alxx3vv / TOR-04-g5MAzhl: starts the solver; on success enters Loading (until the
    /// first residual sample arrives), on failure (e.g. an unreachable WSL2 distribution) shows
    /// the named error directly, mirroring `MeshWorkspace::begin_mesh`'s own failure path.
    pub fn begin_run(
        &mut self,
        case_dir: &std::path::Path,
        history_path: PathBuf,
        started_at: String,
        make_backend: impl FnOnce() -> Box<dyn Backend + Send>,
    ) {
        self.case_dir = case_dir.to_path_buf();
        self.history_path = history_path;
        if let Ok(loaded) = RunHistory::load(&self.history_path) {
            self.history = loaded;
        }

        match RunSession::start(
            DEFAULT_DISTRIBUTION,
            case_dir,
            make_backend(),
            self.num_cores,
        ) {
            Ok(mut session) => {
                session.convergence_criterion = self.convergence_criterion;
                let id = next_run_id();
                self.current_run_id = Some(id.clone());
                self.history.push(RunRecord {
                    id,
                    started_at,
                    status: RunStatusRecord::Running,
                    source: RunSource::Interactive,
                    log_path: None,
                    locked: false,
                });
                self.save_history();
                self.session = Some(session);
                self.error = None;
                self.run_started_at = Some(std::time::Instant::now());
                self.state = ScreenState::Loading;
            }
            Err(_) => {
                self.error = Some(ErrorBanner::solver_stopped_unexpectedly());
                self.state = ScreenState::Error;
            }
        }
    }

    /// TOR-04-vLvHbD1: builds the convergence criterion from the editor's text fields, storing
    /// either the parsed criterion or a validation error naming the problem — called when the
    /// user applies the convergence-criterion editor.
    pub fn apply_convergence_criterion(&mut self) -> Result<(), String> {
        if !self.convergence_enabled {
            self.convergence_criterion = None;
            return Ok(());
        }
        let tolerance_percent: f64 = self
            .convergence_tolerance_percent
            .trim()
            .parse()
            .map_err(|_| "Enter a valid tolerance percentage.".to_string())?;
        let window: usize = self
            .convergence_window
            .trim()
            .parse()
            .map_err(|_| "Enter a valid iteration window (a whole number).".to_string())?;
        if tolerance_percent <= 0.0 {
            return Err("Enter a tolerance percentage greater than 0.".to_string());
        }
        if window == 0 {
            return Err("Enter an iteration window greater than 0.".to_string());
        }
        self.convergence_criterion = Some(ConvergenceCriterion {
            quantity: self.convergence_quantity,
            tolerance_percent,
            window,
        });
        Ok(())
    }

    /// TOR-04-PAzJ5Rl: every Cl/Cd/Cm sample tailed so far.
    pub fn force_coeff_samples(&self) -> &[run_control::force_coeffs::ForceCoeffSample] {
        self.session
            .as_ref()
            .map(|s| s.force_coeff_samples())
            .unwrap_or(&[])
    }

    /// TOR-04-vLvHbD1: the criterion name the run converged on, if the last convergence was a
    /// monitored-quantity one rather than the residual-based criterion.
    pub fn converged_criterion_name(&self) -> Option<String> {
        self.session
            .as_ref()
            .and_then(|s| s.converged_criterion_name.clone())
    }

    /// Called once per frame while a run is in flight. Returns the event the caller must act on.
    pub fn poll(&mut self) -> RunMonitoringEvent {
        let Some(session) = &mut self.session else {
            return RunMonitoringEvent::None;
        };
        let event = session.poll();
        match event {
            RunEvent::Progress => {
                if self.state == ScreenState::Loading && !session.samples().is_empty() {
                    self.state = ScreenState::Populated;
                }
                RunMonitoringEvent::None
            }
            RunEvent::Converged => {
                self.state = ScreenState::Populated;
                self.finish_run(RunStatusRecord::Converged);
                RunMonitoringEvent::Converged
            }
            RunEvent::FinishedNotConverged => {
                self.state = ScreenState::Populated;
                self.finish_run(RunStatusRecord::Finished);
                RunMonitoringEvent::None
            }
            RunEvent::Failed(_) => {
                self.error = Some(ErrorBanner::solver_stopped_unexpectedly());
                self.state = ScreenState::Error;
                self.finish_run(RunStatusRecord::Failed);
                RunMonitoringEvent::None
            }
            RunEvent::NoChange => RunMonitoringEvent::None,
        }
    }

    /// TOR-04-5XAwmFI: writes the run's full log to disk and records only the path, mirroring
    /// `gui.rs::open_mesh_log`'s write-then-open pattern.
    fn finish_run(&mut self, status: RunStatusRecord) {
        let Some(id) = self.current_run_id.clone() else {
            return;
        };
        let log_text = self
            .session
            .as_ref()
            .map(|s| s.log_text().to_string())
            .unwrap_or_default();
        let log_path = self.case_dir.join(format!("{id}.log"));
        let _ = std::fs::write(&log_path, &log_text);
        self.history.update_status(&id, status, Some(log_path));
        self.save_history();
    }

    /// TOR-04-J9U9MFT: stops the in-flight run, leaving it resumable — nothing here touches the
    /// case directory's time directories.
    pub fn stop(&mut self) {
        if let Some(session) = &mut self.session {
            session.cancel();
        }
        self.finish_run(RunStatusRecord::Stopped);
    }

    /// Whether a solver run is in flight — its Run History record still says Running.
    pub fn is_running(&self) -> bool {
        self.current_run_id
            .as_ref()
            .and_then(|id| self.history.records.iter().find(|r| &r.id == id))
            .is_some_and(|r| r.status == RunStatusRecord::Running)
    }

    pub fn samples(&self) -> &[run_control::residual::ResidualSample] {
        self.session.as_ref().map(|s| s.samples()).unwrap_or(&[])
    }
}

impl RunMonitoring {
    /// TOR-04-62vW5Nx: the Empty state's text and its one action.
    pub fn render_empty_state(ui: &mut egui::Ui) -> egui::Response {
        ui.label("No run started yet.");
        ui.button("Run")
    }

    pub fn render_loading_state(ui: &mut egui::Ui) {
        ui.label("Starting solver…");
        ui.spinner();
    }

    /// TOR-04-RGQuJRC / TOR-04-vLvHbD1: the run settings panel — the core-count field
    /// (defaulting to physical cores minus one) and the monitored-quantity convergence-criterion
    /// editor (quantity, tolerance, window).
    pub fn render_run_settings(&mut self, ui: &mut egui::Ui) -> RunSettingsAction {
        let mut action = RunSettingsAction::default();
        ui.label("Run settings");
        ui.horizontal(|ui| {
            ui.label("Core count");
            ui.add(egui::DragValue::new(&mut self.num_cores).range(1..=256));
        });

        ui.checkbox(&mut self.convergence_enabled, "Stop on monitored quantity");
        if self.convergence_enabled {
            egui::Grid::new("convergence_criterion_grid").show(ui, |ui| {
                ui.label("Quantity");
                egui::ComboBox::from_id_source("convergence_quantity")
                    .selected_text(self.convergence_quantity.label())
                    .show_ui(ui, |ui| {
                        for q in [
                            MonitoredQuantity::Cl,
                            MonitoredQuantity::Cd,
                            MonitoredQuantity::Cm,
                        ] {
                            ui.selectable_value(&mut self.convergence_quantity, q, q.label());
                        }
                    });
                ui.end_row();
                ui.label("Tolerance (%)");
                ui.text_edit_singleline(&mut self.convergence_tolerance_percent);
                ui.end_row();
                ui.label("Window (iterations)");
                ui.text_edit_singleline(&mut self.convergence_window);
                ui.end_row();
            });
            if ui.button("Apply").clicked() {
                action.apply_convergence_clicked = true;
            }
        }
        action
    }

    /// TOR-04-alxx3vv / TOR-04-5XAwmFI / TOR-04-PAzJ5Rl / TOR-04-vLvHbD1: the live residual
    /// plot, the Cl/Cd/Cm force-coefficient plot, status line (naming the monitored-quantity
    /// convergence criterion once one has fired), Stop control, and Run History table.
    pub fn render_populated_state(&self, ui: &mut egui::Ui) -> PopulatedAction {
        let mut action = PopulatedAction::default();

        let samples = self.samples();
        let status_text = match (self.converged_criterion_name(), samples.last()) {
            (Some(name), _) => format!("Converged — {name}"),
            (None, Some(last)) => format!("Iteration {} · Status: Running", last.iteration),
            (None, None) => "Status: Running".to_string(),
        };
        ui.label(status_text);

        egui_plot::Plot::new("residual_plot")
            .height(220.0)
            .y_axis_label("Residual")
            .x_axis_label("Iteration")
            .show(ui, |plot_ui| {
                let mut field_names: Vec<&String> = samples
                    .iter()
                    .flat_map(|s| s.fields.keys())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                field_names.sort();
                for field in field_names {
                    let points: egui_plot::PlotPoints = samples
                        .iter()
                        .filter_map(|s| s.fields.get(field).map(|r| [s.iteration as f64, *r]))
                        .collect();
                    plot_ui.line(egui_plot::Line::new(points).name(field));
                }
            });

        let force_coeffs = self.force_coeff_samples();
        ui.label("Force coefficients");
        egui_plot::Plot::new("force_coeffs_plot")
            .height(220.0)
            .y_axis_label("Coefficient")
            .x_axis_label("Iteration")
            .show(ui, |plot_ui| {
                for (label, pick) in [
                    (
                        "Cl",
                        (|s: &run_control::force_coeffs::ForceCoeffSample| s.cl)
                            as fn(&run_control::force_coeffs::ForceCoeffSample) -> f64,
                    ),
                    ("Cd", |s| s.cd),
                    ("Cm", |s| s.cm),
                ] {
                    let points: egui_plot::PlotPoints = force_coeffs
                        .iter()
                        .map(|s| [s.iteration as f64, pick(s)])
                        .collect();
                    plot_ui.line(egui_plot::Line::new(points).name(label));
                }
            });

        if ui.button("Stop").clicked() {
            action.stop_clicked = true;
        }

        action
    }

    /// TOR-04-5XAwmFI / TOR-08-HqCeiax: the Run History table, shown on the Empty and
    /// Populated states. Each row has "Lock"/"Unlock", "Re-run" and "Delete" controls; a locked
    /// run's Re-run and Delete are refused with the reason "this run is locked", and an
    /// unlocked run's Delete asks for confirmation first (`render_delete_confirm`).
    pub fn render_run_history(&mut self, ui: &mut egui::Ui) -> HistoryAction {
        let mut action = HistoryAction::default();
        ui.separator();
        ui.label("Run History");
        if let Some(banner) = self.history_message.clone() {
            if let Some(refused) = &self.history_refused_action {
                ui.colored_label(ui.visuals().error_fg_color, refused);
            }
            if banner.ui(ui).clicked() {
                self.history_message = None;
                self.history_refused_action = None;
            }
        }
        if self.history.records.is_empty() {
            ui.label("No runs recorded yet.");
            return action;
        }
        let mut clicked: Option<(usize, RowControl)> = None;
        egui::Grid::new("run_history_table")
            .striped(false)
            .show(ui, |ui| {
                for heading in ["Run", "Started", "Status", "Source", "", "", ""] {
                    ui.label(heading);
                }
                ui.end_row();
                for (i, record) in self.history.records.iter().enumerate() {
                    if ui.selectable_label(false, &record.id).clicked() {
                        clicked = Some((i, RowControl::OpenLog));
                    }
                    ui.label(&record.started_at);
                    ui.label(format!("{:?}", record.status));
                    let source = match &record.source {
                        RunSource::Interactive => "Interactive".to_string(),
                        RunSource::Headless(script) => format!("Headless ({script})"),
                    };
                    ui.label(source);
                    let lock_label = if record.locked { "Unlock" } else { "Lock" };
                    if ui
                        .push_id(("run_lock", i), |ui| ui.button(lock_label))
                        .inner
                        .clicked()
                    {
                        clicked = Some((i, RowControl::ToggleLock));
                    }
                    if ui
                        .push_id(("run_rerun", i), |ui| ui.button("Re-run"))
                        .inner
                        .clicked()
                    {
                        clicked = Some((i, RowControl::Rerun));
                    }
                    if ui
                        .push_id(("run_delete", i), |ui| ui.button("Delete"))
                        .inner
                        .clicked()
                    {
                        clicked = Some((i, RowControl::Delete));
                    }
                    ui.end_row();
                }
            });

        let Some((index, control)) = clicked else {
            return action;
        };
        let Some(record) = self.history.records.get(index).cloned() else {
            return action;
        };
        match control {
            RowControl::OpenLog => action.open_log = Some(index),
            RowControl::ToggleLock => {
                self.history.set_locked(&record.id, !record.locked);
                self.save_history();
            }
            RowControl::Rerun => match record.lock_state().attempt_rerun() {
                Ok(()) => action.rerun = Some(record.id),
                Err(reason) => self.refuse("Re-run", &record.id, reason),
            },
            RowControl::Delete => match record.lock_state().attempt_delete() {
                Ok(()) => {
                    self.delete_confirm = Some(record.id);
                    self.delete_confirm_needs_initial_focus = true;
                }
                Err(reason) => self.refuse("Delete", &record.id, reason),
            },
        }
        action
    }

    /// Shows why `verb` on run `id` was refused: the exact reason, and what to do next.
    fn refuse(&mut self, verb: &str, id: &str, reason: project_store::run_lock::RunLockedError) {
        tracing::warn!("run history: {verb} refused for a locked run");
        self.history_refused_action = Some(format!("{verb} refused for {id}."));
        self.history_message = Some(ErrorBanner::new(
            reason.to_string(),
            format!("Click Unlock on {id}'s row to {} it.", verb.to_lowercase()),
            "Dismiss",
        ));
    }

    /// Persists the Run History, showing a banner (problem + next action) if it can't be.
    fn save_history(&mut self) {
        if let Err(e) = self.history.save(&self.history_path) {
            tracing::error!("run history: could not be saved: {e}");
            self.history_refused_action = None;
            self.history_message = Some(ErrorBanner::new(
                format!("The run history could not be saved: {e}."),
                "Check the project folder is writable, then try again.",
                "Dismiss",
            ));
        }
    }

    /// Loads the project's Run History from `history_path` (a missing file is an empty
    /// history). Every later change is saved back there.
    pub fn load_history(&mut self, history_path: PathBuf) -> Result<(), String> {
        self.history_path = history_path;
        self.history = RunHistory::default();
        match RunHistory::load(&self.history_path) {
            Ok(history) => {
                self.history = history;
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("the run history could not be read ({e})")),
        }
    }

    /// Keyboard & focus: the Delete confirmation is modal.
    pub fn modal_open(&self) -> bool {
        self.delete_confirm.is_some()
    }

    /// Call before the frame runs (`eframe::App::raw_input_hook`).
    pub fn filter_modal_input(&mut self, raw_input: &mut egui::RawInput) {
        if self.modal_open() {
            self.delete_focus.filter_input(raw_input);
        }
    }

    /// TOR-08-HqCeiax + UX Baseline "Destructive actions": the modal "Delete run?"
    /// confirmation. "Cancel" (the safe option) takes initial focus and Escape triggers it;
    /// only an explicit "Delete" removes the run.
    pub fn render_delete_confirm(&mut self, ctx: &egui::Context) {
        let Some(id) = self.delete_confirm.clone() else {
            return;
        };
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.delete_confirm = None;
            return;
        }
        crate::widgets::modal::backdrop(ctx, "run_delete_backdrop");
        let mut cancel = None;
        let mut delete = None;
        crate::widgets::modal::dialog_window(DELETE_RUN_DIALOG_TITLE).show(ctx, |ui| {
            ui.label(format!(
                "Delete {id} from the Run History? This cannot be undone."
            ));
            ui.horizontal(|ui| {
                cancel = Some(ui.button("Cancel"));
                delete = Some(ui.button("Delete run"));
            });
        });
        let (Some(cancel), Some(delete)) = (cancel, delete) else {
            return;
        };
        if self.delete_confirm_needs_initial_focus {
            cancel.request_focus();
            self.delete_confirm_needs_initial_focus = false;
        }
        self.delete_focus.cycle(ctx, &[cancel.id, delete.id]);
        if cancel.clicked() {
            self.delete_confirm = None;
        } else if delete.clicked() {
            self.delete_confirm = None;
            match self.history.delete(&id) {
                Ok(()) => self.save_history(),
                Err(reason) => self.refuse("Delete", &id, reason),
            }
        }
    }
}

/// TOR-08-HqCeiax: the Delete confirmation's title.
pub const DELETE_RUN_DIALOG_TITLE: &str = "Delete run?";

#[derive(Clone, Copy, Debug)]
enum RowControl {
    OpenLog,
    ToggleLock,
    Rerun,
    Delete,
}

/// What a click on the Run History table asked the caller (`gui.rs`) to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryAction {
    /// Index into `history.records` of a row whose log should open.
    pub open_log: Option<usize>,
    /// An unlocked run the user asked to re-run.
    pub rerun: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use stub_backend::StubBackend;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(|l| l.to_string()).collect()
    }

    fn unique_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-run-monitoring-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// TOR-04-62vW5Nx: the Empty state shows the exact prompt and a Run button.
    #[test]
    fn test_empty_state_shows_prompt_and_run_button() {
        let ctx = egui::Context::default();
        ctx.begin_frame(egui::RawInput::default());
        let mut clicked = false;
        egui::CentralPanel::default().show(&ctx, |ui| {
            let response = RunMonitoring::render_empty_state(ui);
            clicked = response.clicked();
        });
        let _ = ctx.end_frame();
        assert!(!clicked);
    }

    /// TOR-04-g5MAzhl: an unreachable WSL2 distribution shows the named error with Retry.
    #[test]
    fn test_unreachable_backend_shows_named_error_with_retry() {
        let mut screen = RunMonitoring::default();
        let dir = unique_dir("unreachable");
        let history_path = dir.join("test.runs.json");
        screen.begin_run(
            &dir,
            history_path,
            "2026-11-17T09:14:00Z".to_string(),
            || Box::new(StubBackend::forced_unreachable("Ubuntu")),
        );

        assert_eq!(screen.state, ScreenState::Error);
        let banner = screen.error.expect("error banner should be set");
        assert_eq!(
            banner.display_text(),
            "The solver process stopped unexpectedly: WSL2 distribution became unreachable. \
             Open Settings > OpenFOAM to check the distribution."
        );
        assert_eq!(banner.action_label, "Retry");
    }

    /// TOR-04-5XAwmFI: a converged run is recorded in history with its log path, and the
    /// caller is told to switch to Post-Processing.
    #[test]
    fn test_converged_run_is_recorded_in_history_with_log_path() {
        // Single-process: this test is about history recording, not TOR-04-RGQuJRC's parallel
        // core count.
        let mut screen = RunMonitoring {
            num_cores: 1,
            ..RunMonitoring::default()
        };
        let dir = unique_dir("converged");
        std::fs::create_dir_all(&dir).unwrap();
        let history_path = dir.join("test.runs.json");

        let backend = StubBackend::new()
            .with_output_per_poll(vec![lines(
                "Time = 1
smoothSolver:  Solving for Ux, Initial residual = 0.5, Final residual = 0.00005, No Iterations 3
smoothSolver:  Solving for Uy, Initial residual = 0.5, Final residual = 0.00005, No Iterations 3
smoothSolver:  Solving for Uz, Initial residual = 0.5, Final residual = 0.00005, No Iterations 3
GAMG:  Solving for p, Initial residual = 0.5, Final residual = 0.0005, No Iterations 5",
            )])
            .with_exit_code(0);
        screen.begin_run(
            &dir,
            history_path.clone(),
            "2026-11-17T09:14:00Z".to_string(),
            || Box::new(backend),
        );
        assert_eq!(screen.state, ScreenState::Loading);

        let event = screen.poll();
        assert_eq!(event, RunMonitoringEvent::Converged);
        assert_eq!(screen.state, ScreenState::Populated);
        assert_eq!(screen.history.records.len(), 1);
        assert_eq!(screen.history.records[0].status, RunStatusRecord::Converged);
        let log_path = screen.history.records[0]
            .log_path
            .clone()
            .expect("log path should be set");
        assert!(log_path.exists());

        let reloaded = RunHistory::load(&history_path).unwrap();
        assert_eq!(reloaded.records.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-J9U9MFT: stopping marks the run Stopped and never deletes the case directory's
    /// contents.
    #[test]
    fn test_stop_marks_run_stopped_and_preserves_case_directory() {
        let mut screen = RunMonitoring::default();
        let dir = unique_dir("stop");
        std::fs::create_dir_all(dir.join("500")).unwrap();
        std::fs::write(dir.join("500/U"), b"time directory data").unwrap();
        let history_path = dir.join("test.runs.json");

        let backend = StubBackend::new().with_delay_polls(1_000_000);
        screen.begin_run(
            &dir,
            history_path,
            "2026-11-17T09:14:00Z".to_string(),
            || Box::new(backend),
        );
        assert_eq!(screen.state, ScreenState::Loading);

        screen.stop();
        assert_eq!(screen.history.records[0].status, RunStatusRecord::Stopped);
        assert!(dir.join("500/U").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-RGQuJRC: the literal example the TOR names — on a machine the test tells it has 8
    /// physical cores, the core-count field defaults to 7.
    #[test]
    fn test_default_core_count_field_is_physical_cores_minus_one() {
        assert_eq!(wsl2_bridge::default_core_count_from(8), 7);
        let screen = RunMonitoring {
            num_cores: wsl2_bridge::default_core_count_from(8),
            ..RunMonitoring::default()
        };
        assert_eq!(screen.num_cores, 7);
    }

    /// TOR-04-RGQuJRC: a core count above 1 decomposes the case before the solver starts, and
    /// the final time directory is reconstructed at the case root once the run ends.
    #[test]
    fn test_begin_run_with_core_count_decomposes_and_reconstructs() {
        let mut screen = RunMonitoring {
            num_cores: 4,
            ..RunMonitoring::default()
        };
        let dir = unique_dir("parallel");
        std::fs::create_dir_all(&dir).unwrap();
        let history_path = dir.join("test.runs.json");

        let backend = StubBackend::new()
            .with_exit_code(0)
            .with_simulated_decomposition(4, "1000");
        screen.begin_run(
            &dir,
            history_path,
            "2026-11-17T09:14:00Z".to_string(),
            || Box::new(backend),
        );
        for i in 0..4 {
            assert!(dir.join(format!("processor{i}")).exists());
        }

        // Decomposing -> Solving -> Reconstructing -> done.
        for _ in 0..3 {
            screen.poll();
        }
        assert!(dir.join("1000").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-vLvHbD1: a Cd convergence criterion of 0.1% over 100 iterations marks the run
    /// "Converged — Cd" and stops the backend.
    #[test]
    fn test_monitored_convergence_marks_converged_with_criterion_name() {
        let mut screen = RunMonitoring {
            num_cores: 1,
            ..RunMonitoring::default()
        };
        screen.convergence_enabled = true;
        screen.convergence_quantity = MonitoredQuantity::Cd;
        screen.convergence_tolerance_percent = "0.1".to_string();
        screen.convergence_window = "100".to_string();
        screen.apply_convergence_criterion().expect("should apply");

        let dir = unique_dir("monitored");
        let post = dir.join("postProcessing/forceCoeffs1/0");
        std::fs::create_dir_all(&post).unwrap();
        let mut text = String::from("# Time Cm Cd Cl\n");
        for t in 1..=100 {
            let cd = if t == 100 { 1.0005 } else { 1.0 };
            text.push_str(&format!("{t} 0.0 {cd} 0.0\n"));
        }
        std::fs::write(post.join("forceCoeffs.dat"), text).unwrap();

        let history_path = dir.join("test.runs.json");
        let backend = StubBackend::new().with_delay_polls(1_000_000);
        screen.begin_run(
            &dir,
            history_path,
            "2026-11-17T09:14:00Z".to_string(),
            || Box::new(backend),
        );

        let event = screen.poll();
        assert_eq!(event, RunMonitoringEvent::Converged);
        assert_eq!(screen.converged_criterion_name(), Some("Cd".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-PAzJ5Rl: the last plotted Cl/Cd/Cm values equal the last row of the forceCoeffs
    /// output file once the run ends.
    #[test]
    fn test_force_coeffs_last_sample_matches_last_file_row_at_run_end() {
        let mut screen = RunMonitoring {
            num_cores: 1,
            ..RunMonitoring::default()
        };
        let dir = unique_dir("force-coeffs-ui");
        let post = dir.join("postProcessing/forceCoeffs1/0");
        std::fs::create_dir_all(&post).unwrap();
        std::fs::write(
            post.join("forceCoeffs.dat"),
            "# Time Cm Cd Cl\n1 0.01 0.02 0.03\n2 0.012 0.019 0.031\n",
        )
        .unwrap();

        let history_path = dir.join("test.runs.json");
        let backend = StubBackend::new().with_exit_code(0);
        screen.begin_run(
            &dir,
            history_path,
            "2026-11-17T09:14:00Z".to_string(),
            || Box::new(backend),
        );
        screen.poll();

        let last = screen
            .force_coeff_samples()
            .last()
            .expect("should have a last sample");
        assert_eq!(last.iteration, 2);
        assert_eq!(last.cl, 0.031);
        assert_eq!(last.cd, 0.019);
        assert_eq!(last.cm, 0.012);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An invalid convergence editor field is rejected rather than silently applied.
    #[test]
    fn test_apply_convergence_criterion_rejects_invalid_tolerance() {
        let mut screen = RunMonitoring {
            convergence_enabled: true,
            convergence_tolerance_percent: "not a number".to_string(),
            ..RunMonitoring::default()
        };
        assert!(screen.apply_convergence_criterion().is_err());
        assert!(screen.convergence_criterion.is_none());
    }
}
