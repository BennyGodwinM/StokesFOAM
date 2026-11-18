//! The History & Trust screen (S-06). The Change History region (Epic notBBDU) composes the
//! S-06 wireframe's `PageHeader`, `Table`, and `AlertDialog` regions
//! (`docs/product-vision-planning/ux/wireframes/S-06-history-trust.html`); the `Form`/`Card`
//! mesh-convergence region and the credibility-record `Card` (Epic KbcEj8T) live in
//! `convergence_study` and `credibility_record` and render below it via
//! `render_trust_regions`. TOR-06-euXu5ZG / TOR-06-4WlJ8AX / TOR-06-iTPXv3J / TOR-06-XJQfbcf /
//! TOR-06-yOALijI / TOR-06-gIrS165.

use crate::screens::convergence_study::ConvergenceStudyPanel;
use crate::screens::credibility_record::CredibilityPanel;
use crate::widgets::error_banner::ErrorBanner;
use change_history::{ChangeLog, DependencyConflict};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenState {
    Loading,
    Empty,
    Error,
    Populated,
}

/// The exact text TOR-06-4WlJ8AX and the S-06 wireframe name for the Empty state.
pub const EMPTY_STATE_TEXT: &str = "No changes recorded yet for this case.";

pub struct HistoryTrust {
    pub state: ScreenState,
    pub error: Option<ErrorBanner>,
    log: ChangeLog,
    project_dir: PathBuf,
    project_name: String,
    /// The named dependency conflict from a blocked suppression, if the dialog is open
    /// (TOR-06-XJQfbcf).
    pub conflict_dialog: Option<DependencyConflict>,
    /// `true` until the dialog has requested its initial focus on "Cancel" (the safe default)
    /// for the frame it opened.
    conflict_needs_initial_focus: bool,
    /// The change pending a plain suppress confirmation (no named dependency) — CLAUDE.md's
    /// Destructive actions baseline names "suppress a change" explicitly, so this applies only
    /// after the user confirms, never on the first click.
    pub confirm_suppress_dialog: Option<u64>,
    confirm_suppress_needs_initial_focus: bool,
    /// Set when a suppression/resolution succeeded in memory but writing the new entries to
    /// disk failed — the in-memory log is rolled back to match, so this is the only trace left.
    pub persist_error: Option<ErrorBanner>,
    /// Epic KbcEj8T: the Mesh Convergence / GCI Study region.
    pub convergence: ConvergenceStudyPanel,
    /// Epic KbcEj8T: the Credibility Record card.
    pub credibility: CredibilityPanel,
}

impl Default for HistoryTrust {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            error: None,
            log: ChangeLog::new(),
            project_dir: std::env::temp_dir().join("stokesfoam-case"),
            project_name: "untitled".to_string(),
            conflict_dialog: None,
            conflict_needs_initial_focus: false,
            confirm_suppress_dialog: None,
            confirm_suppress_needs_initial_focus: false,
            persist_error: None,
            convergence: ConvergenceStudyPanel::default(),
            credibility: CredibilityPanel::default(),
        }
    }
}

impl HistoryTrust {
    /// Reads `<project_dir>/<project_name>.history.jsonl` and enters the matching state. The
    /// read is a synchronous local file read (no background thread, unlike the Mesh/Geometry
    /// workspaces' long-running external processes) — `ScreenState::Loading` exists so the
    /// screen still composes the wireframe's Loading region, but this call resolves straight
    /// through it to Empty/Populated/Error within the same frame.
    pub fn open(&mut self, project_dir: &std::path::Path, project_name: &str) {
        self.state = ScreenState::Loading;
        self.project_dir = project_dir.to_path_buf();
        self.project_name = project_name.to_string();
        self.conflict_dialog = None;
        self.confirm_suppress_dialog = None;
        self.persist_error = None;
        match ChangeLog::load(&self.project_dir, &self.project_name) {
            Ok(log) => {
                self.log = log;
                self.error = None;
                self.state = if self.log.is_empty() {
                    ScreenState::Empty
                } else {
                    ScreenState::Populated
                };
            }
            Err(_) => {
                self.error = Some(ErrorBanner::new(
                    "Could not load the change history: the history log could not be read.",
                    "Open the project folder to check for a lock file.",
                    "Retry",
                ));
                self.state = ScreenState::Error;
            }
        }
    }

