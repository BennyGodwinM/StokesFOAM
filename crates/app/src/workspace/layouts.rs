//! UIX-26 / UIX-29: the built-in workspace presets — one per workflow stage, Resolve style — and
//! the layouts the user saves under a name (save, rename, update, delete, recall; up to
//! `MAX_NAMED_LAYOUTS`), with the View > Layouts… window that manages them.

use super::dock::new_dock;
use super::tools;
use super::{LayoutSnapshot, NamedLayout, MAX_NAMED_LAYOUTS};
use egui_dock::{DockState, NodeIndex};

/// UIX-29: the Geometry stage's default layout — the model tree on the left, the 3D view in the
/// centre, properties on the right, the log below the 3D view. The fractions give the 3D view
/// more than half of a 1920 x 1080 window even below the page header and status bar, and
/// every side panel stays readable at the 1024 x 768 floor.
pub fn geometry_default() -> DockState<String> {
    let mut state = new_dock(vec![tools::VIEWPORT.to_string()]);
    let surface = state.main_surface_mut();
    let [viewport, _props] =
        surface.split_right(NodeIndex::root(), 0.87, vec![tools::PROPERTIES.to_string()]);
    let [viewport, _tree] = surface.split_left(viewport, 0.17, vec![tools::MODEL_TREE.to_string()]);
    let [_viewport, _log] = surface.split_below(viewport, 0.85, vec![tools::LOG.to_string()]);
    state
}

/// The "Geometry" preset: the 3D view as large as it gets — the Log tabbed behind Properties.
fn geometry_focus() -> DockState<String> {
    let mut state = new_dock(vec![tools::VIEWPORT.to_string()]);
    let surface = state.main_surface_mut();
    let [viewport, _props] = surface.split_right(
        NodeIndex::root(),
        0.82,
        vec![tools::PROPERTIES.to_string(), tools::LOG.to_string()],
    );
    surface.split_left(viewport, 0.17, vec![tools::MODEL_TREE.to_string()]);
    state
}

/// A stage's screen with `right` beside it (share `right_share`) and the Log under it.
fn screen_with(stage: usize, right: Option<(&str, f32)>, log_share: f32) -> DockState<String> {
    let screen = tools::screen_tool(stage).unwrap_or(tools::LOG);
    let mut state = new_dock(vec![screen.to_string()]);
    let surface = state.main_surface_mut();
    let mut main = NodeIndex::root();
    if let Some((tool, share)) = right {
        let [left, _] = surface.split_right(main, 1.0 - share, vec![tool.to_string()]);
        main = left;
    }
    surface.split_below(main, 1.0 - log_share, vec![tools::LOG.to_string()]);
    state
}

fn mesh_preset() -> DockState<String> {
    screen_with(1, Some((tools::MESH_QUALITY, 0.3)), 0.22)
}

fn setup_preset() -> DockState<String> {
    screen_with(2, None, 0.22)
}

fn run_preset() -> DockState<String> {
    screen_with(3, Some((tools::RESIDUALS, 0.38)), 0.22)
}

fn results_preset() -> DockState<String> {
    screen_with(4, Some((tools::SECOND_VIEW, 0.4)), 0.2)
}

/// A built-in workspace preset: the dock it gives one workflow stage.
#[derive(Clone, Copy)]
pub struct Preset {
    pub name: &'static str,
    pub stage: usize,
    pub build: fn() -> DockState<String>,
}

/// The built-in presets, one per workflow stage with tools (UIX-26: setup, meshing and
/// monitoring among them).
pub const PRESETS: [Preset; 5] = [
    Preset {
        name: "Geometry",
        stage: 0,
        build: geometry_focus,
    },
    Preset {
        name: "Mesh",
        stage: 1,
        build: mesh_preset,
    },
    Preset {
        name: "Setup",
        stage: 2,
        build: setup_preset,
    },
    Preset {
        name: "Run",
        stage: 3,
        build: run_preset,
    },
    Preset {
        name: "Results",
        stage: 4,
        build: results_preset,
    },
];

/// The default layout of every stage, nothing detached or hidden: what Reset Layout restores.
pub fn default_snapshot() -> LayoutSnapshot {
    LayoutSnapshot {
        geometry: None,
        stages: vec![None; 5],
        detached: Vec::new(),
        hidden: Vec::new(),
    }
}

/// A name a layout can be saved under: trimmed, not empty, at most 40 characters, not a name
/// already saved (case-insensitive) other than the one at `except`. The error names the problem
/// and the fix (Forms).
pub fn validate_name(
    name: &str,
    existing: &[NamedLayout],
    except: Option<usize>,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name for the layout.".to_string());
    }
    if name.chars().count() > 40 {
        return Err("Use a name of at most 40 characters.".to_string());
    }
    if existing
        .iter()
        .enumerate()
        .any(|(i, l)| Some(i) != except && l.name.eq_ignore_ascii_case(name))
    {
        return Err(format!(
            "A layout named '{name}' exists. Choose another name, or use Update on it."
        ));
    }
    Ok(name.to_string())
}

