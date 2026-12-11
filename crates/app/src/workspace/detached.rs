//! Tools torn off into native OS windows of their own (egui multi-viewport, `eframe`'s wgpu
//! backend), DaVinci Resolve style: moved to another monitor, resized, maximized, kept on top,
//! and docked back by "Dock Back", by dragging the window's grip onto the main window, or by
//! closing the window — closing never loses the tool.
//!
//! Each window is an *immediate* viewport (`Context::show_viewport_immediate`): its contents are
//! drawn during the main window's frame with the app itself, so a tool behaves exactly as it does
//! docked. Where the backend cannot open native windows (egui's tests, or a platform without
//! multi-viewport support) the same window is drawn as an egui window inside the main one.
//!
//! Placement: kept in physical pixels with the display's scale (`WindowPlacementPx`). A window
//! opens where it was, clamped onto a display that is still there; for the first frames after it
//! opens, any difference from the wanted rectangle (winit converts the creation rectangle at the
//! primary monitor's scale, and a window landing on another monitor rescales itself) is
//! corrected, so it ends up within a pixel of where it was saved.

use super::displays::{Display, PxRect};
use super::scaling;
use super::tools;
use super::{DetachedWindow, WindowPlacementPx};

/// How many frames after opening a window's rectangle is checked and corrected.
const SETTLE_FRAMES: u32 = 8;
/// How many corrections are sent at most (a window manager that refuses a position must not be
/// fought forever).
const MAX_CORRECTIONS: u8 = 3;

/// A detached tool and what the app tracks about its window while it is open.
#[derive(Debug, Clone)]
pub struct Detached {
    pub window: DetachedWindow,
    /// Frames this window has been shown (0: not created yet).
    frames: u32,
    /// The rectangle it is being settled onto (from the state file or the tear-off point).
    settle: Option<WindowPlacementPx>,
    corrections: u8,
    /// While the grip is dragged: where in the window it was grabbed (points).
    grip: Option<egui::Pos2>,
    /// Whether the window was in full screen (F11 inside it) — its placement is not recorded then.
    fullscreen: bool,
    /// How many detached windows were open when this one was: the embedded stand-in window is
    /// cascaded by that many steps from the main window's centre.
    pub cascade: usize,
}

/// How far (points) each further window opened without a drag is cascaded from the last.
const CASCADE_STEP: f32 = 28.0;
/// After how many steps the cascade starts over at the centre.
const CASCADE_STEPS: usize = 6;

/// How far (points, down and right) the `index`-th window opened without a drag is moved from
/// the main window's centre, so several detached tools do not stack exactly.
pub fn cascade_offset(index: usize) -> egui::Vec2 {
    egui::Vec2::splat((index % CASCADE_STEPS) as f32 * CASCADE_STEP)
}

/// Where the centre of the `cascade`-th embedded window opens in the main window `screen`.
pub fn embedded_centre(screen: egui::Rect, cascade: usize) -> egui::Pos2 {
    screen.center() + cascade_offset(cascade)
}

/// What a detached window asked for this frame.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Dock Back pressed, the grip dropped on the main window, or the window closed.
    pub dock_back: bool,
    /// The grip is being dragged over the main window (it shows where the tool will dock).
    pub hovering_main: bool,
    /// The window's input this frame, when it has keyboard focus and key presses: the app's
    /// shortcuts (undo, run, zoom, …) act on them as on the main window's.
    pub keys: Option<egui::InputState>,
}

/// The viewport id of `tool`'s window (stable: the same tool is always the same window).
pub fn viewport_id(tool: &str) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("stokesfoam-detached-tool", tool))
}

impl Detached {
    /// A window for `window`, its saved rectangle clamped onto `displays` (if known).
    pub fn new(mut window: DetachedWindow, displays: Option<&[Display]>) -> Self {
        if let (Some(p), Some(displays)) = (window.placement, displays) {
            window.placement = Some(p.clamped(displays));
        }
        Self {
            settle: window.placement,
            window,
            frames: 0,
            corrections: 0,
            grip: None,
            fullscreen: false,
            cascade: 0,
        }
    }

    pub fn tool(&self) -> &str {
        &self.window.tool
    }

    /// Whether its window has been created (shown at least once).
    pub fn is_open(&self) -> bool {
        self.frames > 0
    }

    /// The builder for this frame: title, minimum size, level, and — when the window is created —
    /// its rectangle.
    fn builder(&self, zoom: f32) -> egui::ViewportBuilder {
        let spec = tools::spec_of(self.tool());
        let min = spec.map_or(egui::vec2(260.0, 180.0), |s| s.min_window);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(tools::window_title(self.tool()))
            .with_min_inner_size(min)
            .with_window_level(if self.window.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            });
        if self.frames == 0 {
            match self.window.placement {
                Some(p) => {
                    let (pos, size) = placement_in_points(p, zoom);
                    builder = builder.with_position(pos).with_inner_size(size);
                    if p.maximized {
                        builder = builder.with_maximized(true);
                    }
                }
                None => {
                    builder = builder
                        .with_inner_size(spec.map_or(egui::vec2(480.0, 360.0), |s| s.preferred));
                }
            }
        }
        builder
    }
}

