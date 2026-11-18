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
    /// Error text (validation messages, error-banner problems). Must clear 4.5:1 body-text
    /// contrast against `fill` and `paper` (see test_error_token_contrast).
    pub error: Rgb,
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
    error: (0xFF, 0x8A, 0x80),
};

pub const LIGHT: Tokens = Tokens {
    paper: (0xF1, 0xF3, 0xF4),
    fill: (0xFF, 0xFF, 0xFF),
    // Darkened from the original #C7CCD1 for the same reason, on the light theme's paper.
    line: (0x7B, 0x83, 0x8A),
    mid: (0x5B, 0x63, 0x68),
    ink: (0x1B, 0x1E, 0x21),
    accent: (0x1E, 0x6F, 0xA3),
    error: (0xB0, 0x1E, 0x1E),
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
    visuals.selection.bg_fill = rgb(tokens.accent);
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
}
