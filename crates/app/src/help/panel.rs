//! The help side panel (F1) and the help controls in the workflow bar.
//!
//! The panel opens on the current screen's topic (F1) or on a field's topic (its ⓘ). It is not
//! modal: the screen stays usable beside it. F1 opened from the keyboard moves focus into the
//! panel's search field; Escape with focus in the panel closes it and returns focus to the
//! control that had it.

use super::catalog::{self, HelpTopic};
use super::components::{self, link, section_header};
use super::expert::{self, PrefsStore};
use super::preview::DictPreview;
use super::{take_requested_topic, ui_fmt, ui_text};
use std::path::PathBuf;

/// The panel's default and minimum widths: at the 1024 px window floor the screen keeps about
/// 650 px.
const PANEL_WIDTH: f32 = 340.0;
const PANEL_MIN_WIDTH: f32 = 280.0;

/// The id of the panel's search field (tests focus and read it).
pub fn search_field_id() -> egui::Id {
    egui::Id::new("stokesfoam.help.search")
}

/// Help state the app shell owns: the panel, the persisted Expert switch, and each screen's
/// dictionary preview.
pub struct HelpState {
    pub open: bool,
    /// The topic the panel shows.
    pub topic: String,
    /// Topics visited before this one (Back).
    back: Vec<String>,
    pub search: String,
    focus_search: bool,
    /// The control focused when F1 opened the panel; focused again when it closes.
    return_focus: Option<egui::Id>,
    pub prefs: PrefsStore,
    pub mesh_preview: DictPreview,
    pub case_preview: DictPreview,
    pub run_preview: DictPreview,
    /// The executable's folder, where the installer puts the offline guide.
    exe_dir: Option<PathBuf>,
    /// The preset library every picker uses (installed in the context each frame).
    pub presets: crate::presets::SharedLibrary,
    /// Keyboard focus was inside the panel at the end of the last frame (Escape closes it).
    focus_was_inside: bool,
    /// Help > Help Topics or the palette asked for the current screen's topic; acted on at the
    /// next `begin_frame`, where the screen on show is known.
    screen_help_requested: bool,
}

impl Default for HelpState {
    /// Nothing persists: in-memory preferences and built-in presets only.
    fn default() -> Self {
        Self::new(
            PrefsStore::default(),
            crate::presets::PresetLibrary::builtin_only(),
        )
    }
}

impl HelpState {
    /// Help state whose preferences and user presets live beside the app's state file, in
    /// `dir` (`help-prefs.json`, `presets/`).
    pub fn beside(dir: &std::path::Path) -> Self {
        Self::new(
            PrefsStore::at(Some(crate::state_file::StateFile::at(
                dir.join(super::expert::PREFS_FILE_NAME),
            ))),
            crate::presets::PresetLibrary::with_dir(
                dir.join(crate::presets::library::PRESETS_DIR_NAME),
            ),
        )
    }

