//! Expert mode (UIX-37): one persisted switch that shows every screen's advanced options, their
//! OpenFOAM dictionary names, and the dictionary preview; and the per-section "Show advanced"
//! disclosure that does the same for one section. Both are off by default.
//!
//! The switch is kept in `help-prefs.json` beside the app's state file, written with the same
//! crash-safe `StateFile` (temp file, flush, rename, `.bak` copy).

use super::{components, ui_fmt, ui_text};
use crate::state_file::StateFile;
use serde::{Deserialize, Serialize};

/// The preferences file's name in the per-user app-data folder.
pub const PREFS_FILE_NAME: &str = "help-prefs.json";

fn expert_id() -> egui::Id {
    egui::Id::new("stokesfoam.help.expert")
}

/// Whether Expert mode is on for this window.
pub fn expert_on(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(expert_id()))
        .unwrap_or(false)
}

/// Turns Expert mode on or off for this window (not persisted; see `HelpPrefs`).
pub fn set_expert(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(expert_id(), on));
}

/// What the help system keeps between launches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HelpPrefs {
    pub expert: bool,
}

/// Loads and saves `HelpPrefs`. `None` file (tests, no app-data folder): nothing persists.
#[derive(Debug, Default)]
pub struct PrefsStore {
    file: Option<StateFile>,
    pub prefs: HelpPrefs,
    /// The last save's failure, shown under the toggle until the next successful save.
    pub problem: Option<String>,
}

impl PrefsStore {
    /// The store in the per-user app-data folder (`%APPDATA%\StokesFOAM\help-prefs.json`).
    pub fn in_app_data() -> Self {
        let file =
            dirs::config_dir().map(|d| StateFile::at(d.join("StokesFOAM").join(PREFS_FILE_NAME)));
        Self::at(file)
    }

    pub fn at(file: Option<StateFile>) -> Self {
        let prefs = file
            .as_ref()
            .and_then(|f| f.load::<HelpPrefs>())
            .unwrap_or_default();
        Self {
            file,
            prefs,
            problem: None,
        }
    }

    /// Sets Expert mode and saves it.
    pub fn set_expert(&mut self, on: bool) {
        if self.prefs.expert == on {
            return;
        }
        self.prefs.expert = on;
        if let Some(file) = &self.file {
            let bytes = serde_json::to_vec_pretty(&self.prefs).unwrap_or_default();
            match file.write(&bytes) {
                Ok(()) => self.problem = None,
                Err(e) => {
                    tracing::warn!("the help preferences could not be saved: {e}");
                    self.problem = Some(ui_fmt("expert.save_failed", &[("error", &e.to_string())]));
                }
            }
        }
    }
}

/// The Expert toggle (a checkbox with its hover explanation). Returns `true` when changed.
pub fn expert_toggle(ui: &mut egui::Ui, store: &mut PrefsStore) -> bool {
    let mut on = store.prefs.expert;
    let changed = ui
        .checkbox(&mut on, ui_text("expert.toggle"))
        .on_hover_text(ui_text("expert.toggle_hover"))
        .changed();
    if changed {
        store.set_expert(on);
        set_expert(ui.ctx(), on);
    }
    if let Some(problem) = &store.problem {
        ui.colored_label(ui.visuals().error_fg_color, problem);
    }
    changed
}

fn section_open_id(salt: &str) -> egui::Id {
    egui::Id::new(("stokesfoam.help.advanced_open", salt))
}

/// A per-section "Show advanced" disclosure (UIX-37: advanced options stay hidden until the
/// user turns them on for that panel). With Expert mode on the contents always show and the
/// toggle is not drawn. Returns whether the contents were shown.
pub fn advanced_section(
    ui: &mut egui::Ui,
    salt: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> bool {
    let expert = expert_on(ui.ctx());
    let id = section_open_id(salt);
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if !expert {
        let label = if open {
            ui_text("expert.hide_advanced")
        } else {
            ui_text("expert.show_advanced")
        };
        let response = ui.add(egui::Button::new(label).small());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, open, label)
        });
        if response.clicked() {
            open = !open;
            ui.ctx().data_mut(|d| d.insert_temp(id, open));
        }
    }
    if !(expert || open) {
        return false;
    }
    ui.indent(id.with("body"), |ui| {
        components::tag(ui, ui_text("help.advanced_tag"));
        add_contents(ui);
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_expert_prefs_round_trip_through_the_state_file() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-help-prefs-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let file = StateFile::at(dir.join(PREFS_FILE_NAME));
        let mut store = PrefsStore::at(Some(file.clone()));
        assert!(
            !store.prefs.expert,
            "Expert mode is off by default (UIX-37)"
        );
        store.set_expert(true);
        assert!(store.problem.is_none());
        let reloaded = PrefsStore::at(Some(file));
        assert!(reloaded.prefs.expert, "the switch survives a relaunch");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
