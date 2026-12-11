//! The application chrome drawn by `ui_frame`: the workflow bar (icon + label tabs with a
//! selection indicator that glides between them), the status bar (project, OpenFOAM and run
//! state chips) and the Ctrl+K command palette. Pure drawing: the frame decides what each
//! control does, so this file owns no application state (the palette's own query lives in the
//! egui context, per context, so it also works in a detached window).

use crate::icons::{self, Icon};
use crate::motion::{self, duration, Easing};
use crate::theme::{self, color32, font, radius, space, stroke, type_scale, Status};
use crate::widgets::kit;
use egui::{
    Align2, Color32, Context, FontId, Id, Margin, Pos2, Rect, Response, Rounding, Sense, Stroke,
    Ui, Vec2, WidgetInfo, WidgetType,
};

/// The panel frame of the workflow and status bars: the page background with a hairline.
pub(super) fn bar_frame(ctx: &Context) -> egui::Frame {
    let tk = theme::tokens_for(&ctx.style().visuals);
    egui::Frame::none()
        .fill(color32(tk.paper))
        .inner_margin(Margin::symmetric(space::M, space::XS))
        .stroke(Stroke::new(stroke::HAIRLINE, color32(tk.hairline)))
}

/// The central panel's frame: the surface colour with the page's reading margins.
pub(super) fn page_frame(ctx: &Context) -> egui::Frame {
    let tk = theme::tokens_for(&ctx.style().visuals);
    egui::Frame::none()
        .fill(color32(tk.fill))
        .inner_margin(Margin::symmetric(space::L, space::S))
}

/// The mono label tag above a page title: `STEP 2 OF 6`.
pub(super) fn page_tag(tab: usize) -> String {
    format!("Step {} of 6", tab + 1)
}

/// The one-line subtitle under a page title.
pub(super) fn page_subtitle(tab: usize) -> &'static str {
    match tab {
        0 => "Import, repair and name the surfaces of your geometry.",
        1 => "Set the mesh resolution, refinement and boundary layers.",
        2 => "Choose the physics, boundary conditions and solver settings.",
        3 => "Run the solver and watch residuals and forces converge.",
        4 => "Inspect fields, forces and plots from the finished run.",
        _ => "Review the change history, runs and numerical-trust records.",
    }
}

/// What one workflow tab shows.
pub(super) struct TabSpec {
    pub label: &'static str,
    pub icon: Icon,
    /// A tab behind a gate: drawn dimmed with a lock, takes no focus (a disabled focusable
    /// widget in egui 0.28 would break Tab traversal, see `skippable`).
    pub locked: bool,
    /// Why it is locked (the tooltip).
    pub locked_hint: &'static str,
    /// A run is working under this tab (a turning arc replaces the icon).
    pub busy: bool,
}

pub(super) struct BarResult {
    /// Per tab: its response if it is enabled.
    pub tabs: Vec<Option<Response>>,
    pub version_clicked: bool,
    pub palette_clicked: bool,
}

fn tab_font(ctx: &Context, selected: bool) -> FontId {
    if selected {
        FontId::new(type_scale::BODY, font::semibold_family(ctx))
    } else {
        FontId::new(type_scale::BODY, egui::FontFamily::Proportional)
    }
}

