//! Colour maps and view themes for the generated ParaView files, from the StokesFOAM visual
//! identity (docs/design/brand.md). Every map is written into the state as explicit control
//! points, so it needs no ParaView preset and looks the same in every ParaView version.

use serde::{Deserialize, Serialize};

/// An sRGB colour, 0–255 per channel.
pub type Rgb = (u8, u8, u8);

/// The colour maps a generated view can use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColourMap {
    /// Viridis — perceptually uniform, colour-blind safe; the map StokesFOAM's own viewport uses
    /// (`theme::FIELD_COLORMAP`), so the ParaView view matches the app's.
    #[default]
    Viridis,
    /// Sequential brand blue, dark navy to pale blue (lightness rises monotonically).
    BrandBlue,
    /// Diverging brand blue–amber through a neutral mid-point, for signed fields (pressure
    /// coefficient, vorticity components).
    BrandDiverging,
    /// Moreland's "Cool to Warm" diverging map (ParaView's default, perceptually balanced).
    CoolToWarm,
}

impl ColourMap {
    pub const ALL: [ColourMap; 4] = [
        ColourMap::Viridis,
        ColourMap::BrandBlue,
        ColourMap::BrandDiverging,
        ColourMap::CoolToWarm,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColourMap::Viridis => "Viridis (matches the app)",
            ColourMap::BrandBlue => "StokesFOAM blue (sequential)",
            ColourMap::BrandDiverging => "StokesFOAM blue–amber (diverging)",
            ColourMap::CoolToWarm => "Cool to Warm (diverging)",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            ColourMap::Viridis => {
                "Perceptually uniform and colour-blind safe; the same map StokesFOAM's viewport \
                 uses, so ParaView shows the field exactly as the app does."
            }
            ColourMap::BrandBlue => {
                "Sequential: dark navy (low) to pale blue (high), lightness rising evenly. For \
                 magnitudes such as |U|, k or y+."
            }
            ColourMap::BrandDiverging => {
                "Diverging: blue (below the mid-point) through neutral to amber (above). For \
                 signed fields such as pressure relative to a reference."
            }
            ColourMap::CoolToWarm => {
                "Diverging: Moreland's perceptually balanced blue–red map, ParaView's own default."
            }
        }
    }

    /// The map's control points, `(t in 0..=1, colour)`, low to high.
    pub fn stops(self) -> &'static [(f64, Rgb)] {
        match self {
            // The same five stops as the app's `theme::FIELD_COLORMAP`.
            ColourMap::Viridis => &[
                (0.0, (0x44, 0x01, 0x54)),
                (0.25, (0x3B, 0x52, 0x8B)),
                (0.5, (0x21, 0x91, 0x8C)),
                (0.75, (0x5E, 0xC9, 0x62)),
                (1.0, (0xFD, 0xE7, 0x25)),
            ],
            // Brand blue fill #2F6FEB / #4C8DFF and link blue #6FA8FF, extended to a dark navy
            // and a pale tint so lightness rises monotonically.
            ColourMap::BrandBlue => &[
                (0.0, (0x0B, 0x1A, 0x33)),
                (0.25, (0x17, 0x42, 0x8F)),
                (0.5, (0x2F, 0x6F, 0xEB)),
                (0.75, (0x6F, 0xA8, 0xFF)),
                (1.0, (0xD6, 0xE6, 0xFF)),
            ],
            // Brand blue #2F6FEB, light surface #F6F7F9, brand amber #F5A524 / #A85F00.
            ColourMap::BrandDiverging => &[
                (0.0, (0x1F, 0x4F, 0xB8)),
                (0.25, (0x6F, 0xA8, 0xFF)),
                (0.5, (0xF6, 0xF7, 0xF9)),
                (0.75, (0xF5, 0xA5, 0x24)),
                (1.0, (0xA8, 0x5F, 0x00)),
            ],
            ColourMap::CoolToWarm => &[
                (0.0, (0x3B, 0x4C, 0xC0)),
                (0.5, (0xDD, 0xDD, 0xDD)),
                (1.0, (0xB4, 0x04, 0x26)),
            ],
        }
    }

    /// ParaView's `RGBPoints`: `x, r, g, b` per stop, `x` spread over `range`, colours 0–1.
    pub fn rgb_points(self, range: (f64, f64)) -> Vec<f64> {
        let (lo, hi) = normalised_range(range);
        self.stops()
            .iter()
            .flat_map(|&(t, (r, g, b))| {
                [
                    lo + (hi - lo) * t,
                    f64::from(r) / 255.0,
                    f64::from(g) / 255.0,
                    f64::from(b) / 255.0,
                ]
            })
            .collect()
    }

    /// ParaView's `ColorSpace` enum value: 3 (Lab) keeps interpolation perceptual between the
    /// stops; 2 (Diverging) is Moreland's own space for Cool to Warm.
    pub fn colour_space(self) -> u32 {
        match self {
            ColourMap::CoolToWarm => 2,
            _ => 3,
        }
    }
}

