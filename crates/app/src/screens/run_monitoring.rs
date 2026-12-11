//! The Run & Monitoring screen (S-04) — starts/stops `simpleFoam` over the existing WSL2
//! `Backend` trait via `run_control::session::RunSession`, with no extra background thread
//! (`RunSession::poll` is driven once per UI frame — by `gui.rs` on every frame, whichever tab
//! is showing; `Backend::poll_output`/`try_wait` are already non-blocking).
//! TOR-04-alxx3vv / TOR-04-J9U9MFT / TOR-04-TOXhzlQ / TOR-04-g5MAzhl / TOR-04-62vW5Nx /
//! TOR-04-5XAwmFI.

use crate::theme::Status;
use crate::widgets::core_count::CoreCountField;
use crate::widgets::error_banner::ErrorBanner;
use crate::widgets::kit::{self, ButtonKind};
use run_control::convergence::ConvergenceCriterion;
use run_control::force_coeffs::MonitoredQuantity;
use run_control::history::{RunHistory, RunRecord, RunSource, RunStatusRecord};
use run_control::session::{RunEvent, RunFailure, RunSession, RunStatus};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use wsl2_bridge::{Backend, BackendError, OpenFoamInstallation};

/// UX Baseline "Progress feedback": the Loading state (WSL start, `decomposePar`, the first
/// iteration) offers Cancel once it has lasted this long — the same bound the Mesh Workspace
/// uses.
pub const CANCEL_AFTER: Duration = crate::screens::mesh_workspace::CANCEL_AFTER;

/// TOR-04-62vW5Nx: the Empty state's exact text.
pub const EMPTY_STATE_TEXT: &str = "No run started yet.";
/// TOR-04-62vW5Nx / TOR-04-alxx3vv: the button that starts the solver.
pub const RUN_BUTTON: &str = "Run";
/// TOR-04-PAzJ5Rl / UX Baseline "Screen states": the force-coefficient plot before any
/// forceCoeffs output has been read.
pub const FORCE_COEFFS_EMPTY_TEXT: &str =
    "No force-coefficient data yet — Cl, Cd and Cm are plotted as the solver writes them.";
/// TOR-04-J9U9MFT: the button that stops a running solver.
pub const STOP_BUTTON: &str = "Stop";
/// Issue #101 review (UX Baseline "Progress feedback": over 10 s can be cancelled): offered
/// while the run is stopping and the solver has not been killed yet — ends it at once instead of
/// waiting out the stop timeout.
pub const KILL_NOW_BUTTON: &str = "Kill now";
/// TOR-04-J9U9MFT: the button a stopped run offers to continue from its last time directory.
pub const RESUME_BUTTON: &str = "Resume";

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
    /// Issue #101 review: "Kill now" while the run is stopping.
    pub kill_now_clicked: bool,
    /// TOR-04-J9U9MFT: Resume (after Stop) or Run (after a finished run) — start the solver
    /// again from the case's latest time directory.
    pub run_clicked: bool,
}

/// What a click on the run settings panel asked for.
#[derive(Clone, Copy, Debug, Default)]
pub struct RunSettingsAction {
    pub apply_convergence_clicked: bool,
}

/// UX Baseline "Forms": which convergence-criterion field a validation error belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvergenceField {
    Tolerance,
    Window,
}

/// TOR-04-RGQuJRC: the run settings' core-count field id.
pub fn run_core_count_field_id() -> egui::Id {
    egui::Id::new("run_core_count_field")
}

/// The convergence-criterion fields' stable ids (focus moves to the first invalid one).
pub fn convergence_field_id(field: ConvergenceField) -> egui::Id {
    egui::Id::new(("run_convergence_field", field as u8))
}

pub struct RunMonitoring {
    pub state: ScreenState,
    pub error: Option<ErrorBanner>,
    pub run_started_at: Option<std::time::Instant>,
    session: Option<RunSession>,
    /// The case's `endTime`, read once per case folder for the summary strip's progress.
    end_time_cache: Option<(PathBuf, Option<f64>)>,
    /// Plot point lists grown incrementally from the session's append-only samples, so the
    /// plots are not rebuilt from the whole history every frame (see `plot_series`).
    residual_series: run_control::plot_series::ResidualSeries,
    force_series: run_control::plot_series::ForceCoeffSeries,
    pub history: RunHistory,
    current_run_id: Option<String>,
    pub case_dir: PathBuf,
    history_path: PathBuf,
    /// Runs deleted from the table this session — never re-added when the history file is
    /// merged back in before a save.
    deleted_ids: HashSet<String>,
    /// TOR-04-RGQuJRC: the run settings' core-count field — defaults to physical cores minus
    /// one; the same project core count the Mesh Workspace uses (TOR-02-beIdTso; `gui.rs`
    /// keeps the two in step).
    pub cores: CoreCountField,
    /// TOR-04-vLvHbD1: the monitored-quantity convergence criterion the user has configured, if
    /// any — applied to the session on `begin_run`.
    pub convergence_criterion: Option<ConvergenceCriterion>,
    /// The convergence-criterion editor's text field for tolerance/window, kept as text so an
    /// in-progress edit isn't silently coerced.
    pub convergence_quantity: MonitoredQuantity,
    pub convergence_tolerance_percent: String,
    pub convergence_window: String,
    pub convergence_enabled: bool,
    /// UX Baseline "Forms": the last Apply's validation error, shown next to its field.
    pub convergence_error: Option<(ConvergenceField, String)>,
    focus_convergence_field: Option<ConvergenceField>,
    /// TOR-04-J9U9MFT: a Stop that could not leave the run cleanly resumable (problem + next
    /// action), shown above the plots.
    pub run_message: Option<ErrorBanner>,
    /// TOR-08-HqCeiax: why the last Run History action was refused (or a save failure) —
    /// problem + next action — and which action it was.
    pub history_message: Option<ErrorBanner>,
    pub history_refused_action: Option<String>,
    /// The run awaiting the "Delete run?" confirmation, if any.
    pub delete_confirm: Option<String>,
    delete_confirm_needs_initial_focus: bool,
    delete_focus: crate::widgets::modal::ModalFocus,
    /// Issue #98 review: move focus to the restored Run control (`focus_restored_control`).
    focus_after_refusal: bool,
}

impl Default for RunMonitoring {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            error: None,
            run_started_at: None,
            end_time_cache: None,
            session: None,
            residual_series: Default::default(),
            force_series: Default::default(),
            history: RunHistory::default(),
            current_run_id: None,
            case_dir: std::env::temp_dir().join("stokesfoam-case"),
            history_path: std::env::temp_dir().join("stokesfoam.runs.json"),
            deleted_ids: HashSet::new(),
            cores: CoreCountField::detect(),
            convergence_criterion: None,
            convergence_quantity: MonitoredQuantity::Cd,
            convergence_tolerance_percent: "0.1".to_string(),
            convergence_window: "100".to_string(),
            convergence_enabled: false,
            convergence_error: None,
            focus_convergence_field: None,
            run_message: None,
            history_message: None,
            history_refused_action: None,
            delete_confirm: None,
            delete_confirm_needs_initial_focus: true,
            delete_focus: crate::widgets::modal::ModalFocus::default(),
            focus_after_refusal: false,
        }
    }
}

static RUN_COUNTER: AtomicU32 = AtomicU32::new(0);

fn next_run_id() -> String {
    let n = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("run-{n}-{}", std::process::id())
}

/// TOR-04-g5MAzhl: the banner for a run that could not start at all.
fn start_failure_banner(error: BackendError) -> ErrorBanner {
    match error {
        BackendError::Unreachable { distribution } => ErrorBanner::new(
            format!(
                "Could not start the solver: WSL2 distribution '{distribution}' was not found."
            ),
            "Open Settings > OpenFOAM to choose a distribution, then click Retry.",
            "Retry",
        ),
        BackendError::ProcessError(message) => ErrorBanner::new(
            format!("Could not start the solver: {message}"),
            "Click Retry once that is fixed.",
            "Retry",
        ),
    }
}

