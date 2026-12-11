//! The info icon (ⓘ) and the label-with-help row every hooked field uses.

use super::components;
use super::{catalog, request_topic, ui_text};

/// The icon's size: the body text height, so it sits on the label's line.
const ICON: f32 = 15.0;

/// The 1–3 line explanation shown on hover or keyboard focus: what it is, its unit, its
/// typical values and its effect.
fn tooltip_body(ui: &mut egui::Ui, topic: &catalog::HelpTopic) {
    ui.set_max_width(340.0);
    ui.label(egui::RichText::new(&topic.title).strong());
    ui.label(&topic.summary);
    let mut facts = Vec::new();
    if !topic.unit.is_empty() && topic.unit != "—" {
        facts.push(format!("{}: {}", ui_text("help.unit"), topic.unit));
    }
    facts.push(format!("{}: {}", ui_text("help.typical"), topic.typical));
    ui.label(egui::RichText::new(facts.join(" · ")).small());
    ui.label(egui::RichText::new(format!("{}: {}", ui_text("help.effect"), topic.effect)).small());
    if super::expert_on(ui.ctx()) && !topic.dictionary.is_empty() {
        ui.label(egui::RichText::new(&topic.dictionary).monospace().small());
    }
    ui.label(
        egui::RichText::new(ui_text("help.info_hover_more"))
            .small()
            .color(components::muted(ui)),
    );
}

/// A focusable ⓘ for help topic `id` (written `hid!(<id>)` by callers). Hover or focus shows the
/// short explanation; click, Enter or Space opens the help panel at the topic.
pub fn info(ui: &mut egui::Ui, id: &'static str) -> egui::Response {
    let topic = catalog().get(id);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::click());
    let title = topic.map_or(id, |t| t.title.as_str()).to_string();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Help: {title}"))
    });
    if ui.is_rect_visible(rect) {
        let active = response.hovered() || response.has_focus();
        let color = if active {
            components::accent(ui)
        } else {
            components::muted(ui)
        };
        let center = rect.center();
        ui.painter()
            .circle_stroke(center, ICON / 2.0 - 1.0, egui::Stroke::new(1.2_f32, color));
        ui.painter().text(
            center + egui::vec2(0.0, 0.5),
            egui::Align2::CENTER_CENTER,
            "i",
            egui::FontId::proportional(10.5),
            color,
        );
        if response.has_focus() {
            // UX Baseline: a visible focus indicator.
            ui.painter()
                .circle_stroke(center, ICON / 2.0 + 1.5, ui.visuals().selection.stroke);
        }
    }
    let response = match topic {
        Some(topic) => {
            if response.has_focus() && !response.hovered() {
                // Keyboard users get the same explanation on focus.
                egui::show_tooltip_for(
                    ui.ctx(),
                    ui.layer_id(),
                    response.id.with("focus_tip"),
                    &rect,
                    |ui| tooltip_body(ui, topic),
                );
            }
            response.on_hover_ui(|ui| tooltip_body(ui, topic))
        }
        None => response,
    };
    if response.clicked() {
        request_topic(ui.ctx(), id);
    }
    response
}

/// A field label followed by its ⓘ (and, in Expert mode, its OpenFOAM entry in mono). Returns
/// the label's response, for `labelled_by` on the field.
pub fn label_with_info(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    id: &'static str,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let label = ui.label(text);
        info(ui, id);
        if super::expert_on(ui.ctx()) {
            if let Some(entry) = catalog().get(id).map(|t| short_entry(&t.dictionary)) {
                if !entry.is_empty() {
                    ui.label(
                        egui::RichText::new(entry)
                            .monospace()
                            .size(11.0)
                            .color(components::muted(ui)),
                    );
                }
            }
        }
        label
    })
    .inner
}

/// The dictionary entry without its file part: `addLayersControls.expansionRatio` from
/// `snappyHexMeshDict › addLayersControls.expansionRatio`.
pub fn short_entry(dictionary: &str) -> &str {
    dictionary
        .rsplit_once('›')
        .map_or(dictionary, |(_, entry)| entry)
        .trim()
}

/// A read-only table of advanced entries: the OpenFOAM name in mono, the written value, the
/// help icon. `rows` are (help id, value) pairs.
pub fn dict_rows(ui: &mut egui::Ui, grid_id: &str, rows: &[(&'static str, String)]) {
    egui::Grid::new(grid_id)
        .num_columns(3)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for (id, value) in rows {
                let name = catalog()
                    .get(id)
                    .map(|t| short_entry(&t.dictionary).to_string())
                    .unwrap_or_else(|| id.to_string());
                ui.label(egui::RichText::new(name).monospace().size(12.0));
                ui.label(egui::RichText::new(value).monospace().size(12.0));
                info(ui, id);
                ui.end_row();
            }
        });
}