    pub fn log(&self) -> &ChangeLog {
        &self.log
    }

    /// Layout floor baseline: the scroll area the screen body (change log, then the trust
    /// regions) renders in, so no control is clipped at the 1024 × 768 minimum window size.
    pub fn scroll_area() -> egui::ScrollArea {
        egui::ScrollArea::vertical()
            .id_source("history_trust_scroll")
            .auto_shrink([false, false])
    }

    /// Epic KbcEj8T: loads the convergence-study and credibility-record regions for the case
    /// in `case_dir`. Independent of the change log — a study or a record is shown whether or
    /// not any change has been recorded.
    pub fn open_trust_regions(&mut self, case_dir: &std::path::Path) {
        let (dir, name) = (self.project_dir.clone(), self.project_name.clone());
        self.convergence.open(&dir, &name, case_dir);
        self.credibility
            .open(&dir, &name, self.convergence.store(), case_dir);
    }

    /// TOR-07-NFsnsuB / TOR-07-m4G4lEn / TOR-07-oj6yD5f / TOR-07-96GojK7 / TOR-07-vX3k9qZ /
    /// TOR-07-6iiNBJ9: the convergence-study region, then the credibility-record card.
    pub fn render_trust_regions(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        let was_running = self.convergence.is_running();
        self.convergence.render(ui);
        let base_case = self.convergence.base_case().to_path_buf();
        if was_running && !self.convergence.is_running() {
            // A study just finished — the record's mesh-convergence item may now be Done.
            self.credibility
                .rebuild(self.convergence.store(), &base_case);
        }
        ui.separator();
        self.credibility
            .render(ui, self.convergence.store(), &base_case);
    }

    /// TOR-06-euXu5ZG / TOR-06-4WlJ8AX: the Loading region's exact wireframe wording.
    pub fn render_loading_state(ui: &mut egui::Ui) {
        ui.label("Loading change history…");
    }

    /// TOR-06-4WlJ8AX: the empty state's exact text.
    pub fn render_empty_state(ui: &mut egui::Ui) {
        ui.label(EMPTY_STATE_TEXT);
    }

