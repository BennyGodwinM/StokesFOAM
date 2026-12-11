//! The shared component kit: buttons, chips, section headers, empty states, toasts, progress,
//! segmented controls, switches, popovers, side panels and a sortable table. Every component
//! reads colours from `theme` tokens, sizes from the `theme` scales and motion from `motion`,
//! shows a visible focus ring, and paints text as ordinary text shapes so screens and tests
//! find it by its label.
//!
//! A disabled control takes no keyboard focus (it senses hover only), the same rule as
//! `widgets::skippable`.

use crate::icons::{self, Icon};
use crate::motion::{self, duration, Easing};
use crate::theme::{self, color32, font, radius, space, stroke, type_scale, Status, Tokens};
use egui::{
    Align2, Color32, Context, FontId, Id, Pos2, Rect, Response, Rounding, Sense, Stroke, Ui, Vec2,
    WidgetInfo, WidgetType,
};

fn tokens(ui: &Ui) -> Tokens {
    theme::tokens_for(ui.visuals())
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    egui::lerp(egui::Rgba::from(a)..=egui::Rgba::from(b), t).into()
}

fn rgb_with_alpha(c: theme::Rgb, alpha: f32) -> Color32 {
    color32(c).gamma_multiply(alpha.clamp(0.0, 1.0))
}

/// The keyboard focus ring: a 2 px accent outline `FOCUS_OFFSET` outside the control; it grows
/// in over `FAST` (`t` 0..=1). Drawn only while focused, never clipped by the control's rect.
pub fn paint_focus_ring(ui: &Ui, rect: Rect, rounding: f32, t: f32) {
    if t <= 0.0 {
        return;
    }
    let tk = tokens(ui);
    let grow = stroke::FOCUS_OFFSET * t + stroke::FOCUS / 2.0;
    ui.painter().rect_stroke(
        rect.expand(grow),
        Rounding::same(rounding + grow),
        Stroke::new(stroke::FOCUS, color32(tk.accent).gamma_multiply(t)),
    );
}

// ---- buttons -------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action of a screen or dialog (blue fill).
    Primary,
    /// The default for everything else (outlined).
    Secondary,
    /// Low emphasis: text only, a state layer on hover.
    Tertiary,
    /// An irreversible action (red fill). Never a dialog's default.
    Destructive,
}

/// A kit button. `enabled == false` draws it dimmed and takes no focus.
pub fn button(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
) -> Response {
    let tk = tokens(ui);
    let font_id = FontId::new(type_scale::BODY, font::semibold_family(ui.ctx()));
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font_id, Color32::WHITE);
    let icon_w = if icon.is_some() {
        theme::icon_size::SM + space::XS + 2.0
    } else {
        0.0
    };
    let pad_x = space::M + 2.0;
    let size = Vec2::new(
        (galley.size().x + icon_w + 2.0 * pad_x).max(ui.spacing().interact_size.x),
        ui.spacing().interact_size.y,
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, text));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let ctx = ui.ctx().clone();
    let (hover, press) = motion::hover_press(&ctx, response.id, &response);
    let focus = motion::focus_ring(&ctx, response.id, enabled && response.has_focus());

    let (base, fg, border) = match kind {
        ButtonKind::Primary => (
            color32(tk.accent_fill),
            color32(tk.on_accent),
            Color32::TRANSPARENT,
        ),
        ButtonKind::Secondary => (color32(tk.control), color32(tk.ink), color32(tk.line)),
        ButtonKind::Tertiary => (
            Color32::TRANSPARENT,
            color32(tk.accent),
            Color32::TRANSPARENT,
        ),
        ButtonKind::Destructive => (
            color32(tk.danger),
            color32(tk.on_danger),
            Color32::TRANSPARENT,
        ),
    };
    // State layers: a wash of the text colour over the fill.
    let layer = theme::state_layer::HOVER * hover
        + (theme::state_layer::PRESSED - theme::state_layer::HOVER) * press;
    let wash = match kind {
        ButtonKind::Tertiary => color32(tk.hover),
        _ => fg,
    };
    let fill = if kind == ButtonKind::Tertiary {
        lerp_color(base, wash, hover.max(press * 0.0))
    } else {
        lerp_color(base, wash, layer)
    };
    let opacity = if enabled {
        1.0
    } else {
        theme::state_layer::DISABLED_OPACITY
    };
    // Lift on hover: the painted body rises 1 px (its layout rect does not move).
    let paint_rect = rect.translate(Vec2::new(0.0, -hover * (1.0 - press)));
    let rounding = Rounding::same(radius::MD);
    let painter = ui.painter();
    painter.rect(
        paint_rect,
        rounding,
        fill.gamma_multiply(opacity),
        Stroke::new(stroke::HAIRLINE, border.gamma_multiply(opacity)),
    );
    let mut x = paint_rect.min.x + pad_x;
    let cy = paint_rect.center().y;
    if let Some(icon) = icon {
        let r = Rect::from_center_size(
            Pos2::new(x + theme::icon_size::SM / 2.0, cy),
            Vec2::splat(theme::icon_size::SM),
        );
        icons::paint(painter, icon, r, fg.gamma_multiply(opacity));
        x += icon_w;
    }
    painter.galley_with_override_text_color(
        Pos2::new(x, cy - galley.size().y / 2.0),
        galley,
        fg.gamma_multiply(opacity),
    );
    paint_focus_ring(ui, rect, radius::MD, focus);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A kit button that opens a drop-down menu under it, with egui's menu behaviour: a click opens
/// or closes it, a click outside or Escape closes it, and `ui.close_menu()` inside closes it
/// (after a choice). Returns the button's response and, while the menu is open, what
/// `add_contents` returned.
pub fn menu_button<R>(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    // Keyed like `Ui::menu_button` (the parent `Ui`'s id), so one row can hold several.
    let bar_id = ui.id().with(("kit_menu", text));
    let mut bar = egui::menu::BarState::load(ui.ctx(), bar_id);
    let response = button(ui, kind, icon, text, true);
    let inner = bar.bar_menu(&response, add_contents);
    bar.store(ui.ctx(), bar_id);
    egui::InnerResponse::new(inner.map(|r| r.inner), response)
}

pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    button(ui, ButtonKind::Primary, None, text, true)
}
pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    button(ui, ButtonKind::Secondary, None, text, true)
}
pub fn tertiary_button(ui: &mut Ui, text: &str) -> Response {
    button(ui, ButtonKind::Tertiary, None, text, true)
}
pub fn destructive_button(ui: &mut Ui, text: &str) -> Response {
    button(ui, ButtonKind::Destructive, None, text, true)
}

/// A square icon-only button with a tooltip naming it (also its accessible label).
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let tk = tokens(ui);
    let size = Vec2::splat(ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    if ui.is_rect_visible(rect) {
        let (hover, press) = motion::hover_press(ui.ctx(), response.id, &response);
        let focus = motion::focus_ring(ui.ctx(), response.id, response.has_focus());
        let fill = lerp_color(
            Color32::TRANSPARENT,
            color32(tk.hover),
            (hover + press).min(1.0),
        );
        ui.painter()
            .rect_filled(rect, Rounding::same(radius::MD), fill);
        icons::paint(
            ui.painter(),
            icon,
            Rect::from_center_size(rect.center(), Vec2::splat(theme::icon_size::MD)),
            color32(if response.hovered() { tk.ink } else { tk.mid }),
        );
        paint_focus_ring(ui, rect, radius::MD, focus);
    }
    response.on_hover_text(label)
}

// ---- chips and tags --------------------------------------------------------------------------

/// A status chip: icon + text on a tint of the status colour, a pill. Colour is never the only
/// signal (the icon shape and the words carry it too).
pub fn status_chip(ui: &mut Ui, status: Status, text: &str) -> Response {
    let tk = tokens(ui);
    let icon = match status {
        Status::Ok => Icon::Check,
        Status::Warn => Icon::Warning,
        Status::Error => Icon::Error,
        Status::Info => Icon::Info,
    };
    let fg = color32(tk.status_color(status));
    let bg = color32(tk.status_tint(status, tk.fill));
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::new(type_scale::CAPTION, font::semibold_family(ui.ctx())),
        fg,
    );
    let icon_px = 14.0;
    let size = Vec2::new(
        space::S + icon_px + space::XS + galley.size().x + space::S + 2.0,
        22.0,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(
            rect,
            Rounding::same(radius::PILL),
            bg,
            Stroke::new(1.0_f32, fg.gamma_multiply(0.45)),
        );
        icons::paint(
            p,
            icon,
            Rect::from_center_size(
                Pos2::new(rect.min.x + space::S + icon_px / 2.0, rect.center().y),
                Vec2::splat(icon_px),
            ),
            fg,
        );
        p.galley_with_override_text_color(
            Pos2::new(
                rect.min.x + space::S + icon_px + space::XS,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            fg,
        );
    }
    response
}

