//! The Mesh Workspace (S-02) — runs `blockMesh` then `snappyHexMesh`, checks mesh quality, and
//! gates the Case Setup workflow-bar tab behind every check passing or a justified override
//! (Epic REIorbV). Mirrors `GeometryWorkspace`'s background-thread-plus-channel pattern for its
//! own Loading state.

use crate::widgets::error_banner::ErrorBanner;
use geometry::domain::{DomainBox, RefinementBox};
use geometry::mesh::TriangleMesh;
use geometry::patch::PatchSet;
use meshing::quality_parser::QualityCheck;
use meshing::runner::{run_mesh_sequence, MeshRunOutcome, MeshStage};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use wsl2_bridge::Backend;

/// Label of the Mesh Workspace's one action button on a failure banner.
pub const VIEW_LOG_LABEL: &str = "View log";

/// Hardcoded until a Settings > OpenFOAM distribution picker exists — the same gap the existing
/// "Simulate WSL2 error" debug button already has.
pub const DEFAULT_DISTRIBUTION: &str = "Ubuntu";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenState {
    Loading,
    Empty,
    Error,
    Populated,
}

pub struct MeshWorkspace {
    pub state: ScreenState,
    pub error: Option<ErrorBanner>,
    pub mesh_started_at: Option<std::time::Instant>,

    pending_mesh: Option<mpsc::Receiver<MeshRunOutcome>>,
    /// Checked by the background thread between polls, so Cancel stops the run promptly rather
    /// than just abandoning its channel (TOR-02-eWkXWt8).
    mesh_cancelled: Arc<AtomicBool>,

    /// The last completed run's outcome (its quality checks and log), once one has finished.
    pub last_outcome: Option<MeshRunOutcome>,
    /// TOR-02-Yo3vqyT: which Mesh Check row is selected, if any — drives the viewport's
    /// highlighted cells.
    pub highlighted_check: Option<usize>,

    /// TOR-02-hE7TqDN / TOR-02-U0wFzhR: true once a justified override has been recorded for
    /// the current run — a fresh `begin_mesh` call clears this, so an override never silently
    /// covers a later, different mesh.
    pub override_recorded: bool,
    pub override_dialog_open: bool,
    pub override_justification: String,
    /// `true` until the override dialog has requested its initial focus on "Cancel" (the safe
    /// default) for the frame it opened.
    pub override_needs_initial_focus: bool,
    /// Set after a submission `submit_override` rejected (an empty justification); shown next
    /// to the field until the dialog is closed or resubmitted (Forms TOR: the error stays next
    /// to the field that caused it, naming the fix).
    pub override_validation_error: Option<String>,

    pub case_dir: PathBuf,
}

impl Default for MeshWorkspace {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            error: None,
            mesh_started_at: None,
            pending_mesh: None,
            mesh_cancelled: Arc::new(AtomicBool::new(false)),
            last_outcome: None,
            highlighted_check: None,
            override_recorded: false,
            override_dialog_open: false,
            override_justification: String::new(),
            override_needs_initial_focus: true,
            override_validation_error: None,
            case_dir: std::env::temp_dir().join("stokesfoam-case"),
        }
    }
}

