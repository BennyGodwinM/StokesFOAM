//! The preset picker: one chip per preset (a segmented row) plus "Custom" when the values on
//! screen match none, a Presets… menu (Save as my preset, Rename, Duplicate, Delete, Export,
//! Import), and the dialogs those open. Choosing a preset first shows "Show what this changes"
//! (field: current → preset); nothing changes until Apply.
//!
//! Dialogs are modal: a click-absorbing backdrop, focus placed on the safe option (Cancel) on
//! open and held inside the dialog, Escape cancels, and focus returns to the invoking control
//! on close (UX Baseline "Keyboard & focus", "Destructive actions").

use super::apply::{diff, matches, FieldChange, PresetTarget};
use super::library;
use super::model::{Preset, PresetKind};
use crate::help::components::{chip, muted, tag};
use crate::help::{info, ui_fmt, ui_text};

#[derive(Clone, Debug, Default, PartialEq)]
enum Dialog {
    #[default]
    None,
    Diff {
        name: String,
    },
    SaveAs {
        name: String,
        error: Option<String>,
    },
    Rename {
        old: String,
        name: String,
        error: Option<String>,
    },
    Delete {
        name: String,
    },
}

#[derive(Clone, Debug, Default)]
struct PickerState {
    dialog: Dialog,
    /// Set the frame a dialog opens: focus goes to its safe option once.
    focus_pending: bool,
    /// The control that opened the dialog, to give focus back on close.
    invoker: Option<egui::Id>,
    /// The preset the menu acts on (the last chosen, else the matching one).
    chosen: Option<String>,
    /// The last outcome: (text, is_error).
    status: Option<(String, bool)>,
}

fn state_id(kind: PresetKind) -> egui::Id {
    egui::Id::new(("stokesfoam.presets.picker", kind.key()))
}

/// The id of the chip for preset `name` (tests and focus return use it).
pub fn chip_id(kind: PresetKind, name: &str) -> egui::Id {
    egui::Id::new(("stokesfoam.presets.chip", kind.key(), name.to_string()))
}

/// The id of the Save as / Rename dialog's name field.
pub fn name_field_id(kind: PresetKind) -> egui::Id {
    egui::Id::new(("stokesfoam.presets.name", kind.key()))
}

/// Whether any preset dialog is open (the app holds its own shortcuts and F1 while one is).
pub fn dialog_open(ctx: &egui::Context) -> bool {
    PresetKind::ALL.iter().any(|k| {
        ctx.data(|d| d.get_temp::<PickerState>(state_id(*k)))
            .is_some_and(|s| s.dialog != Dialog::None)
    })
}

/// A file the next Export/Import uses instead of the native file dialog (tests).
pub fn set_test_file(ctx: &egui::Context, path: std::path::PathBuf) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("stokesfoam.presets.test_file"), path));
}

fn pick_file(ctx: &egui::Context, save_name: Option<&str>) -> Option<std::path::PathBuf> {
    if let Some(p) = ctx.data_mut(|d| {
        d.remove_temp::<std::path::PathBuf>(egui::Id::new("stokesfoam.presets.test_file"))
    }) {
        return Some(p);
    }
    let dialog = rfd::FileDialog::new().add_filter("StokesFOAM preset", &["toml"]);
    match save_name {
        Some(name) => dialog.set_file_name(format!("{name}.toml")).save_file(),
        None => dialog.pick_file(),
    }
}

/// What the picker did this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerOutcome {
    None,
    /// A preset was applied to the target.
    Applied(String),
}

