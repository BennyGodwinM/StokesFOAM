//! Perceptual colour maps for field and quality colouring, scalar-range mapping (linear and
//! log), discrete bands, and the scalar bar's tick values and labels.

/// sRGB stops, evenly spaced from low to high.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ColorMap {
    /// Brand sequential blue: dark navy to near white.
    BrandSequential,
    /// Brand diverging: blue, neutral, amber to red.
    BrandDiverging,
    Viridis,
    Inferno,
    /// Moreland's smooth cool-to-warm diverging map (ParaView's default).
    CoolWarm,
}

impl ColorMap {
    pub const ALL: [ColorMap; 5] = [
        ColorMap::BrandSequential,
        ColorMap::BrandDiverging,
        ColorMap::Viridis,
        ColorMap::Inferno,
        ColorMap::CoolWarm,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ColorMap::BrandSequential => "Blue (sequential)",
            ColorMap::BrandDiverging => "Blue\u{2013}amber (diverging)",
            ColorMap::Viridis => "Viridis",
            ColorMap::Inferno => "Inferno",
            ColorMap::CoolWarm => "Cool to warm",
        }
    }

    pub fn stops(self) -> &'static [[u8; 3]] {
        match self {
            ColorMap::BrandSequential => &[
                [0x12, 0x1F, 0x3D],
                [0x1D, 0x45, 0x9A],
                [0x2F, 0x6F, 0xEB],
                [0x5B, 0x9B, 0xFF],
                [0x9F, 0xC6, 0xFF],
                [0xE8, 0xF1, 0xFF],
            ],
            ColorMap::BrandDiverging => &[
                [0x1D, 0x45, 0x9A],
                [0x4C, 0x8D, 0xFF],
                [0xB4, 0xCE, 0xF5],
                [0xEC, 0xEC, 0xEA],
                [0xF7, 0xC9, 0x7E],
                [0xF5, 0xA5, 0x24],
                [0xD8, 0x49, 0x2F],
            ],
            ColorMap::Viridis => &[
                [0x44, 0x01, 0x54],
                [0x48, 0x28, 0x78],
                [0x3E, 0x4A, 0x89],
                [0x31, 0x68, 0x8E],
                [0x26, 0x82, 0x8E],
                [0x1F, 0x9E, 0x89],
                [0x35, 0xB7, 0x79],
                [0x6D, 0xCD, 0x59],
                [0xB4, 0xDE, 0x2C],
                [0xFD, 0xE7, 0x25],
            ],
            ColorMap::Inferno => &[
                [0x00, 0x00, 0x04],
                [0x1B, 0x0C, 0x41],
                [0x4A, 0x0C, 0x6B],
                [0x78, 0x1C, 0x6D],
                [0xA5, 0x2C, 0x60],
                [0xCF, 0x44, 0x46],
                [0xED, 0x69, 0x25],
                [0xFB, 0x9B, 0x06],
                [0xF7, 0xD1, 0x3D],
                [0xFC, 0xFF, 0xA4],
            ],
            ColorMap::CoolWarm => &[
                [0x3B, 0x4C, 0xC0],
                [0x62, 0x82, 0xEA],
                [0x8D, 0xB0, 0xFE],
                [0xB8, 0xD0, 0xF9],
                [0xDD, 0xDD, 0xDD],
                [0xF5, 0xC4, 0xAD],
                [0xF4, 0x9A, 0x7B],
                [0xDE, 0x60, 0x4D],
                [0xB4, 0x04, 0x26],
            ],
        }
    }

    /// The map at `t` in [0, 1] (clamped; NaN reads as 0), as sRGB bytes.
    pub fn sample(self, t: f32) -> [u8; 3] {
        let stops = self.stops();
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        let scaled = t * (stops.len() - 1) as f32;
        let i = (scaled.floor() as usize).min(stops.len() - 2);
        let f = scaled - i as f32;
        let (a, b) = (stops[i], stops[i + 1]);
        let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
        [lerp(a[0], b[0]), lerp(a[1], b[1]), lerp(a[2], b[2])]
    }

    /// A 256-entry RGBA (sRGB) lookup table, the GPU's colour-map texture.
    pub fn lut(self) -> [[u8; 4]; LUT_SIZE] {
        let mut out = [[0u8; 4]; LUT_SIZE];
        for (i, px) in out.iter_mut().enumerate() {
            let c = self.sample(i as f32 / (LUT_SIZE - 1) as f32);
            *px = [c[0], c[1], c[2], 255];
        }
        out
    }
}

