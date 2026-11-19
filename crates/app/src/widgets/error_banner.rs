//! A generic on-screen error banner: every instance names the problem AND the next user
//! action (CLAUDE.md Tool Hygiene "Error message standard"; TOR-01-zunCHHB).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorBanner {
    pub problem: String,
    pub next_action: String,
    /// Label of the banner's one action button.
    pub action_label: String,
}

impl ErrorBanner {
    pub fn new(
        problem: impl Into<String>,
        next_action: impl Into<String>,
        action_label: impl Into<String>,
    ) -> Self {
        Self {
            problem: problem.into(),
            next_action: next_action.into(),
            action_label: action_label.into(),
        }
    }

    /// The WSL2-unreachable condition this epic demonstrates the banner with, driven by the
    /// stub backend's forced-failure mode (see `wsl2_bridge::Backend::Error::Unreachable`).
    pub fn wsl2_unreachable(distribution: &str) -> Self {
        Self::new(
            format!("WSL2 distribution '{distribution}' was not found."),
            "Open Settings > OpenFOAM to choose a distribution.",
            "Open Settings > OpenFOAM",
        )
    }

    /// TOR-04-g5MAzhl: the exact wording Run & Monitoring (S-04) shows when the solver process
    /// stops unexpectedly because its WSL2 distribution became unreachable.
    pub fn solver_stopped_unexpectedly() -> Self {
        Self::new(
            "The solver process stopped unexpectedly: WSL2 distribution became unreachable.",
            "Open Settings > OpenFOAM to check the distribution.",
            "Retry",
        )
    }

    /// TOR-04-g5MAzhl: a solver that ran and exited non-zero (a crash, a divergence, a bad
    /// dictionary) is named as exactly that — never as a lost WSL2 distribution — and points
    /// at the run's own solver log for the reason.
    pub fn solver_crashed(program: &str, code: i32) -> Self {
        Self::new(
            format!("The solver process stopped unexpectedly: {program} exited with code {code}."),
            "Click this run's row in Run History to open its solver log and see why, then click \
             Retry.",
            "Retry",
        )
    }

    /// The bridge found no OpenFOAM environment in the distribution: OpenFOAM is not installed
    /// there — named as that, not as a solver crash whose log would explain nothing. (There is
    /// no Settings screen to choose another installation yet, so the action is the install.)
    pub fn openfoam_not_installed(distribution: &str) -> Self {
        Self::new(
            format!(
                "Could not start the solver: OpenFOAM is not installed in WSL2 distribution \
                 '{distribution}'."
            ),
            "Install OpenFOAM v2406 in that distribution, then click Retry.",
            "Retry",
        )
    }

    /// The OpenFOAM environment loaded but `program` is not part of it: an incomplete install.
    pub fn openfoam_program_missing(distribution: &str, program: &str) -> Self {
        Self::new(
            format!(
                "Could not start the solver: {program} was not found in the OpenFOAM \
                 installation in WSL2 distribution '{distribution}'."
            ),
            "Reinstall the full OpenFOAM v2406 package in that distribution, then click Retry.",
            "Retry",
        )
    }

    /// The single-sentence form shown on screen: problem, then the next action.
    pub fn display_text(&self) -> String {
        format!("{} {}", self.problem, self.next_action)
    }

    /// Renders the banner; returns the action button's response so the caller decides what
    /// the action does.
    pub fn ui(&self, ui: &mut egui::Ui) -> egui::Response {
        ui.colored_label(ui.visuals().error_fg_color, &self.problem);
        ui.label(&self.next_action);
        ui.button(&self.action_label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-zunCHHB: user-facing error messages on screen name the problem AND the next
    /// user action.
    #[test]
    fn test_named_error_and_next_action() {
        let banner = ErrorBanner::wsl2_unreachable("Ubuntu");
        let text = banner.display_text();
        assert!(
            text.contains("WSL2 distribution 'Ubuntu' was not found."),
            "missing problem: {text}"
        );
        assert!(
            text.contains("Open Settings > OpenFOAM to choose a distribution."),
            "missing next action: {text}"
        );
    }

    /// TOR-04-g5MAzhl: the exact text named by the TOR and the S-04 wireframe.
    #[test]
    fn test_solver_stopped_unexpectedly_exact_text() {
        let banner = ErrorBanner::solver_stopped_unexpectedly();
        assert_eq!(
            banner.display_text(),
            "The solver process stopped unexpectedly: WSL2 distribution became unreachable. \
             Open Settings > OpenFOAM to check the distribution."
        );
        assert_eq!(banner.action_label, "Retry");
    }
}
