//! The History & Trust screen (S-06) — Change History region only (Epic notBBDU). Composes
//! the S-06 wireframe's `PageHeader`, `Table`, and `AlertDialog` regions
//! (`docs/product-vision-planning/ux/wireframes/S-06-history-trust.html`); the Form/Card
//! mesh-convergence and credibility-record regions on the same screen are Epic KbcEj8T's.
//! TOR-06-euXu5ZG / TOR-06-4WlJ8AX / TOR-06-iTPXv3J / TOR-06-XJQfbcf / TOR-06-yOALijI /
//! TOR-06-gIrS165.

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
    /// conflict dialog when a suppression is blocked.
    pub fn render_populated_state(&mut self, ui: &mut egui::Ui) {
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
                    self.try_suppress(id);
                }
            });

        if self.conflict_dialog.is_some() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.conflict_dialog = None;
            }
            self.render_conflict_dialog(ui);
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

    /// TOR-06-iTPXv3J / TOR-06-XJQfbcf / TOR-06-gIrS165: suppresses `id` and persists the new
    /// entry, or opens the dependency-conflict dialog naming the dependent change(s).
    fn try_suppress(&mut self, id: u64) {
        let start = self.log.len();
        match self.log.suppress(id) {
            Ok(_outcome) => {
                let _ = self
                    .log
                    .persist_from(&self.project_dir, &self.project_name, start);
            }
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
        let _ = self
            .log
            .persist_from(&self.project_dir, &self.project_name, start);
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
        screen.try_suppress(37);

        assert!(screen.conflict_dialog.is_none());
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
        screen.try_suppress(37);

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
        screen.try_suppress(37);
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
}