/// A neutral pill tag with a 1 px border (brand "pill tags"): mono, small.
pub fn tag(ui: &mut Ui, text: &str) -> Response {
    let tk = tokens(ui);
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::new(type_scale::CAPTION, egui::FontFamily::Monospace),
        color32(tk.mid),
    );
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 2.0 * space::S, 20.0),
        Sense::hover(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    if ui.is_rect_visible(rect) {
        ui.painter().rect_stroke(
            rect,
            Rounding::same(radius::PILL),
            Stroke::new(1.0_f32, color32(tk.line)),
        );
        ui.painter().galley_with_override_text_color(
            Pos2::new(
                rect.min.x + space::S,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            color32(tk.mid),
        );
    }
    response
}

// ---- banners ------------------------------------------------------------------------------------

/// A banner: a tinted frame with the status icon, the `problem` in the status colour (the
/// headline), the `detail` (the next action) in the body colour, and the actions below.
/// Status is carried by icon + words + colour (WCAG 1.4.1). Returns what `actions` returned.
pub fn banner<R>(
    ui: &mut Ui,
    status: Status,
    problem: &str,
    detail: Option<&str>,
    actions: impl FnOnce(&mut Ui) -> R,
) -> R {
    let tk = tokens(ui);
    let fg = color32(tk.status_color(status));
    let icon = match status {
        Status::Ok => Icon::Check,
        Status::Warn => Icon::Warning,
        Status::Error => Icon::Error,
        Status::Info => Icon::Info,
    };
    let mut out = None;
    let icon_col = theme::icon_size::MD + space::S;
    let framed = egui::Frame::none()
        .fill(color32(tk.status_tint(status, tk.fill)))
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.45)))
        .rounding(Rounding::same(radius::MD))
        .inner_margin(egui::Margin {
            left: space::M + icon_col,
            right: space::M,
            top: space::S,
            bottom: space::S,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(problem).color(fg)).wrap());
            if let Some(detail) = detail {
                ui.add(egui::Label::new(egui::RichText::new(detail).color(color32(tk.ink))).wrap());
            }
            ui.add_space(space::XS);
            out = Some(actions(ui));
        });
    // The status icon sits in the left margin, aligned with the first line.
    let icon_rect = Rect::from_min_size(
        framed.response.rect.min + Vec2::new(space::M, space::S),
        Vec2::splat(theme::icon_size::MD),
    );
    icons::paint(ui.painter(), icon, icon_rect, fg);
    ui.add_space(space::XS);
    out.expect("actions run")
}

// ---- headers, sections, empty states ----------------------------------------------------------

/// The page header: a mono label tag, the serif title (the page's one heading), an optional
/// one-line subtitle, and the primary action on the right. Returns what `actions` returned.
pub fn page_header<R>(
    ui: &mut Ui,
    label_tag: &str,
    title: &str,
    subtitle: Option<&str>,
    actions: impl FnOnce(&mut Ui) -> R,
) -> R {
    let tk = tokens(ui);
    let mut result = None;
    // The tag sits beside the title on one row at every window size, so the page's content
    // (the 3D view above all, UIX-29) keeps the height.
    let compact = true;
    // How wide the actions and tag at the right were last frame: the subtitle stops short of
    // them (a narrow screen, or the help panel open beside it, would otherwise draw it under the
    // step tag) and is cut with an ellipsis, its whole text on hover.
    let actions_id = ui.id().with(("page_header_actions", title));
    let reserved = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(actions_id))
        .unwrap_or(0.0);
    ui.vertical(|ui| {
        if !compact {
            ui.label(font::label_tag(label_tag, color32(tk.accent)));
        }
        ui.horizontal(|ui| {
            // The page's one heading: a Heading-role label at the title size.
            ui.add(egui::Label::new(
                egui::RichText::new(title).heading().size(type_scale::TITLE),
            ));
            if let Some(subtitle) = subtitle {
                ui.add_space(space::S);
                let width = (ui.available_width() - reserved - space::M).max(0.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, ui.available_height()),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_max_width(width);
                        ui.add(
                            egui::Label::new(egui::RichText::new(subtitle).color(color32(tk.mid)))
                                .truncate(),
                        );
                    },
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                result = Some(actions(ui));
                if compact {
                    ui.label(font::label_tag(label_tag, color32(tk.accent)));
                }
                let used = ui.min_rect().width();
                if (used - reserved).abs() > 0.5 {
                    ui.ctx().data_mut(|d| d.insert_temp(actions_id, used));
                    ui.ctx().request_repaint();
                }
            });
        });
        ui.add_space(space::XS);
    });
    result.expect("the header's actions slot always runs")
}

/// A hairline-separated collapsible group: a chevron that turns, a semibold title, an optional
/// slot at the right of the header (an info button, a count chip), and a body that opens and
/// closes. The body is clipped to the animated height; its text never reflows.
pub fn section<R>(
    ui: &mut Ui,
    id_source: impl std::hash::Hash,
    title: &str,
    default_open: bool,
    header_slot: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    section_impl(ui, id_source, title, default_open, true, header_slot, body)
}

/// [`section`], with or without its hairline rule above (a [`tagged_section`] draws the rule
/// above its label tag instead).
fn section_impl<R>(
    ui: &mut Ui,
    id_source: impl std::hash::Hash,
    title: &str,
    default_open: bool,
    rule: bool,
    header_slot: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let tk = tokens(ui);
    let id = ui.make_persistent_id(id_source);
    let mut open = ui
        .ctx()
        .data_mut(|d| *d.get_persisted_mut_or(id, default_open));
    if rule {
        ui.separator();
    }
    let header = ui.horizontal(|ui| {
        let row = ui.allocate_response(
            // The header slot keeps 120 pt at the right; a narrow panel keeps 30 % for it.
            Vec2::new(
                (ui.available_width() - 120.0_f32.min(ui.available_width() * 0.3)).max(0.0),
                ui.spacing().interact_size.y,
            ),
            Sense::click(),
        );
        row.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
        let t = motion::openness(ui.ctx(), id, open);
        let focus = motion::focus_ring(ui.ctx(), id, row.has_focus());
        if ui.is_rect_visible(row.rect) {
            let p = ui.painter();
            // The chevron turns: painted as down at t = 1 and right at 0 via a blend of the
            // two glyphs' alpha, so no rotation transform is needed.
            let c = Rect::from_center_size(
                Pos2::new(row.rect.min.x + 10.0, row.rect.center().y),
                Vec2::splat(theme::icon_size::SM),
            );
            icons::paint(
                p,
                Icon::ChevronRight,
                c,
                color32(tk.mid).gamma_multiply(1.0 - t),
            );
            icons::paint(p, Icon::ChevronDown, c, color32(tk.mid).gamma_multiply(t));
            let galley = p.layout_no_wrap(
                title.to_owned(),
                FontId::new(type_scale::SUBHEAD, font::semibold_family(ui.ctx())),
                color32(if row.hovered() { tk.accent } else { tk.ink }),
            );
            p.galley_with_override_text_color(
                Pos2::new(
                    row.rect.min.x + 26.0,
                    row.rect.center().y - galley.size().y / 2.0,
                ),
                galley,
                color32(tk.ink),
            );
            paint_focus_ring(ui, row.rect, radius::SM, focus);
        }
        if row.clicked() {
            open = !open;
            ui.ctx().data_mut(|d| d.insert_persisted(id, open));
        }
        header_slot(ui);
    });
    let _ = header;
    let t = motion::openness(ui.ctx(), id, open);
    if t <= 0.0 {
        return None;
    }
    let mut out = None;
    let full = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(id.with("h")))
        .unwrap_or(0.0);
    if t < 1.0 && full > 0.0 {
        // Mid-animation: clip to the animated height so the group grows in without reflowing
        // its own text.
        egui::Frame::none().show(ui, |ui| {
            let clip =
                Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), full * t));
            let mut child = ui.child_ui(
                Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), full)),
                *ui.layout(),
                None,
            );
            child.set_clip_rect(clip.intersect(ui.clip_rect()));
            out = Some(body(&mut child));
            ui.allocate_space(Vec2::new(ui.available_width(), full * t));
        });
    } else {
        let r = ui.vertical(|ui| body(ui));
        ui.ctx()
            .data_mut(|d| d.insert_temp(id.with("h"), r.response.rect.height()));
        out = Some(r.inner);
    }
    out
}