/// TOR-04-g5MAzhl: the banner for a run that stopped unexpectedly — each cause named as itself.
/// Only a lost distribution gets the "WSL2 distribution became unreachable" text.
fn failure_banner(failure: &RunFailure) -> ErrorBanner {
    match failure {
        RunFailure::Unreachable { .. } => ErrorBanner::solver_stopped_unexpectedly(),
        RunFailure::OpenFoamNotInstalled {
            distribution,
            bashrc,
        } => ErrorBanner::openfoam_not_installed(distribution, bashrc),
        RunFailure::OpenFoamProgramMissing {
            distribution,
            program,
        } => ErrorBanner::openfoam_program_missing(distribution, program),
        RunFailure::ProgramExited { program, code } => ErrorBanner::solver_crashed(program, *code),
        RunFailure::StartFailed(message) => ErrorBanner::new(
            format!("The solver process stopped unexpectedly: the next stage could not start ({message})"),
            "Click Retry to run the case again.",
            "Retry",
        ),
    }
}

impl RunMonitoring {
    /// TOR-04-Dlcn7iN / TOR-04-RwbAli4 / TOR-04-GAvLFt0: Run was refused before any solver
    /// started (no usable OpenFOAM installation) — shown on the Error state with its "Open
    /// Settings" action.
    pub fn show_refusal(&mut self, banner: ErrorBanner) {
        self.session = None;
        self.error = Some(banner);
        self.state = ScreenState::Error;
    }

    /// Issue #98 (TOR-04-YpbpMsh): a usable installation is now chosen, so a refusal shown
    /// earlier no longer holds — it is dropped and the Empty state offers "Run" again (with the
    /// run settings and Run History). Only a refusal (`ErrorBanner::refusal`) is cleared; any
    /// other error stays. Returns whether a refusal was cleared.
    pub fn clear_refusal(&mut self) -> bool {
        let refused = self.state == ScreenState::Error
            && self.error.as_ref().is_some_and(ErrorBanner::is_refusal);
        if refused {
            self.error = None;
            self.state = ScreenState::Empty;
        }
        refused
    }

    /// Issue #98 review (UX Baseline "Keyboard & focus"): the restored Run control takes focus
    /// the first frame it can (once Settings > OpenFOAM has closed).
    pub fn focus_restored_control(&mut self) {
        self.focus_after_refusal = true;
    }

    /// Gives `control` (the restored Run button) the focus `focus_restored_control` asked for.
    pub fn take_restored_focus(&mut self, ui: &egui::Ui, control: &egui::Response) {
        if self.focus_after_refusal && ui.is_enabled() {
            control.request_focus();
            self.focus_after_refusal = false;
        }
    }

    /// TOR-04-alxx3vv / TOR-04-g5MAzhl: starts the solver; on success enters Loading (until the
    /// first residual sample arrives), on failure (e.g. an unreachable WSL2 distribution) shows
    /// the named error directly, mirroring `MeshWorkspace::begin_mesh`'s own failure path.
    pub fn begin_run(
        &mut self,
        case_dir: &std::path::Path,
        history_path: PathBuf,
        started_at: String,
        installation: &OpenFoamInstallation,
        make_backend: impl FnOnce() -> Box<dyn Backend + Send>,
    ) {
        self.case_dir = case_dir.to_path_buf();
        self.history_path = history_path;
        // Pick up runs a headless sweep added to the same project's history file meanwhile.
        if let Ok(loaded) = RunHistory::load(&self.history_path) {
            self.history = loaded;
        }
        self.run_message = None;
        let Some(num_cores) = self.cores.value else {
            self.session = None;
            self.error = Some(ErrorBanner::new(
                "Could not start the solver: the run settings have no core count.",
                "Enter a core count from 1 to 256 in \"Core count\", then click Retry.",
                "Retry",
            ));
            self.state = ScreenState::Error;
            return;
        };

        match RunSession::start(installation, case_dir, make_backend(), num_cores) {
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
                    case_dir: Some(case_dir.to_path_buf()),
                    final_iteration: None,
                });
                self.save_history();
                self.session = Some(session);
                self.residual_series.clear();
                self.force_series.clear();
                self.error = None;
                self.run_started_at = Some(std::time::Instant::now());
                self.end_time_cache = None;
                self.state = ScreenState::Loading;
            }
            Err(e) => {
                tracing::error!("solver could not start");
                self.session = None;
                self.error = Some(start_failure_banner(e));
                self.state = ScreenState::Error;
            }
        }
    }

    /// TOR-04-vLvHbD1: builds the convergence criterion from the editor's text fields, storing
    /// either the parsed criterion or a validation error naming the problem and its field.
    pub fn apply_convergence_criterion(&mut self) -> Result<(), (ConvergenceField, String)> {
        if !self.convergence_enabled {
            self.convergence_criterion = None;
            return Ok(());
        }
        let tolerance_percent: f64 =
            self.convergence_tolerance_percent
                .trim()
                .parse()
                .map_err(|_| {
                    (
                        ConvergenceField::Tolerance,
                        "Enter a valid tolerance percentage (a number such as 0.1).".to_string(),
                    )
                })?;
        if !(tolerance_percent > 0.0 && tolerance_percent.is_finite()) {
            return Err((
                ConvergenceField::Tolerance,
                "Enter a tolerance percentage greater than 0.".to_string(),
            ));
        }
        let window: usize = self.convergence_window.trim().parse().map_err(|_| {
            (
                ConvergenceField::Window,
                "Enter a valid iteration window (a whole number such as 100).".to_string(),
            )
        })?;
        if window == 0 {
            return Err((
                ConvergenceField::Window,
                "Enter an iteration window greater than 0.".to_string(),
            ));
        }
        self.convergence_criterion = Some(ConvergenceCriterion {
            quantity: self.convergence_quantity,
            tolerance_percent,
            window,
        });
        Ok(())
    }

    /// UX Baseline "Forms": Apply — on a validation error the message is shown next to its
    /// field and focus moves to that field; on success any earlier error is cleared.
    pub fn submit_convergence_criterion(&mut self) {
        match self.apply_convergence_criterion() {
            Ok(()) => {
                self.convergence_error = None;
                self.focus_convergence_field = None;
            }
            Err((field, message)) => {
                self.convergence_error = Some((field, message));
                self.focus_convergence_field = Some(field);
            }
        }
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

    /// The current (or last) run's status, if a run has started this session.
    pub fn run_status(&self) -> Option<RunStatus> {
        self.session.as_ref().map(|s| s.status)
    }

    /// Called once per frame (whichever tab is showing) while a run is in flight. Returns the
    /// event the caller must act on.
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
            RunEvent::Failed(failure) => {
                tracing::error!("solver run failed: {failure}");
                self.error = Some(failure_banner(&failure));
                self.state = ScreenState::Error;
                self.finish_run(RunStatusRecord::Failed);
                RunMonitoringEvent::None
            }
            // Issue #101: the stopped solver has really ended — only now is the run Stopped
            // (and Resume offered).
            RunEvent::Stopped => {
                if let Some(note) = session.stop_note.clone() {
                    self.run_message = Some(ErrorBanner::new(
                        format!("The run was stopped, but not cleanly: {note}"),
                        "Click Resume to continue from the last written time.",
                        "Dismiss",
                    ));
                }
                self.state = ScreenState::Populated;
                self.finish_run(RunStatusRecord::Stopped);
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
        let log_path = match std::fs::write(&log_path, &log_text) {
            Ok(()) => Some(log_path),
            Err(e) => {
                tracing::error!("solver log could not be written: {e}");
                self.history_refused_action = None;
                self.history_message = Some(ErrorBanner::new(
                    format!("The solver log could not be written ({e})."),
                    "Check the case folder is writable; the next run's log will be written there.",
                    "Dismiss",
                ));
                None
            }
        };
        self.history.update_status(&id, status, log_path);
        let final_iteration = self.samples().last().map(|s| s.iteration);
        self.history.set_final_iteration(&id, final_iteration);
        self.save_history();
    }

    /// TOR-04-J9U9MFT / issue #101: stops the in-flight run — the solver is asked to stop, and
    /// the screen shows "Stopping the solver…" with a spinner (Stop disabled, Run and Re-run
    /// refused, since the run is still in flight) until the process has really ended. `poll`
    /// then records it Stopped: the time directories it wrote stay, the case resumes from the
    /// latest one (`startFrom latestTime;`), and Resume appears. Anything that kept the stop
    /// from being clean is shown with its next action.
    pub fn stop(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.status != RunStatus::Running || session.is_stopping() {
            return;
        }
        if let Err(problem) = session.cancel() {
            tracing::error!("run could not be stopped cleanly");
            self.run_message = Some(ErrorBanner::new(
                format!("The run is stopping, but {problem}"),
                "Fix that, then click Resume.",
                "Dismiss",
            ));
        }
        self.state = ScreenState::Populated;
    }

    /// Issue #101 review: the stopped solver could not be confirmed ended — Resume stays off.
    pub fn process_unconfirmed(&self) -> bool {
        wsl2_bridge::unconfirmed_refusal(&self.case_dir).is_some() || self.mark_failed()
    }

    /// Issue #101 review: the stopped process could not be confirmed ended AND the case folder
    /// could not be marked (the one case the marker file cannot cover): held in memory, with its
    /// own banner and acknowledgement. The session flag `process_unconfirmed` alone gates nothing.
    pub fn mark_failed(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.mark_failed)
    }

    /// Issue #101 review: the user says the unconfirmed solver is gone; Resume is allowed again.
    pub fn acknowledge_process_gone(&mut self) {
        if let Some(session) = &mut self.session {
            session.acknowledge_process_gone();
        }
    }

    /// Issue #101 review: whether "Kill now" is on offer (the run is stopping, not yet killed).
    pub fn can_kill_now(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.can_kill_now())
    }

    /// Issue #101 review: "Kill now" — ends the stopping solver and everything it started at
    /// once; the screen keeps showing "Stopping the solver…" until the process is really gone.
    pub fn kill_now(&mut self) {
        if let Some(session) = &mut self.session {
            session.kill_now();
        }
    }

    /// Issue #101: whether a stopped run is still waiting for its solver to end.
    pub fn is_stopping(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.is_stopping())
    }

    /// Whether a solver run is in flight.
    pub fn is_running(&self) -> bool {
        self.run_status() == Some(RunStatus::Running)
    }

    /// Epic 5VCJdAl review (no silent fallback): why no residuals can be shown for this run, when
    /// the solver's time lines could not be read.
    pub fn residual_notice(&self) -> Option<&str> {
        self.session
            .as_ref()
            .and_then(|s| s.residual_notice.as_deref())
    }

    /// Issue #79: set when this run archived the `processor<N>` folders of an earlier parallel
    /// run — where they are kept, and that archives take disk space.
    pub fn archive_note(&self) -> Option<&str> {
        self.session
            .as_ref()
            .and_then(|s| s.archive_note.as_deref())
    }

    /// Brings the plotted series up to date with the run's samples (cleared with no run).
    pub fn update_plot_series(&mut self) {
        if let Some(session) = &self.session {
            self.residual_series.update(session.samples());
            self.force_series.update(session.force_coeff_samples());
        } else {
            self.residual_series.clear();
            self.force_series.clear();
        }
    }

    /// The residual series as S-04's plot draws them (call `update_plot_series` first).
    pub fn residual_series(&self) -> &run_control::plot_series::ResidualSeries {
        &self.residual_series
    }

    pub fn samples(&self) -> &[run_control::residual::ResidualSample] {
        self.session.as_ref().map(|s| s.samples()).unwrap_or(&[])
    }

    /// Issue #84: the stage a running parallel run is in when it is not iterating the solver
    /// ("Decomposing the case", "Reconstructing the final time").
    pub fn stage_text(&self) -> Option<&'static str> {
        self.session.as_ref().and_then(|s| s.stage_text())
    }

    /// TOR-04-TOXhzlQ / TOR-04-J9U9MFT: the status line, derived from the run's own status.
    pub fn status_text(&self) -> String {
        let iteration = self.samples().last().map(|s| s.iteration);
        match (self.run_status(), iteration) {
            (None, _) => EMPTY_STATE_TEXT.to_string(),
            // Issue #84: a parallel run's decompose and reconstruct stages are named.
            (Some(RunStatus::Running), i) if self.stage_text().is_some() => {
                let stage = self.stage_text().unwrap_or_default();
                match i {
                    Some(i) => format!("Iteration {i} · Status: {stage}…"),
                    None => format!("Status: {stage}…"),
                }
            }
            (Some(RunStatus::Running), _) if self.converged_criterion_name().is_some() => format!(
                "Status: {} converged — writing the final time step",
                self.converged_criterion_name().unwrap_or_default()
            ),
            (Some(RunStatus::Running), Some(i)) => format!("Iteration {i} · Status: Running"),
            (Some(RunStatus::Running), None) => "Status: Running".to_string(),
            (Some(RunStatus::Converged), _) => match self.converged_criterion_name() {
                Some(name) => format!("Status: Converged — {name}"),
                None => "Status: Converged".to_string(),
            },
            (Some(RunStatus::Finished), _) => "Status: Finished (not converged)".to_string(),
            (Some(RunStatus::Stopped), Some(i)) => {
                format!("Iteration {i} · Status: Stopped (resumable)")
            }
            (Some(RunStatus::Stopped), None) => "Status: Stopped (resumable)".to_string(),
            (Some(RunStatus::Failed), _) => "Status: Failed".to_string(),
        }
    }
}