/// The preset row for `target`. `help_id` is the screen-specific ⓘ topic.
pub fn picker(
    ui: &mut egui::Ui,
    target: &mut dyn PresetTarget,
    help_id: &'static str,
) -> PickerOutcome {
    let kind = target.kind();
    let ctx = ui.ctx().clone();
    let mut state: PickerState = ctx.data(|d| d.get_temp(state_id(kind))).unwrap_or_default();
    let lib = library(&ctx);
    let entries: Vec<(Preset, bool)> = lib
        .lock()
        .map(|l| {
            l.of_kind(kind)
                .into_iter()
                .map(|e| (e.preset.clone(), e.builtin))
                .collect()
        })
        .unwrap_or_default();
    let unavailable = target.unavailable();
    let matching = entries
        .iter()
        .find(|(p, _)| unavailable.is_none() && matches(&*target, &p.values))
        .map(|(p, _)| p.name.clone());
    let mut outcome = PickerOutcome::None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        tag(ui, ui_text("presets.heading"));
        info(ui, help_id);
        ui.add_space(4.0);
        for (preset, builtin) in &entries {
            let selected = matching.as_deref() == Some(preset.name.as_str());
            let response = ui
                .push_id(chip_id(kind, &preset.name), |ui| {
                    chip(ui, &preset.name, selected, unavailable.is_none())
                })
                .inner;
            let mut hover = preset.description.clone();
            if *builtin {
                hover = format!("{hover} ({})", ui_text("presets.builtin_tag"));
            }
            let response = response.on_hover_text(hover);
            if response.clicked() {
                state.chosen = Some(preset.name.clone());
                state.invoker = Some(response.id);
                state.dialog = Dialog::Diff {
                    name: preset.name.clone(),
                };
                state.focus_pending = true;
            }
        }
        if matching.is_none() && unavailable.is_none() {
            chip(ui, ui_text("presets.custom"), true, false)
                .on_hover_text(ui_text("presets.custom_hover"));
        }
        ui.add_space(6.0);
        let menu = ui.menu_button(ui_text("presets.manage"), |ui| {
            menu_items(ui, &mut state, target, &entries, matching.as_deref(), kind);
        });
        if state.invoker.is_none() || state.dialog == Dialog::None {
            state.invoker = Some(menu.response.id);
        }
    });

    if let Some(what) = &unavailable {
        ui.label(
            egui::RichText::new(ui_fmt("presets.unavailable", &[("what", what)]))
                .small()
                .color(muted(ui)),
        );
    }
    if let Some((text, is_error)) = &state.status {
        let color = if *is_error {
            ui.visuals().error_fg_color
        } else {
            muted(ui)
        };
        ui.label(egui::RichText::new(text).small().color(color));
    }
    let load_problems: Vec<String> = lib
        .lock()
        .map(|l| l.load_problems.iter().map(|e| e.to_string()).collect())
        .unwrap_or_default();
    for problem in load_problems {
        ui.label(
            egui::RichText::new(problem)
                .small()
                .color(ui.visuals().error_fg_color),
        );
    }

    if state.dialog != Dialog::None {
        if let Some(applied) = dialogs(&ctx, &mut state, target, &entries) {
            outcome = PickerOutcome::Applied(applied);
        }
    }
    ctx.data_mut(|d| d.insert_temp(state_id(kind), state));
    outcome
}