/// Draws the bar's contents. `active` is the current tab.
pub(super) fn workflow_bar(
    ui: &mut Ui,
    tabs: &[TabSpec],
    active: usize,
    version_label: &str,
) -> BarResult {
    let tk = theme::tokens_for(ui.visuals());
    let mut result = BarResult {
        tabs: Vec::new(),
        version_clicked: false,
        palette_clicked: false,
    };
    let bar_id = ui.id().with("workflow_bar");

    // Compact mode (no icons on the inactive tabs, tighter padding) when the full bar would
    // not fit the window at the 1024 px floor.
    let measure = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), tab_font(ui.ctx(), true), Color32::WHITE)
            .size()
            .x
    };
    let full: f32 = tabs
        .iter()
        .map(|t| measure(t.label) + theme::icon_size::SM + space::XS + 2.0 * space::M)
        .sum();
    let needed = full + 360.0;
    let compact = needed > ui.available_width();

    let mut rects: Vec<Option<Rect>> = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::XS;
        let brand = font::semibold(ui.ctx(), "StokesFOAM").size(16.0);
        let name = ui.label(brand);
        name.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, "StokesFOAM"));
        ui.add_space(space::S);
        for (i, tab) in tabs.iter().enumerate() {
            let selected = i == active;
            let galley = ui.painter().layout_no_wrap(
                tab.label.to_owned(),
                tab_font(ui.ctx(), true),
                Color32::WHITE,
            );
            let show_icon = !compact || selected || tab.busy;
            let pad = if compact { space::S } else { space::M };
            let icon_w = if show_icon {
                theme::icon_size::SM + space::XS + 2.0
            } else {
                0.0
            };
            let size = Vec2::new(galley.size().x + icon_w + 2.0 * pad, 34.0);
            let sense = if tab.locked {
                Sense::hover()
            } else {
                Sense::click()
            };
            let (rect, response) = ui.allocate_exact_size(size, sense);
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    !tab.locked,
                    selected,
                    tab.label,
                )
            });
            let (hover, press) = motion::hover_press(ui.ctx(), response.id, &response);
            let focus = motion::focus_ring(ui.ctx(), response.id, response.has_focus());
            if ui.is_rect_visible(rect) {
                let p = ui.painter();
                let wash = (hover * theme::state_layer::HOVER * 2.0 + press * 0.1).min(1.0);
                if wash > 0.0 && !selected {
                    p.rect_filled(
                        rect,
                        Rounding::same(radius::MD),
                        // Clamped: a full hover (wash 0.25+) must not push the factor past 1.
                        color32(tk.hover).gamma_multiply((wash * 4.0).min(1.0)),
                    );
                }
                let (fg, opacity) = if tab.locked {
                    (color32(tk.mid), theme::state_layer::DISABLED_OPACITY + 0.15)
                } else if selected || response.hovered() {
                    (color32(tk.ink), 1.0)
                } else {
                    (color32(tk.mid), 1.0)
                };
                let fg = fg.gamma_multiply(opacity);
                let mut x = rect.min.x + pad;
                if show_icon {
                    let r = Rect::from_center_size(
                        Pos2::new(x + theme::icon_size::SM / 2.0, rect.center().y),
                        Vec2::splat(theme::icon_size::SM),
                    );
                    if tab.busy {
                        let ph = motion::indeterminate_phase(ui.ctx(), 0.9) * std::f32::consts::TAU;
                        icons::paint_arc(p, r.center(), 6.0, ph, ph + 4.2, color32(tk.accent));
                    } else if tab.locked {
                        icons::paint(p, Icon::Lock, r, fg);
                    } else {
                        icons::paint(
                            p,
                            tab.icon,
                            r,
                            if selected { color32(tk.accent) } else { fg },
                        );
                    }
                    x += icon_w;
                }
                let galley = ui.painter().layout_no_wrap(
                    tab.label.to_owned(),
                    tab_font(ui.ctx(), selected),
                    fg,
                );
                // Painted vertically centred; a bold selected label is no wider than the box
                // (measured semibold) so nothing shifts.
                ui.painter().galley_with_override_text_color(
                    Pos2::new(x, rect.center().y - galley.size().y / 2.0),
                    galley,
                    fg,
                );
                paint_tab_focus(ui, rect, focus);
            }
            if tab.locked {
                response.clone().on_hover_text(tab.locked_hint);
                rects.push(None);
                result.tabs.push(None);
            } else {
                rects.push(Some(rect));
                result.tabs.push(Some(response));
            }
        }
        // The version button (About) and the palette hint.
        ui.add_space(space::S);
        result.version_clicked = kit::tertiary_button(ui, version_label).clicked();
        result.palette_clicked = palette_hint(ui).clicked();
    });

    // The selection indicator: a 2 px blue bar under the active tab that glides to the next.
    if let Some(Some(target)) = rects.get(active) {
        let ctx = ui.ctx().clone();
        let gx = motion::glide(
            &ctx,
            bar_id.with("x"),
            target.min.x,
            duration::BASE,
            Easing::EaseOut,
        );
        let gw = motion::glide(
            &ctx,
            bar_id.with("w"),
            target.width(),
            duration::BASE,
            Easing::EaseOut,
        );
        let gy = motion::glide(
            &ctx,
            bar_id.with("y"),
            target.max.y,
            duration::BASE,
            Easing::EaseOut,
        );
        let bar = Rect::from_min_size(
            Pos2::new(gx + space::S, gy - 2.0),
            Vec2::new((gw - 2.0 * space::S).max(8.0), 2.0),
        );
        ui.painter()
            .rect_filled(bar, Rounding::same(1.0), color32(tk.accent_fill));
    }
    result
}