impl RunMonitoring {
    /// TOR-04-62vW5Nx: the Empty state's text and its one action.
    pub fn render_empty_state(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
        kit::field_tag(ui, "Solver");
        ui.label(
            crate::theme::font::semibold(ui.ctx(), EMPTY_STATE_TEXT)
                .size(crate::theme::type_scale::SUBHEAD),
        );
        caption(
            ui,
            "Run starts the solver on the written case; residuals and force coefficients are \
             plotted here as it iterates.",
        );
        ui.add_space(crate::theme::space::S);
        let run = kit::skippable_button(ui, ButtonKind::Primary, RUN_BUTTON, enabled);
        ui.add_space(crate::theme::space::L);
        run
    }

    /// UX Baseline "Progress feedback": the progress indicator is shown at once; Cancel (which
    /// stops the run) appears once the start has taken `CANCEL_AFTER`. Returns whether Cancel
    /// was clicked. `elapsed` comes from the caller's (injectable) clock.
    pub fn render_loading_state(ui: &mut egui::Ui, elapsed: Duration) -> bool {
        ui.horizontal(|ui| {
            kit::spinner(ui, 18.0);
            ui.label(crate::theme::font::semibold(ui.ctx(), "Starting solver…"));
        });
        ui.add_space(crate::theme::space::XS);
        kit::progress_bar(ui, None, "Starting solver");
        ui.add_space(crate::theme::space::S);
        if elapsed >= CANCEL_AFTER {
            kit::secondary_button(ui, "Cancel").clicked()
        } else {
            false
        }
    }