impl MeshWorkspace {
    /// TOR-02-yyvFKQN / TOR-02-eWkXWt8: writes the case (blockMeshDict/snappyHexMeshDict/the
    /// geometry STL) and starts `blockMesh` → `snappyHexMesh` → `checkMesh` on a background
    /// thread, entering the Loading state so the UI keeps drawing a progress indicator (and,
    /// after 10s, a Cancel control) while the run is in flight.
    pub fn begin_mesh(
        &mut self,
        mesh: &TriangleMesh,
        domain: &DomainBox,
        refinement_boxes: &[RefinementBox],
        patches: &PatchSet,
        make_backend: impl FnOnce() -> Box<dyn Backend + Send> + Send + 'static,
    ) {
        if let Err(e) = meshing::case_writer::write_case(
            &self.case_dir,
            mesh,
            domain,
            refinement_boxes,
            patches,
        ) {
            self.error = Some(ErrorBanner::new(
                "Could not start meshing: the case files could not be written.",
                format!("{e} Check the project folder is writable and try again."),
                "Retry",
            ));
            self.state = ScreenState::Error;
            return;
        }

        self.override_recorded = false;
        self.highlighted_check = None;
        self.mesh_cancelled.store(false, Ordering::Relaxed);
        let cancelled = Arc::clone(&self.mesh_cancelled);
        let case_dir = self.case_dir.clone();

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut backend = make_backend();
            let outcome =
                run_mesh_sequence(&mut *backend, DEFAULT_DISTRIBUTION, &case_dir, &cancelled);
            let _ = tx.send(outcome);
        });

        self.pending_mesh = Some(rx);
        self.mesh_started_at = Some(std::time::Instant::now());
        self.state = ScreenState::Loading;
    }

    /// Applies the background run's result if it has arrived. Returns `true` once done.
    pub fn poll_mesh(&mut self) -> bool {
        let Some(rx) = &self.pending_mesh else {
            return true;
        };
        match rx.try_recv() {
            Ok(outcome) => {
                self.finish_mesh(outcome);
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_mesh = None;
                self.mesh_started_at = None;
                self.error = Some(ErrorBanner::new(
                    "Mesh generation failed: the run stopped unexpectedly.",
                    "Try meshing again.",
                    "Retry",
                ));
                self.state = ScreenState::Error;
                true
            }
        }
    }

    /// TOR-02-eWkXWt8: stops the in-flight run.
    pub fn cancel_mesh(&mut self) {
        self.mesh_cancelled.store(true, Ordering::Relaxed);
        self.pending_mesh = None;
        self.mesh_started_at = None;
        self.state = ScreenState::Empty;
    }

    fn finish_mesh(&mut self, outcome: MeshRunOutcome) {
        self.pending_mesh = None;
        self.mesh_started_at = None;
        if outcome.cancelled {
            // cancel_mesh already moved the screen to Empty synchronously; a late outcome
            // carrying `cancelled: true` (a race between the thread noticing and the user
            // clicking Cancel) is simply discarded.
            return;
        }
        match outcome.stage_failed {
            Some(stage) => {
                self.error = Some(Self::failure_banner(stage));
                self.last_outcome = Some(outcome);
                self.state = ScreenState::Error;
            }
            None => {
                self.last_outcome = Some(outcome);
                self.error = None;
                self.state = ScreenState::Populated;
            }
        }
    }

    /// TOR-02-8ZWRzWX: the exact message a failed run shows, naming the failing stage.
    fn failure_banner(stage: MeshStage) -> ErrorBanner {
        let program = match stage {
            MeshStage::BlockMesh => "blockMesh",
            MeshStage::SnappyHexMesh => "snappyHexMesh",
            MeshStage::CheckMesh => "checkMesh",
        };
        ErrorBanner::new(
            format!("Mesh generation failed: {program} exited with an error."),
            "See the log for the failing stage.",
            VIEW_LOG_LABEL,
        )
    }

    /// TOR-02-hE7TqDN: the Case Setup tab unlocks once the latest run passed every check, or an
    /// override has been recorded for it.
    pub fn case_setup_unlocked(&self) -> bool {
        if self.override_recorded {
            return true;
        }
        self.last_outcome
            .as_ref()
            .is_some_and(|o| o.stage_failed.is_none() && o.checks.iter().all(|c| c.passed))
    }

    pub fn checks(&self) -> &[QualityCheck] {
        self.last_outcome
            .as_ref()
            .map(|o| o.checks.as_slice())
            .unwrap_or(&[])
    }

    /// TOR-02-Yo3vqyT: selects (or, on a repeat click, clears) the check whose row was clicked,
    /// returning the exact set of cells the viewport should highlight — empty when cleared.
    pub fn toggle_highlighted_check(&mut self, index: usize) -> Vec<usize> {
        if self.highlighted_check == Some(index) {
            self.highlighted_check = None;
            return Vec::new();
        }
        self.highlighted_check = Some(index);
        self.checks()
            .get(index)
            .map(|c| c.failed_cells.clone())
            .unwrap_or_default()
    }

    /// TOR-02-U0wFzhR: records the override with its justification, both unlocking Case Setup
    /// and writing a change-history entry. Rejects an empty justification (Forms TOR: a
    /// validation error naming the fix) rather than recording a meaningless one.
    pub fn submit_override(
        &mut self,
        project_dir: &std::path::Path,
        project_name: &str,
    ) -> Result<(), String> {
        let justification = self.override_justification.trim();
        if justification.is_empty() {
            let err = "Enter a one-line justification before overriding.".to_string();
            self.override_validation_error = Some(err.clone());
            return Err(err);
        }
        change_history::append_entry(
            project_dir,
            project_name,
            &change_history::ChangeEntry {
                timestamp: change_history::now_rfc3339(),
                kind: "mesh_quality_override".to_string(),
                description: "Mesh quality gate overridden".to_string(),
                justification: Some(justification.to_string()),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        self.override_recorded = true;
        self.override_dialog_open = false;
        self.override_justification.clear();
        Ok(())
    }
}

impl MeshWorkspace {
    /// TOR-02-yyvFKQN: the Empty state's text and its one action.
    pub fn render_empty_state(ui: &mut egui::Ui) -> egui::Response {
        ui.label("No mesh generated yet.");
        ui.button("Mesh")
    }

    /// TOR-02-yyvFKQN / TOR-02-eWkXWt8: progress indicator always visible; Cancel only once the
    /// run has been going for more than 10 seconds. Mirrors
    /// `GeometryWorkspace::render_loading_state`'s elapsed-time gate.
    pub fn render_loading_state(ui: &mut egui::Ui, elapsed: std::time::Duration) -> bool {
        ui.label("Generating mesh…");
        ui.spinner();
        if elapsed >= std::time::Duration::from_secs(10) {
            ui.button("Cancel").clicked()
        } else {
            false
        }
    }

    /// TOR-02-O3QQncJ / TOR-02-Yo3vqyT / TOR-02-tJ0k0k0 / TOR-02-U0wFzhR: the Mesh Check table,
    /// Suggested Fix card, and Override control. `on_row_clicked`/`on_apply_fix`/`on_override`
    /// return what the caller (holding the viewport and project paths this screen doesn't own)
    /// should do; this function only renders and reports clicks, so it stays testable with a
    /// headless `egui::Context` and no GPU resources.
    pub fn render_populated_state(&mut self, ui: &mut egui::Ui) -> PopulatedAction {
        let mut action = PopulatedAction::default();

        let checks = self.checks().to_vec();
        egui::Grid::new("mesh_check_table")
            .striped(false)
            .show(ui, |ui| {
                ui.label("Check");
                ui.label("Value");
                ui.label("Limit");
                ui.label("Status");
                ui.end_row();
                for (i, check) in checks.iter().enumerate() {
                    let selected = self.highlighted_check == Some(i);
                    if ui.selectable_label(selected, &check.name).clicked() {
                        action.row_clicked = Some(i);
                    }
                    ui.label(format!("{:.1}", check.value));
                    ui.label(&check.limit);
                    if check.passed {
                        ui.label("Pass");
                    } else {
                        ui.strong("Fail");
                    }
                    ui.end_row();
                }
            });

        if let Some(fix) = meshing::suggested_fix::suggest_fix(&checks) {
            ui.separator();
            ui.label("Suggested Fix");
            ui.label(&fix.remedy);
            if ui.button("Apply and Re-mesh").clicked() {
                action.apply_fix = true;
            }
        }

        ui.separator();
        if self.case_setup_unlocked() {
            ui.label("Case Setup is unlocked.");
        } else if ui.button("Override…").clicked() {
            self.override_dialog_open = true;
            self.override_needs_initial_focus = true;
            self.override_validation_error = None;
        }

        if self.override_dialog_open {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.override_dialog_open = false;
            }
            egui::Window::new("Override mesh-quality gate?")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        "Solving on a mesh that failed checks may give an unreliable result. \
                         This override is recorded in the change history.",
                    );
                    ui.label("Justification");
                    ui.text_edit_singleline(&mut self.override_justification);
                    if let Some(err) = &self.override_validation_error {
                        ui.colored_label(egui::Color32::from_rgb(0xC0, 0x40, 0x40), err);
                    }
                    ui.horizontal(|ui| {
                        let cancel = ui.button("Cancel");
                        if self.override_needs_initial_focus {
                            cancel.request_focus();
                            self.override_needs_initial_focus = false;
                        }
                        if cancel.clicked() {
                            self.override_dialog_open = false;
                        }
                        if ui.button("Override and Solve").clicked() {
                            action.override_submitted = true;
                        }
                    });
                });
        }

        action
    }
}

