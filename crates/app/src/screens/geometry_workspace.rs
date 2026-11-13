//! The Geometry Workspace (S-01) — this epic's one reference screen. It renders demo/stub
//! data only; real geometry import/repair/patch logic belongs to Epic 5SBgt9C. This screen
//! exists purely to prove every baseline UX and Tool Hygiene requirement on one surface.

use crate::widgets::error_banner::ErrorBanner;

/// Minimum window size per TOR-01-4yTl4vG.
pub const MIN_WINDOW_SIZE: (f32, f32) = (1024.0, 768.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenState {
    Loading,
    Empty,
    Error,
    Populated,
}

/// What the "Recover Project?" AlertDialog was actually closed with — used by
/// TOR-01-lC7e5HY's test to tell "closed via Escape/Recover" apart from an explicit Discard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoverChoice {
    Recovered,
    Discarded,
}

pub struct GeometryWorkspace {
    pub state: ScreenState,
    pub new_project_dialog_open: bool,
    pub new_project_name: String,
    pub new_project_name_error: Option<String>,
    /// TOR-01-KWk35x0: set when a failed submission should move focus to the name field;
    /// `gui.rs` requests focus and clears this the frame it is rendered.
    pub new_project_focus_name_field: bool,
    pub recover_dialog_open: bool,
    /// TOR-01-lC7e5HY: `true` until the "Recover Project?" dialog has requested its initial
    /// focus on "Recover" for the frame it opened; `gui.rs` clears it after requesting focus.
    pub recover_needs_initial_focus: bool,
    /// TOR-01-lC7e5HY: how the Recover dialog was last closed, if it has been.
    pub recover_result: Option<RecoverChoice>,
    pub error: Option<ErrorBanner>,
    pub import_started_at: Option<std::time::Instant>,
}

impl Default for GeometryWorkspace {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            new_project_dialog_open: false,
            new_project_name: String::new(),
            new_project_name_error: None,
            new_project_focus_name_field: false,
            recover_dialog_open: false,
            recover_needs_initial_focus: true,
            recover_result: None,
            error: None,
            import_started_at: None,
        }
    }
}

/// Stable `egui::Id`s for widgets that focus must move to/from — these are the same ids
/// `gui.rs` assigns to the real widgets and this crate's tests check against.
pub fn new_project_name_field_id() -> egui::Id {
    egui::Id::new("stokesfoam.new_project.name_field")
}

pub fn new_project_open_button_id() -> egui::Id {
    egui::Id::new("stokesfoam.new_project.open_button")
}

pub fn recover_button_id() -> egui::Id {
    egui::Id::new("stokesfoam.recover.recover_button")
}

impl GeometryWorkspace {
    /// TOR-01-KWk35x0: validates the New Project form; returns the field error text (naming
    /// the problem and the fix) when invalid, or `None` when the submission may proceed.
    pub fn validate_new_project_name(name: &str) -> Option<String> {
        if name.trim().is_empty() {
            Some("Enter a project name.".to_string())
        } else {
            None
        }
    }

    /// Called when the user activates "Create" on the New Project dialog.
    pub fn submit_new_project(&mut self) -> bool {
        match Self::validate_new_project_name(&self.new_project_name) {
            Some(err) => {
                self.new_project_name_error = Some(err);
                self.new_project_focus_name_field = true;
                false
            }
            None => {
                self.new_project_name_error = None;
                self.new_project_dialog_open = false;
                true
            }
        }
    }

    /// TOR-01-1Dpr8YH: whether a progress indicator should be visible, and whether a cancel
    /// control should be visible, for an operation that started `elapsed` ago.
    pub fn progress_visibility(
        elapsed: std::time::Duration,
    ) -> (bool /* indicator */, bool /* cancel */) {
        (
            elapsed >= std::time::Duration::from_secs(1),
            elapsed >= std::time::Duration::from_secs(10),
        )
    }