    /// TOR-04-RGQuJRC / TOR-04-vLvHbD1: the run settings panel — the core-count field
    /// (defaulting to physical cores minus one) and the monitored-quantity convergence-criterion
    /// editor (quantity, tolerance, window). UX Baseline "Forms": every field is labelled
    /// programmatically, and Apply's validation error is shown next to its field, which takes
    /// focus.
    pub fn render_run_settings(&mut self, ui: &mut egui::Ui) -> RunSettingsAction {
        let mut action = RunSettingsAction::default();
        kit::field_tag(ui, "Before you run");
        ui.label(crate::theme::font::semibold(ui.ctx(), "Run settings"));
        ui.add_space(crate::theme::space::XXS);
        ui.horizontal(|ui| {
            self.cores.ui(ui, "Core count", run_core_count_field_id());
            crate::help::field_help(ui, crate::hid!("run.cores"));
        });

        // Presets fill the convergence rule below and apply it with the same Apply.
        crate::presets::picker(
            ui,
            &mut crate::presets::apply::RunTarget { run: self },
            crate::hid!("presets"),
        );
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.convergence_enabled, "Stop on monitored quantity");
            crate::help::field_help(ui, crate::hid!("run.convergence_monitor"));
        });
        if self.convergence_enabled {
            let focus = self.focus_convergence_field.take();
            let error = self.convergence_error.clone();
            egui::Grid::new("convergence_criterion_grid").show(ui, |ui| {
                let label = crate::help::label_with_info(
                    ui,
                    "Quantity",
                    crate::hid!("run.convergence_monitor"),
                );
                egui::ComboBox::from_id_source("convergence_quantity")
                    .selected_text(self.convergence_quantity.label())
                    .show_ui(ui, |ui| {
                        for q in [
                            MonitoredQuantity::Cl,
                            MonitoredQuantity::Cd,
                            MonitoredQuantity::Cm,
                        ] {
                            crate::widgets::selectable::selectable_value(
                                ui,
                                &mut self.convergence_quantity,
                                q,
                                q.label(),
                            );
                        }
                    })
                    .response
                    .labelled_by(label.id);
                ui.end_row();
                for (field, text, caption, help) in [
                    (
                        ConvergenceField::Tolerance,
                        &mut self.convergence_tolerance_percent,
                        "Tolerance (%)",
                        crate::hid!("run.convergence_tolerance"),
                    ),
                    (
                        ConvergenceField::Window,
                        &mut self.convergence_window,
                        "Window (iterations)",
                        crate::hid!("run.convergence_window"),
                    ),
                ] {
                    let label = crate::help::label_with_info(ui, caption, help);
                    ui.horizontal(|ui| {
                        let response = ui
                            .add(
                                egui::TextEdit::singleline(text)
                                    .id(convergence_field_id(field))
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(120.0),
                            )
                            .labelled_by(label.id);
                        if focus == Some(field) {
                            response.request_focus();
                        }
                        if let Some((error_field, message)) = &error {
                            if *error_field == field {
                                ui.colored_label(ui.visuals().error_fg_color, message);
                            }
                        }
                    });
                    ui.end_row();
                }
            });
            if kit::secondary_button(ui, "Apply").clicked() {
                action.apply_convergence_clicked = true;
            }
        }
        action
    }

    /// TOR-04-alxx3vv / TOR-04-J9U9MFT / TOR-04-TOXhzlQ / TOR-04-PAzJ5Rl / TOR-04-vLvHbD1: the
    /// status line (from the run's own status), the live residual plot, the Cl/Cd/Cm
    /// force-coefficient plot, and the run control — Stop while running, Resume once stopped,
    /// Run once a run has ended.
    pub fn render_populated_state(&mut self, ui: &mut egui::Ui) -> PopulatedAction {
        let mut action = PopulatedAction::default();

        if let Some(banner) = self.run_message.clone() {
            if ui
                .push_id("run_message", |ui| banner.ui(ui))
                .inner
                .clicked()
            {
                self.run_message = None;
            }
        }
        self.render_summary_strip(ui);
        if let Some(note) = self
            .session
            .as_ref()
            .and_then(|s| s.final_write_note.clone())
        {
            ui.colored_label(ui.visuals().warn_fg_color, note);
        }
        // Issue #101 review: a stopped process that could not be confirmed ended keeps Run and
        // Resume off in every state, with the reason; the way back is explicit.
        let unconfirmed = self.process_unconfirmed() && !self.is_running();
        ui.add_space(crate::theme::space::S);
        ui.horizontal(|ui| match self.run_status() {
            Some(RunStatus::Running) => {
                // Issue #101: Stop is not offered again while the solver is already stopping.
                let stop = kit::skippable_button(
                    ui,
                    ButtonKind::Secondary,
                    STOP_BUTTON,
                    !self.is_stopping(),
                );
                if stop.clicked() {
                    action.stop_clicked = true;
                }
                // Issue #101 review: a stop can take up to 40 s; it can be cut short.
                if self.can_kill_now() {
                    let kill_now = kit::destructive_button(ui, KILL_NOW_BUTTON);
                    // #169 review (#177 rule): Stop disables itself once pressed; a keyboard
                    // user's focus moves on to Kill now instead of being lost.
                    crate::widgets::skippable::hand_focus_to(&stop, &kill_now);
                    if kill_now.clicked() {
                        action.kill_now_clicked = true;
                    }
                }
            }
            Some(RunStatus::Stopped) => {
                if kit::skippable_button(ui, ButtonKind::Primary, RESUME_BUTTON, !unconfirmed)
                    .clicked()
                {
                    action.run_clicked = true;
                }
            }
            _ => {
                if kit::skippable_button(ui, ButtonKind::Primary, RUN_BUTTON, !unconfirmed)
                    .clicked()
                {
                    action.run_clicked = true;
                }
            }
        });
        ui.add_space(crate::theme::space::M);

        self.update_plot_series();
        let visuals = ui.visuals().clone();

        // Residuals span decades, so they are plotted on a log10 axis (ticks read 1e-3 ...).
        kit::field_tag(ui, "Residuals · log scale");
        residual_plot(ui, "residual_plot", 220.0, self.residual_series.drawn());
        ui.add_space(crate::theme::space::M);

        kit::field_tag(ui, "Force coefficients");
        if self.force_coeff_samples().is_empty() {
            // No plot (and no crosshair over an empty axis) until there is data to read.
            let tk = crate::theme::tokens_for(ui.visuals());
            egui::Frame::none()
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    crate::theme::color32(tk.hairline),
                ))
                .rounding(egui::Rounding::same(crate::theme::radius::LG))
                .inner_margin(egui::Margin::symmetric(
                    crate::theme::space::M,
                    crate::theme::space::XL,
                ))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(FORCE_COEFFS_EMPTY_TEXT)
                                .color(crate::theme::color32(tk.mid)),
                        );
                    });
                });
        } else {
            egui_plot::Plot::new("force_coeffs_plot")
                .height(220.0)
                .x_axis_label("Iteration")
                .allow_scroll(false)
                .label_formatter(|name, point| {
                    if name.is_empty() {
                        String::new()
                    } else {
                        format!("{name}\niteration {:.0}\n{:.4}", point.x, point.y)
                    }
                })
                .legend(egui_plot::Legend::default().position(egui_plot::Corner::RightTop))
                .show(ui, |plot_ui| {
                    for (i, (label, points)) in self.force_series.drawn().into_iter().enumerate() {
                        plot_ui.line(series_line(&visuals, i, label, points));
                    }
                });
        }
        ui.add_space(crate::theme::space::S);

        action
    }

    /// The summary strip above the plots: the status chip and status line, then the run's key
    /// figures (the iteration in amber: the screen's one key number), and progress towards the
    /// case's end time.
    fn render_summary_strip(&mut self, ui: &mut egui::Ui) {
        let tk = crate::theme::tokens_for(ui.visuals());
        let iteration = self.samples().last().map(|s| s.iteration);
        let end_time = self.end_time();
        let status = self.run_status();
        let (chip_status, chip_text) = match status {
            Some(RunStatus::Running) if self.is_stopping() => (Status::Warn, "Stopping"),
            Some(RunStatus::Running) => (Status::Info, "Running"),
            Some(RunStatus::Converged) => (Status::Ok, "Converged"),
            Some(RunStatus::Finished) => (Status::Warn, "Not converged"),
            Some(RunStatus::Stopped) => (Status::Warn, "Stopped"),
            Some(RunStatus::Failed) => (Status::Error, "Failed"),
            None => (Status::Info, "Idle"),
        };
        let latest_residual = self.samples().last().and_then(|s| {
            s.fields
                .values()
                .copied()
                .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))))
        });
        let elapsed = match (status, self.run_started_at) {
            (Some(RunStatus::Running), Some(started)) => {
                let secs = started.elapsed().as_secs();
                Some(format!("{}:{:02}", secs / 60, secs % 60))
            }
            _ => None,
        };
        egui::Frame::none()
            .stroke(egui::Stroke::new(
                1.0_f32,
                crate::theme::color32(tk.hairline),
            ))
            .rounding(egui::Rounding::same(crate::theme::radius::LG))
            .inner_margin(egui::Margin::same(crate::theme::space::M))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    kit::status_chip(ui, chip_status, chip_text);
                    ui.label(self.status_text());
                    // Issue #84 / UX Baseline "Progress feedback": a decompose or reconstruct
                    // stage shows a progress indicator; Stop (below) cancels it.
                    if self.stage_text().is_some() || self.is_stopping() {
                        kit::spinner(ui, 16.0);
                    }
                });
                ui.add_space(crate::theme::space::S);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = crate::theme::space::XL;
                    kit::stat(
                        ui,
                        "Iteration",
                        &iteration.map_or("—".to_string(), |i| i.to_string()),
                        true,
                    );
                    kit::stat(
                        ui,
                        "End time",
                        &end_time.map_or("—".to_string(), |t| format!("{t}")),
                        false,
                    );
                    kit::stat(
                        ui,
                        "Max residual",
                        &latest_residual.map_or("—".to_string(), |r| format!("{r:.2e}")),
                        false,
                    );
                    // A steady solver (simpleFoam) has no time step, so no Courant number.
                    kit::stat(ui, "Courant", "— (steady)", false);
                    if let Some(elapsed) = &elapsed {
                        kit::stat(ui, "Elapsed", elapsed, false);
                    }
                });
                if let (Some(i), Some(end)) = (iteration, end_time) {
                    if end > 0.0 {
                        ui.add_space(crate::theme::space::S);
                        let fraction = (i as f64 / end).clamp(0.0, 1.0) as f32;
                        let label = format!("Iteration {i} of {end}");
                        ui.horizontal(|ui| {
                            kit::progress_bar(ui, Some(fraction), &label);
                            caption(ui, format!("{:.0}% of the end time", fraction * 100.0));
                        });
                    }
                }
            });
    }

    /// The case's `endTime` (system/controlDict), read once per case folder.
    fn end_time(&mut self) -> Option<f64> {
        if self.end_time_cache.as_ref().map(|(dir, _)| dir) != Some(&self.case_dir) {
            let value = std::fs::read_to_string(self.case_dir.join("system").join("controlDict"))
                .ok()
                .and_then(|text| parse_end_time(&text));
            self.end_time_cache = Some((self.case_dir.clone(), value));
        }
        self.end_time_cache.as_ref().and_then(|(_, v)| *v)
    }

    /// TOR-04-5XAwmFI / TOR-08-HqCeiax: the Run History table, shown on every state but
    /// Loading. Each row shows when the run started, its status, and its source (Interactive
    /// or Headless — a headless row's sweep script is its tooltip); clicking the row's id opens
    /// its solver log. Each row has "Lock"/"Unlock", "Re-run" and "Delete" controls; a locked
    /// run's Re-run and Delete are refused with the reason "this run is locked", and an
    /// unlocked run's Delete asks for confirmation first (`render_delete_confirm`).
    pub fn render_run_history(&mut self, ui: &mut egui::Ui) -> HistoryAction {
        let mut action = HistoryAction::default();
        ui.add_space(crate::theme::space::S);
        kit::hairline(ui);
        ui.add_space(crate::theme::space::S);
        kit::field_tag(ui, "Past runs");
        ui.label(crate::theme::font::semibold(ui.ctx(), "Run History"));
        ui.add_space(crate::theme::space::XXS);
        if let Some(banner) = self.history_message.clone() {
            if let Some(refused) = &self.history_refused_action {
                ui.colored_label(ui.visuals().error_fg_color, refused);
            }
            if ui
                .push_id("history_message", |ui| banner.ui(ui))
                .inner
                .clicked()
            {
                self.history_message = None;
                self.history_refused_action = None;
            }
        }
        if self.history.records.is_empty() {
            caption(ui, "No runs recorded yet.");
            return action;
        }
        let mut clicked: Option<(usize, RowControl)> = None;
        let tk = crate::theme::tokens_for(ui.visuals());
        egui::Grid::new("run_history_table")
            .striped(false)
            .spacing([crate::theme::space::L, crate::theme::space::XXS])
            .show(ui, |ui| {
                for heading in ["Run ID", "Started", "Status", "Source"] {
                    ui.label(crate::theme::font::label_tag(
                        heading,
                        crate::theme::color32(tk.mid),
                    ));
                }
                ui.label("");
                ui.end_row();
                for (i, record) in self.history.records.iter().enumerate() {
                    if crate::widgets::selectable::selectable_label(
                        ui,
                        false,
                        crate::theme::font::mono(record.id.as_str()),
                    )
                    .on_hover_text("Open this run's solver log")
                    .clicked()
                    {
                        clicked = Some((i, RowControl::OpenLog));
                    }
                    ui.label(
                        crate::theme::font::mono(record.started_at.as_str())
                            .color(crate::theme::color32(tk.mid)),
                    );
                    let status = match record.status {
                        RunStatusRecord::Running => Status::Info,
                        RunStatusRecord::Converged => Status::Ok,
                        RunStatusRecord::Finished | RunStatusRecord::Stopped => Status::Warn,
                        RunStatusRecord::Failed => Status::Error,
                    };
                    kit::status_chip(ui, status, record.status.label());
                    match &record.source {
                        RunSource::Interactive => {
                            ui.label("Interactive");
                        }
                        RunSource::Headless(script) => {
                            ui.label("Headless")
                                .on_hover_text(format!("Sweep: {script}"));
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = crate::theme::space::XXS;
                        let lock_label = if record.locked { "Unlock" } else { "Lock" };
                        let lock_icon = if record.locked {
                            None
                        } else {
                            Some(crate::icons::Icon::Lock)
                        };
                        if ui
                            .push_id(("run_lock", i), |ui| {
                                kit::button(ui, ButtonKind::Tertiary, lock_icon, lock_label, true)
                            })
                            .inner
                            .clicked()
                        {
                            clicked = Some((i, RowControl::ToggleLock));
                        }
                        if ui
                            .push_id(("run_rerun", i), |ui| kit::tertiary_button(ui, "Re-run"))
                            .inner
                            .clicked()
                        {
                            clicked = Some((i, RowControl::Rerun));
                        }
                        if ui
                            .push_id(("run_delete", i), |ui| kit::tertiary_button(ui, "Delete"))
                            .inner
                            .clicked()
                        {
                            clicked = Some((i, RowControl::Delete));
                        }
                    });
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

    /// Shows a Run History problem (problem + next action) above the table.
    pub fn show_history_problem(&mut self, banner: ErrorBanner) {
        self.history_refused_action = None;
        self.history_message = Some(banner);
    }

    /// Persists the Run History, showing a banner (problem + next action) if it can't be. Runs
    /// a headless sweep appended to the same file since it was last read are merged back in
    /// first, so saving never drops them.
    fn save_history(&mut self) {
        if let Ok(on_disk) = RunHistory::load(&self.history_path) {
            for record in on_disk.records {
                let known = self.history.records.iter().any(|r| r.id == record.id);
                if !known && !self.deleted_ids.contains(&record.id) {
                    self.history.records.push(record);
                }
            }
        }
        if let Err(e) = self.history.save(&self.history_path) {
            tracing::error!("run history: could not be saved: {e}");
            self.show_history_problem(ErrorBanner::new(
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
        self.deleted_ids.clear();
        match RunHistory::load(&self.history_path) {
            Ok(history) => {
                self.history = history;
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("the run history could not be read ({e})")),
        }
    }

    /// TOR-04-5XAwmFI: re-reads the Run History file when the screen is opened, so runs a
    /// headless sweep recorded since are listed. Skipped while a run is in flight (its record
    /// is being updated in memory).
    pub fn reload_history(&mut self) -> Result<(), String> {
        if self.is_running() {
            return Ok(());
        }
        let deleted = std::mem::take(&mut self.deleted_ids);
        let result = self.load_history(self.history_path.clone());
        self.history.records.retain(|r| !deleted.contains(&r.id));
        self.deleted_ids = deleted;
        result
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
            ui.add_space(crate::theme::space::M);
            ui.horizontal(|ui| {
                // The safe option first, and the default (it takes the initial focus).
                cancel = Some(kit::secondary_button(ui, "Cancel"));
                delete = Some(kit::destructive_button(ui, "Delete run"));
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
                Ok(()) => {
                    self.deleted_ids.insert(id);
                    self.save_history();
                }
                Err(reason) => self.refuse("Delete", &id, reason),
            }
        }
    }
}

/// A caption: small text in the muted colour.
fn caption(ui: &mut egui::Ui, text: impl Into<String>) {
    let mid = crate::theme::color32(crate::theme::tokens_for(ui.visuals()).mid);
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .size(crate::theme::type_scale::CAPTION)
                .color(mid),
        )
        .wrap(),
    );
}

/// The residual plot: one line per field on a log10 axis (ticks read 1e-3 …), in the theme's
/// series colours. S-04's plot and the detachable Residuals tool both draw through this, so a
/// plot looks the same docked, detached or on another monitor. `residuals` are the drawn
/// (decimated) series, `(field, [iteration, residual])`.
pub fn residual_plot(
    ui: &mut egui::Ui,
    id_source: &str,
    height: f32,
    residuals: Vec<(&str, Vec<[f64; 2]>)>,
) -> egui::Response {
    let visuals = ui.visuals().clone();
    let has_residuals = residuals.iter().any(|(_, p)| !p.is_empty());
    egui_plot::Plot::new(id_source)
        .height(height)
        .x_axis_label("Iteration")
        .allow_scroll(false)
        .show_x(has_residuals)
        .show_y(has_residuals)
        .y_axis_formatter(|mark, _range| format!("1e{}", mark.value.round() as i64))
        .y_grid_spacer(egui_plot::uniform_grid_spacer(|_| [1.0, 1.0, 1.0]))
        .label_formatter(|name, point| {
            if name.is_empty() {
                String::new()
            } else {
                format!(
                    "{name}\niteration {:.0}\n{:.3e}",
                    point.x,
                    10f64.powf(point.y)
                )
            }
        })
        .legend(egui_plot::Legend::default().position(egui_plot::Corner::RightTop))
        .show(ui, |plot_ui| {
            for (i, (field, points)) in residuals.into_iter().enumerate() {
                let logged: Vec<[f64; 2]> = points
                    .into_iter()
                    .filter(|[_, y]| *y > 0.0)
                    .map(|[x, y]| [x, y.log10()])
                    .collect();
                plot_ui.line(series_line(&visuals, i, field, logged));
            }
        })
        .response
}

/// Plot series `i` in the brand categorical order; past the fifth colour the order repeats
/// dashed, so no two series look the same.
fn series_line(
    visuals: &egui::Visuals,
    i: usize,
    name: &str,
    points: Vec<[f64; 2]>,
) -> egui_plot::Line {
    let line = egui_plot::Line::new(egui_plot::PlotPoints::from(points))
        .name(name)
        .color(crate::theme::series_color(visuals, i))
        .width(1.5_f32);
    if i >= crate::theme::SERIES_DARK.len() {
        line.style(egui_plot::LineStyle::dashed_dense())
    } else {
        line
    }
}

/// The `endTime` entry of a controlDict, if it is a plain number.
fn parse_end_time(control_dict: &str) -> Option<f64> {
    control_dict.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("endTime")?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        rest.trim().trim_end_matches(';').trim().parse::<f64>().ok()
    })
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

    /// The bridge wrapper's own exits — no OpenFOAM environment (120), program missing from it
    /// (121) — become named failures through a real `RunSession`, naming the chosen
    /// installation and pointing at Settings > OpenFOAM (Epic 5VCJdAl). A 127 from the program
    /// itself stays its exit code.
    #[test]
    fn test_wrapper_exit_codes_name_missing_openfoam_and_127_stays_an_exit_code() {
        let failure_for = |code: i32| {
            let dir = std::env::temp_dir().join(format!(
                "stokesfoam-wrapper-exit-{code}-{}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let backend = StubBackend::new().with_exit_code(code);
            let mut session = run_control::session::RunSession::start(
                &test_install(),
                &dir,
                Box::new(backend),
                1,
            )
            .unwrap();
            let event = loop {
                match session.poll() {
                    run_control::session::RunEvent::Failed(f) => break f,
                    run_control::session::RunEvent::Progress
                    | run_control::session::RunEvent::NoChange => continue,
                    other => panic!("exit {code}: unexpected {other:?}"),
                }
            };
            let _ = std::fs::remove_dir_all(&dir);
            event
        };

        let not_installed = failure_for(wsl2_bridge::OPENFOAM_ENV_MISSING_EXIT_CODE);
        assert_eq!(
            not_installed,
            RunFailure::OpenFoamNotInstalled {
                distribution: "Ubuntu".to_string(),
                bashrc: "/usr/lib/openfoam/openfoam2406/etc/bashrc".to_string(),
            }
        );
        let banner = failure_banner(&not_installed).display_text();
        assert_eq!(
            banner,
            "Could not start the solver: the chosen OpenFOAM installation is missing from WSL2 \
             distribution 'Ubuntu' (no /usr/lib/openfoam/openfoam2406/etc/bashrc). Open \
             Settings > OpenFOAM to choose another installation, then click Retry."
        );
        let headless = not_installed.to_string();
        assert!(
            headless.contains("missing from WSL2 distribution 'Ubuntu'"),
            "{headless}"
        );
        assert!(!headless.contains("v2406 in"), "{headless}");

        let missing = failure_for(wsl2_bridge::OPENFOAM_PROGRAM_MISSING_EXIT_CODE);
        assert_eq!(
            missing,
            RunFailure::OpenFoamProgramMissing {
                distribution: "Ubuntu".to_string(),
                program: "simpleFoam".to_string()
            }
        );
        let banner = failure_banner(&missing).display_text();
        assert!(banner.contains("simpleFoam was not found in the OpenFOAM installation"));
        assert!(
            banner.contains("Reinstall that OpenFOAM installation in full"),
            "{banner}"
        );

        // 127 is the program's (or bash's) own — never guessed to mean "OpenFOAM missing".
        let own = failure_for(127);
        assert_eq!(
            own,
            RunFailure::ProgramExited {
                program: "simpleFoam".to_string(),
                code: 127
            }
        );
        assert_eq!(own.to_string(), "simpleFoam exited with code 127");
        assert!(failure_banner(&own)
            .display_text()
            .contains("exited with code 127"));

        // TOR-04-WPrADCJ: the two installation failures name the screen that fixes them; the
        // program's own exit does not.
        assert!(failure_banner(&not_installed).names_openfoam_settings());
        assert!(failure_banner(&missing).names_openfoam_settings());
        assert!(!failure_banner(&own).names_openfoam_settings());
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(|l| l.to_string()).collect()
    }

    fn test_install() -> OpenFoamInstallation {
        crate::screens::mesh_workspace::tests::test_install()
    }

    fn unique_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-run-monitoring-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// A distribution that cannot be reached when the run *starts* is named as a start failure
    /// (problem + next action, with Retry) — the mid-run "became unreachable" text of
    /// TOR-04-g5MAzhl is for a run that was already going (see the app-level test).
    #[test]
    fn test_unreachable_backend_at_start_shows_named_error_with_retry() {
        let mut screen = RunMonitoring::default();
        let dir = unique_dir("unreachable");
        let history_path = dir.join("test.runs.json");
        screen.begin_run(
            &dir,
            history_path,
            "2026-11-17T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(StubBackend::forced_unreachable("Ubuntu")),
        );

        assert_eq!(screen.state, ScreenState::Error);
        let banner = screen.error.expect("error banner should be set");
        assert_eq!(
            banner.display_text(),
            "Could not start the solver: WSL2 distribution 'Ubuntu' was not found. Open \
             Settings > OpenFOAM to choose a distribution, then click Retry."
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
            cores: CoreCountField::fixed(1),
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
            &test_install(),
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

    /// #169 review (WCAG 2.4.3, the #177 rule): Stop pressed from the keyboard disables itself;
    /// focus moves on to "Kill now" instead of being dropped (which would send the next Tab back
    /// to the menu bar).
    #[test]
    fn test_issue_101_stop_pressed_by_keyboard_hands_focus_to_kill_now() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
            ..RunMonitoring::default()
        };
        let dir = unique_dir("stop-focus");
        std::fs::create_dir_all(&dir).unwrap();
        let backend = StubBackend::new()
            .with_delay_polls(1_000_000)
            .with_ignores_cancel();
        screen.begin_run(
            &dir,
            dir.join("test.runs.json"),
            "2026-11-23T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(backend),
        );
        let ctx = egui::Context::default();
        let key = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let frame = |screen: &mut RunMonitoring, events: Vec<egui::Event>| {
            let raw = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut action = None;
            let output = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = Some(screen.render_populated_state(ui));
                });
            });
            (output, action.unwrap())
        };
        let gained = |output: &egui::FullOutput, label: &str| {
            output.platform_output.events.iter().any(|e| {
                matches!(e, egui::output::OutputEvent::FocusGained(info)
                    if info.label.as_deref() == Some(label))
            })
        };
        frame(&mut screen, vec![]);
        // Tab until Stop has focus.
        let mut stop_id = None;
        let mut on_stop = false;
        for _ in 0..40 {
            let (output, _) = frame(&mut screen, vec![key(egui::Key::Tab)]);
            if gained(&output, STOP_BUTTON) {
                stop_id = ctx.memory(|m| m.focused());
                on_stop = true;
                break;
            }
        }
        assert!(on_stop, "Stop is reachable by Tab");
        let (_, action) = frame(&mut screen, vec![key(egui::Key::Enter)]);
        assert!(action.stop_clicked, "Enter pressed Stop");
        screen.stop();
        for _ in 0..3 {
            frame(&mut screen, vec![]);
        }
        let now = ctx.memory(|m| m.focused());
        assert!(
            now.is_some(),
            "focus is not dropped when Stop disables itself"
        );
        assert_ne!(now, stop_id, "focus moved off the disabled Stop");
        // The focused control is Kill now: Enter on it asks to kill.
        let (_, action) = frame(&mut screen, vec![key(egui::Key::Enter)]);
        assert!(action.kill_now_clicked, "focus landed on Kill now");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #101 review (BAS-08): while the solver is stopping, "Kill now" is on offer; using
    /// it ends the solver at once (without waiting for the stop timeout) and the screen goes
    /// Stopped. It is not on offer before Stop, or after it has been used.
    #[test]
    fn test_issue_101_kill_now_is_offered_while_stopping_and_ends_the_solver() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
            ..RunMonitoring::default()
        };
        let dir = unique_dir("kill-now");
        std::fs::create_dir_all(&dir).unwrap();
        let backend = StubBackend::new()
            .with_delay_polls(1_000_000)
            .with_ignores_cancel();
        screen.begin_run(
            &dir,
            dir.join("test.runs.json"),
            "2026-11-23T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(backend),
        );
        assert!(!screen.can_kill_now(), "not before Stop");
        screen.stop();
        assert!(screen.can_kill_now());
        // The control is drawn while it is on offer.
        let ctx = egui::Context::default();
        let mut texts = Vec::new();
        for _ in 0..2 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    screen.render_populated_state(ui);
                });
            });
            texts = output
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect();
        }
        assert!(
            texts.iter().any(|t| t == KILL_NOW_BUTTON),
            "drawn while stopping"
        );
        screen.poll();
        assert!(
            screen.is_stopping(),
            "a solver that ignores Stop is still running"
        );
        screen.kill_now();
        assert!(!screen.can_kill_now(), "offered once");
        let mut polls = 0;
        while screen.run_status() == Some(RunStatus::Running) {
            screen.poll();
            std::thread::sleep(std::time::Duration::from_millis(1));
            polls += 1;
            assert!(polls < 2000, "Kill now did not end the run");
        }
        assert_eq!(screen.run_status(), Some(RunStatus::Stopped));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #101 review: a stopped solver that could not be confirmed ended keeps Resume off and
    /// says why; "Solver is gone" is the way back.
    #[test]
    fn test_issue_101_an_unconfirmed_solver_keeps_resume_off_until_acknowledged() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
            ..RunMonitoring::default()
        };
        let dir = unique_dir("unconfirmed");
        std::fs::create_dir_all(&dir).unwrap();
        let backend = StubBackend::new()
            .with_delay_polls(1_000_000)
            .with_force_stop_error();
        screen.begin_run(
            &dir,
            dir.join("test.runs.json"),
            "2026-11-23T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(backend),
        );
        if let Some(s) = screen.session.as_mut() {
            s.force_stop_grace = std::time::Duration::from_millis(20);
        }
        screen.stop();
        screen.kill_now();
        let mut polls = 0;
        while screen.is_running() {
            screen.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
            polls += 1;
            assert!(polls < 2000);
        }
        assert!(screen.process_unconfirmed());
        assert!(
            wsl2_bridge::unconfirmed_refusal(&dir).is_some(),
            "marked on disk"
        );
        wsl2_bridge::clear_unconfirmed(&dir).unwrap();
        screen.acknowledge_process_gone();
        assert!(!screen.process_unconfirmed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #101 review: the reason and the way back are shown in every state that offers Run —
    /// here a finished run (the `Run` arm), not only a stopped one (`Resume`).
    #[test]
    fn test_issue_101_the_unconfirmed_reason_is_shown_for_a_finished_run_too() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
            ..RunMonitoring::default()
        };
        let dir = unique_dir("unconfirmed-finished");
        std::fs::create_dir_all(&dir).unwrap();
        screen.begin_run(
            &dir,
            dir.join("test.runs.json"),
            "2026-11-23T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(StubBackend::new().with_exit_code(0)),
        );
        let mut polls = 0;
        while screen.is_running() {
            screen.poll();
            polls += 1;
            assert!(polls < 200);
        }
        assert_ne!(screen.run_status(), Some(RunStatus::Stopped));
        // The in-memory flag alone gates nothing; the marker on disk does.
        screen.session.as_mut().unwrap().process_unconfirmed = true;
        assert!(!screen.process_unconfirmed());
        wsl2_bridge::mark_unconfirmed(&dir).unwrap();
        assert!(screen.process_unconfirmed());
        // A finished run is the `Run` arm: Run is disabled there too, with no way to click it.
        let ctx = egui::Context::default();
        let mut run_clicked = false;
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    run_clicked |= screen.render_populated_state(ui).run_clicked;
                });
            });
        }
        assert!(!run_clicked);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #101 review: the unconfirmed state comes from the marker on disk — a fresh screen
    /// with no session (a restart, a reopened project, a mark the mesher set) still has Run off,
    /// and clearing the marker is what turns it back on.
    /// Issue #101 review: a marker deleted by hand (the command-line way back) turns Run back on
    /// even though the session still remembers the stop, and a mark that could not be written
    /// is gated in memory with its own acknowledgement.
    #[test]
    fn test_issue_101_the_marker_is_the_only_gate_and_a_failed_mark_is_held_in_memory() {
        let dir = unique_dir("marker-gate");
        std::fs::create_dir_all(&dir).unwrap();
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
            ..RunMonitoring::default()
        };
        screen.begin_run(
            &dir,
            dir.join("test.runs.json"),
            "2026-11-23T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(StubBackend::new().with_exit_code(0)),
        );
        let session = screen.session.as_mut().unwrap();
        session.process_unconfirmed = true;
        assert!(!screen.process_unconfirmed(), "flag only: Run stays on");
        wsl2_bridge::mark_unconfirmed(&dir).unwrap();
        assert!(screen.process_unconfirmed());
        std::fs::remove_file(dir.join(wsl2_bridge::UNCONFIRMED_MARKER)).unwrap();
        assert!(
            !screen.process_unconfirmed(),
            "deleted by hand: Run is back"
        );
        screen.session.as_mut().unwrap().mark_failed = true;
        assert!(
            screen.process_unconfirmed(),
            "could not be marked: held in memory"
        );
        screen.acknowledge_process_gone();
        assert!(!screen.process_unconfirmed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_issue_101_a_marker_on_disk_keeps_run_off_for_a_fresh_screen() {
        let dir = unique_dir("marker-fresh");
        std::fs::create_dir_all(&dir).unwrap();
        let screen = RunMonitoring {
            case_dir: dir.clone(),
            ..RunMonitoring::default()
        };
        assert!(!screen.process_unconfirmed());
        wsl2_bridge::mark_unconfirmed(&dir).unwrap();
        assert!(screen.process_unconfirmed(), "no session needed");
        wsl2_bridge::clear_unconfirmed(&dir).unwrap();
        assert!(!screen.process_unconfirmed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-J9U9MFT: stopping marks the run Stopped and never deletes the case directory's
    /// contents.
    #[test]
    fn test_stop_marks_run_stopped_and_preserves_case_directory() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
            ..RunMonitoring::default()
        };
        let dir = unique_dir("stop");
        std::fs::create_dir_all(dir.join("500")).unwrap();
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/controlDict"), "startFrom startTime;\n").unwrap();
        std::fs::write(dir.join("500/U"), b"time directory data").unwrap();
        let history_path = dir.join("test.runs.json");

        let backend = StubBackend::new().with_delay_polls(1_000_000);
        screen.begin_run(
            &dir,
            history_path,
            "2026-11-17T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(backend),
        );
        assert_eq!(screen.state, ScreenState::Loading);

        screen.stop();
        // Issue #101: Stopping until the solver has ended, then Stopped.
        assert_eq!(screen.status_text(), "Status: Stopping the solver…");
        assert!(screen.is_running() && screen.is_stopping());
        screen.poll();
        assert_eq!(screen.history.records[0].status, RunStatusRecord::Stopped);
        assert_eq!(screen.state, ScreenState::Populated);
        assert!(screen.run_message.is_none());
        assert!(dir.join("500/U").exists());
        assert_eq!(screen.status_text(), "Status: Stopped (resumable)");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// UX Baseline "Forms": Apply with an invalid window names the problem next to the Window
    /// field (not the Tolerance one) and moves focus there.
    #[test]
    fn test_invalid_convergence_window_is_shown_next_to_its_field_with_focus() {
        let mut screen = RunMonitoring {
            convergence_enabled: true,
            convergence_window: "ten".to_string(),
            ..RunMonitoring::default()
        };
        screen.submit_convergence_criterion();
        assert_eq!(
            screen.convergence_error,
            Some((
                ConvergenceField::Window,
                "Enter a valid iteration window (a whole number such as 100).".to_string()
            ))
        );

        let ctx = egui::Context::default();
        let mut painted = Vec::new();
        for _ in 0..2 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    screen.render_run_settings(ui);
                });
            });
            painted = output
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.pos.y)),
                    _ => None,
                })
                .collect();
        }
        let y_of = |text: &str| {
            painted
                .iter()
                .find(|(t, _)| t == text)
                .unwrap_or_else(|| panic!("{text:?} not painted: {painted:?}"))
                .1
        };
        let error_y = y_of("Enter a valid iteration window (a whole number such as 100).");
        assert!(
            (error_y - y_of("Window (iterations)")).abs() < 4.0,
            "beside its field"
        );
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(convergence_field_id(ConvergenceField::Window))
        );

        // Fixed and applied again: the error is gone and the criterion is set.
        screen.convergence_window = "100".to_string();
        screen.submit_convergence_criterion();
        assert!(screen.convergence_error.is_none());
        assert_eq!(screen.convergence_criterion.map(|c| c.window), Some(100));
    }

    /// TOR-04-RGQuJRC: the literal example the TOR names — on a machine the test tells it has 8
    /// physical cores, the core-count field defaults to 7.
    #[test]
    fn test_default_core_count_field_is_physical_cores_minus_one() {
        let screen = RunMonitoring {
            cores: CoreCountField::from_detection(Ok(8)),
            ..RunMonitoring::default()
        };
        assert_eq!(screen.cores.value, Some(7));
        assert_eq!(screen.cores.text, "7");
    }

    /// TOR-04-RGQuJRC: no detected core count means no run — refused with the fix named, and no
    /// solver process is started.
    #[test]
    fn test_run_refused_without_core_count() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::from_detection(Err("test".to_string())),
            ..RunMonitoring::default()
        };
        let dir = unique_dir("no-cores");
        std::fs::create_dir_all(&dir).unwrap();
        let backend = StubBackend::new();
        let started = backend.observations();
        screen.begin_run(
            &dir,
            dir.join("h.runs.json"),
            "t".to_string(),
            &test_install(),
            || Box::new(backend),
        );
        assert_eq!(screen.state, ScreenState::Error);
        assert!(screen
            .error
            .unwrap()
            .display_text()
            .contains("Enter a core count"));
        assert!(started.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-RGQuJRC: a core count above 1 decomposes the case before the solver starts, and
    /// the final time directory is reconstructed at the case root once the run ends.
    #[test]
    fn test_begin_run_with_core_count_decomposes_and_reconstructs() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(4),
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
            &test_install(),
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

    /// Issue #84 / UX Baseline "Progress feedback": a parallel run names its decompose and
    /// reconstruct stages in the status line (not a bare "Running"), and Stop cancels the run
    /// while it reconstructs.
    #[test]
    fn test_parallel_run_names_its_reconstruct_stage_and_stop_cancels_it() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(2),
            ..RunMonitoring::default()
        };
        let dir = unique_dir("reconstruct-stage");
        std::fs::create_dir_all(&dir).unwrap();
        let backend = StubBackend::new()
            .with_delay_polls(3)
            .with_simulated_decomposition(2, "1000");
        screen.begin_run(
            &dir,
            dir.join("test.runs.json"),
            "2026-11-22T09:14:00Z".to_string(),
            &test_install(),
            || Box::new(backend),
        );
        assert_eq!(screen.status_text(), "Status: Decomposing the case…");
        let mut polls = 0;
        while screen.stage_text() != Some("Reconstructing the final time") {
            screen.poll();
            polls += 1;
            assert!(polls < 50, "never reached the reconstruct stage");
        }
        assert_eq!(
            screen.status_text(),
            "Status: Reconstructing the final time…"
        );
        assert!(screen.is_running());
        screen.stop();
        assert_eq!(screen.status_text(), "Status: Stopping the solver…");
        screen.poll();
        assert_eq!(screen.run_status(), Some(RunStatus::Stopped));
        assert_eq!(screen.stage_text(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-vLvHbD1: a Cd convergence criterion of 0.1% over 100 iterations marks the run
    /// "Converged — Cd" and stops the backend.
    #[test]
    fn test_monitored_convergence_marks_converged_with_criterion_name() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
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
            &test_install(),
            || Box::new(backend),
        );

        // No controlDict, so no final write can be requested: the solver is stopped instead
        // (issue #101: Converged once it has ended).
        let mut event = screen.poll();
        for _ in 0..3 {
            if event == RunMonitoringEvent::Converged {
                break;
            }
            event = screen.poll();
        }
        assert_eq!(event, RunMonitoringEvent::Converged);
        assert_eq!(screen.converged_criterion_name(), Some("Cd".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-PAzJ5Rl: the last plotted Cl/Cd/Cm values equal the last row of the forceCoeffs
    /// output file once the run ends.
    #[test]
    fn test_force_coeffs_last_sample_matches_last_file_row_at_run_end() {
        let mut screen = RunMonitoring {
            cores: CoreCountField::fixed(1),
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
            &test_install(),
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

/// Issue #98: only an installation refusal is cleared; a solver failure stays on screen.
#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn test_issue_98_run_refusal_clears_but_a_solver_failure_stays() {
        let mut screen = RunMonitoring::default();
        screen.show_refusal(ErrorBanner::open_settings(
            "No OpenFOAM installation was found in WSL2.",
            "Open Settings > OpenFOAM to add one.",
        ));
        assert!(screen.clear_refusal());
        assert_eq!(screen.state, ScreenState::Empty);
        assert!(screen.error.is_none());

        let crash = ErrorBanner::solver_crashed("simpleFoam", 1);
        screen.error = Some(crash.clone());
        screen.state = ScreenState::Error;
        assert!(!screen.clear_refusal());
        assert_eq!(screen.state, ScreenState::Error);
        assert_eq!(screen.error, Some(crash));
    }
}
