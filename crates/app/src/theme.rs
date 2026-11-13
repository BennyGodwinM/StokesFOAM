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
}

pub const DARK: Tokens = Tokens {
    paper: (0x15, 0x17, 0x1A),
    fill: (0x20, 0x23, 0x27),
    // Lightened from the original #3A3F44 so the hairline/boundary color itself clears the
    // WCAG 3:1 non-text contrast minimum against `paper` (see test_contrast_ratios).
    line: (0x65, 0x6D, 0x74),
    mid: (0x9B, 0xA3, 0xAA),
    ink: (0xE6, 0xE8, 0xEA),
    accent: (0x4F, 0xA8, 0xD8),
};

pub const LIGHT: Tokens = Tokens {
    paper: (0xF1, 0xF3, 0xF4),
    fill: (0xFF, 0xFF, 0xFF),
    // Darkened from the original #C7CCD1 for the same reason, on the light theme's paper.
    line: (0x7B, 0x83, 0x8A),
    mid: (0x5B, 0x63, 0x68),
    ink: (0x1B, 0x1E, 0x21),
    accent: (0x1E, 0x6F, 0xA3),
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
    visuals.selection.bg_fill = rgb(tokens.accent);
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-BFxMmJO: body text >= 4.5:1, control/focus boundaries >= 3:1, in both themes.
    #[test]
    fn test_contrast_ratios() {
        for tokens in [DARK, LIGHT] {
            let body = contrast_ratio(tokens.ink, tokens.paper);
            assert!(
                body >= 4.5,
                "body text contrast {body} < 4.5:1 for {tokens:?}"
            );

            let boundary = contrast_ratio(tokens.line, tokens.paper);
            let focus = contrast_ratio(tokens.accent, tokens.paper);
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
}