fn paint_tab_focus(ui: &Ui, rect: Rect, t: f32) {
    kit::paint_focus_ring(ui, rect, radius::MD, t);
}

/// The compact "Search  Ctrl+K" pill in the workflow bar.
fn palette_hint(ui: &mut Ui) -> Response {
    let tk = theme::tokens_for(ui.visuals());
    let galley = ui.painter().layout_no_wrap(
        "Ctrl+K".to_owned(),
        FontId::new(type_scale::CAPTION, egui::FontFamily::Monospace),
        color32(tk.mid),
    );
    let size = Vec2::new(
        space::S + theme::icon_size::SM + space::XS + galley.size().x + space::S,
        28.0,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Search commands"));
    let (hover, press) = motion::hover_press(ui.ctx(), response.id, &response);
    let focus = motion::focus_ring(ui.ctx(), response.id, response.has_focus());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(
            rect,
            Rounding::same(radius::PILL),
            color32(tk.hover).gamma_multiply((hover + press).min(1.0)),
            Stroke::new(1.0_f32, color32(tk.line)),
        );
        icons::paint(
            p,
            Icon::Search,
            Rect::from_center_size(
                Pos2::new(
                    rect.min.x + space::S + theme::icon_size::SM / 2.0,
                    rect.center().y,
                ),
                Vec2::splat(theme::icon_size::SM),
            ),
            color32(tk.mid),
        );
        p.galley_with_override_text_color(
            Pos2::new(
                rect.max.x - space::S - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            color32(tk.mid),
        );
        kit::paint_focus_ring(ui, rect, radius::PILL, focus);
    }
    response.on_hover_text("Search commands (Ctrl+K)")
}

// ---- toasts queued from code that has no `Context` ------------------------------------------------

thread_local! {
    /// Toasts queued on the UI thread (the only thread that queues them) for its next frame. Per
    /// thread, so one window's toast never shows in another's (each test's app runs on its own
    /// test thread; a shared queue let one test's toast land in another's frame).
    static QUEUED_TOASTS: std::cell::RefCell<Vec<(Status, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Queues a toast from application logic (saved, exported, recovered); the frame shows it.
pub(super) fn queue_toast(status: Status, text: impl Into<String>) {
    let text = text.into();
    QUEUED_TOASTS.with(|q| q.borrow_mut().push((status, text)));
}

pub(super) fn take_queued_toasts() -> Vec<(Status, String)> {
    QUEUED_TOASTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

// ---- status bar --------------------------------------------------------------------------------

/// What the status bar reports.
pub(super) struct StatusInfo {
    pub project: Option<String>,
    pub openfoam_ready: bool,
    pub run_active: bool,
    pub history_held: bool,
    /// The UI zoom (BAS-15): shown while it is not 100 %.
    pub ui_zoom: f32,
}

pub(super) fn status_bar(ctx: &Context, info: &StatusInfo) {
    let tk = theme::tokens_for(&ctx.style().visuals);
    egui::TopBottomPanel::bottom("status_bar")
        .frame(bar_frame(ctx))
        .show_separator_line(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S;
                match &info.project {
                    Some(name) => {
                        ui.label(
                            egui::RichText::new("PROJECT")
                                .font(FontId::new(type_scale::LABEL, egui::FontFamily::Monospace))
                                .color(color32(tk.mid)),
                        );
                        ui.label(font::mono(name.clone()));
                    }
                    None => {
                        ui.label(egui::RichText::new("No project open").color(color32(tk.mid)));
                    }
                }
                ui.separator();
                if info.openfoam_ready {
                    kit::status_chip(ui, Status::Ok, "OpenFOAM ready");
                } else {
                    kit::status_chip(ui, Status::Warn, "OpenFOAM not set up");
                }
                if info.run_active {
                    kit::spinner(ui, 16.0);
                    kit::status_chip(ui, Status::Info, "Run in progress");
                } else {
                    kit::tag(ui, "No run active");
                }
                if info.history_held {
                    kit::status_chip(ui, Status::Error, "Saves held");
                }
                if (info.ui_zoom - 1.0).abs() > 0.001 {
                    ui.separator();
                    ui.label(crate::workspace::zoom_indicator::text(info.ui_zoom))
                        .on_hover_text("The UI zoom. Ctrl+0 (View > Actual Size) returns to 100%.");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("Ctrl+K  commands")
                            .font(FontId::new(
                                type_scale::CAPTION,
                                egui::FontFamily::Monospace,
                            ))
                            .color(color32(tk.mid)),
                    );
                });
            });
        });
}