pub const LUT_SIZE: usize = 256;

/// How field values map onto the colour map.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScalarMapping {
    pub min: f32,
    pub max: f32,
    pub log: bool,
    /// Number of discrete colour bands; 0 = continuous.
    pub bands: u32,
}

impl Default for ScalarMapping {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 1.0,
            log: false,
            bands: 0,
        }
    }
}

impl ScalarMapping {
    /// Whether log scale is usable: both ends strictly positive.
    pub fn log_valid(&self) -> bool {
        self.min > 0.0 && self.max > self.min
    }

    /// Position of `v` along the map in [0, 1] (clamped), honouring log scale and bands.
    pub fn normalize(&self, v: f32) -> f32 {
        if !v.is_finite() {
            return 0.0;
        }
        let t = if self.log && self.log_valid() {
            let v = v.max(self.min);
            (v.ln() - self.min.ln()) / (self.max.ln() - self.min.ln())
        } else {
            let span = self.max - self.min;
            if span.abs() <= f32::MIN_POSITIVE {
                0.5
            } else {
                (v - self.min) / span
            }
        };
        let t = t.clamp(0.0, 1.0);
        if self.bands > 0 {
            let n = self.bands as f32;
            ((t * n).floor().min(n - 1.0) + 0.5) / n
        } else {
            t
        }
    }

    /// Inverse of `normalize` (without bands): the value at map position `t`.
    pub fn value_at(&self, t: f32) -> f32 {
        if self.log && self.log_valid() {
            (self.min.ln() + (self.max.ln() - self.min.ln()) * t).exp()
        } else {
            self.min + (self.max - self.min) * t
        }
    }

    /// Tick values for a scalar bar: "nice" numbers (1, 2, 5 x 10^n) inside the range, or the
    /// decades for log scale. Always includes something; at most about `target` ticks.
    pub fn ticks(&self, target: usize) -> Vec<f32> {
        if self.log && self.log_valid() {
            let lo = self.min.log10().ceil() as i32;
            let hi = self.max.log10().floor() as i32;
            let mut out: Vec<f32> = (lo..=hi).map(|e| 10f32.powi(e)).collect();
            if out.len() < 2 {
                out = vec![self.min, self.max];
            }
            return out;
        }
        let span = self.max - self.min;
        if !(span.is_finite() && span > 0.0) {
            return vec![self.min];
        }
        let step = nice_step(span / target.max(1) as f32);
        let first = (self.min / step).ceil() * step;
        let mut out = Vec::new();
        let mut v = first;
        while v <= self.max + step * 1e-4 && out.len() < 64 {
            out.push(if v.abs() < step * 1e-6 { 0.0 } else { v });
            v += step;
        }
        out
    }
}

/// The nearest 1, 2 or 5 x 10^n at or above `raw`.
pub fn nice_step(raw: f32) -> f32 {
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let exp = raw.log10().floor();
    let base = 10f32.powf(exp);
    let m = raw / base;
    let nice = if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * base
}

/// The largest 1, 2 or 5 x 10^n at or below `raw` (scale bar lengths).
pub fn nice_floor(raw: f32) -> f32 {
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let exp = raw.log10().floor();
    let base = 10f32.powf(exp);
    let m = raw / base;
    let nice = if m >= 5.0 {
        5.0
    } else if m >= 2.0 {
        2.0
    } else {
        1.0
    };
    nice * base
}

