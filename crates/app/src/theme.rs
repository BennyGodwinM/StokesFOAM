//! The project's single token file (CLAUDE.md UX Baseline "Design system": tokens live here,
//! never hard-coded per widget). Every later screen must read colors from here.

/// One named color, stored as (r, g, b) in 0-255.
pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub paper: Rgb,
    pub fill: Rgb,
    pub line: Rgb,
    pub mid: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
    /// The fill behind a selected item (`egui` `selection.bg_fill`): the workflow bar's current
    /// tab, selected rows, chosen combo entries, and text-edit selection highlights. A tint of
    /// `accent`, so selected text, painted in `accent`, clears 4.5:1 on it, and `ink` (the text
    /// inside a text-edit selection) does too (issue #47, test_contrast_ratios).
    pub selection_fill: Rgb,
    /// Error text (validation messages, error-banner problems). Must clear 4.5:1 body-text
    /// contrast against `fill` and `paper` (see test_error_token_contrast).
    pub error: Rgb,
    /// The 3D viewport's canvas, its placeholder text, the plain mesh surface, and the
    /// highlighted (failed-check) cells' surface. The canvas is dark in both themes, as 3D
    /// viewports conventionally are.
    pub viewport_bg: Rgb,
    pub viewport_text: Rgb,
    pub mesh_surface: Rgb,
    pub mesh_highlight: Rgb,
    /// S-05's cut-plane outline (its fill is this at low alpha) and picked-point marker —
    /// both non-text graphics, so >= 3:1 against `viewport_bg` (test_viewport_token_contrast).
    pub cut_plane: Rgb,
    pub pick_marker: Rgb,
}

pub const DARK: Tokens = Tokens {
    paper: (0x15, 0x17, 0x1A),
    fill: (0x20, 0x23, 0x27),
    // `line` is what `egui_visuals` actually applies as the control-boundary stroke, rendered
    // against `fill` (the real panel background), not `paper` — lightened again here so
    // contrast_ratio(line, fill) clears WCAG's 3:1 non-text minimum (see test_contrast_ratios).
    line: (0x6F, 0x77, 0x7E),
    mid: (0x9B, 0xA3, 0xAA),
    ink: (0xE6, 0xE8, 0xEA),
    accent: (0x4F, 0xA8, 0xD8),
    selection_fill: (0x16, 0x30, 0x42),
    error: (0xFF, 0x8A, 0x80),
    viewport_bg: (0x28, 0x2B, 0x30),
    viewport_text: (0xC8, 0xCD, 0xD2),
    mesh_surface: (0x8C, 0x94, 0x9E),
    mesh_highlight: (0xD9, 0x40, 0x33),
    cut_plane: (0x4F, 0xC3, 0xF7),
    pick_marker: (0xFF, 0xD5, 0x4F),
};