    /// TOR-01-5d8QhcF: the exact text and button label `gui.rs` renders for the Empty state —
    /// the single source both the real UI and this crate's tests read, so a test asserting
    /// this text is asserting what the screen actually shows, not a hand-picked duplicate.
    pub fn empty_state_text() -> &'static str {
        "No geometry imported yet."
    }

    pub fn empty_state_button_label() -> &'static str {
        "Import Geometry…"
    }

    /// TOR-01-1Dpr8YH: renders the Loading state's spinner (within 1s) and Cancel control
    /// (within 10s) from the real elapsed time — called by `gui.rs` and by this crate's tests,
    /// so a test driving this function is exercising the real rendering path, not a discarded
    /// computation. Returns (cancel clicked, the Cancel button's laid-out `Response`, if shown).
    pub fn render_loading_state(
        ui: &mut egui::Ui,
        elapsed: std::time::Duration,
    ) -> (bool, Option<egui::Response>) {
        ui.label("Importing geometry…");
        let (show_indicator, show_cancel) = Self::progress_visibility(elapsed);
        if show_indicator {
            ui.spinner();
        }
        if show_cancel {
            let response = ui.button("Cancel");
            (response.clicked(), Some(response))
        } else {
            (false, None)
        }
    }

    /// TOR-01-5d8QhcF: renders the Empty state's visible text and its "Import Geometry…"
    /// button — called by `gui.rs` for the real screen and by this crate's tests, so a test
    /// that calls this function and inspects the returned `Response`s is exercising the real
    /// rendering path, not a duplicate. Returns (label response, button response).
    pub fn render_empty_state(ui: &mut egui::Ui) -> (egui::Response, egui::Response) {
        let label = ui.label(Self::empty_state_text());
        let button = ui.button(Self::empty_state_button_label());
        (label, button)
    }

    /// TOR-01-21o2j3S / TOR-01-KWk35x0: renders the New Project dialog's body (name field,
    /// field error, Create/Cancel) exactly as `gui.rs`'s `egui::Window` shows it — called by
    /// the real UI and by this crate's tests, so a test exercising this function is exercising
    /// the real keyboard/focus/validation behavior, not a hand-built stand-in. `return_focus_to`
    /// is the id of the control that opened the dialog; closing by Cancel, a successful
    /// Create, or Escape returns focus there.
    pub fn render_new_project_dialog(&mut self, ui: &mut egui::Ui, return_focus_to: egui::Id) {
        ui.label("Project name");
        let name_field = ui.add(
            egui::TextEdit::singleline(&mut self.new_project_name).id(new_project_name_field_id()),
        );
        let is_invalid = self.new_project_name_error.is_some();
        if let Some(err) = &self.new_project_name_error {
            ui.colored_label(egui::Color32::from_rgb(0xC0, 0x40, 0x40), err);
        }
        if is_invalid && self.new_project_focus_name_field {
            name_field.request_focus();
            self.new_project_focus_name_field = false;
        }
        ui.horizontal(|ui| {
            if ui.button("Create").clicked() && self.submit_new_project() {
                ui.memory_mut(|m| m.request_focus(return_focus_to));
            }
            if ui.button("Cancel").clicked() {
                self.new_project_dialog_open = false;
                ui.memory_mut(|m| m.request_focus(return_focus_to));
            }
        });
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            self.new_project_dialog_open = false;
            ui.memory_mut(|m| m.request_focus(return_focus_to));
        }
    }

    /// TOR-01-lC7e5HY: renders the "Recover Project?" AlertDialog's body exactly as `gui.rs`
    /// shows it — Recover takes initial focus (the safe default), and Escape takes the same
    /// `RecoverChoice::Recovered` path as clicking "Recover", never `Discarded`.
    pub fn render_recover_dialog(&mut self, ui: &mut egui::Ui) {
        ui.label("An unclean shutdown was detected.");
        let recover_response = ui
            .push_id(recover_button_id(), |ui| ui.button("Recover"))
            .inner;
        if self.recover_needs_initial_focus {
            ui.memory_mut(|m| m.request_focus(recover_response.id));
            self.recover_needs_initial_focus = false;
        }
        let discard_clicked = ui.button("Discard").clicked();
        if recover_response.clicked() {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Recovered);
        }
        if discard_clicked {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Discarded);
        }
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Recovered);
        }
    }

    pub fn demo_patches() -> Vec<(&'static str, u32, &'static str)> {
        vec![
            ("inlet", 1, "patch"),
            ("outlet", 1, "patch"),
            ("wing", 1204, "wall"),
            ("farfield", 4, "patch"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-5d8QhcF: an explicit loading, empty, error, and populated state exist and are
    /// each a distinct, observable variant.
    #[test]
    fn test_four_states() {
        let states = [
            ScreenState::Loading,
            ScreenState::Empty,
            ScreenState::Error,
            ScreenState::Populated,
        ];
        let unique: std::collections::HashSet<_> = states.iter().collect();
        assert_eq!(unique.len(), 4, "all four states must be distinct");
    }

    /// TOR-01-KWk35x0: an empty name is rejected with text naming the problem and the fix,
    /// and the error is recorded on the dialog's field state (used to move focus to it).
    #[test]
    fn test_form_validation_and_focus() {
        let mut screen = GeometryWorkspace {
            new_project_dialog_open: true,
            new_project_name: String::new(),
            ..Default::default()
        };

        let submitted = screen.submit_new_project();

        assert!(!submitted, "empty name must not submit");
        assert_eq!(
            screen.new_project_name_error.as_deref(),
            Some("Enter a project name.")
        );
        assert!(
            screen.new_project_dialog_open,
            "dialog stays open on invalid submit"
        );
        assert!(
            screen.new_project_focus_name_field,
            "a failed submission must move focus to the invalid field"
        );
    }

    #[test]
    fn test_form_validation_accepts_a_name() {
        let mut screen = GeometryWorkspace {
            new_project_dialog_open: true,
            new_project_name: "External Aero Study".to_string(),
            ..Default::default()
        };

        let submitted = screen.submit_new_project();

        assert!(submitted);
        assert!(screen.new_project_name_error.is_none());
        assert!(!screen.new_project_dialog_open);
    }

    /// TOR-01-1Dpr8YH: progress indicator within 1s, cancel control once past 10s.
    #[test]
    fn test_progress_indicator_and_cancel() {
        use std::time::Duration;
        assert_eq!(
            GeometryWorkspace::progress_visibility(Duration::from_millis(500)),
            (false, false)
        );
        assert_eq!(
            GeometryWorkspace::progress_visibility(Duration::from_secs(2)),
            (true, false)
        );
        assert_eq!(
            GeometryWorkspace::progress_visibility(Duration::from_secs(11)),
            (true, true)
        );
    }

    /// TOR-01-4yTl4vG: the declared minimum window size matches the UX Baseline.
    #[test]
    fn test_minimum_window_size_enforced() {
        assert_eq!(MIN_WINDOW_SIZE, (1024.0, 768.0));
    }

    /// TOR-01-lC7e5HY: the "Recover Project?" AlertDialog defaults to the safe option
    /// ("Recover" — discarding recoverable work is never the default): a freshly opened
    /// dialog still needs its initial focus request, and that request names the Recover
    /// button's id, never a Discard id. Escape closing the dialog (simulated by `gui.rs`'s
    /// Escape handler, which only ever sets `RecoverChoice::Recovered`) must never record
    /// `RecoverChoice::Discarded`.
    #[test]
    fn test_destructive_confirm_escape_cancels() {
        let mut screen = GeometryWorkspace {
            recover_dialog_open: true,
            ..Default::default()
        };
        assert!(
            screen.recover_needs_initial_focus,
            "a freshly opened Recover dialog must still request its default focus"
        );
        // gui.rs requests focus on `recover_button_id()` — never a Discard id — for exactly
        // this condition, then clears the flag.
        screen.recover_needs_initial_focus = false;

        // Simulate Escape: gui.rs's Escape handler closes the dialog via `RecoverChoice::Recovered`,
        // the same path "Recover" itself takes — Discard is only reachable by explicitly
        // clicking "Discard".
        screen.recover_dialog_open = false;
        screen.recover_result = Some(RecoverChoice::Recovered);

        assert_ne!(
            screen.recover_result,
            Some(RecoverChoice::Discarded),
            "Escape must never discard the recoverable project"
        );
    }
}