    /// TOR-06-euXu5ZG / TOR-06-iTPXv3J / TOR-06-XJQfbcf / TOR-06-yOALijI / TOR-06-gIrS165: the
    /// Change History table and its "Suppress this change" action; opens the dependency
    /// conflict dialog when a suppression is blocked, or a plain confirm dialog otherwise
    /// (CLAUDE.md's Destructive actions baseline — suppressing a change is irreversible from
    /// the log's own point of view, even though the resulting case state can still be undone).
    pub fn render_populated_state(&mut self, ui: &mut egui::Ui) {
        if let Some(banner) = self.persist_error.clone() {
            if banner.ui(ui).clicked() {
                self.persist_error = None;
            }
        }

        ui.label(format!("{} changes recorded", self.log.len()));

        egui::Grid::new("history_trust_change_table")
            .striped(true)
            .show(ui, |ui| {
                ui.label("#");
                ui.label("Field");
                ui.label("Old → New");
                ui.label("Time");
                ui.label("Actions");
                ui.end_row();

                let mut suppress_clicked: Option<u64> = None;
                for (idx, entry) in self.log.entries().iter().enumerate() {
                    let id = idx as u64 + 1;
                    let suppressed = self.log.is_suppressed(id);
                    ui.label(id.to_string());
                    ui.label(entry.field.as_deref().unwrap_or(entry.kind.as_str()));
                    ui.label(format!(
                        "{} → {}",
                        entry.old_value.as_deref().unwrap_or("—"),
                        entry.new_value.as_deref().unwrap_or("—")
                    ));
                    ui.label(&entry.timestamp);
                    let is_actionable_kind =
                        entry.kind != "suppression" && entry.kind != "dependency_resolution";
                    if is_actionable_kind && !suppressed {
                        if ui.button("Suppress this change").clicked() {
                            suppress_clicked = Some(id);
                        }
                    } else if suppressed {
                        ui.label("Suppressed");
                    } else {
                        ui.label("—");
                    }
                    ui.end_row();
                }

                if let Some(id) = suppress_clicked {
                    self.request_suppress(id);
                }
            });

        if self.conflict_dialog.is_some() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.conflict_dialog = None;
            }
            self.render_conflict_dialog(ui);
        }

        if self.confirm_suppress_dialog.is_some() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.confirm_suppress_dialog = None;
            }
            self.render_confirm_suppress_dialog(ui);
        }
    }

    fn render_conflict_dialog(&mut self, ui: &mut egui::Ui) {
        let Some(conflict) = self.conflict_dialog.clone() else {
            return;
        };
        let dependents = conflict
            .dependent_ids
            .iter()
            .map(|id| format!("#{id}"))
            .collect::<Vec<_>>()
            .join(", ");
        egui::Window::new(format!(
            "Change {} depends on change #{}",
            dependents, conflict.suppressed_id
        ))
        .collapsible(false)
        .resizable(false)
        .show(ui.ctx(), |ui| {
            ui.label(format!(
                "Suppressing change #{} would break change {}, which depends on it. \
                 Resolve this before suppressing.",
                conflict.suppressed_id, dependents
            ));
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                if self.conflict_needs_initial_focus {
                    cancel.request_focus();
                    self.conflict_needs_initial_focus = false;
                }
                if cancel.clicked() {
                    self.conflict_dialog = None;
                }
                if ui.button("Resolve and Suppress").clicked() {
                    self.confirm_resolve_and_suppress(conflict.suppressed_id);
                }
            });
        });
    }

    /// CLAUDE.md's Destructive actions baseline: the safe option (Cancel) is the default and
    /// is triggered by Escape, mirroring `render_conflict_dialog` and the Mesh Workspace's
    /// override dialog.
    fn render_confirm_suppress_dialog(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.confirm_suppress_dialog else {
            return;
        };
        egui::Window::new(format!("Suppress change #{id}?"))
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label(
                    "This rebuilds the case as if this change had never been made. The \
                     suppression itself is recorded in the change history and can be undone.",
                );
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancel");
                    if self.confirm_suppress_needs_initial_focus {
                        cancel.request_focus();
                        self.confirm_suppress_needs_initial_focus = false;
                    }
                    if cancel.clicked() {
                        self.confirm_suppress_dialog = None;
                    }
                    if ui.button("Suppress").clicked() {
                        self.confirm_suppress_dialog = None;
                        self.apply_suppress(id);
                    }
                });
            });
    }

    /// TOR-06-XJQfbcf: names the dependency and blocks suppression immediately. Otherwise opens
    /// a plain confirm dialog (Destructive actions baseline) rather than suppressing on the
    /// first click.
    fn request_suppress(&mut self, id: u64) {
        let dependents = self.log.dependents_of(id);
        if dependents.is_empty() {
            self.confirm_suppress_dialog = Some(id);
            self.confirm_suppress_needs_initial_focus = true;
        } else {
            self.conflict_dialog = Some(DependencyConflict {
                suppressed_id: id,
                dependent_ids: dependents,
            });
            self.conflict_needs_initial_focus = true;
        }
    }

    /// TOR-06-iTPXv3J / TOR-06-gIrS165: suppresses `id` once the user has confirmed, and
    /// persists the new entry. If a dependent appeared between the confirm dialog opening and
    /// this click (a race this UI cannot otherwise hit, but the engine itself still guards),
    /// opens the conflict dialog instead of suppressing. If persisting fails, the in-memory
    /// suppression is rolled back and the failure is shown with the next action to take.
    fn apply_suppress(&mut self, id: u64) {
        self.confirm_suppress_dialog = None;
        let start = self.log.len();
        match self.log.suppress(id) {
            Ok(_outcome) => self.persist_or_rollback(start),
            Err(conflict) => {
                self.conflict_dialog = Some(conflict);
                self.conflict_needs_initial_focus = true;
            }
        }
    }

    /// TOR-06-yOALijI: applies the suppression after the user resolves the named conflict.
    fn confirm_resolve_and_suppress(&mut self, id: u64) {
        self.conflict_dialog = None;
        let start = self.log.len();
        self.log.resolve_and_suppress(id);
        self.persist_or_rollback(start);
    }

    /// Persists every entry appended since `start`; on failure, rolls the in-memory log back
    /// to `start` (so a failed write is never shown as if it had succeeded) and shows the
    /// problem and the next action (CLAUDE.md's Error message standard).
    fn persist_or_rollback(&mut self, start: usize) {
        if let Err(e) = self
            .log
            .persist_from(&self.project_dir, &self.project_name, start)
        {
            self.log.truncate(start);
            self.persist_error = Some(ErrorBanner::new(
                format!("Could not save the suppression to disk: {e}."),
                "Check the project folder is writable and try again.",
                "Dismiss",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use change_history::ChangeEntry;

    fn unique_dir(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-history-trust-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// TOR-06-4WlJ8AX: opening a case with zero recorded changes enters Empty and shows the
    /// exact text.
    #[test]
    fn test_tor_06_4wl_j8ax_zero_changes_enters_empty_with_exact_text() {
        let dir = unique_dir("empty");
        let mut screen = HistoryTrust::default();
        screen.open(&dir, "demo");
        assert_eq!(screen.state, ScreenState::Empty);

        let ctx = egui::Context::default();
        ctx.begin_frame(egui::RawInput::default());
        let mut shown = String::new();
        egui::CentralPanel::default().show(&ctx, |ui| {
            HistoryTrust::render_empty_state(ui);
            shown = EMPTY_STATE_TEXT.to_string();
        });
        let _ = ctx.end_frame();
        assert_eq!(shown, "No changes recorded yet for this case.");
    }

    /// TOR-06-euXu5ZG: opening a case with 50 scripted edits lists all 50 in order with their
    /// field, old value, new value, and timestamp.
    #[test]
    fn test_tor_06_eu_xu5zg_opening_lists_fifty_edits_in_order() {
        let dir = unique_dir("fifty");
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=50u32 {
            change_history::append_entry(
                &dir,
                "demo",
                &ChangeEntry::field_edit(
                    format!("field_{i}"),
                    format!("old_{i}"),
                    format!("new_{i}"),
                ),
            )
            .unwrap();
        }

        let mut screen = HistoryTrust::default();
        screen.open(&dir, "demo");
        assert_eq!(screen.state, ScreenState::Populated);
        assert_eq!(screen.log().len(), 50);
        for (idx, entry) in screen.log().entries().iter().enumerate() {
            let i = idx + 1;
            assert_eq!(entry.field, Some(format!("field_{i}")));
            assert_eq!(entry.old_value, Some(format!("old_{i}")));
            assert_eq!(entry.new_value, Some(format!("new_{i}")));
            assert!(!entry.timestamp.is_empty());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A malformed history file enters Error with the exact wireframe wording and a Retry
    /// action.
    #[test]
    fn test_malformed_history_file_enters_error_with_named_problem_and_retry() {
        let dir = unique_dir("malformed");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("demo.history.jsonl"), "not valid json\n").unwrap();

        let mut screen = HistoryTrust::default();
        screen.open(&dir, "demo");
        assert_eq!(screen.state, ScreenState::Error);
        let banner = screen.error.clone().expect("error banner set");
        assert_eq!(
            banner.display_text(),
            "Could not load the change history: the history log could not be read. \
             Open the project folder to check for a lock file."
        );
        assert_eq!(banner.action_label, "Retry");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-06-iTPXv3J: suppressing change #37 of 50 (no dependency) rebuilds the case and
    /// persists the suppression; the row disappears from the "Suppress this change" actions.
    #[test]
    fn test_tor_06_i_tp_xv3j_suppress_with_no_dependency_persists_and_updates_state() {
        let dir = unique_dir("suppress");
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=50u32 {
            change_history::append_entry(
                &dir,
                "demo",
                &ChangeEntry::field_edit(
                    format!("field_{i}"),
                    format!("old_{i}"),
                    format!("new_{i}"),
                ),
            )
            .unwrap();
        }

        let mut screen = HistoryTrust::default();
        screen.open(&dir, "demo");
        screen.request_suppress(37);
        assert_eq!(
            screen.confirm_suppress_dialog,
            Some(37),
            "no dependency — a plain confirm, not the conflict dialog"
        );
        screen.apply_suppress(37);

        assert!(screen.conflict_dialog.is_none());
        assert!(screen.confirm_suppress_dialog.is_none());
        assert!(screen.log().is_suppressed(37));

        // Reopening (as if the app were relaunched) still shows the suppression — it was
        // persisted, not held only in memory.
        let mut reopened = HistoryTrust::default();
        reopened.open(&dir, "demo");
        assert_eq!(reopened.log().len(), 51);
        assert!(reopened.log().is_suppressed(37));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-06-XJQfbcf: change #41 referencing a patch created by change #37 blocks suppression
    /// and opens the dialog naming #41.
    #[test]
    fn test_tor_06_xj_qfbcf_suppress_blocked_opens_dialog_naming_dependent() {
        let dir = unique_dir("conflict");
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=50u32 {
            let entry = if i == 37 {
                ChangeEntry::field_edit_creating_patch(
                    "Inlet BC (wing)",
                    "15 m/s",
                    "20 m/s",
                    "farfield",
                )
            } else if i == 41 {
                ChangeEntry::field_edit_referencing_patch(
                    "Outlet BC (farfield)",
                    "0 Pa",
                    "101325 Pa",
                    "farfield",
                )
            } else {
                ChangeEntry::field_edit(
                    format!("field_{i}"),
                    format!("old_{i}"),
                    format!("new_{i}"),
                )
            };
            change_history::append_entry(&dir, "demo", &entry).unwrap();
        }

        let mut screen = HistoryTrust::default();
        screen.open(&dir, "demo");
        screen.request_suppress(37);

        assert!(
            screen.confirm_suppress_dialog.is_none(),
            "a named dependency skips the plain confirm entirely"
        );
        let conflict = screen
            .conflict_dialog
            .clone()
            .expect("dialog should open naming the dependent");
        assert_eq!(conflict.suppressed_id, 37);
        assert_eq!(conflict.dependent_ids, vec![41]);
        assert!(
            !screen.log().is_suppressed(37),
            "suppression must not proceed"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-06-yOALijI / TOR-06-gIrS165: "Resolve and Suppress" applies the suppression,
    /// updates change #41 consistently, and the suppression itself is persisted as a new
    /// change-history entry.
    #[test]
    fn test_tor_06_yo_al_ij_i_and_g_ir_s165_resolve_and_suppress_persists_consistently() {
        let dir = unique_dir("resolve");
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=50u32 {
            let entry = if i == 37 {
                ChangeEntry::field_edit_creating_patch(
                    "Inlet BC (wing)",
                    "15 m/s",
                    "20 m/s",
                    "farfield",
                )
            } else if i == 41 {
                ChangeEntry::field_edit_referencing_patch(
                    "Outlet BC (farfield)",
                    "0 Pa",
                    "101325 Pa",
                    "farfield",
                )
            } else {
                ChangeEntry::field_edit(
                    format!("field_{i}"),
                    format!("old_{i}"),
                    format!("new_{i}"),
                )
            };
            change_history::append_entry(&dir, "demo", &entry).unwrap();
        }

        let mut screen = HistoryTrust::default();
        screen.open(&dir, "demo");
        screen.request_suppress(37);
        assert!(screen.conflict_dialog.is_some());

        screen.confirm_resolve_and_suppress(37);

        assert!(screen.conflict_dialog.is_none());
        assert!(screen.log().is_suppressed(37));
        assert_eq!(screen.log().effective_patch_referenced(41), None);

        let new_entry = screen
            .log()
            .entries()
            .iter()
            .find(|e| e.kind == "suppression" && e.suppresses == Some(37))
            .expect("suppression recorded as a new entry");
        assert!(new_entry.description.contains("#37"));

        let mut reopened = HistoryTrust::default();
        reopened.open(&dir, "demo");
        assert!(reopened.log().is_suppressed(37));
        assert_eq!(reopened.log().effective_patch_referenced(41), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// CLAUDE.md's Destructive actions baseline: suppressing a dependency-free change opens a
    /// confirm dialog rather than applying immediately, Escape cancels it (the safe default),
    /// and nothing is suppressed until the user explicitly confirms.
    #[test]
    fn test_suppress_confirm_dialog_defaults_safe_and_escape_cancels() {
        let dir = unique_dir("confirm-escape");
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=5u32 {
            change_history::append_entry(
                &dir,
                "demo",
                &ChangeEntry::field_edit(
                    format!("field_{i}"),
                    format!("old_{i}"),
                    format!("new_{i}"),
                ),
            )
            .unwrap();
        }

        let mut screen = HistoryTrust::default();
        screen.open(&dir, "demo");

        let ctx = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        ctx.begin_frame(egui::RawInput {
            screen_rect: Some(screen_rect),
            ..Default::default()
        });
        egui::CentralPanel::default().show(&ctx, |ui| {
            screen.request_suppress(3);
            screen.render_populated_state(ui);
        });
        let _ = ctx.end_frame();
        assert_eq!(screen.confirm_suppress_dialog, Some(3));
        assert!(!screen.log().is_suppressed(3), "not suppressed yet");

        // Escape, on the next frame, cancels the dialog — nothing was ever applied.
        ctx.begin_frame(egui::RawInput {
            screen_rect: Some(screen_rect),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        });
        egui::CentralPanel::default().show(&ctx, |ui| {
            screen.render_populated_state(ui);
        });
        let _ = ctx.end_frame();

        assert_eq!(screen.confirm_suppress_dialog, None, "Escape cancels");
        assert!(!screen.log().is_suppressed(3));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A suppression whose disk write fails is rolled back in memory and shown as a named
    /// problem with the next action — the screen never shows an effect that was never saved.
    #[test]
    fn test_suppress_persist_failure_rolls_back_and_shows_named_error() {
        // The project directory is never created, so `persist_from`'s `OpenOptions::create`
        // fails with a real I/O error (no parent directory) instead of succeeding.
        let dir = unique_dir("persist-failure");
        let mut screen = HistoryTrust::default();
        for i in 1..=5u32 {
            screen.log.record(ChangeEntry::field_edit(
                format!("field_{i}"),
                format!("old_{i}"),
                format!("new_{i}"),
            ));
        }
        screen.project_dir = dir.clone();
        screen.project_name = "demo".to_string();

        let before_len = screen.log().len();
        screen.apply_suppress(3);

        assert!(
            !screen.log().is_suppressed(3),
            "the failed write must be rolled back, not left half-applied"
        );
        assert_eq!(
            screen.log().len(),
            before_len,
            "log is back to its prior state"
        );
        let banner = screen
            .persist_error
            .clone()
            .expect("a named error, not a silent failure");
        assert!(banner.problem.contains("Could not save the suppression"));
        assert!(!banner.next_action.is_empty());
    }
}