/// The empty state: icon, title, one line of guidance and (optionally) the primary action.
/// Returns whether the action was clicked. Distinguishable from loading, error and populated
/// states by its visible text (UX Baseline "Screen states").
pub fn empty_state(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    guidance: &str,
    action: Option<&str>,
) -> bool {
    let tk = tokens(ui);
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(space::XL);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
        ui.painter().rect_stroke(
            rect,
            Rounding::same(radius::LG),
            Stroke::new(1.0_f32, color32(tk.hairline)),
        );
        icons::paint(
            ui.painter(),
            icon,
            Rect::from_center_size(rect.center(), Vec2::splat(theme::icon_size::LG)),
            color32(tk.mid),
        );
        ui.add_space(space::S);
        let head = font::semibold(ui.ctx(), title).size(type_scale::SUBHEAD);
        ui.label(head);
        ui.add(egui::Label::new(egui::RichText::new(guidance).color(color32(tk.mid))).wrap());
        if let Some(label) = action {
            ui.add_space(space::S);
            clicked = primary_button(ui, label).clicked();
        }
        ui.add_space(space::XL);
    });
    clicked
}

// ---- progress, spinner, skeleton --------------------------------------------------------------

/// A progress bar. `Some(fraction)` glides to the value; `None` is an indeterminate sweep.
/// `label` is the text next to it (never colour alone).
pub fn progress_bar(ui: &mut Ui, fraction: Option<f32>, label: &str) -> Response {
    let tk = tokens(ui);
    let width = ui.available_width().clamp(120.0, 360.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ProgressIndicator, true, label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, Rounding::same(3.0), color32(tk.track));
        match fraction {
            Some(f) => {
                let shown = motion::glide(
                    ui.ctx(),
                    response.id,
                    f.clamp(0.0, 1.0),
                    duration::BASE,
                    Easing::EaseOut,
                );
                let fill =
                    Rect::from_min_size(rect.min, Vec2::new(rect.width() * shown, rect.height()));
                p.rect_filled(fill, Rounding::same(3.0), color32(tk.accent_fill));
            }
            None => {
                let phase = motion::indeterminate_phase(ui.ctx(), 1.4);
                let seg = rect.width() * 0.3;
                let x = rect.min.x + (rect.width() + seg) * phase - seg;
                let r = Rect::from_min_max(
                    Pos2::new(x.max(rect.min.x), rect.min.y),
                    Pos2::new((x + seg).min(rect.max.x), rect.max.y),
                );
                if r.width() > 0.0 {
                    p.rect_filled(r, Rounding::same(3.0), color32(tk.accent_fill));
                }
            }
        }
    }
    response
}

/// A small spinner (an arc that turns; a static arc under reduced motion).
pub fn spinner(ui: &mut Ui, size: f32) -> Response {
    let tk = tokens(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ProgressIndicator, true, "Working"));
    if ui.is_rect_visible(rect) {
        let phase = motion::indeterminate_phase(ui.ctx(), 0.9);
        let start = phase * std::f32::consts::TAU;
        icons::paint_arc(
            ui.painter(),
            rect.center(),
            size / 2.0 - 2.0,
            start,
            start + 4.2,
            color32(tk.accent),
        );
    }
    response
}

/// A skeleton placeholder block: a quiet pulse while content loads. Pair it with visible
/// "Loading ..." text (the screen-state rule); the block itself is decorative.
pub fn skeleton(ui: &mut Ui, size: Vec2) -> Response {
    let tk = tokens(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let pulse = if motion::reduced(ui.ctx()) {
            0.5
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
            let t = ui.ctx().input(|i| i.time) as f32;
            0.5 + 0.5 * (t * std::f32::consts::TAU / 1.6).sin()
        };
        let a = color32(tk.track);
        let b = color32(tk.hairline);
        ui.painter().rect_filled(
            rect,
            Rounding::same(radius::SM),
            lerp_color(a, b, pulse * 0.0 + (1.0 - pulse) * 0.6),
        );
    }
    response
}

// ---- segmented control and switch -------------------------------------------------------------

/// A segmented control; the selected segment's highlight glides between segments.
pub fn segmented(
    ui: &mut Ui,
    id_source: impl std::hash::Hash,
    current: &mut usize,
    labels: &[&str],
) -> bool {
    let tk = tokens(ui);
    let id = ui.make_persistent_id(id_source);
    let font_id = FontId::new(type_scale::BODY, egui::FontFamily::Proportional);
    let galleys: Vec<_> = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), font_id.clone(), Color32::WHITE)
        })
        .collect();
    let h = ui.spacing().interact_size.y;
    let widths: Vec<f32> = galleys
        .iter()
        .map(|g| g.size().x + 2.0 * space::M)
        .collect();
    let total: f32 = widths.iter().sum();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total + 2.0, h), Sense::hover());
    let mut changed = false;
    let mut x = rect.min.x + 1.0;
    let mut spans = Vec::new();
    for w in &widths {
        spans.push((x, *w));
        x += w;
    }
    let p = ui.painter().clone();
    p.rect(
        rect,
        Rounding::same(radius::MD),
        color32(tk.control),
        Stroke::new(1.0_f32, color32(tk.line)),
    );
    let (sel_x, sel_w) = spans.get(*current).copied().unwrap_or((rect.min.x, 0.0));
    let gx = motion::glide(
        ui.ctx(),
        id.with("x"),
        sel_x,
        duration::BASE,
        Easing::EaseOut,
    );
    let gw = motion::glide(
        ui.ctx(),
        id.with("w"),
        sel_w,
        duration::BASE,
        Easing::EaseOut,
    );
    p.rect_filled(
        Rect::from_min_size(Pos2::new(gx, rect.min.y + 2.0), Vec2::new(gw, h - 4.0)),
        Rounding::same(radius::MD - 2.0),
        color32(tk.accent_fill),
    );
    for (i, (galley, (sx, sw))) in galleys.into_iter().zip(spans).enumerate() {
        let seg = Rect::from_min_size(Pos2::new(sx, rect.min.y), Vec2::new(sw, h));
        let r = ui.interact(seg, id.with(i), Sense::click());
        r.widget_info(|| {
            WidgetInfo::selected(WidgetType::RadioButton, true, i == *current, labels[i])
        });
        if r.clicked() && *current != i {
            *current = i;
            changed = true;
        }
        let selected = i == *current;
        let color = if selected {
            color32(tk.on_accent)
        } else if r.hovered() {
            color32(tk.ink)
        } else {
            color32(tk.mid)
        };
        p.galley_with_override_text_color(
            Pos2::new(
                seg.center().x - galley.size().x / 2.0,
                seg.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
        let focus = motion::focus_ring(ui.ctx(), id.with(("f", i)), r.has_focus());
        paint_focus_ring(ui, seg.shrink(1.0), radius::MD - 2.0, focus);
    }
    changed
}

/// An on/off switch with its label; the thumb glides with a small overshoot.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let tk = tokens(ui);
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::new(type_scale::BODY, egui::FontFamily::Proportional),
        color32(tk.ink),
    );
    let track = Vec2::new(34.0, 20.0);
    let size = Vec2::new(
        track.x + space::S + galley.size().x,
        ui.spacing().interact_size.y.max(track.y),
    );
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, label));
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = motion::bool_t(ui.ctx(), response.id, *on, duration::BASE, Easing::Spring);
        let focus = motion::focus_ring(ui.ctx(), response.id, response.has_focus());
        let tr = Rect::from_min_size(
            Pos2::new(rect.min.x, rect.center().y - track.y / 2.0),
            track,
        );
        let p = ui.painter();
        let off = color32(tk.control);
        let onc = color32(tk.accent_fill);
        p.rect(
            tr,
            Rounding::same(radius::PILL),
            lerp_color(off, onc, t.clamp(0.0, 1.0)),
            Stroke::new(1.0_f32, color32(tk.line)),
        );
        let thumb_x = egui::lerp((tr.min.x + 10.0)..=(tr.max.x - 10.0), t);
        let thumb_color = if *on {
            color32(tk.on_accent)
        } else {
            color32(tk.mid)
        };
        p.circle_filled(Pos2::new(thumb_x, tr.center().y), 7.0, thumb_color);
        p.galley_with_override_text_color(
            Pos2::new(tr.max.x + space::S, rect.center().y - galley.size().y / 2.0),
            galley,
            color32(tk.ink),
        );
        paint_focus_ring(ui, tr, radius::PILL, focus);
    }
    response
}

