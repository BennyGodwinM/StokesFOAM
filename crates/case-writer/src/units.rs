//! The project's length unit and its one conversion table to SI.
//!
//! Issue #38 introduced `LengthUnit` in `meshing::case_writer` to write the meshing case in
//! metres. Epic KkBQccl moves it here, to the lowest crate that needs it: the Case Setup Wizard
//! (this crate) takes the moment centre, reference length, and reference area in the project's
//! unit and writes them to OpenFOAM in metres. `meshing` depends on this crate and re-exports
//! the type, and `app::project::Units` converts into it — so every length the app writes goes
//! through the same table (the #38 review's single source of truth).

/// The length unit the geometry's coordinates and every length the user enters are in — the
/// project's unit (TOR-01-SSU1p1F). OpenFOAM reads every length in metres, so writers convert
/// each one with `to_metres`; nothing OpenFOAM reads is left in the geometry's own unit. There
/// is no default: the caller names the unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthUnit {
    Millimetre,
    Metre,
    Inch,
}

impl LengthUnit {
    /// The exact metres per one of this unit (1 in = 0.0254 m by definition).
    pub fn metres_per_unit(self) -> f64 {
        match self {
            LengthUnit::Millimetre => 1e-3,
            LengthUnit::Metre => 1.0,
            LengthUnit::Inch => 0.0254,
        }
    }

    /// The unit's symbol as the app shows it next to a field and in messages.
    pub fn label(self) -> &'static str {
        match self {
            LengthUnit::Millimetre => "mm",
            LengthUnit::Metre => "m",
            LengthUnit::Inch => "in",
        }
    }

    /// `value` (in this unit) in metres. Millimetres divide by 1000 rather than multiply by
    /// 1e-3, so a whole number of millimetres converts to the correctly rounded metre value
    /// (1000 mm × 100 mm → exactly the `0.1` a metre project writes).
    pub fn to_metres(self, value: f64) -> f64 {
        match self {
            LengthUnit::Millimetre => value / 1000.0,
            LengthUnit::Metre => value,
            LengthUnit::Inch => value * 0.0254,
        }
    }

    /// An area `value` in this unit squared, in square metres — the length conversion applied
    /// twice (200000 mm² → 0.2 m²), so it rounds exactly like two `to_metres` steps.
    pub fn area_to_square_metres(self, value: f64) -> f64 {
        self.to_metres(self.to_metres(value))
    }

    /// `value` (in this unit) as the metre value the meshing case files carry: converted in
    /// `f64`, then written at `f32` precision — the precision the geometry's coordinates are
    /// stored in (`TriangleMesh` is `f32`), so no digit past what the geometry holds is written.
    /// Same physical geometry ⇒ same case text in every unit (a 100 mm edge and a 0.1 m edge
    /// both write `0.1`).
    pub fn to_written_metres(self, value: f64) -> f32 {
        self.to_metres(value) as f32
    }

    /// `metres` converted back to this unit — how a coordinate read from the SI mesh
    /// (`constant/polyMesh/points`) is placed over the geometry, which stays in its own unit.
    pub fn from_metres(self, metres: f64) -> f64 {
        match self {
            LengthUnit::Millimetre => metres * 1000.0,
            LengthUnit::Metre => metres,
            LengthUnit::Inch => metres / 0.0254,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_area_converts_through_the_length_table_twice() {
        assert_eq!(LengthUnit::Millimetre.area_to_square_metres(200000.0), 0.2);
        assert_eq!(LengthUnit::Metre.area_to_square_metres(0.2), 0.2);
        let a = LengthUnit::Inch.area_to_square_metres(1.0);
        assert!((a - 0.0254 * 0.0254).abs() <= 1e-18, "{a}");
    }

    #[test]
    fn test_labels() {
        assert_eq!(LengthUnit::Millimetre.label(), "mm");
        assert_eq!(LengthUnit::Metre.label(), "m");
        assert_eq!(LengthUnit::Inch.label(), "in");
    }
}
