//! BAS-15 / UX Baseline "Layout floor": scale-factor math and the app's own UI zoom.
//!
//! Three factors decide how big one egui point is on screen:
//!
//! * the **native scale** of the display a window is on (Windows' 100/125/150/200/250 %, winit's
//!   `scale_factor`, egui's `native_pixels_per_point`) — per window, so a window dragged onto a
//!   monitor with another scale re-renders at that monitor's scale (winit's `ScaleFactorChanged`,
//!   which egui turns into a new `pixels_per_point` and a re-rasterised font atlas: text stays
//!   crisp, never a stretched bitmap);
//! * the **UI zoom** the user picks in StokesFOAM (View > Zoom In / Zoom Out / Actual Size,
//!   Ctrl+= / Ctrl+- / Ctrl+0), independent of the OS scale, kept in the state file; and
//! * their product, egui's `pixels_per_point`, which every window uses for its layout.
//!
//! Rectangles kept across launches are kept in **physical pixels** with the native scale they
//! were measured at, as Windows keeps window placements: points depend on the zoom and on the
//! monitor, pixels do not.

/// The zoom levels Zoom In / Zoom Out step through (1.0 = 100 %).
pub const ZOOM_STEPS: [f32; 13] = [
    0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];

/// The smallest and largest UI zoom (a hand-edited state file is clamped to these).
pub const MIN_ZOOM: f32 = ZOOM_STEPS[0];
pub const MAX_ZOOM: f32 = ZOOM_STEPS[ZOOM_STEPS.len() - 1];

/// A zoom the app can use: finite and within `MIN_ZOOM..=MAX_ZOOM`; anything else is 100 %.
pub fn sanitize_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

/// The next zoom step above `zoom` (or `MAX_ZOOM`).
pub fn zoom_in(zoom: f32) -> f32 {
    let zoom = sanitize_zoom(zoom);
    ZOOM_STEPS
        .iter()
        .copied()
        .find(|step| *step > zoom + 0.005)
        .unwrap_or(MAX_ZOOM)
}

/// The next zoom step below `zoom` (or `MIN_ZOOM`).
pub fn zoom_out(zoom: f32) -> f32 {
    let zoom = sanitize_zoom(zoom);
    ZOOM_STEPS
        .iter()
        .rev()
        .copied()
        .find(|step| *step < zoom - 0.005)
        .unwrap_or(MIN_ZOOM)
}

/// "125%" for 1.25.
pub fn percent_label(zoom: f32) -> String {
    format!("{}%", (zoom * 100.0).round() as i32)
}

/// What the zoom shortcuts ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomCommand {
    In,
    Out,
    Reset,
}

impl ZoomCommand {
    /// The zoom after this command, from `zoom`.
    pub fn apply(self, zoom: f32) -> f32 {
        match self {
            Self::In => zoom_in(zoom),
            Self::Out => zoom_out(zoom),
            Self::Reset => 1.0,
        }
    }
}

/// Ctrl+= (or Ctrl++), Ctrl+- and Ctrl+0, read from this frame's key events — the standard
/// Windows zoom shortcuts (browsers, Office, Explorer).
pub fn zoom_command(input: &egui::InputState) -> Option<ZoomCommand> {
    input.events.iter().find_map(|event| match event {
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if modifiers.command && !modifiers.alt => match key {
            egui::Key::Equals | egui::Key::Plus => Some(ZoomCommand::In),
            egui::Key::Minus => Some(ZoomCommand::Out),
            egui::Key::Num0 if !modifiers.shift => Some(ZoomCommand::Reset),
            _ => None,
        },
        _ => None,
    })
}

/// F11 (no modifiers): toggles true full screen — the Windows convention (Explorer, browsers).
pub fn fullscreen_toggle_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::F11,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if modifiers.is_none()
        )
    })
}

/// egui's `pixels_per_point`: the display's native scale times the UI zoom.
pub fn pixels_per_point(native_scale: f32, zoom: f32) -> f32 {
    native_scale * zoom
}

/// A length in physical pixels as egui points, on a display at `native_scale` with `zoom`.
pub fn px_to_points(px: f32, native_scale: f32, zoom: f32) -> f32 {
    px / pixels_per_point(native_scale, zoom)
}

/// A length in egui points as physical pixels (rounded to the nearest pixel).
pub fn points_to_px(points: f32, native_scale: f32, zoom: f32) -> i32 {
    (points * pixels_per_point(native_scale, zoom)).round() as i32
}

/// The native scale Windows calls `dpi` (96 = 100 %).
pub fn scale_for_dpi(dpi: u32) -> f32 {
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / crate::window_placement::BASE_DPI as f32
    }
}