// ---- popover and side panel -------------------------------------------------------------------

/// An info button (an "i" in a circle). Pair it with [`popover`]: the clicked button toggles the
/// popover that anchors below it. Its accessible label is `label`.
pub fn info_button(ui: &mut Ui, label: &str) -> Response {
    icon_button(ui, Icon::Info, label)
}

/// A popover anchored below `anchor`, toggled by clicking it, closed by a click outside or Esc.
pub fn popover(ui: &Ui, anchor: &Response, add_contents: impl FnOnce(&mut Ui)) {
    let id = anchor.id.with("popover");
    if anchor.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    egui::popup::popup_below_widget(
        ui,
        id,
        anchor,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_max_width(320.0);
            add_contents(ui);
        },
    );
}

/// A right-hand side panel that slides open and closed (`BASE`; instant under reduced motion).
/// `add_contents` draws inside; the header (title and a Close button) is the kit's.
/// Returns `false` once the user closed it.
pub fn side_panel(
    ctx: &Context,
    id: impl Into<Id>,
    open: bool,
    title: &str,
    add_contents: impl FnOnce(&mut Ui),
) -> bool {
    let mut keep = open;
    let tk = theme::tokens_for(&ctx.style().visuals);
    egui::SidePanel::right(id)
        .resizable(true)
        .default_width(320.0)
        .width_range(240.0..=480.0)
        .frame(
            egui::Frame::none()
                .fill(color32(tk.fill))
                .inner_margin(space::L)
                .stroke(Stroke::new(1.0_f32, color32(tk.hairline))),
        )
        .show_animated(ctx, open, |ui| {
            ui.horizontal(|ui| {
                let head = font::semibold(ui.ctx(), title).size(type_scale::SUBHEAD);
                ui.label(head);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, "Close").clicked() {
                        keep = false;
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, add_contents);
        });
    keep
}

// ---- toasts -------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Toast {
    id: u64,
    status: Status,
    text: String,
    born: f64,
    leaving_since: Option<f64>,
}

fn toasts_id() -> Id {
    Id::new("stokesfoam_toasts")
}

/// How long a confirmation stays before it slides out (errors and warnings stay until closed).
pub const TOAST_LIFETIME: f64 = 4.0;

/// Queues a non-blocking toast: "Saved", "Exported", "Recovered". Never steals focus. Call
/// from anywhere that has the `Context`.
pub fn toast(ctx: &Context, status: Status, text: impl Into<String>) {
    let now = ctx.input(|i| i.time);
    let text = text.into();
    ctx.data_mut(|d| {
        let list = d.get_temp_mut_or_default::<Vec<Toast>>(toasts_id());
        // The same message is not stacked twice.
        if list
            .iter()
            .any(|t| t.text == text && t.leaving_since.is_none())
        {
            return;
        }
        let id = list.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        list.push(Toast {
            id,
            status,
            text,
            born: now,
            leaving_since: None,
        });
        // Keep the stack short.
        while list.len() > 4 {
            list.remove(0);
        }
    });
    ctx.request_repaint();
}

/// The messages currently queued (for tests).
pub fn toast_texts(ctx: &Context) -> Vec<String> {
    ctx.data(|d| d.get_temp::<Vec<Toast>>(toasts_id()))
        .unwrap_or_default()
        .into_iter()
        .map(|t| t.text)
        .collect()
}

/// Draws the toast stack bottom-right, above everything but dialogs' focus (they never take
/// focus). Slide-in (rise + fade, `SLOW` ease-out), slide-out (`BASE` ease-in).
pub fn show_toasts(ctx: &Context) {
    let mut list = ctx
        .data(|d| d.get_temp::<Vec<Toast>>(toasts_id()))
        .unwrap_or_default();
    if list.is_empty() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let tk = theme::tokens_for(&ctx.style().visuals);
    let enter_s = motion::dur(ctx, duration::SLOW) as f64;
    let exit_s = motion::dur(ctx, duration::BASE) as f64;
    let mut dismiss: Option<u64> = None;
    let mut next_wake: Option<f64> = None;
    let screen = ctx.screen_rect();
    let mut y = screen.max.y - space::L;
    for toast in list.iter_mut().rev() {
        let transient = matches!(toast.status, Status::Ok | Status::Info);
        if transient && toast.leaving_since.is_none() {
            let due = toast.born + TOAST_LIFETIME;
            if now >= due {
                toast.leaving_since = Some(now);
            } else {
                next_wake = Some(next_wake.map_or(due - now, |w| w.min(due - now)));
            }
        }
        let enter_p = if enter_s <= 0.0 {
            1.0
        } else {
            ((now - toast.born) / enter_s).clamp(0.0, 1.0) as f32
        };
        let exit_p = match toast.leaving_since {
            Some(t0) if exit_s > 0.0 => ((now - t0) / exit_s).clamp(0.0, 1.0) as f32,
            Some(_) => 1.0,
            None => 0.0,
        };
        let appear = Easing::EaseOut.apply(enter_p);
        let vanish = Easing::EaseIn.apply(exit_p);
        let alpha = appear * (1.0 - vanish);
        let rise = (1.0 - appear) * 12.0 + vanish * 8.0;
        if enter_p < 1.0 || (exit_p > 0.0 && exit_p < 1.0) {
            ctx.request_repaint();
        }
        if alpha <= 0.0 {
            continue;
        }
        let fg = color32(tk.status_color(toast.status));
        let area = egui::Area::new(Id::new(("toast", toast.id)))
            .order(egui::Order::Tooltip)
            .anchor(
                Align2::RIGHT_BOTTOM,
                Vec2::new(-space::L, -(screen.max.y - y) + rise),
            )
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                egui::Frame::none()
                    .fill(color32(tk.paper))
                    .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.6)))
                    .rounding(Rounding::same(radius::MD))
                    .shadow(theme::elevation::TOAST.shadow())
                    .inner_margin(egui::Margin::symmetric(space::M, space::S))
                    .show(ui, |ui| {
                        ui.set_max_width(380.0);
                        ui.horizontal(|ui| {
                            let icon = match toast.status {
                                Status::Ok => Icon::Check,
                                Status::Warn => Icon::Warning,
                                Status::Error => Icon::Error,
                                Status::Info => Icon::Info,
                            };
                            icons::icon(ui, icon, theme::icon_size::MD, fg);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&toast.text).color(color32(tk.ink)),
                                )
                                .wrap(),
                            );
                            if icon_button(ui, Icon::Close, "Dismiss").clicked() {
                                dismiss = Some(toast.id);
                            }
                        });
                    });
            });
        y -= area.response.rect.height() + space::S;
    }
    if let Some(id) = dismiss {
        for t in list.iter_mut().filter(|t| t.id == id) {
            t.leaving_since.get_or_insert(now);
        }
    }
    list.retain(|t| match t.leaving_since {
        Some(t0) => now - t0 < exit_s.max(f64::EPSILON),
        None => true,
    });
    if let Some(wake) = next_wake {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wake.max(0.0) + 0.02));
    }
    ctx.data_mut(|d| d.insert_temp(toasts_id(), list));
}

// ---- table ----------------------------------------------------------------------------------------

/// One column of [`table`]: a header (with the unit, e.g. `"p (Pa)"`), whether its cells are
/// numbers (right-aligned, mono) and a fixed width.
pub struct Column {
    pub header: &'static str,
    pub numeric: bool,
    pub width: f32,
}

/// Sort state of a [`table`]: which column and whether ascending.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sort {
    pub column: usize,
    pub descending: bool,
}