/// Where a window placed at `p` is created, in egui points at `zoom` (egui-winit multiplies them
/// back by the zoom and the scale of the display the window opens on — `p.scale` after clamping).
pub fn placement_in_points(p: WindowPlacementPx, zoom: f32) -> (egui::Pos2, egui::Vec2) {
    let s = if p.scale > 0.0 { p.scale } else { 1.0 };
    (
        egui::pos2(
            scaling::px_to_points(p.outer_pos[0] as f32, s, zoom),
            scaling::px_to_points(p.outer_pos[1] as f32, s, zoom),
        ),
        egui::vec2(
            scaling::px_to_points(p.inner_size[0] as f32, s, zoom),
            scaling::px_to_points(p.inner_size[1] as f32, s, zoom),
        ),
    )
}

/// The placement of a window whose viewport reports `outer` and `inner` (points) at native scale
/// `native` and `zoom`.
pub fn placement_from_info(
    outer: egui::Rect,
    inner: egui::Rect,
    native: f32,
    zoom: f32,
    maximized: bool,
) -> WindowPlacementPx {
    let px = |v: f32| scaling::points_to_px(v, native, zoom);
    WindowPlacementPx {
        outer_pos: [px(outer.min.x), px(outer.min.y)],
        inner_size: [px(inner.width()), px(inner.height())],
        scale: native,
        maximized,
    }
}

/// Whether two placements are within `tolerance` pixels of each other (position and size).
pub fn within(a: WindowPlacementPx, b: WindowPlacementPx, tolerance: i32) -> bool {
    (0..2).all(|i| {
        (a.outer_pos[i] - b.outer_pos[i]).abs() <= tolerance
            && (a.inner_size[i] - b.inner_size[i]).abs() <= tolerance
    })
}

/// A rectangle (points, in one window) in physical desktop pixels.
pub fn rect_to_px(rect: egui::Rect, native: f32, zoom: f32) -> PxRect {
    let px = |v: f32| scaling::points_to_px(v, native, zoom);
    [
        px(rect.min.x),
        px(rect.min.y),
        px(rect.max.x),
        px(rect.max.y),
    ]
}

fn contains(rect: PxRect, p: [i32; 2]) -> bool {
    p[0] >= rect[0] && p[0] < rect[2] && p[1] >= rect[1] && p[1] < rect[3]
}

/// Draws `d`'s window for this frame: a header (grip, "Always on top", "Dock Back") over the
/// tool's `content`. `main_inner_px` is the main window's client area in desktop pixels (where a
/// dropped grip docks the tool); `modal_open` greys the window out behind a modal dialog.
pub fn show(
    ctx: &egui::Context,
    d: &mut Detached,
    zoom: f32,
    main_inner_px: Option<PxRect>,
    modal_open: bool,
    content: impl FnOnce(&mut egui::Ui),
) -> Outcome {
    let id = viewport_id(d.tool());
    let builder = d.builder(zoom);
    let mut outcome = Outcome::default();
    ctx.show_viewport_immediate(id, builder, |ctx, class| {
        if class == egui::ViewportClass::Embedded {
            let mut open = true;
            let size = tools::spec_of(d.tool()).map_or(egui::vec2(480.0, 360.0), |s| s.preferred);
            egui::Window::new(tools::window_title(d.tool()))
                .id(egui::Id::new(("stokesfoam-detached-embedded", d.tool())))
                .default_size(size)
                // Opens over the middle of the main window (cascaded like the native windows),
                // not at its top-left corner over the screen's heading; it can still be moved.
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(embedded_centre(ctx.screen_rect(), d.cascade))
                .constrain(true)
                .open(&mut open)
                .show(ctx, |ui| {
                    header(ui, d, &mut outcome, None, None);
                    crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, content);
                });
            if !open {
                outcome.dock_back = true;
            }
            d.frames += 1;
            return;
        }
        let info = ctx.input(|i| i.viewport().clone());
        let native = info.native_pixels_per_point.unwrap_or(1.0);
        egui::TopBottomPanel::top(egui::Id::new(("detached-header", d.window.tool.as_str()))).show(
            ctx,
            |ui| {
                header(
                    ui,
                    d,
                    &mut outcome,
                    Some(&info),
                    main_inner_px.map(|r| (r, native, zoom)),
                )
            },
        );
        egui::CentralPanel::default().show(ctx, |ui| {
            crate::widgets::skippable::add_enabled_ui_behind_modal(ui, modal_open, content);
        });
        if info.close_requested() {
            outcome.dock_back = true;
        }
        // F11 inside a detached window makes *that* window full screen (shortcuts go to the
        // focused window).
        if ctx.input(scaling::fullscreen_toggle_pressed) {
            d.fullscreen = !info.fullscreen.unwrap_or(d.fullscreen);
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(d.fullscreen));
        } else if let Some(fullscreen) = info.fullscreen {
            d.fullscreen = fullscreen;
        }
        track_placement(ctx, d, &info, zoom);
        let focused = info.focused.unwrap_or(false);
        let has_keys = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
        if focused && has_keys {
            outcome.keys = Some(ctx.input(|i| i.clone()));
        }
        d.frames += 1;
    });
    outcome
}