/// A usable colour range: ordered, finite, and never empty (ParaView draws a zero-width range
/// as a single colour and warns).
pub fn normalised_range((a, b): (f64, f64)) -> (f64, f64) {
    let (a, b) = if a.is_finite() && b.is_finite() {
        (a.min(b), a.max(b))
    } else {
        (0.0, 1.0)
    };
    if b - a > f64::EPSILON * a.abs().max(1.0) {
        (a, b)
    } else {
        let pad = a.abs().max(1.0) * 1e-6;
        (a - pad, b + pad)
    }
}

/// The view's background and text colours, from brand.md.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Theme {
    pub fn background(self) -> Rgb {
        match self {
            Theme::Dark => (0x08, 0x09, 0x0A),
            Theme::Light => (0xFF, 0xFF, 0xFF),
        }
    }

    pub fn text(self) -> Rgb {
        match self {
            Theme::Dark => (0xE8, 0xEA, 0xED),
            Theme::Light => (0x0B, 0x0C, 0x0E),
        }
    }

    /// The amber highlight — S-02's failed cells are drawn in it.
    pub fn highlight(self) -> Rgb {
        match self {
            Theme::Dark => (0xF5, 0xA5, 0x24),
            Theme::Light => (0xE0, 0x90, 0x0A),
        }
    }

    /// The muted outline colour (mesh edges, outlines).
    pub fn muted(self) -> Rgb {
        match self {
            Theme::Dark => (0x8A, 0x90, 0x99),
            Theme::Light => (0x5B, 0x60, 0x68),
        }
    }
}

/// A colour as ParaView's three 0–1 floats.
pub fn unit(rgb: Rgb) -> [f64; 3] {
    [
        f64::from(rgb.0) / 255.0,
        f64::from(rgb.1) / 255.0,
        f64::from(rgb.2) / 255.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relative luminance (WCAG) of an sRGB colour.
    fn luminance((r, g, b): Rgb) -> f64 {
        let lin = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }

    #[test]
    fn test_sequential_maps_rise_monotonically_in_lightness() {
        for map in [ColourMap::Viridis, ColourMap::BrandBlue] {
            let l: Vec<f64> = map.stops().iter().map(|s| luminance(s.1)).collect();
            assert!(l.windows(2).all(|w| w[1] > w[0]), "{map:?}: {l:?}");
        }
    }

    #[test]
    fn test_diverging_maps_peak_in_the_middle() {
        for map in [ColourMap::BrandDiverging, ColourMap::CoolToWarm] {
            let stops = map.stops();
            let mid = stops.iter().position(|s| s.0 == 0.5).unwrap();
            let l: Vec<f64> = stops.iter().map(|s| luminance(s.1)).collect();
            assert!(
                l[..=mid].windows(2).all(|w| w[1] > w[0]),
                "{map:?} rising half"
            );
            assert!(
                l[mid..].windows(2).all(|w| w[1] < w[0]),
                "{map:?} falling half"
            );
        }
    }

    #[test]
    fn test_rgb_points_span_the_range() {
        let pts = ColourMap::Viridis.rgb_points((-2.0, 6.0));
        assert_eq!(pts.len(), 5 * 4);
        assert_eq!(pts[0], -2.0);
        assert_eq!(pts[4], 0.0);
        assert_eq!(pts[16], 6.0);
        assert!((pts[1] - 0x44 as f64 / 255.0).abs() < 1e-12);
        // A reversed or empty range is still usable.
        let pts = ColourMap::CoolToWarm.rgb_points((3.0, 3.0));
        assert!(pts[0] < 3.0 && pts[8] > 3.0);
        assert_eq!(normalised_range((5.0, 1.0)), (1.0, 5.0));
        assert_eq!(normalised_range((f64::NAN, 1.0)), (0.0, 1.0));
    }

    #[test]
    fn test_theme_text_contrast_meets_wcag() {
        for theme in [Theme::Dark, Theme::Light] {
            let (a, b) = (luminance(theme.background()), luminance(theme.text()));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 4.5, "{theme:?}: {ratio}");
        }
    }
}