fn menu_items(
    ui: &mut egui::Ui,
    state: &mut PickerState,
    target: &dyn PresetTarget,
    entries: &[(Preset, bool)],
    matching: Option<&str>,
    kind: PresetKind,
) {
    let chosen = state
        .chosen
        .clone()
        .filter(|c| entries.iter().any(|(p, _)| &p.name == c))
        .or_else(|| matching.map(str::to_string));
    let chosen_builtin = chosen
        .as_ref()
        .and_then(|c| entries.iter().find(|(p, _)| &p.name == c))
        .is_some_and(|(_, b)| *b);
    let ctx = ui.ctx().clone();
    let lib = library(&ctx);

    if crate::widgets::skippable::add_enabled_skippable(
        ui,
        target.unavailable().is_none(),
        egui::Button::new(ui_text("presets.save_as")),
    )
    .clicked()
    {
        state.dialog = Dialog::SaveAs {
            name: String::new(),
            error: None,
        };
        state.focus_pending = true;
        ui.close_menu();
    }
    ui.separator();
    let label = |key: &str| match &chosen {
        Some(c) => format!("{} ({c})", ui_text(key).trim_end_matches('…')),
        None => ui_text(key).to_string(),
    };
    let own = chosen.is_some() && !chosen_builtin;
    if crate::widgets::skippable::add_enabled_skippable(
        ui,
        own,
        egui::Button::new(label("presets.rename")),
    )
    .on_disabled_hover_text(ui_text("presets.readonly"))
    .clicked()
    {
        if let Some(c) = &chosen {
            state.dialog = Dialog::Rename {
                old: c.clone(),
                name: c.clone(),
                error: None,
            };
            state.focus_pending = true;
        }
        ui.close_menu();
    }
    if crate::widgets::skippable::add_enabled_skippable(
        ui,
        chosen.is_some(),
        egui::Button::new(label("presets.duplicate")),
    )
    .clicked()
    {
        if let Some(c) = &chosen {
            let result = lib
                .lock()
                .map_err(|_| String::new())
                .and_then(|mut l| l.duplicate(kind, c));
            state.status = Some(match result {
                Ok(name) => {
                    state.chosen = Some(name.clone());
                    (ui_fmt("presets.saved", &[("name", &name)]), false)
                }
                Err(e) => (e, true),
            });
        }
        ui.close_menu();
    }
    if crate::widgets::skippable::add_enabled_skippable(
        ui,
        own,
        egui::Button::new(label("presets.delete")),
    )
    .on_disabled_hover_text(ui_text("presets.readonly"))
    .clicked()
    {
        if let Some(c) = &chosen {
            state.dialog = Dialog::Delete { name: c.clone() };
            state.focus_pending = true;
        }
        ui.close_menu();
    }
    ui.separator();
    if crate::widgets::skippable::add_enabled_skippable(
        ui,
        chosen.is_some(),
        egui::Button::new(label("presets.export")),
    )
    .clicked()
    {
        ui.close_menu();
        if let Some(c) = &chosen {
            if let Some(path) = pick_file(&ctx, Some(c)) {
                let file = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let result = lib
                    .lock()
                    .map_err(|_| String::new())
                    .and_then(|l| l.export(kind, c, &path));
                state.status = Some(match result {
                    Ok(()) => (
                        ui_fmt("presets.exported", &[("name", c), ("file", &file)]),
                        false,
                    ),
                    Err(e) => (e, true),
                });
            }
        }
    }
    if ui.button(ui_text("presets.import")).clicked() {
        ui.close_menu();
        if let Some(path) = pick_file(&ctx, None) {
            let result = lib
                .lock()
                .map_err(|_| String::new())
                .and_then(|mut l| l.import(&path));
            state.status = Some(match result {
                Ok((k, name)) if k == kind => {
                    state.chosen = Some(name.clone());
                    (ui_fmt("presets.imported", &[("name", &name)]), false)
                }
                Ok((k, name)) => (
                    format!(
                        "{} It is a {} preset; it appears in that picker.",
                        ui_fmt("presets.imported", &[("name", &name)]),
                        k.key()
                    ),
                    false,
                ),
                Err(e) => (e, true),
            });
        }
    }
}

/// Keeps keyboard focus inside the dialog: if it left (Tab past the last control), it goes
/// back to the first (Tab) or last (Shift+Tab) control.
fn hold_focus(ctx: &egui::Context, order: &[egui::Id]) {
    if order.is_empty() {
        return;
    }
    let focused = ctx.memory(|m| m.focused());
    if focused.is_some_and(|f| !order.contains(&f)) {
        let shift = ctx.input(|i| i.modifiers.shift);
        let to = if shift {
            order[order.len() - 1]
        } else {
            order[0]
        };
        ctx.memory_mut(|m| m.request_focus(to));
    }
}