/// Records where the window is, or — while it is settling — corrects it towards where it should
/// be.
fn track_placement(ctx: &egui::Context, d: &mut Detached, info: &egui::ViewportInfo, zoom: f32) {
    let (Some(outer), Some(inner), Some(native)) = (
        info.outer_rect,
        info.inner_rect,
        info.native_pixels_per_point,
    ) else {
        return; // minimized, or not reported (yet)
    };
    if d.fullscreen || info.minimized == Some(true) {
        return;
    }
    let maximized = info.maximized.unwrap_or(false);
    let now = placement_from_info(outer, inner, native, zoom, maximized);
    if let Some(target) = d.settle {
        if d.frames >= SETTLE_FRAMES || d.corrections >= MAX_CORRECTIONS {
            d.settle = None;
        } else if target.maximized {
            if !maximized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                d.corrections += 1;
            } else {
                d.settle = None;
            }
            return;
        } else if !within(now, target, 1) {
            let (pos, size) = placement_in_points(
                WindowPlacementPx {
                    scale: native,
                    ..target
                },
                zoom,
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            d.corrections += 1;
            return;
        } else {
            d.settle = None;
        }
    }
    if maximized {
        // The rectangle kept is the one it un-maximizes to (the last one seen un-maximized).
        if let Some(p) = &mut d.window.placement {
            p.maximized = true;
        } else {
            d.window.placement = Some(now);
        }
    } else {
        d.window.placement = Some(now);
    }
}

/// The header strip: a grip to drag the window (dropped on the main window, it docks the tool),
/// "Always on top", and "Dock Back". `info`/`main` are `None` for an embedded window.
fn header(
    ui: &mut egui::Ui,
    d: &mut Detached,
    outcome: &mut Outcome,
    info: Option<&egui::ViewportInfo>,
    main: Option<(PxRect, f32, f32)>,
) {
    // No hover tooltips here: in a zoomed immediate viewport egui (0.28) can lay a tooltip
    // over the very control it explains for a frame, swallowing a quick click on it.
    ui.horizontal_wrapped(|ui| {
        let icon = tools::spec_of(d.tool()).map_or("", |s| s.icon);
        let dots = grip_dots(ui);
        let label = ui.add(
            egui::Label::new(egui::RichText::new(format!("{icon} {}", d.tool())).strong())
                .sense(egui::Sense::drag()),
        );
        let grip = dots | label;
        if let (Some(info), Some((main_px, native, zoom))) = (info, main) {
            drag_grip(ui.ctx(), d, outcome, &grip, info, main_px, native, zoom);
        }
        let mut on_top = d.window.always_on_top;
        if ui.checkbox(&mut on_top, "Always on top").changed() {
            d.window.always_on_top = on_top;
        }
        if ui.button("Dock Back").clicked() {
            outcome.dock_back = true;
        }
    });
}

/// Moves the window with the grip (the pointer stays on the grip, so each frame's offset from
/// where it was grabbed is how far the window moves) and docks the tool when the grip is dropped
/// over the main window.
#[allow(clippy::too_many_arguments)]
fn drag_grip(
    ctx: &egui::Context,
    d: &mut Detached,
    outcome: &mut Outcome,
    grip: &egui::Response,
    info: &egui::ViewportInfo,
    main_px: PxRect,
    native: f32,
    zoom: f32,
) {
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let screen_px = match (pointer, info.inner_rect) {
        (Some(p), Some(inner)) => Some([
            scaling::points_to_px(inner.min.x + p.x, native, zoom),
            scaling::points_to_px(inner.min.y + p.y, native, zoom),
        ]),
        _ => None,
    };
    if grip.drag_started() {
        d.grip = pointer;
    }
    if grip.dragged() {
        if let (Some(start), Some(now), Some(outer)) = (d.grip, pointer, info.outer_rect) {
            let delta = now - start;
            if delta.length_sq() > 0.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(outer.min + delta));
            }
        }
        outcome.hovering_main = screen_px.is_some_and(|p| contains(main_px, p));
    }
    if grip.drag_stopped() {
        d.grip = None;
        if screen_px.is_some_and(|p| contains(main_px, p)) {
            outcome.dock_back = true;
        }
    }
}