    pub fn new(prefs: PrefsStore, presets: crate::presets::PresetLibrary) -> Self {
        Self {
            open: false,
            topic: super::screen_topic(0).to_string(),
            back: Vec::new(),
            search: String::new(),
            focus_search: false,
            return_focus: None,
            prefs,
            mesh_preview: DictPreview::default(),
            case_preview: DictPreview::default(),
            run_preview: DictPreview::default(),
            exe_dir: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(PathBuf::from)),
            presets: std::sync::Arc::new(std::sync::Mutex::new(presets)),
            focus_was_inside: false,
            screen_help_requested: false,
        }
    }

    /// Help > Help Topics (F1) and the palette's "Help Topics": opens the panel at the topic of
    /// the screen on show, at the start of the next frame. Unlike F1 it never closes the panel.
    pub fn request_screen_help(&mut self) {
        self.screen_help_requested = true;
    }

    /// Opens the panel at the topic of workflow tab `tab`, remembering the focused control.
    fn open_screen_help(&mut self, ctx: &egui::Context, tab: usize) {
        if !self.open {
            self.return_focus = ctx.memory(|m| m.focused());
        }
        self.back.clear();
        self.topic = super::screen_topic(tab).to_string();
        self.open = true;
        self.focus_search = true;
    }

    /// Opens the panel at `topic` (keeping the previous topic for Back).
    pub fn open_at(&mut self, topic: &str) {
        if self.open && self.topic != topic {
            self.back
                .push(std::mem::replace(&mut self.topic, topic.to_string()));
        } else {
            self.topic = topic.to_string();
        }
        self.open = true;
    }

    pub fn close(&mut self, ctx: &egui::Context) {
        self.open = false;
        self.back.clear();
        if let Some(id) = self.return_focus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// Start of frame: puts the Expert switch where every screen reads it, and handles F1 and
    /// info-icon requests. `tab` is the workflow tab on screen. Nothing happens while a modal
    /// dialog is open (its keys are its own).
    pub fn begin_frame(&mut self, ctx: &egui::Context, tab: usize, modal_open: bool) {
        expert::set_expert(ctx, self.prefs.prefs.expert);
        crate::presets::install(ctx, self.presets.clone());
        if let Some(topic) = take_requested_topic(ctx) {
            self.open_at(&topic);
        }
        if modal_open {
            self.screen_help_requested = false;
            return;
        }
        if std::mem::take(&mut self.screen_help_requested) {
            self.open_screen_help(ctx, tab);
        }
        let f1 = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1));
        if f1 {
            if self.open {
                self.close(ctx);
            } else {
                self.open_screen_help(ctx, tab);
            }
        }
    }

    /// The workflow-bar controls: "Help (F1)" and the Expert switch.
    pub fn chrome(&mut self, ui: &mut egui::Ui, tab: usize) {
        if ui
            .button(ui_text("help.button"))
            .on_hover_text(ui_text("help.button_hover"))
            .clicked()
        {
            if self.open {
                self.close(ui.ctx());
            } else {
                self.back.clear();
                self.topic = super::screen_topic(tab).to_string();
                self.open = true;
            }
        }
        expert::expert_toggle(ui, &mut self.prefs);
    }

    /// The side panel, when open. Call before the central panel.
    pub fn show(&mut self, ctx: &egui::Context, modal_open: bool) {
        if !self.open {
            self.focus_was_inside = false;
            return;
        }
        // Escape with focus inside the panel closes it. egui drops keyboard focus on Escape
        // before any widget runs, so where focus was is taken from the end of the last frame.
        if !modal_open
            && self.focus_was_inside
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.close(ctx);
            self.focus_was_inside = false;
            return;
        }
        let response = egui::SidePanel::right("stokesfoam_help_panel")
            .resizable(true)
            .default_width(PANEL_WIDTH)
            .min_width(PANEL_MIN_WIDTH)
            .show(ctx, |ui| {
                crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.body(ui));
                });
            });
        let panel = response.response.rect;
        self.focus_was_inside = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| panel.contains_rect(r.rect));
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            components::tag(ui, ui_text("help.panel_label"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(ui_text("help.close")).clicked() {
                    self.close(ui.ctx());
                }
                if !self.back.is_empty() && ui.button(ui_text("help.back")).clicked() {
                    if let Some(previous) = self.back.pop() {
                        self.topic = previous;
                    }
                }
            });
        });
        let label = ui.label(ui_text("help.search_label"));
        let search = ui
            .add(
                egui::TextEdit::singleline(&mut self.search)
                    .id(search_field_id())
                    .hint_text(ui_text("help.search_hint"))
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
        if std::mem::take(&mut self.focus_search) {
            search.request_focus();
        }
        let query = self.search.trim().to_string();
        if !query.is_empty() {
            let hits = catalog::catalog().search(&query);
            if hits.is_empty() {
                ui.label(ui_fmt("help.no_results", &[("query", &query)]));
            }
            let mut chosen = None;
            for hit in hits.iter().take(12) {
                if link(ui, &hit.title).clicked() {
                    chosen = Some(hit.id.clone());
                }
            }
            if let Some(id) = chosen {
                self.search.clear();
                self.open_at(&id);
            }
            ui.separator();
        }
        match catalog::catalog().get(&self.topic) {
            Some(topic) => {
                let topic = topic.clone();
                self.topic_body(ui, &topic);
            }
            None => {
                ui.label(ui_fmt("help.unknown_topic", &[("id", &self.topic)]));
            }
        }
    }

    fn topic_body(&mut self, ui: &mut egui::Ui, topic: &HelpTopic) {
        ui.add_space(6.0);
        // Not `ui.heading`: each screen has exactly one heading (UX Baseline "Navigation").
        ui.label(egui::RichText::new(&topic.title).size(19.0).strong());
        if topic.advanced {
            components::chip(ui, ui_text("help.advanced_tag"), false, false);
        }

        section_header(ui, ui_text("help.what"));
        ui.label(&topic.summary);
        ui.label(format!("{}: {}", ui_text("help.effect"), topic.effect));

        section_header(ui, ui_text("help.how"));
        if !topic.how_to_choose.is_empty() {
            ui.label(&topic.how_to_choose);
        }
        egui::Grid::new(("help_facts", &topic.id))
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                if !topic.unit.is_empty() {
                    ui.label(
                        egui::RichText::new(ui_text("help.unit")).color(components::muted(ui)),
                    );
                    ui.add(egui::Label::new(&topic.unit).wrap());
                    ui.end_row();
                }
                ui.label(egui::RichText::new(ui_text("help.typical")).color(components::muted(ui)));
                ui.add(egui::Label::new(&topic.typical).wrap());
                ui.end_row();
                ui.label(egui::RichText::new(ui_text("help.risk")).color(components::muted(ui)));
                ui.add(egui::Label::new(&topic.risk).wrap());
                ui.end_row();
            });
        if !topic.values.is_empty() {
            ui.add_space(4.0);
            egui::Grid::new(("help_values", &topic.id))
                .num_columns(2)
                .striped(true)
                .spacing([12.0, 3.0])
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(ui_text("help.values_case")).strong());
                    ui.label(egui::RichText::new(ui_text("help.values_value")).strong());
                    ui.end_row();
                    for [case, value] in &topic.values {
                        ui.label(case);
                        ui.label(egui::RichText::new(value).monospace());
                        ui.end_row();
                    }
                });
        }

        if !topic.theory.trim().is_empty() {
            section_header(ui, ui_text("help.theory"));
            // Equations keep their line layout: no wrapping, scrolled sideways if wide.
            egui::ScrollArea::horizontal()
                .id_source("help_theory")
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(topic.theory.trim())
                                .monospace()
                                .size(12.5),
                        )
                        .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
        }
        if !topic.dictionary.is_empty() {
            section_header(ui, ui_text("help.dictionary"));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&topic.dictionary)
                        .monospace()
                        .size(12.5),
                )
                .wrap(),
            );
        }
        if !topic.related.is_empty() {
            section_header(ui, ui_text("help.related"));
            let mut chosen = None;
            ui.horizontal_wrapped(|ui| {
                for id in &topic.related {
                    if let Some(related) = catalog::catalog().get(id) {
                        if link(ui, &related.title).clicked() {
                            chosen = Some(id.clone());
                        }
                        ui.label("·");
                    }
                }
            });
            if let Some(id) = chosen {
                self.open_at(&id);
            }
        }

        ui.add_space(8.0);
        let page = catalog::guide_page(&topic.guide);
        if link(ui, ui_text("help.learn_more"))
            .on_hover_text(ui_fmt("help.learn_more_hover", &[("page", &page)]))
            .clicked()
        {
            // INT-22: no network use unless the user asks; this is that ask.
            let url = catalog::guide_url(&topic.guide, self.exe_dir.as_deref());
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        ui.add_space(8.0);
    }
}
