//! Small presentational pieces the help panel and the preset picker use: a section header (mono
//! label tag over a hairline rule), a pill chip, a segmented control and a text link. They
//! follow docs/design/brand.md with the theme tokens in `theme.rs`, and are kept here, behind
//! these four functions, so the shared component set can replace them without touching callers.

use crate::theme;

/// The blue accent text colour of the current theme.
pub fn accent(ui: &egui::Ui) -> egui::Color32 {
    theme::color32(theme::tokens_for(ui.visuals()).accent)
}

/// The muted text colour of the current theme.
pub fn muted(ui: &egui::Ui) -> egui::Color32 {
    theme::color32(theme::tokens_for(ui.visuals()).mid)
}

/// What a label tag shows for `text` (upper case), for tests that look for it on screen.
pub fn tag_text(text: &str) -> String {
    text.to_uppercase()
}

/// A mono, upper-case, letter-spaced blue label (brand "label tag"). The spacing is layout
/// spacing, so the text itself (and what a screen reader reads) stays the plain words.
pub fn tag(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &tag_text(text),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::monospace(11.0),
            color: accent(ui),
            extra_letter_spacing: 1.0,
            ..Default::default()
        },
    );
    ui.label(job)
}

/// A section header: label tag, then a hairline rule.
pub fn section_header(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    tag(ui, text);
    let rect = ui.available_rect_before_wrap();
    let y = ui.cursor().top() + 1.0;
    ui.painter().hline(
        rect.left()..=rect.right(),
        y,
        egui::Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color),
    );
    ui.add_space(4.0);
}

/// A pill chip with a 1 px border; `selected` fills it with the accent. Clickable and
/// focusable when `interactive`.
pub fn chip(ui: &mut egui::Ui, text: &str, selected: bool, interactive: bool) -> egui::Response {
    let tokens = theme::tokens_for(ui.visuals());
    let (fg, bg) = if selected {
        (
            theme::color32(tokens.on_accent),
            theme::color32(tokens.accent),
        )
    } else {
        (theme::color32(tokens.ink), egui::Color32::TRANSPARENT)
    };
    let sense = if interactive {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_string(), egui::FontId::proportional(12.5), fg);
    let size = galley.size() + egui::vec2(16.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let stroke_color = if selected {
            theme::color32(tokens.accent)
        } else {
            theme::color32(tokens.line)
        };
        let radius = rect.height() / 2.0;
        ui.painter()
            .rect(rect, radius, bg, egui::Stroke::new(1.0_f32, stroke_color));
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                radius + 2.0,
                ui.visuals().selection.stroke,
            );
        }
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, fg);
    }
    let label = text.to_string();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &label)
    });
    response
}

/// A segmented control: one chip per option, `selected` marked. Returns the option clicked
/// this frame (keyboard: Tab to a segment, Enter or Space).
pub fn segmented(ui: &mut egui::Ui, options: &[String], selected: Option<usize>) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, option) in options.iter().enumerate() {
            if chip(ui, option, selected == Some(i), true).clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// Text styled as a link (accent colour, underlined on hover), keyboard-focusable.
pub fn link(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let color = accent(ui);
    let response = ui
        .add(egui::Label::new(egui::RichText::new(text).color(color)).sense(egui::Sense::click()));
    if response.hovered() || response.has_focus() {
        let rect = response.rect;
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.bottom(),
            egui::Stroke::new(1.0_f32, color),
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            2.0,
            ui.visuals().selection.stroke,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, text));
    response
}
