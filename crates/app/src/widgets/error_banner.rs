//! A generic on-screen error banner: every instance names the problem AND the next user
//! action (CLAUDE.md Tool Hygiene "Error message standard"; TOR-01-zunCHHB).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorBanner {
    pub problem: String,
    pub next_action: String,
}

impl ErrorBanner {
    pub fn new(problem: impl Into<String>, next_action: impl Into<String>) -> Self {
        Self {
            problem: problem.into(),
            next_action: next_action.into(),
        }
    }

    /// The WSL2-unreachable condition this epic demonstrates the banner with, driven by the
    /// stub backend's forced-failure mode (see `wsl2_bridge::Backend::Error::Unreachable`).
    pub fn wsl2_unreachable(distribution: &str) -> Self {
        Self::new(
            format!("WSL2 distribution '{distribution}' was not found."),
            "Open Settings > OpenFOAM to choose a distribution.",
        )
    }

    /// The single-sentence form shown on screen: problem, then the next action.
    pub fn display_text(&self) -> String {
        format!("{} {}", self.problem, self.next_action)
    }

    pub fn ui(&self, ui: &mut egui::Ui) {
        ui.colored_label(egui::Color32::from_rgb(0xC0, 0x40, 0x40), &self.problem);
        ui.label(&self.next_action);
        if ui.button("Open Settings > OpenFOAM").clicked() {
            // Wiring to the real Settings panel is a later epic's job; the skeleton only
            // proves the banner names the action.
        }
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
}
