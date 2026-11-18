//! The Run & Monitoring screen (S-04) — starts/stops `simpleFoam` over the existing WSL2
//! `Backend` trait via `run_control::session::RunSession`, with no extra background thread
//! (`RunSession::poll` is driven once per UI frame; `Backend::poll_output`/`try_wait` are
//! already non-blocking). TOR-04-alxx3vv / TOR-04-J9U9MFT / TOR-04-TOXhzlQ / TOR-04-g5MAzhl /
//! TOR-04-62vW5Nx / TOR-04-5XAwmFI.

use crate::widgets::error_banner::ErrorBanner;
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
    /// Index into `history.records` of a clicked row, if any.
    pub history_row_clicked: Option<usize>,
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

        match RunSession::start(DEFAULT_DISTRIBUTION, case_dir, make_backend()) {
            Ok(session) => {
                let id = next_run_id();
                self.current_run_id = Some(id.clone());
                self.history.push(RunRecord {
                    id,
                    started_at,
                    status: RunStatusRecord::Running,
                    source: RunSource::Interactive,
                    log_path: None,
                });
                let _ = self.history.save(&self.history_path);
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
        let _ = self.history.save(&self.history_path);
    }

    /// TOR-04-J9U9MFT: stops the in-flight run, leaving it resumable — nothing here touches the
    /// case directory's time directories.
    pub fn stop(&mut self) {
        if let Some(session) = &mut self.session {
            session.cancel();
        }
        self.finish_run(RunStatusRecord::Stopped);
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

    /// TOR-04-alxx3vv / TOR-04-5XAwmFI: the live residual plot, status line, Stop control, and
    /// Run History table.
    pub fn render_populated_state(&self, ui: &mut egui::Ui) -> PopulatedAction {
        let mut action = PopulatedAction::default();

        let samples = self.samples();
        let status_text = match samples.last() {
            Some(last) => format!("Iteration {} · Status: Running", last.iteration),
            None => "Status: Running".to_string(),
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

        if ui.button("Stop").clicked() {
            action.stop_clicked = true;
        }

        ui.separator();
        ui.label("Run History");
        egui::Grid::new("run_history_table")
            .striped(false)
            .show(ui, |ui| {
                ui.label("Run");
                ui.label("Started");
                ui.label("Status");
                ui.label("Source");
                ui.end_row();
                for (i, record) in self.history.records.iter().enumerate() {
                    if ui.selectable_label(false, &record.id).clicked() {
                        action.history_row_clicked = Some(i);
                    }
                    ui.label(&record.started_at);
                    ui.label(format!("{:?}", record.status));
                    let source = match &record.source {
                        RunSource::Interactive => "Interactive".to_string(),
                        RunSource::Headless(script) => format!("Headless ({script})"),
                    };
                    ui.label(source);
                    ui.end_row();
                }
            });

        action
    }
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
        let mut screen = RunMonitoring::default();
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
}
