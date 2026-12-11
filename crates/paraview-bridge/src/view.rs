//! What the app is showing, described for ParaView: the case, field, time, camera, colour map
//! and the filters S-05 has — the single input both the `.pvsm` writer ([`crate::pvsm`]) and the
//! script writer ([`crate::python`]) turn into a file.
//!
//! Every path in a `ViewSpec` is already in the path space of the ParaView that will open it
//! (see [`crate::paths`]): a Windows path for Windows ParaView, a Linux path for WSL ParaView.

use crate::colour::{ColourMap, Theme};
use serde::{Deserialize, Serialize};

/// The OpenFOAM reader's `CaseType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseType {
    /// The case root's time directories (after `reconstructPar`, or a serial run).
    #[default]
    Reconstructed,
    /// The `processor*` directories of a parallel run, read without reconstructing.
    Decomposed,
}

impl CaseType {
    /// The reader property's enum value (checked on ParaView 5.11.2: 0 Decomposed, 1
    /// Reconstructed).
    pub fn reader_value(self) -> u32 {
        match self {
            CaseType::Decomposed => 0,
            CaseType::Reconstructed => 1,
        }
    }

    /// `paraview.simple`'s spelling.
    pub fn python_text(self) -> &'static str {
        match self {
            CaseType::Decomposed => "Decomposed Case",
            CaseType::Reconstructed => "Reconstructed Case",
        }
    }
}

/// Where a coloured array lives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Association {
    /// Cell-centred values, as OpenFOAM stores them and as StokesFOAM's viewport colours them.
    #[default]
    Cells,
    /// Values interpolated to the points (the reader's cell-to-point data).
    Points,
}

impl Association {
    /// `ColorArrayName`'s association number (vtkDataObject: 0 points, 1 cells).
    pub fn number(self) -> u32 {
        match self {
            Association::Points => 0,
            Association::Cells => 1,
        }
    }

    pub fn python_text(self) -> &'static str {
        match self {
            Association::Points => "POINTS",
            Association::Cells => "CELLS",
        }
    }
}

/// Which part of a vector the colour map shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Component {
    #[default]
    Magnitude,
    X,
    Y,
    Z,
}

impl Component {
    /// `VectorMode`/`VectorComponent` as the lookup table stores them: `(mode, component)`,
    /// mode 0 magnitude, 1 component.
    pub fn lut_mode(self) -> (u32, u32) {
        match self {
            Component::Magnitude => (0, 0),
            Component::X => (1, 0),
            Component::Y => (1, 1),
            Component::Z => (1, 2),
        }
    }

    pub fn python_text(self) -> &'static str {
        match self {
            Component::Magnitude => "Magnitude",
            Component::X => "X",
            Component::Y => "Y",
            Component::Z => "Z",
        }
    }
}

/// The coloured field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldSpec {
    /// The OpenFOAM field name (`p`, `U`, `k`…). Only names of letters, digits and `_.:()`
    /// are written; see [`is_safe_name`].
    pub name: String,
    pub association: Association,
    /// For vectors: which part to colour by. Ignored for scalars.
    pub component: Component,
    /// The colour range; `None` lets ParaView fit it to the data.
    pub range: Option<(f64, f64)>,
    /// Whether the field is a vector (needs `component`).
    pub is_vector: bool,
}

/// The camera, in ParaView's terms.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraSpec {
    pub position: [f64; 3],
    pub focal_point: [f64; 3],
    pub view_up: [f64; 3],
    /// Vertical field of view, degrees.
    pub view_angle: f64,
}

impl CameraSpec {
    /// StokesFOAM's orbit camera (yaw/pitch about a pivot at a distance, +Y up, 45° field of
    /// view — `viewport::OrbitCamera`) as a ParaView camera.
    pub fn from_orbit(yaw: f64, pitch: f64, distance: f64, pivot: [f64; 3]) -> Self {
        let offset = [
            distance * pitch.cos() * yaw.sin(),
            distance * pitch.sin(),
            distance * pitch.cos() * yaw.cos(),
        ];
        Self {
            position: [
                pivot[0] + offset[0],
                pivot[1] + offset[1],
                pivot[2] + offset[2],
            ],
            focal_point: pivot,
            view_up: [0.0, 1.0, 0.0],
            view_angle: 45.0,
        }
    }
}