/// A data table: a sticky header (click a header to sort), hovered-row highlight, numbers
/// right-aligned in mono, hairline row rules. `cell(row, col)` returns the text of a cell; the
/// caller sorts its own rows from the returned `Sort` (the table only reports it). Returns the
/// clicked row, if any.
pub fn table(
    ui: &mut Ui,
    id_source: impl std::hash::Hash,
    columns: &[Column],
    rows: usize,
    max_height: f32,
    sort: &mut Sort,
    cell: impl Fn(usize, usize) -> String,
) -> Option<usize> {
    let tk = tokens(ui);
    let id = ui.make_persistent_id(id_source);
    let row_h = 26.0;
    let mut clicked_row = None;
    // Header, outside the scroll area so it stays put.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (c, col) in columns.iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(Vec2::new(col.width, row_h), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, col.header));
            let arrow = if sort.column == c {
                if sort.descending {
                    " v"
                } else {
                    " ^"
                }
            } else {
                ""
            };
            let text = format!("{}{arrow}", col.header.to_uppercase());
            let galley = ui.painter().layout_no_wrap(
                text,
                FontId::new(type_scale::LABEL, egui::FontFamily::Monospace),
                color32(if r.hovered() { tk.accent } else { tk.mid }),
            );
            let x = if col.numeric {
                rect.max.x - galley.size().x - space::S
            } else {
                rect.min.x + space::S
            };
            ui.painter().galley_with_override_text_color(
                Pos2::new(x, rect.center().y - galley.size().y / 2.0),
                galley,
                color32(tk.mid),
            );
            if r.clicked() {
                if sort.column == c {
                    sort.descending = !sort.descending;
                } else {
                    *sort = Sort {
                        column: c,
                        descending: false,
                    };
                }
            }
            let focus = motion::focus_ring(ui.ctx(), id.with(("h", c)), r.has_focus());
            paint_focus_ring(ui, rect.shrink(1.0), radius::SM, focus);
        }
    });
    ui.painter().hline(
        ui.min_rect().x_range(),
        ui.cursor().min.y,
        Stroke::new(1.0_f32, color32(tk.hairline)),
    );
    egui::ScrollArea::vertical()
        .id_source(id.with("scroll"))
        .max_height(max_height)
        .auto_shrink([false, true])
        .show_rows(ui, row_h, rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in range {
                let total_w: f32 = columns.iter().map(|c| c.width).sum();
                let (rect, r) = ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click());
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Row"));
                let hover = motion::bool_t(
                    ui.ctx(),
                    id.with(("row", row)),
                    r.hovered(),
                    duration::FAST,
                    Easing::EaseOut,
                );
                let p = ui.painter();
                p.rect_filled(rect, Rounding::ZERO, rgb_with_alpha(tk.hover, hover));
                p.hline(
                    rect.x_range(),
                    rect.max.y,
                    Stroke::new(1.0_f32, color32(tk.hairline)),
                );
                let mut x = rect.min.x;
                for (c, col) in columns.iter().enumerate() {
                    let text = cell(row, c);
                    let family = if col.numeric {
                        egui::FontFamily::Monospace
                    } else {
                        egui::FontFamily::Proportional
                    };
                    let galley = p.layout_no_wrap(
                        text,
                        FontId::new(type_scale::BODY - 1.0, family),
                        color32(tk.ink),
                    );
                    let tx = if col.numeric {
                        x + col.width - galley.size().x - space::S
                    } else {
                        x + space::S
                    };
                    p.galley_with_override_text_color(
                        Pos2::new(tx, rect.center().y - galley.size().y / 2.0),
                        galley,
                        color32(tk.ink),
                    );
                    x += col.width;
                }
                if r.clicked() {
                    clicked_row = Some(row);
                }
            }
        });
    clicked_row
}

// ---- kit-styled egui widgets, dialog headers, steppers, stats, colour bars ---------------------

/// A kit-styled `egui::Button` (fill, border, text colour, semibold font, 8 px radius) for the
/// buttons that go through `widgets::skippable::add_enabled_skippable`: a busy-able button must
/// be a real `egui::Button` so egui drops its focus and marks it disabled for assistive
/// technology. Hover reads the button's last-frame response (by its next auto id) and washes
/// the fill like [`button`].
pub fn button_widget(ui: &Ui, kind: ButtonKind, text: &str) -> egui::Button<'static> {
    let tk = tokens(ui);
    let id = ui.next_auto_id();
    let hovered = ui
        .ctx()
        .read_response(id)
        .is_some_and(|r| r.hovered() && r.enabled());
    let hover = motion::bool_t(
        ui.ctx(),
        id.with("kit_hover"),
        hovered,
        duration::FAST,
        Easing::EaseOut,
    );
    let (base, fg, border) = match kind {
        ButtonKind::Primary => (
            color32(tk.accent_fill),
            color32(tk.on_accent),
            Color32::TRANSPARENT,
        ),
        ButtonKind::Secondary => (color32(tk.control), color32(tk.ink), color32(tk.line)),
        ButtonKind::Tertiary => (
            Color32::TRANSPARENT,
            color32(tk.accent),
            Color32::TRANSPARENT,
        ),
        ButtonKind::Destructive => (
            color32(tk.danger),
            color32(tk.on_danger),
            Color32::TRANSPARENT,
        ),
    };
    let fill = match kind {
        ButtonKind::Tertiary => lerp_color(base, color32(tk.hover), hover),
        _ => lerp_color(base, fg, theme::state_layer::HOVER * hover),
    };
    let text = egui::RichText::new(text)
        .family(font::semibold_family(ui.ctx()))
        .size(type_scale::BODY)
        .color(fg);
    egui::Button::new(text)
        .fill(fill)
        .stroke(Stroke::new(stroke::HAIRLINE, border))
        .rounding(Rounding::same(radius::MD))
        .min_size(Vec2::new(
            ui.spacing().interact_size.x,
            ui.spacing().interact_size.y,
        ))
}

/// A kit button that can be disabled while busy: drawn by [`button_widget`] through
/// `skippable::add_enabled_skippable` (a disabled one takes no focus and reads as disabled to
/// assistive technology; `skippable::hand_focus_to` works on it), with the kit focus ring.
pub fn skippable_button(ui: &mut Ui, kind: ButtonKind, text: &str, enabled: bool) -> Response {
    let widget = button_widget(ui, kind, text);
    let response = crate::widgets::skippable::add_enabled_skippable(ui, enabled, widget);
    let focus = motion::focus_ring(
        ui.ctx(),
        response.id.with("kit_focus"),
        enabled && response.has_focus(),
    );
    paint_focus_ring(ui, response.rect, radius::MD, focus);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A modal dialog's header, for a dialog drawn without egui's title bar (so its title shows
/// once): a mono label tag, the serif title (the dialog's one heading) and a hairline rule.
pub fn dialog_header(ui: &mut Ui, label_tag: &str, title: &str) {
    let tk = tokens(ui);
    ui.label(font::label_tag(label_tag, color32(tk.accent)));
    ui.add(egui::Label::new(
        egui::RichText::new(title)
            .heading()
            .size(type_scale::SECTION)
            .family(font::serif_family(ui.ctx()))
            .color(color32(tk.ink)),
    ));
    ui.add_space(space::XS);
    hairline(ui);
    ui.add_space(space::S);
}

/// A full-width hairline rule (a quieter separator than `ui.separator()`).
pub fn hairline(ui: &mut Ui) {
    let tk = tokens(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, color32(tk.hairline)),
    );
}

/// A small uppercase mono label tag above a group of controls, in the muted colour.
pub fn field_tag(ui: &mut Ui, text: &str) -> Response {
    let tk = tokens(ui);
    ui.label(font::label_tag(text, color32(tk.mid)))
}

/// A step header for a wizard: numbered steps joined by a rule; finished steps show a check,
/// the current step is filled with the accent and its name is in the body colour. Display only
/// (Next / Back move between steps). Each step's accessible label names its number, its name
/// and whether it is current.
pub fn stepper(ui: &mut Ui, id_source: impl std::hash::Hash, steps: &[&str], current: usize) {
    let tk = tokens(ui);
    let id = ui.make_persistent_id(id_source);
    let dot = 22.0;
    let gap = space::S;
    let font_id = FontId::new(type_scale::BODY, font::semibold_family(ui.ctx()));
    let galleys: Vec<_> = steps
        .iter()
        .map(|s| {
            ui.painter()
                .layout_no_wrap((*s).to_owned(), font_id.clone(), Color32::WHITE)
        })
        .collect();
    let labels_w: f32 = galleys.iter().map(|g| dot + gap + g.size().x).sum();
    let avail = ui.available_width();
    let joins = steps.len().saturating_sub(1) as f32;
    let join_w = ((avail - labels_w) / joins.max(1.0) - 2.0 * space::S).clamp(space::M, 96.0);
    let total = labels_w + joins * (join_w + 2.0 * space::S);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total.min(avail), dot + 4.0), Sense::hover());
    let p = ui.painter().clone();
    let cy = rect.center().y;
    let mut x = rect.min.x;
    for (i, galley) in galleys.into_iter().enumerate() {
        let done = i < current;
        let is_current = i == current;
        let t = motion::bool_t(
            ui.ctx(),
            id.with(("on", i)),
            is_current || done,
            duration::BASE,
            Easing::EaseOut,
        );
        let c = Pos2::new(x + dot / 2.0, cy);
        let fill = if is_current {
            lerp_color(color32(tk.control), color32(tk.accent_fill), t)
        } else {
            color32(tk.control)
        };
        let ring = if done || is_current {
            color32(tk.accent)
        } else {
            color32(tk.line)
        };
        p.circle(c, dot / 2.0, fill, Stroke::new(1.0_f32, ring));
        if done {
            icons::paint(
                &p,
                Icon::Check,
                Rect::from_center_size(c, Vec2::splat(14.0)),
                color32(tk.accent),
            );
        } else {
            p.text(
                c,
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                FontId::new(type_scale::CAPTION, egui::FontFamily::Monospace),
                if is_current {
                    color32(tk.on_accent)
                } else {
                    color32(tk.mid)
                },
            );
        }
        let lx = x + dot + gap;
        let text_color = if is_current {
            color32(tk.ink)
        } else {
            color32(tk.mid)
        };
        let gw = galley.size().x;
        p.galley_with_override_text_color(
            Pos2::new(lx, cy - galley.size().y / 2.0),
            galley,
            text_color,
        );
        let step_rect =
            Rect::from_min_max(Pos2::new(x, rect.min.y), Pos2::new(lx + gw, rect.max.y));
        let r = ui.interact(step_rect, id.with(("step", i)), Sense::hover());
        let state = if is_current {
            "current"
        } else if done {
            "done"
        } else {
            "to do"
        };
        let name = format!("Step {} of {}: {} ({state})", i + 1, steps.len(), steps[i]);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &name));
        x = lx + gw;
        if i + 1 < steps.len() {
            let a = x + space::S;
            let b = a + join_w;
            p.hline(
                a..=b,
                cy,
                Stroke::new(1.0_f32, color32(if done { tk.accent } else { tk.line })),
            );
            x = b + space::S;
        }
    }
}