/// `rect` with every edge on a whole physical pixel at `pixels_per_point` — a panel edge
/// between pixels is drawn blurred (anti-aliased over two pixel columns).
pub fn snap_rect_to_pixels(rect: egui::Rect, pixels_per_point: f32) -> egui::Rect {
    let snap = |v: f32| (v * pixels_per_point).round() / pixels_per_point;
    egui::Rect::from_min_max(
        egui::pos2(snap(rect.min.x), snap(rect.min.y)),
        egui::pos2(snap(rect.max.x), snap(rect.max.y)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zoom_steps_walk_up_and_down_and_stop_at_the_ends() {
        assert_eq!(zoom_in(1.0), 1.1);
        assert_eq!(zoom_in(1.1), 1.25);
        assert_eq!(zoom_out(1.0), 0.9);
        assert_eq!(zoom_out(0.9), 0.8);
        assert_eq!(zoom_in(MAX_ZOOM), MAX_ZOOM);
        assert_eq!(zoom_out(MIN_ZOOM), MIN_ZOOM);
        // A zoom between steps goes to the next step in that direction.
        assert_eq!(zoom_in(1.3), 1.5);
        assert_eq!(zoom_out(1.3), 1.25);
        // Up then down returns to where it started, from every step.
        for step in ZOOM_STEPS {
            if step < MAX_ZOOM {
                assert_eq!(zoom_out(zoom_in(step)), step, "{step}");
            }
        }
        assert_eq!(ZoomCommand::Reset.apply(2.5), 1.0);
    }

    #[test]
    fn test_unusable_zoom_values_are_sanitised() {
        assert_eq!(sanitize_zoom(f32::NAN), 1.0);
        assert_eq!(sanitize_zoom(f32::INFINITY), 1.0);
        assert_eq!(sanitize_zoom(0.0), 1.0);
        assert_eq!(sanitize_zoom(-2.0), 1.0);
        assert_eq!(sanitize_zoom(9.0), MAX_ZOOM);
        assert_eq!(sanitize_zoom(0.1), MIN_ZOOM);
        assert_eq!(sanitize_zoom(1.25), 1.25);
    }

    /// BAS-15: at every Windows scale (100–250 %) and every zoom step, a length converted from
    /// pixels to points and back is within half a pixel (rounded: exact) — what a window
    /// rectangle restored at another scale relies on.
    #[test]
    fn test_pixel_point_round_trip_at_every_scale_and_zoom() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            let scale = scale_for_dpi(dpi);
            for zoom in ZOOM_STEPS {
                for px in [0, 1, 7, 333, 1024, 1919, 3840, -1280, -7] {
                    let points = px_to_points(px as f32, scale, zoom);
                    assert_eq!(
                        points_to_px(points, scale, zoom),
                        px,
                        "dpi {dpi} zoom {zoom} px {px}"
                    );
                }
            }
        }
        assert_eq!(scale_for_dpi(96), 1.0);
        assert_eq!(scale_for_dpi(240), 2.5);
        assert_eq!(scale_for_dpi(0), 1.0, "unknown DPI is 100 %");
        assert_eq!(pixels_per_point(1.5, 2.0), 3.0);
    }

    #[test]
    fn test_snapped_rect_edges_are_whole_pixels() {
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let rect = egui::Rect::from_min_max(egui::pos2(10.33, 7.71), egui::pos2(401.49, 99.06));
            let snapped = snap_rect_to_pixels(rect, ppp);
            for v in [snapped.min.x, snapped.min.y, snapped.max.x, snapped.max.y] {
                let px = v * ppp;
                assert!((px - px.round()).abs() < 1e-3, "{ppp}: {v} is {px} px");
            }
            assert!((snapped.width() - rect.width()).abs() <= 1.0 / ppp + 1e-4);
        }
    }

    fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn input_with(events: Vec<egui::Event>) -> egui::InputState {
        let ctx = egui::Context::default();
        let mut out = None;
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| out = Some(ctx.input(|i| i.clone())),
        );
        out.unwrap()
    }

    #[test]
    fn test_zoom_and_full_screen_shortcuts() {
        let ctrl = egui::Modifiers::COMMAND;
        let cases = [
            (egui::Key::Equals, ctrl, Some(ZoomCommand::In)),
            (egui::Key::Plus, ctrl, Some(ZoomCommand::In)),
            (egui::Key::Minus, ctrl, Some(ZoomCommand::Out)),
            (egui::Key::Num0, ctrl, Some(ZoomCommand::Reset)),
            (egui::Key::Equals, egui::Modifiers::NONE, None),
            (egui::Key::Num0, egui::Modifiers::NONE, None),
        ];
        for (key, modifiers, wanted) in cases {
            let input = input_with(vec![key_event(key, modifiers)]);
            assert_eq!(zoom_command(&input), wanted, "{key:?} {modifiers:?}");
        }
        assert!(fullscreen_toggle_pressed(&input_with(vec![key_event(
            egui::Key::F11,
            egui::Modifiers::NONE
        )])));
        assert!(!fullscreen_toggle_pressed(&input_with(vec![key_event(
            egui::Key::F11,
            egui::Modifiers::SHIFT
        )])));
    }
}