// ---- command palette ---------------------------------------------------------------------------

/// A command the palette can run. The frame maps each to the same method the menu and the
/// shortcut call, so the palette is one more way in, never a second implementation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    GoTab(usize),
    OpenProject,
    ExportReport,
    Settings,
    Run,
    Stop,
    Undo,
    Redo,
    ResetLayout,
    OpenInParaView,
    ParaViewSettings,
    HelpTopics,
    About,
}

pub(super) struct Entry {
    pub command: Command,
    pub label: String,
    pub shortcut: &'static str,
    pub icon: Icon,
    pub enabled: bool,
}

#[derive(Clone, Default)]
struct PaletteState {
    open: bool,
    query: String,
    selected: usize,
    return_focus: Option<Id>,
}

fn palette_id() -> Id {
    Id::new("stokesfoam_command_palette")
}

fn palette_state(ctx: &Context) -> PaletteState {
    ctx.data(|d| d.get_temp::<PaletteState>(palette_id()))
        .unwrap_or_default()
}

fn set_palette_state(ctx: &Context, state: PaletteState) {
    ctx.data_mut(|d| d.insert_temp(palette_id(), state));
}

pub(super) fn palette_open(ctx: &Context) -> bool {
    palette_state(ctx).open
}

/// Opens the palette, remembering what had focus so closing returns there.
pub(super) fn open_palette(ctx: &Context) {
    let mut s = palette_state(ctx);
    if !s.open {
        s = PaletteState {
            open: true,
            query: String::new(),
            selected: 0,
            return_focus: ctx.memory(|m| m.focused()),
        };
        set_palette_state(ctx, s);
        ctx.request_repaint();
    }
}

/// Words of the query must each appear (case-insensitive) in the label.
pub(super) fn matches(query: &str, label: &str) -> bool {
    let label = label.to_lowercase();
    query
        .split_whitespace()
        .all(|w| label.contains(&w.to_lowercase()))
}