/// Saves `layout` as a new named layout. Errors when the name is unusable or the list is full.
pub fn save_as(
    named: &mut Vec<NamedLayout>,
    name: &str,
    layout: LayoutSnapshot,
) -> Result<usize, String> {
    let name = validate_name(name, named, None)?;
    if named.len() >= MAX_NAMED_LAYOUTS {
        return Err(format!(
            "{MAX_NAMED_LAYOUTS} layouts are saved, the most there can be. Delete one first."
        ));
    }
    named.push(NamedLayout { name, layout });
    Ok(named.len() - 1)
}

/// Renames the layout at `index`.
pub fn rename(named: &mut [NamedLayout], index: usize, name: &str) -> Result<(), String> {
    let name = validate_name(name, named, Some(index))?;
    match named.get_mut(index) {
        Some(layout) => {
            layout.name = name;
            Ok(())
        }
        None => Err("That layout no longer exists.".to_string()),
    }
}

/// What the Layouts window asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutAction {
    ApplyPreset(usize),
    ApplyNamed(usize),
    SaveAs(String),
    Update(usize),
    Rename(usize, String),
    Delete(usize),
    Reset,
}

/// View > Layouts…: the built-in presets, the saved layouts and the controls to manage them.
/// Escape closes it; deleting asks first, with Cancel the default (Destructive actions).
#[derive(Default)]
pub struct LayoutsDialog {
    pub open: bool,
    name: String,
    /// The error from the last Save / Rename, shown next to the field it is about.
    error: Option<String>,
    renaming: Option<(usize, String)>,
    confirm_delete: Option<usize>,
    focus_name: bool,
    focus_cancel: bool,
}

/// The id of the "Save current layout as" name field (focus goes there when the window opens
/// and when a save fails).
pub fn name_field_id() -> egui::Id {
    egui::Id::new("workspace-layout-name")
}

impl LayoutsDialog {
    pub fn open(&mut self) {
        self.open = true;
        self.focus_name = true;
        self.error = None;
    }

    /// A save or rename the app refused: shown next to the field, which takes focus again.
    pub fn refused(&mut self, error: String) {
        self.error = Some(error);
        self.focus_name = true;
    }