/// One figure of a summary strip: a small mono label tag over a mono value. `emphasis` paints
/// the value amber: the one key number of the screen.
pub fn stat(ui: &mut Ui, label: &str, value: &str, emphasis: bool) -> Response {
    let tk = tokens(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(font::label_tag(label, color32(tk.mid)));
        ui.label(
            egui::RichText::new(value)
                .font(FontId::new(
                    type_scale::SUBHEAD,
                    egui::FontFamily::Monospace,
                ))
                .color(color32(if emphasis { tk.amber } else { tk.ink })),
        )
    })
    .inner
}

// ---- metrics, tagged sections, data tables, field grids -----------------------------------------

/// One figure of a summary strip: a small uppercase mono label tag above the value. The value
/// is mono; `key` paints it in amber (the one key number of a screen) and a step larger.
/// `tooltip` says what the number is and where it comes from.
pub fn metric(ui: &mut Ui, label: &str, value: &str, key: bool, tooltip: &str) -> Response {
    let tk = tokens(ui);
    let r = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::XXS;
            ui.label(font::label_tag(label, color32(tk.mid)));
            let size = if key {
                type_scale::SECTION
            } else {
                type_scale::SUBHEAD + 1.0
            };
            let color = if key { tk.amber } else { tk.ink };
            ui.label(
                egui::RichText::new(value)
                    .font(FontId::new(size, egui::FontFamily::Monospace))
                    .color(color32(color)),
            );
        })
        .response;
    if tooltip.is_empty() {
        r
    } else {
        r.on_hover_text(tooltip)
    }
}

/// A summary strip: a quiet framed row (surface fill, hairline, 12 px radius) that holds
/// [`metric`]s and chips, separated by hairline rules ([`strip_rule`]). Wraps at narrow widths.
pub fn summary_strip<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let tk = tokens(ui);
    egui::Frame::none()
        .fill(color32(tk.fill))
        .stroke(Stroke::new(stroke::HAIRLINE, color32(tk.hairline)))
        .rounding(Rounding::same(radius::LG))
        .inner_margin(egui::Margin::symmetric(space::L, space::M))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::L;
                add_contents(ui)
            })
            .inner
        })
        .inner
}

/// A vertical hairline between figures of a [`summary_strip`].
pub fn strip_rule(ui: &mut Ui) {
    let tk = tokens(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 34.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(stroke::HAIRLINE, color32(tk.hairline)),
    );
}

/// [`section`] with a small uppercase mono label tag (accent) above its title, as the brand's
/// section headings have. Same behaviour: a hairline above, a chevron that turns, the body
/// opening and closing over `BASE` (instant under reduced motion). The header slot sits at the
/// right of the title row (an info button, a count chip).
pub fn tagged_section<R>(
    ui: &mut Ui,
    id_source: impl std::hash::Hash,
    tag: &str,
    title: &str,
    default_open: bool,
    header_slot: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let tk = tokens(ui);
    ui.add_space(space::S);
    ui.separator();
    ui.add_space(space::XS);
    ui.label(font::label_tag(tag, color32(tk.accent)));
    ui.add_space(-space::XS);
    section_impl(
        ui,
        id_source,
        title,
        default_open,
        false,
        header_slot,
        |ui| {
            ui.add_space(space::XS);
            let r = body(ui);
            ui.add_space(space::S);
            r
        },
    )
}

/// What [`data_table`] reports: the row clicked this frame (with the click's modifiers).
#[derive(Clone, Copy, Debug, Default)]
pub struct TableClick {
    pub row: Option<usize>,
    pub modifiers: egui::Modifiers,
}