/// Draws the palette when open and returns the command chosen this frame. Ctrl+K (handled by the
/// caller through `open_palette`) opens it; Esc closes it and focus returns; arrows move,
/// Enter runs. Disabled entries show but do not run.
pub(super) fn palette(ctx: &Context, entries: &[Entry]) -> Option<Command> {
    let mut state = palette_state(ctx);
    if !state.open {
        return None;
    }
    let tk = theme::tokens_for(&ctx.style().visuals);
    // The palette keeps Tab inside itself: Tab would otherwise walk to controls behind it.
    ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
        i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab);
    });
    let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let down = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
    let up = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
    let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));

    // Backdrop dim (fades in).
    let t = motion::appear(
        ctx,
        palette_id().with("in"),
        duration::BASE,
        Easing::EaseOut,
    );
    egui::Area::new(Id::new("palette_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(ctx.screen_rect().min)
        .interactable(true)
        .show(ctx, |ui| {
            let rect = ctx.screen_rect();
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha((110.0 * t) as u8));
            if ui.allocate_rect(rect, Sense::click()).clicked() {
                state.open = false;
            }
        });

    let mut chosen = None;
    let visible: Vec<&Entry> = entries
        .iter()
        .filter(|e| matches(&state.query, &e.label))
        .collect();
    if !visible.is_empty() {
        state.selected = state.selected.min(visible.len() - 1);
        if down {
            state.selected = (state.selected + 1) % visible.len();
        }
        if up {
            state.selected = (state.selected + visible.len() - 1) % visible.len();
        }
    }
    let rise = (1.0 - t) * 10.0;
    egui::Area::new(Id::new("palette_area"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 72.0 + rise))
        .show(ctx, |ui| {
            ui.set_opacity(t);
            egui::Frame::none()
                .fill(color32(tk.fill))
                .stroke(Stroke::new(1.0_f32, color32(tk.line)))
                .rounding(Rounding::same(radius::LG))
                .shadow(theme::elevation::DIALOG.shadow())
                .inner_margin(Margin::same(space::S))
                .show(ui, |ui| {
                    ui.set_width(520.0);
                    ui.horizontal(|ui| {
                        icons::icon(ui, Icon::Search, theme::icon_size::MD, color32(tk.mid));
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut state.query)
                                .id(palette_id().with("query"))
                                .hint_text("Type a command")
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                        edit.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "Command search")
                        });
                        edit.request_focus();
                        if edit.changed() {
                            state.selected = 0;
                        }
                    });
                    ui.separator();
                    if visible.is_empty() {
                        ui.add_space(space::S);
                        ui.label(
                            egui::RichText::new(
                                "No command matches. Clear the search to list them all.",
                            )
                            .color(color32(tk.mid)),
                        );
                        ui.add_space(space::S);
                    }
                    let list_id = palette_id().with("list");
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            // The highlight glides between rows.
                            let sel_y = ui.cursor().min.y + state.selected as f32 * 30.0;
                            let gy = motion::glide(
                                ui.ctx(),
                                list_id,
                                sel_y,
                                duration::FAST,
                                Easing::EaseOut,
                            );
                            let row_w = ui.available_width();
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(ui.cursor().min.x, gy),
                                    Vec2::new(row_w, 28.0),
                                ),
                                Rounding::same(radius::MD),
                                color32(tk.hover),
                            );
                            for (i, entry) in visible.iter().enumerate() {
                                let (rect, r) =
                                    ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::click());
                                r.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        entry.enabled,
                                        &entry.label,
                                    )
                                });
                                if r.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                                    state.selected = i;
                                }
                                let selected = i == state.selected;
                                let fg = if !entry.enabled {
                                    color32(tk.mid).gamma_multiply(0.6)
                                } else if selected {
                                    color32(tk.ink)
                                } else {
                                    color32(tk.mid)
                                };
                                let p = ui.painter();
                                icons::paint(
                                    p,
                                    entry.icon,
                                    Rect::from_center_size(
                                        Pos2::new(rect.min.x + 16.0, rect.center().y),
                                        Vec2::splat(theme::icon_size::SM),
                                    ),
                                    if selected && entry.enabled {
                                        color32(tk.accent)
                                    } else {
                                        fg
                                    },
                                );
                                let g = p.layout_no_wrap(
                                    entry.label.clone(),
                                    FontId::new(type_scale::BODY, egui::FontFamily::Proportional),
                                    fg,
                                );
                                p.galley_with_override_text_color(
                                    Pos2::new(
                                        rect.min.x + 34.0,
                                        rect.center().y - g.size().y / 2.0,
                                    ),
                                    g,
                                    fg,
                                );
                                if !entry.shortcut.is_empty() {
                                    let g = p.layout_no_wrap(
                                        entry.shortcut.to_owned(),
                                        FontId::new(
                                            type_scale::CAPTION,
                                            egui::FontFamily::Monospace,
                                        ),
                                        color32(tk.mid),
                                    );
                                    p.galley_with_override_text_color(
                                        Pos2::new(
                                            rect.max.x - g.size().x - space::S,
                                            rect.center().y - g.size().y / 2.0,
                                        ),
                                        g,
                                        color32(tk.mid),
                                    );
                                }
                                if (r.clicked() && entry.enabled)
                                    || (enter && selected && entry.enabled)
                                {
                                    chosen = Some(entry.command);
                                }
                            }
                        });
                });
        });
    if chosen.is_some() || escape {
        state.open = false;
    }
    if !state.open {
        // Focus returns to the control that had it when the palette opened.
        if let Some(id) = state.return_focus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
    set_palette_state(ctx, state);
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_palette_matching_is_word_based_and_case_insensitive() {
        assert!(matches("", "Open Project…"));
        assert!(matches("open pro", "Open Project…"));
        assert!(matches("RUN", "Run & Monitor"));
        assert!(!matches("mesh run", "Run & Monitor"));
    }
}