/// One filter of the S-05 pipeline, applied to the case (the reader).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FilterSpec {
    /// A cut plane (ParaView's Slice).
    Slice { origin: [f64; 3], normal: [f64; 3] },
    /// Cuts the case at a plane. `invert` is ParaView's own Invert: `true` keeps the side behind
    /// the plane (opposite the normal), `false` the side the normal points to.
    Clip {
        origin: [f64; 3],
        normal: [f64; 3],
        invert: bool,
    },
    /// Iso-surfaces of a scalar (point data) at the given values.
    Contour { field: String, values: Vec<f64> },
    /// Streamlines of a vector field seeded along a line.
    Streamlines {
        field: String,
        seed_start: [f64; 3],
        seed_end: [f64; 3],
        seeds: u32,
        max_length: f64,
    },
    /// Arrows of a vector field, scaled by its magnitude.
    Glyphs {
        field: String,
        scale: f64,
        max_glyphs: u32,
    },
}

impl FilterSpec {
    /// The name the filter gets in ParaView's Pipeline Browser.
    pub fn display_name(&self, index: usize) -> String {
        let kind = match self {
            FilterSpec::Slice { .. } => "Cut plane",
            FilterSpec::Clip { .. } => "Clip",
            FilterSpec::Contour { .. } => "Contour",
            FilterSpec::Streamlines { .. } => "Streamlines",
            FilterSpec::Glyphs { .. } => "Vectors",
        };
        format!("{kind} {}", index + 1)
    }
}

/// Which parts of the mesh the reader loads (S-02/S-05 patch visibility).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Regions {
    /// The cells (`internalMesh`).
    pub internal_mesh: bool,
    /// Boundary patches shown, by OpenFOAM name.
    pub patches: Vec<String>,
}

impl Default for Regions {
    fn default() -> Self {
        Self {
            internal_mesh: true,
            patches: Vec::new(),
        }
    }
}

impl Regions {
    /// The reader's `MeshRegions` names (ParaView 5.10+: `internalMesh`, `patch/<name>`).
    pub fn reader_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        if self.internal_mesh {
            names.push("internalMesh".to_string());
        }
        names.extend(self.patches.iter().map(|p| format!("patch/{p}")));
        names
    }
}

/// S-02's failed cells (or another selection), exported as legacy VTK by
/// [`crate::vtk_legacy`] and drawn over the case in the highlight colour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighlightSpec {
    /// The `.vtk` file, in the target ParaView's path space.
    pub file: String,
    /// The Pipeline Browser name, e.g. "Failed cells: Max skewness".
    pub label: String,
}

/// Everything a generated ParaView view shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewSpec {
    /// The `<case>.foam` marker, in the target ParaView's path space.
    pub foam_file: String,
    /// The reader's name in the Pipeline Browser (the marker's file name).
    pub reader_name: String,
    pub case_type: CaseType,
    pub regions: Regions,
    /// The coloured field; `None` shows the mesh in a solid colour.
    pub field: Option<FieldSpec>,
    /// Fields the reader loads (empty: all).
    pub cell_arrays: Vec<String>,
    /// The time shown; `None` shows the latest.
    pub time: Option<f64>,
    /// Every time the run wrote (the animation spans them). Empty: the mesh only.
    pub times: Vec<f64>,
    /// Whether the `0` directory is listed (the reader's `SkipZeroTime`, inverted).
    pub include_zero_time: bool,
    pub colour_map: ColourMap,
    pub scalar_bar: bool,
    pub camera: Option<CameraSpec>,
    pub filters: Vec<FilterSpec>,
    pub highlight: Option<HighlightSpec>,
    pub theme: Theme,
    /// Draw the mesh's cell edges on the case surface.
    pub show_edges: bool,
    /// Hide the case surface itself (for example when a slice is the subject).
    pub hide_case_surface: bool,
}