/// A data table whose cells are laid out by the caller (labels, chips, info buttons): the
/// mono uppercase header (units in it), hairline row rules, a hover wash, the selected rows on
/// an accent tint that fades in, and a 2 px accent bar that glides to the first selected row.
/// A column of `width <= 0` takes the rest of the width; numeric columns lay out right to left
/// (mono numbers line up). Rows are focusable (Tab, Enter or Space picks one) and show the
/// focus ring. `on_row` gets each drawn row's response (for a context menu). Virtualised: only
/// the rows in view are drawn.
#[allow(clippy::too_many_arguments)]
pub fn data_table(
    ui: &mut Ui,
    id_source: impl std::hash::Hash,
    columns: &[Column],
    rows: usize,
    max_height: f32,
    selected: impl Fn(usize) -> bool,
    mut cell: impl FnMut(&mut Ui, usize, usize),
    mut on_row: impl FnMut(usize, &Response),
) -> TableClick {
    let tk = tokens(ui);
    let id = ui.make_persistent_id(id_source);
    let row_h = 28.0;
    let total = ui.available_width();
    let fixed: f32 = columns.iter().map(|c| c.width.max(0.0)).sum();
    let widths: Vec<f32> = columns
        .iter()
        .map(|c| {
            if c.width > 0.0 {
                c.width
            } else {
                (total - fixed).max(48.0)
            }
        })
        .collect();
    let mut click = TableClick::default();
    // Header.
    let (head, _) = ui.allocate_exact_size(Vec2::new(total, 24.0), Sense::hover());
    let mut x = head.min.x;
    for (col, w) in columns.iter().zip(&widths) {
        let galley = ui.painter().layout_no_wrap(
            col.header.to_uppercase(),
            FontId::new(type_scale::LABEL, egui::FontFamily::Monospace),
            color32(tk.mid),
        );
        let tx = if col.numeric {
            x + w - galley.size().x - space::S
        } else {
            x + space::S
        };
        ui.painter().galley(
            Pos2::new(tx, head.center().y - galley.size().y / 2.0),
            galley,
            color32(tk.mid),
        );
        x += w;
    }
    ui.painter().hline(
        head.x_range(),
        head.max.y,
        Stroke::new(stroke::HAIRLINE, color32(tk.line).gamma_multiply(0.5)),
    );
    let mut first_selected: Option<f32> = None;
    let mut list_top = None;
    // The rows get their own room: on a scrolling screen `ui` only offers what is left of the
    // first screenful, so a table further down was squashed to a row or two (screenshot review).
    let rows_height = (row_h * rows.max(1) as f32).min(max_height);
    ui.allocate_ui(Vec2::new(total, rows_height), |ui| {
        // Rows touch: `show_rows` sizes the list with this spacing, so it must be the one the
        // rows are laid out with (otherwise the list scrolls on into empty space).
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_source(id.with("scroll"))
            .max_height(max_height)
            .auto_shrink([false, true])
            .show_rows(ui, row_h, rows, |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let start = range.start;
                for row in range {
                    let (rect, r) = ui.allocate_exact_size(Vec2::new(total, row_h), Sense::click());
                    if row == start {
                        list_top = Some(rect.min.y - row_h * start as f32);
                    }
                    let is_sel = selected(row);
                    r.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, is_sel, "Row")
                    });
                    let hover = motion::bool_t(
                        ui.ctx(),
                        id.with(("hover", row)),
                        r.hovered(),
                        duration::FAST,
                        Easing::EaseOut,
                    );
                    let sel = motion::bool_t(
                        ui.ctx(),
                        id.with(("sel", row)),
                        is_sel,
                        duration::FAST,
                        Easing::EaseOut,
                    );
                    if is_sel && first_selected.is_none() {
                        first_selected = Some(row as f32);
                    }
                    {
                        let p = ui.painter();
                        p.rect_filled(rect, Rounding::ZERO, rgb_with_alpha(tk.hover, hover));
                        if sel > 0.0 {
                            p.rect_filled(
                                rect,
                                Rounding::ZERO,
                                color32(tk.accent_fill).gamma_multiply(0.16 * sel),
                            );
                        }
                        p.hline(
                            rect.x_range(),
                            rect.max.y - 0.5,
                            Stroke::new(stroke::HAIRLINE, color32(tk.hairline)),
                        );
                    }
                    let mut x = rect.min.x;
                    for (c, (col, w)) in columns.iter().zip(&widths).enumerate() {
                        let cell_rect =
                            Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(*w, row_h))
                                .shrink2(Vec2::new(space::S, 0.0));
                        let layout = if col.numeric {
                            egui::Layout::right_to_left(egui::Align::Center)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Center)
                        };
                        let mut child = ui.child_ui(cell_rect, layout, None);
                        child.set_clip_rect(cell_rect.intersect(ui.clip_rect()));
                        child.spacing_mut().item_spacing.x = space::XS;
                        cell(&mut child, row, c);
                        x += w;
                    }
                    let focus = motion::focus_ring(ui.ctx(), id.with(("f", row)), r.has_focus());
                    paint_focus_ring(ui, rect.shrink(2.0), radius::SM, focus);
                    if r.clicked() {
                        click = TableClick {
                            row: Some(row),
                            modifiers: ui.input(|i| i.modifiers),
                        };
                    }
                    on_row(row, &r);
                }
            });
    });
    // The selection bar glides to the first selected row on screen.
    if let (Some(row), Some(top)) = (first_selected, list_top) {
        let y = motion::glide(
            ui.ctx(),
            id.with("bar"),
            top + row * row_h,
            duration::BASE,
            Easing::EaseOut,
        );
        let clip = ui.clip_rect().intersect(Rect::from_min_max(
            Pos2::new(head.min.x, head.max.y),
            Pos2::new(head.max.x, ui.min_rect().max.y),
        ));
        ui.painter().with_clip_rect(clip).rect_filled(
            Rect::from_min_size(Pos2::new(head.min.x, y + 3.0), Vec2::new(2.0, row_h - 6.0)),
            Rounding::same(1.0),
            color32(tk.accent),
        );
    }
    click
}

/// A unit beside a field: mono, muted ("mm", "chords", "m/s").
pub fn unit_label(ui: &mut Ui, unit: &str) -> Response {
    let tk = tokens(ui);
    ui.label(
        egui::RichText::new(unit)
            .font(FontId::new(
                type_scale::CAPTION,
                egui::FontFamily::Monospace,
            ))
            .color(color32(tk.mid)),
    )
}

/// A validation message beside a field: the error icon and the text (problem and fix) in the
/// error colour, wrapped to `max_width`. Never colour alone: the icon and the words carry it.
pub fn field_error(ui: &mut Ui, message: &str, max_width: f32) -> Response {
    field_message(ui, Status::Error, message, max_width)
}

/// [`field_error`] for any status (a warning beside a field that is valid but suspect).
pub fn field_message(ui: &mut Ui, status: Status, message: &str, max_width: f32) -> Response {
    let tk = tokens(ui);
    let fg = color32(match status {
        Status::Error => tk.error,
        Status::Warn => tk.warn,
        other => tk.status_color(other),
    });
    let icon = match status {
        Status::Ok => Icon::Check,
        Status::Warn => Icon::Warning,
        Status::Error => Icon::Error,
        Status::Info => Icon::Info,
    };
    ui.horizontal_top(|ui| {
        // The width is set before anything is placed (setting it later moves the cursor back
        // to the row's start, over the icon).
        ui.set_max_width(max_width);
        ui.spacing_mut().item_spacing.x = space::XS;
        icons::icon(ui, icon, theme::icon_size::SM, fg);
        ui.add(egui::Label::new(egui::RichText::new(message).color(fg)).wrap())
    })
    .inner
}

/// A horizontal colour bar for a field colour map: the gradient sampled from
/// `theme::colormap`, with the low and high values in mono at its ends. `label` is its
/// accessible name (the full legend sentence).
pub fn color_bar(ui: &mut Ui, width: f32, low: &str, high: &str, label: &str) -> Response {
    let tk = tokens(ui);
    let mono = FontId::new(type_scale::CAPTION, egui::FontFamily::Monospace);
    let lo = ui
        .painter()
        .layout_no_wrap(low.to_owned(), mono.clone(), color32(tk.ink));
    let hi = ui
        .painter()
        .layout_no_wrap(high.to_owned(), mono, color32(tk.ink));
    let bar_h = 10.0;
    let text_h = lo.size().y.max(hi.size().y);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            width.max(lo.size().x + hi.size().x + space::M),
            bar_h + 2.0 + text_h,
        ),
        Sense::hover(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label));
    if ui.is_rect_visible(rect) {
        let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), bar_h));
        let mut mesh = egui::Mesh::default();
        let n = 48;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let [r, g, b] = theme::colormap(t);
            let c = Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
            let x = egui::lerp(bar.min.x..=bar.max.x, t);
            mesh.colored_vertex(Pos2::new(x, bar.min.y), c);
            mesh.colored_vertex(Pos2::new(x, bar.max.y), c);
            if k > 0 {
                let i = (2 * k) as u32;
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i - 1, i, i + 1);
            }
        }
        let p = ui.painter();
        p.add(egui::Shape::mesh(mesh));
        p.rect_stroke(
            bar,
            Rounding::same(2.0),
            Stroke::new(1.0_f32, color32(tk.line)),
        );
        let y = bar.max.y + 2.0;
        p.galley_with_override_text_color(Pos2::new(rect.min.x, y), lo, color32(tk.ink));
        let hw = hi.size().x;
        p.galley_with_override_text_color(Pos2::new(rect.max.x - hw, y), hi, color32(tk.ink));
    }
    response
}