/// The grip's six dots, painted (no font has to carry a grip glyph), sensing drags.
fn grip_dots(ui: &mut egui::Ui) -> egui::Response {
    let height = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(8.0, height), egui::Sense::drag());
    if ui.is_rect_visible(rect) {
        let color = ui.visuals().widgets.noninteractive.fg_stroke.color;
        for col in 0..2 {
            for row in 0..3 {
                let at = rect.center() + egui::vec2(col as f32 * 4.0 - 2.0, row as f32 * 4.0 - 4.0);
                ui.painter().circle_filled(at, 1.1, color);
            }
        }
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UIX-26 for detached windows: a placement saved at any Windows scale and UI zoom is created
    /// at points that egui-winit turns back into the same pixels — within 1 px — and reading the
    /// created window back gives the saved placement.
    #[test]
    fn test_a_detached_placement_round_trips_within_a_pixel() {
        for dpi in [96, 120, 144, 192, 240] {
            let scale = scaling::scale_for_dpi(dpi);
            for zoom in [0.8, 1.0, 1.25, 2.0] {
                for saved in [
                    WindowPlacementPx {
                        outer_pos: [-1913, 37],
                        inner_size: [641, 479],
                        scale,
                        maximized: false,
                    },
                    WindowPlacementPx {
                        outer_pos: [3851, -1077],
                        inner_size: [1203, 917],
                        scale,
                        maximized: true,
                    },
                ] {
                    let (pos, size) = placement_in_points(saved, zoom);
                    // What egui-winit does: points x zoom x the window's scale.
                    let ppp = scaling::pixels_per_point(scale, zoom);
                    let outer = egui::Rect::from_min_size(pos, egui::vec2(size.x + 2.0, size.y));
                    let inner = egui::Rect::from_min_size(pos + egui::vec2(1.0, 31.0), size);
                    let created_outer = [
                        (outer.min.x * ppp).round() as i32,
                        (outer.min.y * ppp).round() as i32,
                    ];
                    let created_inner = [
                        (inner.width() * ppp).round() as i32,
                        (inner.height() * ppp).round() as i32,
                    ];
                    assert_eq!(created_outer, saved.outer_pos, "dpi {dpi} zoom {zoom}");
                    assert_eq!(created_inner, saved.inner_size, "dpi {dpi} zoom {zoom}");
                    let read = placement_from_info(outer, inner, scale, zoom, saved.maximized);
                    assert!(within(read, saved, 1), "{read:?} vs {saved:?}");
                }
            }
        }
    }

    #[test]
    fn test_within() {
        let a = WindowPlacementPx {
            outer_pos: [10, 10],
            inner_size: [100, 100],
            scale: 1.0,
            maximized: false,
        };
        let mut b = a;
        b.outer_pos[0] += 1;
        assert!(within(a, b, 1));
        b.inner_size[1] += 2;
        assert!(!within(a, b, 1));
    }

    /// Off a multi-viewport backend (these tests), a detached tool is drawn as a window inside
    /// the main one, with its title, header and contents; closing it asks for it to dock back.
    #[test]
    fn test_an_embedded_detached_window_shows_its_tool_and_docks_back_on_close() {
        let ctx = egui::Context::default();
        let mut d = Detached::new(
            DetachedWindow {
                tool: tools::RESIDUALS.to_string(),
                placement: None,
                always_on_top: false,
                origin_stage: 3,
            },
            None,
        );
        let run = |ctx: &egui::Context, d: &mut Detached, events: Vec<egui::Event>| {
            let mut outcome = None;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |_| {});
                    outcome = Some(show(ctx, d, 1.0, None, false, |ui| {
                        ui.label("residual plot here");
                    }));
                },
            );
            (output, outcome.unwrap())
        };
        let mut texts = Vec::new();
        let mut last = None;
        for _ in 0..3 {
            let (output, outcome) = run(&ctx, &mut d, vec![]);
            assert!(!outcome.dock_back);
            texts = crate::workspace::test_support::texts(&output);
            last = Some(output);
        }
        assert!(d.is_open());
        for wanted in ["StokesFOAM — Residuals", "residual plot here", "Dock Back"] {
            assert!(
                texts.iter().any(|(t, _)| t == wanted),
                "{wanted}: {texts:?}"
            );
        }
        // Dock Back.
        let at = texts
            .iter()
            .find(|(t, _)| t == "Dock Back")
            .map(|(_, r)| r.center())
            .unwrap();
        let _ = last;
        run(&ctx, &mut d, vec![egui::Event::PointerMoved(at)]);
        run(
            &ctx,
            &mut d,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let (_, outcome) = run(
            &ctx,
            &mut d,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(outcome.dock_back);
    }
}