/// What the caller should do after rendering the Populated state this frame — the viewport
/// update and the override's project-path I/O live in `gui.rs`, which owns both.
#[derive(Clone, Debug, Default)]
pub struct PopulatedAction {
    pub row_clicked: Option<usize>,
    pub apply_fix: bool,
    pub override_submitted: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::mesh::TriangleMesh;
    use stub_backend::StubBackend;

    fn test_mesh() -> TriangleMesh {
        TriangleMesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        }
    }

    fn unique_case_dir() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-mesh-workspace-test-{}-{n}",
            std::process::id()
        ))
    }

    /// TOR-02-yyvFKQN: starting a mesh run enters Loading, and the real background path (via
    /// `poll_mesh`) ends in Populated with a non-empty Mesh Check table once the stub backend
    /// reports success.
    #[test]
    fn test_mesh_run_shows_progress_until_populated() {
        let mut workspace = MeshWorkspace {
            case_dir: unique_case_dir(),
            ..MeshWorkspace::default()
        };
        let mesh = test_mesh();
        workspace.begin_mesh(
            &mesh,
            &DomainBox {
                upstream_chords: 1.0,
                downstream_chords: 1.0,
            },
            &[],
            &PatchSet::default(),
            || {
                Box::new(
                    StubBackend::new()
                        .with_exit_code(0)
                        .with_output(vec!["Non-orthogonality: 10 (limit 70)".to_string()]),
                )
            },
        );
        assert_eq!(workspace.state, ScreenState::Loading);

        for _ in 0..200 {
            if workspace.poll_mesh() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(workspace.state, ScreenState::Populated);
        assert!(!workspace.checks().is_empty());

        let _ = std::fs::remove_dir_all(&workspace.case_dir);
    }

    /// TOR-02-eWkXWt8: cancelling an in-flight run returns the screen to Empty, without waiting
    /// for the backend to ever report completion.
    #[test]
    fn test_cancel_stops_run_and_returns_to_empty() {
        let mut workspace = MeshWorkspace {
            case_dir: unique_case_dir(),
            ..MeshWorkspace::default()
        };
        let mesh = test_mesh();
        workspace.begin_mesh(
            &mesh,
            &DomainBox {
                upstream_chords: 1.0,
                downstream_chords: 1.0,
            },
            &[],
            &PatchSet::default(),
            || Box::new(StubBackend::new().with_delay_polls(1_000_000)),
        );
        assert_eq!(workspace.state, ScreenState::Loading);

        workspace.cancel_mesh();
        assert_eq!(workspace.state, ScreenState::Empty);
        assert!(workspace.pending_mesh.is_none());

        let _ = std::fs::remove_dir_all(&workspace.case_dir);
    }

    /// TOR-02-8ZWRzWX: a failing stage reports the exact named error with a "View log" action.
    #[test]
    fn test_failed_stage_shows_named_error_with_view_log_action() {
        let mut workspace = MeshWorkspace {
            case_dir: unique_case_dir(),
            ..MeshWorkspace::default()
        };
        let mesh = test_mesh();
        workspace.begin_mesh(
            &mesh,
            &DomainBox {
                upstream_chords: 1.0,
                downstream_chords: 1.0,
            },
            &[],
            &PatchSet::default(),
            || Box::new(StubBackend::forced_unreachable("Ubuntu")),
        );

        for _ in 0..200 {
            if workspace.poll_mesh() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(workspace.state, ScreenState::Error);
        let banner = workspace.error.expect("error banner should be set");
        assert_eq!(
            banner.display_text(),
            "Mesh generation failed: blockMesh exited with an error. See the log for the failing stage."
        );
        assert_eq!(banner.action_label, VIEW_LOG_LABEL);

        let _ = std::fs::remove_dir_all(&workspace.case_dir);
    }

    /// Builds a `MeshWorkspace` whose `last_outcome` already carries `checks` — used by the
    /// tests below that don't need a real background run to set up their state.
    fn workspace_with_checks(checks: Vec<QualityCheck>) -> MeshWorkspace {
        MeshWorkspace {
            last_outcome: Some(MeshRunOutcome {
                stage_failed: None,
                log_text: String::new(),
                checks,
                cancelled: false,
            }),
            ..MeshWorkspace::default()
        }
    }

    /// TOR-02-Yo3vqyT: clicking a failed row sets exactly that check's `failed_cells` as the
    /// highlight set; clicking it again clears the highlight.
    #[test]
    fn test_clicking_failed_row_sets_exact_highlighted_cells() {
        let mut workspace = workspace_with_checks(vec![
            QualityCheck {
                name: "Non-orthogonality".to_string(),
                value: 82.4,
                limit: "70".to_string(),
                passed: false,
                failed_cells: vec![1, 2, 3],
            },
            QualityCheck {
                name: "Skewness".to_string(),
                value: 5.1,
                limit: "4".to_string(),
                passed: false,
                failed_cells: vec![10, 11],
            },
        ]);

        let highlighted = workspace.toggle_highlighted_check(1);
        assert_eq!(highlighted, vec![10, 11]);
        assert_eq!(workspace.highlighted_check, Some(1));

        let cleared = workspace.toggle_highlighted_check(1);
        assert_eq!(cleared, Vec::<usize>::new());
        assert_eq!(workspace.highlighted_check, None);
    }

    /// TOR-02-hE7TqDN: the Case Setup tab stays locked with one failed check and no override,
    /// and unlocks once every check passes, or separately once an override is recorded.
    #[test]
    fn test_case_setup_tab_gate() {
        let mut workspace = workspace_with_checks(vec![QualityCheck {
            name: "Skewness".to_string(),
            value: 5.0,
            limit: "4".to_string(),
            passed: false,
            failed_cells: vec![],
        }]);
        assert!(!workspace.case_setup_unlocked());

        workspace.override_recorded = true;
        assert!(workspace.case_setup_unlocked());

        workspace.override_recorded = false;
        workspace.last_outcome.as_mut().unwrap().checks[0].passed = true;
        assert!(workspace.case_setup_unlocked());
    }

    /// TOR-02-U0wFzhR: submitting a justified override unlocks Case Setup and writes exactly
    /// one change-history entry naming the override and its justification.
    #[test]
    fn test_override_enables_case_setup_and_writes_change_log_entry() {
        let dir = unique_case_dir();
        std::fs::create_dir_all(&dir).unwrap();

        let mut workspace = workspace_with_checks(vec![QualityCheck {
            name: "Skewness".to_string(),
            value: 5.0,
            limit: "4".to_string(),
            passed: false,
            failed_cells: vec![],
        }]);
        workspace.override_justification = "Known acceptable for this coarse study".to_string();

        workspace
            .submit_override(&dir, "demo")
            .expect("override should be accepted");
        assert!(workspace.case_setup_unlocked());

        let log_path = dir.join("demo.history.jsonl");
        let contents = std::fs::read_to_string(&log_path).unwrap();
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines.len(), 1);
        let entry: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(entry["kind"], "mesh_quality_override");
        assert_eq!(
            entry["justification"],
            "Known acceptable for this coarse study"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-02-U0wFzhR: an empty justification is rejected rather than recorded.
    #[test]
    fn test_empty_justification_rejected() {
        let mut workspace = MeshWorkspace {
            override_justification: "   ".to_string(),
            ..MeshWorkspace::default()
        };
        let dir = unique_case_dir();
        assert!(workspace.submit_override(&dir, "demo").is_err());
        assert!(!workspace.override_recorded);
    }
}