/// Muted secondary text (a note under a group): body size, `mid`, wrapping.
pub fn note(ui: &mut Ui, text: &str) -> Response {
    let tk = tokens(ui);
    ui.add(egui::Label::new(egui::RichText::new(text).color(color32(tk.mid))).wrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast_ratio, egui_visuals, Mode, DARK, LIGHT};

    fn run_ui(mode: Mode, mut add: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let ctx = Context::default();
        theme::install_style(&ctx);
        motion::configure(&ctx, true);
        let tk = mode.tokens();
        ctx.set_visuals(egui_visuals(tk, mode));
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| add(ui));
            },
        )
    }

    fn texts(out: &egui::FullOutput) -> Vec<String> {
        fn walk(s: &egui::Shape, v: &mut Vec<String>) {
            match s {
                egui::Shape::Text(t) => v.push(t.galley.text().to_owned()),
                egui::Shape::Vec(l) => l.iter().for_each(|s| walk(s, v)),
                _ => {}
            }
        }
        let mut v = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut v);
        }
        v
    }

    /// Layout floor — Given a page header narrower than its title, subtitle and actions (the
    /// Mesh screen at 1024 x 768 with the help panel open), When it has settled, Then the
    /// subtitle is cut short of the step tag and the actions instead of drawn under them.
    #[test]
    fn test_a_narrow_page_header_never_draws_its_subtitle_under_the_actions() {
        let ctx = Context::default();
        theme::install_style(&ctx);
        motion::configure(&ctx, true);
        let subtitle = "Set the mesh resolution, refinement and boundary layers.";
        let mut out = None;
        for _ in 0..3 {
            out = Some(ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(680.0, 200.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        page_header(ui, "STEP 2 OF 6", "Mesh", Some(subtitle), |ui| {
                            let _ = secondary_button(ui, "Help (F1)");
                        });
                    });
                },
            ));
        }
        let out = out.unwrap();
        let mut rects: Vec<(String, Rect)> = Vec::new();
        fn walk(s: &egui::Shape, v: &mut Vec<(String, Rect)>) {
            match s {
                egui::Shape::Text(t) => v.push((
                    t.galley.text().to_owned(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                egui::Shape::Vec(l) => l.iter().for_each(|s| walk(s, v)),
                _ => {}
            }
        }
        for c in &out.shapes {
            walk(&c.shape, &mut rects);
        }
        let find = |prefix: &str| {
            rects
                .iter()
                .find(|(t, _)| t.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix} not painted: {rects:?}"))
                .1
        };
        let sub = find("Set the mesh");
        for other in ["STEP 2 OF 6", "Help (F1)"] {
            let r = find(other);
            assert!(
                sub.max.x <= r.min.x,
                "the subtitle {sub:?} runs under '{other}' {r:?}"
            );
        }
    }

    /// Screenshot review — Given a data table below the first screenful of a scrolling screen
    /// (the Mesh checks under the viewport), Then it still takes the height of its rows instead
    /// of what was left of the first screenful.
    #[test]
    fn test_a_table_below_the_fold_keeps_its_rows_height() {
        let columns = [Column {
            header: "Check",
            numeric: false,
            width: 0.0,
        }];
        let mut height = 0.0;
        run_ui(Mode::Dark, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(900.0);
                let top = ui.cursor().min.y;
                data_table(
                    ui,
                    "below_the_fold",
                    &columns,
                    10,
                    28.0 * 10.0,
                    |_| false,
                    |ui, row, _| {
                        ui.label(format!("row {row}"));
                    },
                    |_, _| {},
                );
                height = ui.cursor().min.y - top;
            });
        });
        assert!(
            height >= 24.0 + 28.0 * 10.0,
            "header and ten rows take {height} points"
        );
    }

    #[test]
    fn test_every_component_paints_its_text() {
        for mode in [Mode::Dark, Mode::Light] {
            let out = run_ui(mode, |ui| {
                primary_button(ui, "Run");
                secondary_button(ui, "Cancel");
                tertiary_button(ui, "Skip");
                destructive_button(ui, "Delete run");
                status_chip(ui, Status::Ok, "Converged");
                status_chip(ui, Status::Error, "Diverged");
                tag(ui, "v2406");
                progress_bar(ui, Some(0.4), "Meshing");
                empty_state(
                    ui,
                    Icon::Geometry,
                    "No geometry",
                    "Import an STL or STEP file.",
                    Some("Import Geometry"),
                );
                let mut on = true;
                switch(ui, &mut on, "Use shells");
                let mut cur = 0;
                segmented(ui, "seg", &mut cur, &["SI", "Imperial"]);
            });
            let t = texts(&out);
            for want in [
                "Run",
                "Cancel",
                "Skip",
                "Delete run",
                "Converged",
                "Diverged",
                "v2406",
                "No geometry",
                "Import an STL or STEP file.",
                "Import Geometry",
                "Use shells",
                "SI",
                "Imperial",
            ] {
                assert!(
                    t.contains(&want.to_string()),
                    "{want:?} missing in {mode:?}: {t:?}"
                );
            }
        }
    }

    /// A kit button's text is found and clicked by its label, like any egui button.
    #[test]
    fn test_a_kit_button_is_clickable_by_its_label() {
        let ctx = Context::default();
        theme::install_style(&ctx);
        motion::configure(&ctx, false);
        let mut clicks = 0;
        let frame = |events: Vec<egui::Event>, clicks: &mut i32| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if primary_button(ui, "Mesh").clicked() {
                            *clicks += 1;
                        }
                    });
                },
            );
        };
        frame(vec![], &mut clicks);
        let pos = Pos2::new(40.0, 25.0);
        frame(vec![egui::Event::PointerMoved(pos)], &mut clicks);
        let btn = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![btn(true)], &mut clicks);
        frame(vec![btn(false)], &mut clicks);
        assert_eq!(clicks, 1);
    }

    /// Status chips: text on the tint keeps 4.5:1 for every status in both themes, and every
    /// status has its own icon (not colour alone).
    #[test]
    fn test_status_chip_contrast() {
        for tk in [DARK, LIGHT] {
            for s in [Status::Ok, Status::Warn, Status::Error, Status::Info] {
                for base in [tk.fill, tk.paper] {
                    let fg = tk.status_color(s);
                    let bg = tk.status_tint(s, base);
                    let r = contrast_ratio(fg, bg);
                    assert!(r >= 4.5, "{s:?} on its chip over {base:?}: {r:.2}");
                }
            }
        }
    }

    #[test]
    fn test_toast_queue_dedupes_and_expires() {
        let ctx = Context::default();
        theme::install_style(&ctx);
        motion::configure(&ctx, true);
        let input = |t: f64| egui::RawInput {
            time: Some(t),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        };
        let _ = ctx.run(input(0.0), |ctx| {
            toast(ctx, Status::Ok, "Project saved");
            toast(ctx, Status::Ok, "Project saved");
            toast(ctx, Status::Error, "Export failed");
        });
        assert_eq!(toast_texts(&ctx), vec!["Project saved", "Export failed"]);
        // An egui area is laid out invisibly on its first frame.
        let _ = ctx.run(input(0.1), show_toasts);
        let out = ctx.run(input(0.12), show_toasts);
        assert!(texts(&out).contains(&"Project saved".to_string()));
        // After the lifetime the confirmation goes; the error stays until dismissed.
        let _ = ctx.run(input(TOAST_LIFETIME + 1.0), show_toasts);
        let _ = ctx.run(input(TOAST_LIFETIME + 1.5), show_toasts);
        assert_eq!(toast_texts(&ctx), vec!["Export failed"]);
    }

    /// A banner in a top panel with room (`default_height`, as the app gives its banner strip)
    /// paints its problem, its detail and its action on the frame it appears; egui clips what
    /// overflows a panel's 20 px first-frame height.
    #[test]
    fn test_banner_paints_everything_on_the_first_frame() {
        let ctx = Context::default();
        theme::install_style(&ctx);
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::TopBottomPanel::top("p")
                    .default_height(160.0)
                    .show(ctx, |ui| {
                        banner(
                            ui,
                            Status::Error,
                            "Problem text.",
                            Some("Detail text."),
                            |ui| {
                                secondary_button(ui, "Fix it");
                            },
                        );
                    });
            },
        );
        let t = texts(&out);
        for want in ["Problem text.", "Detail text.", "Fix it"] {
            assert!(t.contains(&want.to_string()), "{want:?} missing: {t:?}");
        }
    }

    /// Idle: a settled kit screen asks for no repaint (CPU ~0).
    #[test]
    fn test_a_settled_kit_screen_schedules_no_repaint() {
        let ctx = Context::default();
        theme::install_style(&ctx);
        motion::configure(&ctx, false);
        let mut delay = std::time::Duration::ZERO;
        for i in 0..6 {
            let out = ctx.run(
                egui::RawInput {
                    time: Some(i as f64),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        primary_button(ui, "Run");
                        status_chip(ui, Status::Ok, "Ready");
                        progress_bar(ui, Some(0.5), "x");
                        let mut cur = 1;
                        segmented(ui, "s", &mut cur, &["a", "b"]);
                        let mut on = false;
                        switch(ui, &mut on, "t");
                    });
                    show_toasts(ctx);
                },
            );
            delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert_eq!(delay, std::time::Duration::MAX);
    }
}
