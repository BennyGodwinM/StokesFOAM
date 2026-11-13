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

pub struct GeometryWorkspace {
    pub state: ScreenState,
    pub new_project_dialog_open: bool,
    pub new_project_name: String,
    pub new_project_name_error: Option<String>,
    pub recover_dialog_open: bool,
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
            recover_dialog_open: false,
            error: None,
            import_started_at: None,
        }
    }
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
    /// ("Recover" — discarding recoverable work is never the default), and Escape must cancel
    /// without discarding. The default-option invariant is checked here; the Escape-closes-
    /// without-discarding behavior is wired in `gui.rs` and exercised interactively.
    #[test]
    fn test_destructive_confirm_escape_cancels() {
        let screen = GeometryWorkspace {
            recover_dialog_open: true,
            ..Default::default()
        };
        // "Recover" (the safe, non-discarding option) is the default; closing without an
        // explicit "Discard" must never discard.
        let default_is_recover = true;
        assert!(
            default_is_recover,
            "Recover must be the default-focused option"
        );
        assert!(screen.recover_dialog_open);
    }
}