impl ViewSpec {
    /// A view of the whole case, coloured by nothing, at the latest time.
    pub fn new(foam_file: impl Into<String>, reader_name: impl Into<String>) -> Self {
        Self {
            foam_file: foam_file.into(),
            reader_name: reader_name.into(),
            case_type: CaseType::Reconstructed,
            regions: Regions::default(),
            field: None,
            cell_arrays: Vec::new(),
            time: None,
            times: Vec::new(),
            include_zero_time: false,
            colour_map: ColourMap::default(),
            scalar_bar: true,
            camera: None,
            filters: Vec::new(),
            highlight: None,
            theme: Theme::Dark,
            show_edges: false,
            hide_case_surface: false,
        }
    }

    /// The time shown: the chosen one, else the latest written, else 0.
    pub fn shown_time(&self) -> f64 {
        self.time
            .or_else(|| self.times.iter().copied().reduce(f64::max))
            .unwrap_or(0.0)
    }

    /// Checks every name that ends up inside a generated file. Field, patch and region names
    /// come from the case's own files, so a hand-edited case could carry anything; a name that
    /// is not an OpenFOAM word is refused rather than escaped into a script.
    pub fn validate(&self) -> Result<(), String> {
        let mut names: Vec<&str> = self.cell_arrays.iter().map(String::as_str).collect();
        names.extend(self.regions.patches.iter().map(String::as_str));
        if let Some(f) = &self.field {
            names.push(&f.name);
        }
        for filter in &self.filters {
            match filter {
                FilterSpec::Contour { field, .. }
                | FilterSpec::Streamlines { field, .. }
                | FilterSpec::Glyphs { field, .. } => names.push(field),
                _ => {}
            }
        }
        match names.into_iter().find(|n| !is_safe_name(n)) {
            Some(bad) => Err(format!(
                "The case has a field or patch named '{}', which is not an OpenFOAM word, so it \
                 cannot be passed to ParaView. Rename it in the case files, then try again.",
                bad.chars().filter(|c| !c.is_control()).collect::<String>()
            )),
            None => Ok(()),
        }
    }
}

/// An OpenFOAM `word` as StokesFOAM passes it on: letters, digits and `_ . : ( ) - +`, at most
/// 256 characters, not empty. No quotes, spaces, backslashes or control characters, so it can
/// never end a string literal in a generated script or an argument to an OpenFOAM utility.
pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.:()-+".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_orbit_camera_matches_the_app_viewport_eye() {
        // Yaw 0, pitch 0: the eye is straight along +z from the pivot.
        let c = CameraSpec::from_orbit(0.0, 0.0, 4.0, [1.0, 2.0, 3.0]);
        assert_eq!(c.position, [1.0, 2.0, 7.0]);
        assert_eq!(c.focal_point, [1.0, 2.0, 3.0]);
        assert_eq!(c.view_up, [0.0, 1.0, 0.0]);
        assert_eq!(c.view_angle, 45.0);
        // Pitch 90°: straight above.
        let c = CameraSpec::from_orbit(0.0, std::f64::consts::FRAC_PI_2, 2.0, [0.0; 3]);
        assert!((c.position[1] - 2.0).abs() < 1e-12 && c.position[2].abs() < 1e-12);
    }

    #[test]
    fn test_regions_use_paraview_5_10_names() {
        let r = Regions {
            internal_mesh: true,
            patches: vec!["inlet".into(), "walls".into()],
        };
        assert_eq!(
            r.reader_names(),
            vec!["internalMesh", "patch/inlet", "patch/walls"]
        );
    }

    #[test]
    fn test_shown_time_defaults_to_latest() {
        let mut v = ViewSpec::new("/c/case.foam", "case.foam");
        assert_eq!(v.shown_time(), 0.0);
        v.times = vec![0.5, 2.0, 1.0];
        assert_eq!(v.shown_time(), 2.0);
        v.time = Some(1.0);
        assert_eq!(v.shown_time(), 1.0);
    }

    #[test]
    fn test_unsafe_names_are_refused_with_next_action() {
        assert!(is_safe_name("p_rgh") && is_safe_name("alpha.water") && is_safe_name("grad(U)"));
        for bad in ["", "p'", "a b", "x\"); import os", "a\\b", "a\nb"] {
            assert!(!is_safe_name(bad), "{bad:?}");
        }
        let mut v = ViewSpec::new("/c/case.foam", "case.foam");
        v.regions.patches.push("in'let".into());
        let e = v.validate().unwrap_err();
        assert!(e.contains("in'let") && e.contains("Rename it"));
    }
}