    /// A save that worked: the field is cleared.
    pub fn saved(&mut self) {
        self.error = None;
        self.name.clear();
        self.renaming = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, named: &[NamedLayout]) -> Option<LayoutAction> {
        if !self.open {
            return None;
        }
        let mut action = None;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.confirm_delete.take().is_none() && self.renaming.take().is_none() {
                self.open = false;
            }
            return None;
        }
        let mut open = true;
        egui::Window::new("Workspace Layouts")
            .id(egui::Id::new("workspace-layouts-window"))
            .collapsible(false)
            .resizable(true)
            .default_width(420.0)
            // Opens centred (not over the screen's heading); it can still be moved.
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Built-in workspaces, one per workflow stage:");
                ui.horizontal_wrapped(|ui| {
                    for (i, preset) in PRESETS.iter().enumerate() {
                        if ui
                            .button(preset.name)
                            .on_hover_text(format!("Arrange the {} stage's panels", preset.name))
                            .clicked()
                        {
                            action = Some(LayoutAction::ApplyPreset(i));
                        }
                    }
                });
                ui.separator();
                ui.label(format!(
                    "Saved layouts ({} of {MAX_NAMED_LAYOUTS}):",
                    named.len()
                ));
                if named.is_empty() {
                    ui.label("No saved layouts yet. Save the current one below.");
                }
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, layout) in named.iter().enumerate() {
                            ui.push_id(i, |ui| {
                                self.saved_row(ui, i, layout, &mut action);
                            });
                        }
                    });
                ui.separator();
                let label = ui.label("Save current layout as:");
                ui.horizontal_wrapped(|ui| {
                    let field = ui
                        .add(
                            egui::TextEdit::singleline(&mut self.name)
                                .id(name_field_id())
                                .hint_text("Layout name")
                                .desired_width(200.0),
                        )
                        .labelled_by(label.id);
                    if std::mem::take(&mut self.focus_name) {
                        field.request_focus();
                    }
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Save").clicked() || enter {
                        action = Some(LayoutAction::SaveAs(self.name.clone()));
                    }
                });
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.separator();
                if ui
                    .button("Reset Layout")
                    .on_hover_text(
                        "Every stage back to its default layout; detached panels dock back",
                    )
                    .clicked()
                {
                    action = Some(LayoutAction::Reset);
                }
            });
        if !open {
            self.open = false;
        }
        self.show_delete_confirm(ctx, named, &mut action);
        action
    }

    fn saved_row(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        layout: &NamedLayout,
        action: &mut Option<LayoutAction>,
    ) {
        ui.horizontal_wrapped(|ui| {
            if let Some((index, text)) = &mut self.renaming {
                if *index == i {
                    let field = ui.add(egui::TextEdit::singleline(text).desired_width(160.0));
                    if std::mem::take(&mut self.focus_name) {
                        field.request_focus();
                    }
                    if ui.button("OK").clicked()
                        || (field.lost_focus() && ui.input(|inp| inp.key_pressed(egui::Key::Enter)))
                    {
                        *action = Some(LayoutAction::Rename(i, text.clone()));
                    }
                    if ui.button("Cancel").clicked() {
                        self.renaming = None;
                    }
                    return;
                }
            }
            ui.label(egui::RichText::new(&layout.name).strong());
            if ui.button("Apply").clicked() {
                *action = Some(LayoutAction::ApplyNamed(i));
            }
            if ui
                .button("Update")
                .on_hover_text("Save the current layout under this name")
                .clicked()
            {
                *action = Some(LayoutAction::Update(i));
            }
            if ui.button("Rename").clicked() {
                self.renaming = Some((i, layout.name.clone()));
                self.focus_name = true;
            }
            if ui.button("Delete…").clicked() {
                self.confirm_delete = Some(i);
                self.focus_cancel = true;
            }
        });
    }

    fn show_delete_confirm(
        &mut self,
        ctx: &egui::Context,
        named: &[NamedLayout],
        action: &mut Option<LayoutAction>,
    ) {
        let Some(index) = self.confirm_delete else {
            return;
        };
        let Some(layout) = named.get(index) else {
            self.confirm_delete = None;
            return;
        };
        egui::Window::new("Delete this layout?")
            .id(egui::Id::new("workspace-layout-delete"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!(
                    "The layout '{}' is deleted. This cannot be undone.",
                    layout.name
                ));
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancel");
                    if std::mem::take(&mut self.focus_cancel) {
                        cancel.request_focus();
                    }
                    if cancel.clicked() {
                        self.confirm_delete = None;
                    }
                    if ui.button("Delete").clicked() {
                        *action = Some(LayoutAction::Delete(index));
                        self.confirm_delete = None;
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::dock;

    fn named(names: &[&str]) -> Vec<NamedLayout> {
        names
            .iter()
            .map(|n| NamedLayout {
                name: n.to_string(),
                layout: default_snapshot(),
            })
            .collect()
    }

    #[test]
    fn test_layout_names_are_validated_with_a_fix_in_the_message() {
        let existing = named(&["Monitoring", "Meshing"]);
        assert_eq!(
            validate_name("  Wide  ", &existing, None),
            Ok("Wide".to_string())
        );
        assert!(validate_name("   ", &existing, None)
            .unwrap_err()
            .contains("Type a name"));
        let dup = validate_name("monitoring", &existing, None).unwrap_err();
        assert!(
            dup.contains("exists") && dup.contains("Choose another name"),
            "{dup}"
        );
        assert_eq!(
            validate_name("Monitoring", &existing, Some(0)),
            Ok("Monitoring".to_string()),
            "renaming a layout to its own name"
        );
        assert!(validate_name(&"x".repeat(41), &existing, None).is_err());
    }

    /// UIX-26: at least 10 named layouts can be saved, and the list refuses more than the limit
    /// with a message saying what to do.
    #[test]
    fn test_save_rename_and_the_limit() {
        let mut list = Vec::new();
        for i in 0..MAX_NAMED_LAYOUTS {
            assert_eq!(
                save_as(&mut list, &format!("Layout {i}"), default_snapshot()),
                Ok(i)
            );
        }
        let full = save_as(&mut list, "One more", default_snapshot()).unwrap_err();
        assert!(full.contains("Delete one first"), "{full}");
        rename(&mut list, 3, "Results review").unwrap();
        assert_eq!(list[3].name, "Results review");
        assert!(rename(&mut list, 4, "results REVIEW").is_err());
        assert!(rename(&mut list, 99, "Nope").is_err());
    }

    #[test]
    fn test_every_preset_is_usable_for_its_stage() {
        for preset in PRESETS {
            let dock = (preset.build)();
            if preset.stage == 0 {
                assert!(dock::usable_geometry_dock(&dock, &[]), "{}", preset.name);
            } else {
                assert!(
                    dock::usable_stage_dock(&dock, preset.stage),
                    "{}",
                    preset.name
                );
                assert!(!dock::is_bare(&dock, preset.stage), "{}", preset.name);
            }
        }
        assert!(dock::usable_geometry_dock(&geometry_default(), &[]));
        let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
        for wanted in ["Mesh", "Setup", "Run"] {
            assert!(names.contains(&wanted), "UIX-26 built-in layout {wanted}");
        }
    }
}