pub const LIGHT: Tokens = Tokens {
    paper: (0xF1, 0xF3, 0xF4),
    fill: (0xFF, 0xFF, 0xFF),
    // Darkened from the original #C7CCD1 for the same reason, on the light theme's paper.
    line: (0x7B, 0x83, 0x8A),
    mid: (0x5B, 0x63, 0x68),
    ink: (0x1B, 0x1E, 0x21),
    accent: (0x1E, 0x6F, 0xA3),
    selection_fill: (0xDF, 0xEE, 0xF8),
    error: (0xB0, 0x1E, 0x1E),
    viewport_bg: (0x28, 0x2B, 0x30),
    viewport_text: (0xC8, 0xCD, 0xD2),
    mesh_surface: (0x8C, 0x94, 0x9E),
    mesh_highlight: (0xD9, 0x40, 0x33),
    cut_plane: (0x4F, 0xC3, 0xF7),
    pick_marker: (0xFF, 0xD5, 0x4F),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

impl Mode {
    /// Follows the OS setting unless the user overrode it. On Windows, `dark_light`-style
    /// detection reads the registry; this stays feature-gated behind `cfg(windows)` so unit
    /// tests on any host still compile.
    pub fn follow_system() -> Mode {
        #[cfg(windows)]
        {
            if dark_light::detect() == dark_light::Mode::Dark {
                Mode::Dark
            } else {
                Mode::Light
            }
        }
        #[cfg(not(windows))]
        Mode::Dark
    }

    pub fn tokens(self) -> Tokens {
        match self {
            Mode::Dark => DARK,
            Mode::Light => LIGHT,
        }
    }
}

/// Relative luminance per WCAG 2.x, used by `contrast_ratio`.
fn relative_luminance((r, g, b): Rgb) -> f64 {
    fn channel(c: u8) -> f64 {
        let c = c as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// WCAG contrast ratio between two colors, always >= 1.0.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a) + 0.05;
    let lb = relative_luminance(b) + 0.05;
    if la > lb {
        la / lb
    } else {
        lb / la
    }
}

/// The field colour map (low → high) S-05's viewport colours the mesh surface with — the
/// perceptually uniform, colour-blind-safe viridis ramp, the same in both themes.
pub const FIELD_COLORMAP: [Rgb; 5] = [
    (0x44, 0x01, 0x54),
    (0x3B, 0x52, 0x8B),
    (0x21, 0x91, 0x8C),
    (0x5E, 0xC9, 0x62),
    (0xFD, 0xE7, 0x25),
];

/// `FIELD_COLORMAP` sampled at `t` in [0, 1] (clamped; NaN reads as 0), linearly between
/// stops, as linear 0-1 floats for the GPU.
pub fn colormap(t: f32) -> [f32; 3] {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let scaled = t * (FIELD_COLORMAP.len() - 1) as f32;
    let i = (scaled.floor() as usize).min(FIELD_COLORMAP.len() - 2);
    let f = scaled - i as f32;
    let (a, b) = (FIELD_COLORMAP[i], FIELD_COLORMAP[i + 1]);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f) / 255.0;
    [lerp(a.0, b.0), lerp(a.1, b.1), lerp(a.2, b.2)]
}

/// A token as linear 0-1 floats, for GPU vertex colours.
pub fn rgb_f32((r, g, b): Rgb) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// A token as an `egui` colour.
pub fn color32((r, g, b): Rgb) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

/// The token set behind the visuals a screen is drawn with (screens get `ui.visuals()`, not
/// the `Mode`).
pub fn tokens_for(visuals: &egui::Visuals) -> Tokens {
    if visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

/// Builds an `egui::Visuals` from the token set, so every screen composes from one place.
pub fn egui_visuals(tokens: Tokens, mode: Mode) -> egui::Visuals {
    let mut visuals = match mode {
        Mode::Dark => egui::Visuals::dark(),
        Mode::Light => egui::Visuals::light(),
    };
    let rgb = |(r, g, b): Rgb| egui::Color32::from_rgb(r, g, b);
    visuals.panel_fill = rgb(tokens.fill);
    visuals.window_fill = rgb(tokens.fill);
    visuals.widgets.noninteractive.bg_fill = rgb(tokens.fill);
    visuals.widgets.noninteractive.fg_stroke.color = rgb(tokens.ink);
    visuals.widgets.inactive.fg_stroke.color = rgb(tokens.mid);
    visuals.hyperlink_color = rgb(tokens.accent);
    visuals.error_fg_color = rgb(tokens.error);
    // Issue #47: egui paints a selected label's text in `selection.stroke` over
    // `selection.bg_fill`. Both used to be `accent` (1:1, unreadable). The fill is now an
    // accent tint and the text stays `accent`: 5.16:1 dark, 4.59:1 light.
    visuals.selection.bg_fill = rgb(tokens.selection_fill);
    // TOR-01-BFxMmJO: `line` is the real control-boundary stroke (every widget state's
    // `bg_stroke`), and `accent` is the real focus-indicator stroke — both genuinely rendered,
    // not just computed for the contrast test.
    visuals.widgets.noninteractive.bg_stroke.color = rgb(tokens.line);
    visuals.widgets.inactive.bg_stroke.color = rgb(tokens.line);
    visuals.widgets.hovered.bg_stroke.color = rgb(tokens.line);
    visuals.widgets.active.bg_stroke.color = rgb(tokens.line);
    visuals.widgets.open.bg_stroke.color = rgb(tokens.line);
    visuals.selection.stroke.color = rgb(tokens.accent);
    visuals.widgets.active.fg_stroke.color = rgb(tokens.accent);
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-BFxMmJO: body text >= 4.5:1, control/focus boundaries >= 3:1, in both themes —
    /// measured against `fill`, the color `egui_visuals` actually sets as `panel_fill` /
    /// `window_fill` (what body text and widget boundaries are really rendered against), not
    /// `paper`, which no widget in `egui_visuals` uses as a background.
    #[test]
    fn test_contrast_ratios() {
        for tokens in [DARK, LIGHT] {
            let body = contrast_ratio(tokens.ink, tokens.fill);
            assert!(
                body >= 4.5,
                "body text contrast {body} < 4.5:1 for {tokens:?}"
            );

            // Issue #47: selected text (accent) and text inside a text-edit selection (ink),
            // both on the selection fill.
            let selected = contrast_ratio(tokens.accent, tokens.selection_fill);
            let highlighted = contrast_ratio(tokens.ink, tokens.selection_fill);
            assert!(
                selected >= 4.5,
                "selected text contrast {selected} < 4.5:1 for {tokens:?}"
            );
            assert!(
                highlighted >= 4.5,
                "text-edit selection contrast {highlighted} < 4.5:1 for {tokens:?}"
            );

            let boundary = contrast_ratio(tokens.line, tokens.fill);
            let focus = contrast_ratio(tokens.accent, tokens.fill);
            assert!(
                boundary >= 3.0,
                "control boundary contrast {boundary} < 3:1 for {tokens:?}"
            );
            assert!(
                focus >= 3.0,
                "focus indicator contrast {focus} < 3:1 for {tokens:?}"
            );
        }
    }

    /// UX Baseline "Contrast" (S-02 Mesh Workspace and every error text): the `error` token
    /// clears WCAG's 4.5:1 body-text minimum against both backgrounds of each theme, and is the
    /// color `egui_visuals` really applies as `error_fg_color` (what error text is drawn with).
    #[test]
    fn test_error_token_contrast() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            for (background_name, background) in [("fill", tokens.fill), ("paper", tokens.paper)] {
                let ratio = contrast_ratio(tokens.error, background);
                assert!(
                    ratio >= 4.5,
                    "error text contrast {ratio:.2} < 4.5:1 against {background_name} for {mode:?}"
                );
            }
            let visuals = egui_visuals(tokens, mode);
            let c = visuals.error_fg_color;
            assert_eq!((c.r(), c.g(), c.b()), tokens.error);
        }
    }

    /// TOR-01-BFxMmJO: the tokens actually applied by `egui_visuals` carry the contrast — not
    /// just the raw token values. This renders a frame and reads back the real stroke/fill
    /// colors `egui` will paint, then re-checks contrast against those.
    #[test]
    fn test_rendered_visuals_carry_contrast() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            let visuals = egui_visuals(tokens, mode);
            let to_rgb = |c: egui::Color32| (c.r(), c.g(), c.b());
            let rendered_fill = to_rgb(visuals.panel_fill);
            let rendered_boundary = to_rgb(visuals.widgets.noninteractive.bg_stroke.color);
            let rendered_focus = to_rgb(visuals.widgets.active.fg_stroke.color);

            assert_eq!(rendered_fill, tokens.fill);
            assert!(
                contrast_ratio(rendered_boundary, rendered_fill) >= 3.0,
                "rendered control-boundary stroke fails 3:1 against the rendered panel fill for {mode:?}"
            );
            assert!(
                contrast_ratio(rendered_focus, rendered_fill) >= 3.0,
                "rendered focus-indicator stroke fails 3:1 against the rendered panel fill for {mode:?}"
            );
        }
    }

    /// UX Baseline "Contrast" (S-05): the viewport's placeholder text clears 4.5:1, and the
    /// cut-plane outline and picked-point marker (non-text graphics) clear 3:1, against the
    /// viewport canvas, in both themes.
    #[test]
    fn test_viewport_token_contrast() {
        for tokens in [DARK, LIGHT] {
            assert!(contrast_ratio(tokens.viewport_text, tokens.viewport_bg) >= 4.5);
            assert!(contrast_ratio(tokens.cut_plane, tokens.viewport_bg) >= 3.0);
            assert!(contrast_ratio(tokens.pick_marker, tokens.viewport_bg) >= 3.0);
            assert!(contrast_ratio(tokens.mesh_surface, tokens.viewport_bg) >= 3.0);
        }
    }

    /// TOR-01-BFxMmJO / TOR-01-x9cOO3y (issue #47): a selected item, such as the workflow bar's
    /// current tab, a selected patch row, or a chosen combo entry, must be readable. This
    /// renders a real selected `SelectableLabel` with the theme's visuals, reads back the text
    /// colour and the colour of the fill painted behind it, and measures their contrast.
    #[test]
    fn test_tor_01_bfxmmjo_selected_text_contrasts_with_selection_fill() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            let ctx = egui::Context::default();
            ctx.set_visuals(egui_visuals(tokens, mode));
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add(egui::SelectableLabel::new(true, "Geometry"));
                });
            });
            let mut text_color = None;
            let mut fills = Vec::new();
            fn walk(
                shape: &egui::Shape,
                text: &mut Option<egui::Color32>,
                fills: &mut Vec<egui::Color32>,
            ) {
                match shape {
                    egui::Shape::Text(t) => {
                        // A section colored `PLACEHOLDER` is painted in the shape's
                        // `fallback_color` (egui 0.28): read the colour actually painted.
                        let section = t.galley.job.sections[0].format.color;
                        let c = t.override_text_color.unwrap_or(
                            if section == egui::Color32::PLACEHOLDER {
                                t.fallback_color
                            } else {
                                section
                            },
                        );
                        *text = Some(c);
                    }
                    egui::Shape::Rect(r) if r.fill.a() > 0 => fills.push(r.fill),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, fills)),
                    _ => {}
                }
            }
            for clipped in &output.shapes {
                walk(&clipped.shape, &mut text_color, &mut fills);
            }
            let text = text_color.expect("the selected label painted its text");
            let behind = *fills.last().expect("the selected label painted a fill");
            let ratio = contrast_ratio(
                (text.r(), text.g(), text.b()),
                (behind.r(), behind.g(), behind.b()),
            );
            assert!(
                ratio >= 4.5,
                "selected text contrast {ratio:.2}:1 < 4.5:1 for {mode:?} (text {text:?} on {behind:?})"
            );
        }
    }

    #[test]
    fn test_colormap_endpoints_and_clamping() {
        assert_eq!(colormap(0.0), rgb_f32(FIELD_COLORMAP[0]));
        assert_eq!(colormap(1.0), rgb_f32(FIELD_COLORMAP[4]));
        assert_eq!(colormap(-5.0), colormap(0.0));
        assert_eq!(colormap(f32::NAN), colormap(0.0));
        assert_eq!(colormap(0.5), rgb_f32(FIELD_COLORMAP[2]));
    }
}