fn close(ctx: &egui::Context, state: &mut PickerState) {
    state.dialog = Dialog::None;
    if let Some(id) = state.invoker {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

/// Draws the open dialog; returns the applied preset's name if Apply was chosen.
fn dialogs(
    ctx: &egui::Context,
    state: &mut PickerState,
    target: &mut dyn PresetTarget,
    entries: &[(Preset, bool)],
) -> Option<String> {
    let kind = target.kind();
    let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if escape {
        close(ctx, state);
        return None;
    }
    crate::widgets::modal::backdrop(ctx, "stokesfoam.presets.backdrop");
    let focus_now = std::mem::take(&mut state.focus_pending);
    let mut applied = None;
    match state.dialog.clone() {
        Dialog::None => {}
        Dialog::Diff { name } => {
            let Some((preset, _)) = entries.iter().find(|(p, _)| p.name == name) else {
                close(ctx, state);
                return None;
            };
            let changes = diff(&*target, &preset.values);
            let title = ui_fmt("presets.diff_title", &[("name", &name)]);
            let mut choice = None;
            crate::widgets::modal::dialog_window(&title).show(ctx, |ui| {
                ui.set_max_width(520.0);
                if !preset.description.is_empty() {
                    ui.label(&preset.description);
                    ui.add_space(4.0);
                }
                match &changes {
                    Ok(changes) if changes.is_empty() => {
                        ui.label(ui_text("presets.diff_none"));
                    }
                    Ok(changes) => {
                        ui.label(
                            egui::RichText::new(ui_text("presets.diff_intro"))
                                .small()
                                .color(muted(ui)),
                        );
                        diff_table(ui, changes);
                    }
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let cancel = ui.add(egui::Button::new(ui_text("presets.cancel")));
                    let can_apply = changes.as_ref().is_ok_and(|c| !c.is_empty());
                    let apply = crate::widgets::skippable::add_enabled_skippable(
                        ui,
                        can_apply,
                        egui::Button::new(ui_text("presets.apply")),
                    );
                    if focus_now {
                        cancel.request_focus();
                    }
                    hold_focus(
                        ui.ctx(),
                        &if can_apply {
                            vec![cancel.id, apply.id]
                        } else {
                            vec![cancel.id]
                        },
                    );
                    if cancel.clicked() {
                        choice = Some(false);
                    }
                    if apply.clicked() {
                        choice = Some(true);
                    }
                });
            });
            match choice {
                Some(true) => {
                    match target.apply(&preset.values) {
                        Ok(()) => {
                            let key = if kind == PresetKind::Run {
                                "presets.applied_run"
                            } else {
                                "presets.applied"
                            };
                            state.status = Some((ui_fmt(key, &[("name", &name)]), false));
                            applied = Some(name.clone());
                        }
                        Err(e) => {
                            state.status =
                                Some((ui_fmt("presets.problem", &[("problem", &e)]), true));
                        }
                    }
                    close(ctx, state);
                }
                Some(false) => close(ctx, state),
                None => {}
            }
        }
        Dialog::SaveAs { name, error } | Dialog::Rename { name, error, .. } => {
            let renaming = match &state.dialog {
                Dialog::Rename { old, .. } => Some(old.clone()),
                _ => None,
            };
            let title = match &renaming {
                Some(old) => ui_fmt("presets.rename_title", &[("name", old)]),
                None => ui_text("presets.save_title").to_string(),
            };
            let mut text = name;
            let mut error = error;
            let mut submit = false;
            let mut cancel_clicked = false;
            crate::widgets::modal::dialog_window(&title).show(ctx, |ui| {
                let label = ui.label(ui_text("presets.name_label"));
                let field = ui
                    .add(
                        egui::TextEdit::singleline(&mut text)
                            .id(name_field_id(kind))
                            .desired_width(280.0)
                            .char_limit(super::model::MAX_NAME_CHARS),
                    )
                    .labelled_by(label.id);
                if focus_now || (error.is_some() && submit) {
                    field.request_focus();
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if let Some(e) = &error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let cancel = ui.button(ui_text("presets.cancel"));
                    let save = ui.add(
                        egui::Button::new(ui_text("presets.save"))
                            .fill(ui.visuals().selection.bg_fill),
                    );
                    hold_focus(ui.ctx(), &[field.id, cancel.id, save.id]);
                    cancel_clicked = cancel.clicked();
                    submit |= save.clicked();
                });
            });
            if cancel_clicked {
                close(ctx, state);
                return None;
            }
            if submit {
                let lib = library(ctx);
                let result = match &renaming {
                    Some(old) => lib
                        .lock()
                        .map_err(|_| String::new())
                        .and_then(|mut l| l.rename(kind, old, &text)),
                    None => target
                        .capture()
                        .map_err(|what| ui_fmt("presets.unavailable", &[("what", &what)]))
                        .and_then(|values| {
                            lib.lock().map_err(|_| String::new()).and_then(|mut l| {
                                l.save_new(Preset {
                                    name: text.clone(),
                                    description: String::new(),
                                    values,
                                })
                            })
                        }),
                };
                match result {
                    Ok(()) => {
                        state.chosen = Some(text.trim().to_string());
                        state.status =
                            Some((ui_fmt("presets.saved", &[("name", text.trim())]), false));
                        close(ctx, state);
                        return None;
                    }
                    Err(e) => {
                        error = Some(e);
                        ctx.memory_mut(|m| m.request_focus(name_field_id(kind)));
                    }
                }
            }
            match &mut state.dialog {
                Dialog::SaveAs { name, error: e } | Dialog::Rename { name, error: e, .. } => {
                    *name = text;
                    *e = error;
                }
                _ => {}
            }
        }
        Dialog::Delete { name } => {
            let title = ui_fmt("presets.delete_title", &[("name", &name)]);
            let mut choice = None;
            crate::widgets::modal::dialog_window(&title).show(ctx, |ui| {
                ui.label(ui_text("presets.delete_body"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    // Cancel first and focused: the safe option is the default.
                    let cancel = ui.button(ui_text("presets.cancel"));
                    let delete = ui.add(egui::Button::new(
                        egui::RichText::new(ui_text("presets.delete_confirm"))
                            .color(ui.visuals().error_fg_color),
                    ));
                    if focus_now {
                        cancel.request_focus();
                    }
                    hold_focus(ui.ctx(), &[cancel.id, delete.id]);
                    if cancel.clicked() {
                        choice = Some(false);
                    }
                    if delete.clicked() {
                        choice = Some(true);
                    }
                });
            });
            match choice {
                Some(true) => {
                    let result = library(ctx)
                        .lock()
                        .map_err(|_| String::new())
                        .and_then(|mut l| l.delete(kind, &name));
                    state.status = Some(match result {
                        Ok(()) => {
                            state.chosen = None;
                            state.invoker = None;
                            (ui_fmt("presets.deleted", &[("name", &name)]), false)
                        }
                        Err(e) => (e, true),
                    });
                    close(ctx, state);
                }
                Some(false) => close(ctx, state),
                None => {}
            }
        }
    }
    applied
}

/// The "Show what this changes" table: field | current → preset.
fn diff_table(ui: &mut egui::Ui, changes: &[FieldChange]) {
    egui::Grid::new("stokesfoam.presets.diff")
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.label(egui::RichText::new(ui_text("presets.diff_field")).strong());
            ui.label(egui::RichText::new(ui_text("presets.diff_current")).strong());
            ui.label(egui::RichText::new(ui_text("presets.diff_preset")).strong());
            ui.end_row();
            for c in changes {
                ui.label(&c.field);
                ui.label(egui::RichText::new(&c.current).monospace().color(muted(ui)));
                ui.label(egui::RichText::new(format!("→ {}", c.preset)).monospace());
                ui.end_row();
            }
        });
}