/// A compact label for `v` given the range it sits in: plain decimals from 0.001 up to 10^7
/// (absolute pressures in Pa stay readable), as many as the span needs; scientific notation
/// outside that.
pub fn format_value(v: f32, span: f32) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let a = v.abs();
    if !(1e-3..1e7).contains(&a) {
        return format!("{v:.3e}");
    }
    let span = span.abs().max(a * 1e-6);
    let decimals = (-(span.log10().floor()) + 2.0).clamp(0.0, 6.0) as usize;
    format!("{v:.decimals$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_hit_their_end_stops_and_clamp() {
        for map in ColorMap::ALL {
            let stops = map.stops();
            assert_eq!(map.sample(0.0), stops[0]);
            assert_eq!(map.sample(1.0), *stops.last().unwrap());
            assert_eq!(map.sample(-3.0), stops[0]);
            assert_eq!(map.sample(f32::NAN), stops[0]);
            assert_eq!(map.sample(7.0), *stops.last().unwrap());
            let lut = map.lut();
            assert_eq!(lut[0][..3], stops[0]);
            assert_eq!(lut[LUT_SIZE - 1][..3], *stops.last().unwrap());
        }
    }

    #[test]
    fn sequential_maps_are_monotonic_in_lightness() {
        let luminance =
            |c: [u8; 3]| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32;
        for map in [
            ColorMap::BrandSequential,
            ColorMap::Viridis,
            ColorMap::Inferno,
        ] {
            let mut last = -1.0;
            for i in 0..=50 {
                let l = luminance(map.sample(i as f32 / 50.0));
                assert!(l >= last - 0.75, "{map:?} not monotonic at {i}");
                last = l;
            }
        }
    }

    #[test]
    fn linear_log_and_banded_mapping() {
        let m = ScalarMapping {
            min: -2.0,
            max: 6.0,
            log: false,
            bands: 0,
        };
        assert_eq!(m.normalize(-2.0), 0.0);
        assert_eq!(m.normalize(6.0), 1.0);
        assert_eq!(m.normalize(2.0), 0.5);
        assert_eq!(m.normalize(100.0), 1.0);
        assert_eq!(m.value_at(0.25), 0.0);

        let log = ScalarMapping {
            min: 1e-3,
            max: 10.0,
            log: true,
            bands: 0,
        };
        assert!((log.normalize(0.1) - 0.5).abs() < 1e-6);
        assert!((log.value_at(0.25) - 1e-2).abs() < 1e-6);
        assert_eq!(log.ticks(5), vec![1e-3, 1e-2, 1e-1, 1.0, 10.0]);
        // Log on a range that includes zero falls back to linear.
        let bad = ScalarMapping {
            min: 0.0,
            max: 10.0,
            log: true,
            bands: 0,
        };
        assert_eq!(bad.normalize(5.0), 0.5);

        let banded = ScalarMapping {
            min: 0.0,
            max: 1.0,
            log: false,
            bands: 4,
        };
        assert_eq!(banded.normalize(0.1), 0.125);
        assert_eq!(banded.normalize(0.3), 0.375);
        assert_eq!(banded.normalize(1.0), 0.875);
    }

    #[test]
    fn ticks_are_nice_numbers_inside_the_range() {
        let m = ScalarMapping {
            min: -3.7,
            max: 12.2,
            log: false,
            bands: 0,
        };
        let ticks = m.ticks(5);
        assert_eq!(ticks, vec![0.0, 5.0, 10.0]);
        let m = ScalarMapping {
            min: 101_325.0,
            max: 101_480.0,
            log: false,
            bands: 0,
        };
        let ticks = m.ticks(5);
        assert!(ticks.len() >= 3 && ticks.iter().all(|t| (101_325.0..=101_480.0).contains(t)));
        assert_eq!(nice_step(0.37), 0.5);
        assert_eq!(nice_floor(0.37), 0.2);
        assert_eq!(nice_floor(7.0), 5.0);
    }

    #[test]
    fn value_labels_are_compact() {
        assert_eq!(format_value(0.0, 1.0), "0");
        assert_eq!(format_value(12.5, 10.0), "12.5");
        assert_eq!(format_value(12.5, 1.0), "12.50");
        assert_eq!(format_value(101_400.0, 100.0), "101400");
        assert_eq!(format_value(2.5e8, 1e8), "2.500e8");
        assert_eq!(format_value(0.0002, 0.001), "2.000e-4");
    }
}
