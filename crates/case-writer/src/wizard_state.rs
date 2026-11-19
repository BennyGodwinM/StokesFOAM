//! The Case Setup Wizard's state and validation. TOR-03-gpGbgWg / TOR-03-tJKl1WO /
//! TOR-03-IKDRVS2 / TOR-03-sQ3UyPe / TOR-03-uvQrkP0 / TOR-03-2PuprqL.
//!
//! Every physical input is kept as the raw text the user typed (never silently erased or
//! replaced by a default) and is parsed and validated on demand: a missing, non-numeric,
//! non-finite, or out-of-range value is an explicit `FieldError` naming the problem and the fix.

use crate::is_valid_openfoam_word;

/// The MVP's single solver family. An enum of one — the wireframe's selector lists a second
/// ("Transient incompressible") as wireframe content only; no TOR requires it to work, so it
/// isn't offered as a real choice (see this epic's Context in the implementation plan).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SolverFamily {
    SteadyIncompressibleRans,
}

impl SolverFamily {
    pub fn label(&self) -> &'static str {
        match self {
            SolverFamily::SteadyIncompressibleRans => "Steady incompressible RANS (simpleFoam)",
        }
    }
}

/// TOR-03-uvQrkP0: every non-constraint mesh patch gets one of these roles — the "required
/// field" the TOR means is the role itself (see this epic's Context).
///
/// `Freestream` is for an outer far-field boundary such as the single `domain` patch
/// `blockMeshDict` writes around the whole background box: `freestreamVelocity` /
/// `freestreamPressure` switch per face between inflow and outflow, so one patch can carry both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PatchRole {
    Inlet,
    Outlet,
    Wall,
    Freestream,
}

impl PatchRole {
    pub const ALL: [PatchRole; 4] = [
        PatchRole::Inlet,
        PatchRole::Outlet,
        PatchRole::Wall,
        PatchRole::Freestream,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            PatchRole::Inlet => "Inlet",
            PatchRole::Outlet => "Outlet",
            PatchRole::Wall => "Wall",
            PatchRole::Freestream => "Freestream",
        }
    }
}

/// Mesh patch types whose field boundary condition is fixed by the mesh itself (every field file
/// must use the same `type` as the patch) — these take no user-chosen role.
pub const CONSTRAINT_PATCH_TYPES: [&str; 6] = [
    "empty",
    "symmetry",
    "symmetryPlane",
    "wedge",
    "cyclic",
    "cyclicAMI",
];

/// One boundary patch of the mesh, as read from `constant/polyMesh/boundary` (or, before a mesh
/// exists, as the meshing step will create it).
#[derive(Clone, Debug, PartialEq)]
pub struct MeshPatch {
    pub name: String,
    /// The polyMesh patch type (`wall`, `patch`, `empty`, …), when known.
    pub patch_type: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PatchAssignment {
    pub patch_name: String,
    pub mesh_patch_type: Option<String>,
    pub role: Option<PatchRole>,
}

impl PatchAssignment {
    /// `Some(type)` when the mesh fixes this patch's boundary condition (`empty`, `symmetry`, …).
    pub fn constraint_type(&self) -> Option<&str> {
        self.mesh_patch_type
            .as_deref()
            .filter(|t| CONSTRAINT_PATCH_TYPES.contains(t))
    }
}

/// The RANS turbulence models the wizard offers for simpleFoam.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TurbulenceModel {
    KEpsilon,
    KOmegaSst,
}

impl TurbulenceModel {
    pub const ALL: [TurbulenceModel; 2] = [TurbulenceModel::KEpsilon, TurbulenceModel::KOmegaSst];

    /// The OpenFOAM model name (`RASModel` / `model` entry).
    pub fn name(&self) -> &'static str {
        match self {
            TurbulenceModel::KEpsilon => "kEpsilon",
            TurbulenceModel::KOmegaSst => "kOmegaSST",
        }
    }

    /// The model's second transported turbulence field besides `k`.
    pub fn dissipation_field(&self) -> &'static str {
        match self {
            TurbulenceModel::KEpsilon => "epsilon",
            TurbulenceModel::KOmegaSst => "omega",
        }
    }
}

/// A small, documented, fixed set of simpleFoam-appropriate schemes — not a scheme-
/// recommendation engine computed from the mesh/flow regime (see this epic's Context).
/// TOR-03-IKDRVS2: these are what get written when the user doesn't override them.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SchemeDefaults {
    pub turbulence_model: TurbulenceModel,
    pub div_scheme: String,
    pub grad_scheme: String,
    pub laplacian_scheme: String,
}

impl Default for SchemeDefaults {
    fn default() -> Self {
        Self {
            turbulence_model: TurbulenceModel::KEpsilon,
            div_scheme: "Gauss upwind".to_string(),
            grad_scheme: "Gauss linear".to_string(),
            laplacian_scheme: "Gauss linear corrected".to_string(),
        }
    }
}

/// The wizard's individually validated, non-patch inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldId {
    InletVelocity,
    TurbulenceIntensity,
    TurbulenceLengthScale,
    KinematicViscosity,
    DivScheme,
    GradScheme,
    LaplacianScheme,
}

/// What a `FieldError` is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorLocation {
    /// A boundary patch's role (TOR-03-uvQrkP0).
    Patch(String),
    Field(FieldId),
    /// Writing the case to disk (not a form field).
    CaseDirectory,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldError {
    pub location: ErrorLocation,
    /// Names the problem and the fix (CLAUDE.md error-message standard).
    pub message: String,
}

impl FieldError {
    fn field(id: FieldId, message: String) -> Self {
        Self {
            location: ErrorLocation::Field(id),
            message,
        }
    }
}

/// The wizard's validated physical inputs, in SI units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalInputs {
    /// Inlet / freestream speed along +x (the meshing domain's chord axis), m/s.
    pub inlet_velocity_mps: f64,
    /// Turbulence intensity, percent of the inlet speed (0 < I <= 100).
    pub turbulence_intensity_percent: f64,
    /// Turbulence (mixing) length scale, m.
    pub turbulence_length_scale_m: f64,
    /// Kinematic viscosity nu, m^2/s.
    pub kinematic_viscosity_m2ps: f64,
}

/// TOR-03-IKDRVS2 declared default: kinematic viscosity of air at 20 °C and 1 atm, m^2/s —
/// 1.516e-5 rounded to 1.5e-5 (Çengel & Cimbala, *Fluid Mechanics*, Table A-9, properties of
/// air at 1 atm). Prefilled visibly in the wizard's field (hint "Default: air at 20 °C"),
/// editable, and still validated; it is what gets written as `nu`.
pub const AIR_20C_KINEMATIC_VISCOSITY_M2PS: f64 = 1.5e-5;

/// TOR-03-IKDRVS2 declared default: turbulence length scale = 0.07 × the characteristic
/// length L (here the chord: the geometry's bounding-box X-extent in metres) — the standard
/// fully-developed-flow estimate l = 0.07 L (Versteeg & Malalasekera, *An Introduction to
/// Computational Fluid Dynamics*, 2nd ed., §9.10; ANSYS Fluent User's Guide, "Estimating
/// Turbulence Length Scale"). With no chord known the field stays empty and required.
pub const LENGTH_SCALE_CHORD_FRACTION: f64 = 0.07;

/// The text a declared default is prefilled as: 5 significant digits, then shortest form.
pub fn default_text(value: f64) -> String {
    let rounded: f64 = format!("{value:.4e}").parse().unwrap_or(value);
    rounded.to_string()
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WizardState {
    pub solver_family: Option<SolverFamily>,
    pub patch_roles: Vec<PatchAssignment>,
    /// Raw text as typed, m/s.
    pub inlet_velocity_text: String,
    /// Raw text as typed, %.
    pub turbulence_intensity_text: String,
    /// Raw text as typed, m.
    pub turbulence_length_scale_text: String,
    /// Raw text as typed, m^2/s.
    pub kinematic_viscosity_text: String,
    pub schemes: SchemeDefaults,
}

/// Parses one strictly positive, finite physical value, naming the problem and the fix on
/// failure. `max` is an inclusive upper bound where the quantity has one.
fn parse_positive(
    text: &str,
    id: FieldId,
    name: &str,
    unit: &str,
    example: &str,
    max: Option<f64>,
) -> Result<f64, FieldError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(FieldError::field(
            id,
            format!("{name} is required. Enter a value in {unit}."),
        ));
    }
    let value = match trimmed.parse::<f64>() {
        Ok(v) if v.is_finite() => v,
        _ => {
            return Err(FieldError::field(
                id,
                format!("{name} must be a number. Enter a number in {unit}, e.g. {example}."),
            ))
        }
    };
    if value <= 0.0 {
        return Err(FieldError::field(
            id,
            format!(
                "{name} must be greater than 0. Enter a positive value in {unit}, e.g. {example}."
            ),
        ));
    }
    if let Some(max) = max {
        if value > max {
            return Err(FieldError::field(
                id,
                format!("{name} must be at most {max} {unit}. Enter a value between 0 and {max}, e.g. {example}."),
            ));
        }
    }
    Ok(value)
}

/// A scheme entry is written verbatim into `fvSchemes`, so it must be non-empty and contain no
/// dictionary syntax (`;`, `{`, `}`, quotes, newlines).
fn scheme_error(text: &str, id: FieldId, name: &str, example: &str) -> Option<FieldError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(FieldError::field(
            id,
            format!("{name} is required. Enter a scheme such as '{example}'."),
        ));
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || " ._-(),".contains(c);
    if !trimmed.chars().all(allowed) {
        return Some(FieldError::field(
            id,
            format!(
                "{name} contains characters OpenFOAM cannot read. Use letters, digits, spaces, \
                 and . _ - ( ) , only, e.g. '{example}'."
            ),
        ));
    }
    None
}

impl WizardState {
    /// The prefilled kinematic-viscosity text (`AIR_20C_KINEMATIC_VISCOSITY_M2PS`).
    pub fn kinematic_viscosity_default_text() -> String {
        default_text(AIR_20C_KINEMATIC_VISCOSITY_M2PS)
    }

    /// The prefilled length-scale text, `0.07 × chord_m`; `None` with no usable chord.
    pub fn length_scale_default_text(chord_m: Option<f64>) -> Option<String> {
        chord_m
            .filter(|c| c.is_finite() && *c > 0.0)
            .map(|c| default_text(LENGTH_SCALE_CHORD_FRACTION * c))
    }

    /// TOR-03-IKDRVS2: prefills the declared, visible defaults for viscosity and (when the
    /// chord is known) the turbulence length scale. Never inlet velocity or intensity.
    pub fn prefill_declared_defaults(&mut self, chord_m: Option<f64>) {
        self.kinematic_viscosity_text = Self::kinematic_viscosity_default_text();
        self.turbulence_length_scale_text =
            Self::length_scale_default_text(chord_m).unwrap_or_default();
    }

    /// Seeds one `PatchAssignment` (role unset) per boundary patch of the mesh.
    pub fn seed_patch_roles(&mut self, patches: &[MeshPatch]) {
        self.patch_roles = patches
            .iter()
            .map(|p| PatchAssignment {
                patch_name: p.name.clone(),
                mesh_patch_type: p.patch_type.clone(),
                role: None,
            })
            .collect();
    }

    /// TOR-03-uvQrkP0: the Patch Roles step's errors, in row order — an unassigned role (named
    /// patch + named field), a Wall role on a non-wall mesh patch (wall functions need a wall
    /// patch), or a patch name that is not a valid OpenFOAM word.
    pub fn patch_role_errors(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        for p in &self.patch_roles {
            let location = ErrorLocation::Patch(p.patch_name.clone());
            if !is_valid_openfoam_word(&p.patch_name) {
                errors.push(FieldError {
                    location,
                    message: format!(
                        "Patch '{}' is not a valid OpenFOAM name. Rename it on the Geometry \
                         Workspace using letters, digits, and underscores.",
                        p.patch_name
                    ),
                });
                continue;
            }
            if p.constraint_type().is_some() {
                continue;
            }
            match (p.role, p.mesh_patch_type.as_deref()) {
                (None, _) => errors.push(FieldError {
                    location,
                    message: format!(
                        "Patch '{}' is missing a required field: Role. Choose Inlet, Outlet, \
                         Wall, or Freestream.",
                        p.patch_name
                    ),
                }),
                (Some(PatchRole::Wall), Some(t)) if t != "wall" => errors.push(FieldError {
                    location,
                    message: format!(
                        "Patch '{}' is a '{t}' patch in the mesh, so it cannot use the Wall role \
                         (wall functions need a wall patch). Choose Inlet, Outlet, or Freestream.",
                        p.patch_name
                    ),
                }),
                _ => {}
            }
        }
        errors
    }

    /// TOR-03-tJKl1WO: the Boundary Conditions step's errors, in on-screen field order.
    pub fn boundary_condition_errors(&self) -> Vec<FieldError> {
        self.physical_inputs().err().unwrap_or_default()
    }

    /// The Numerics step's errors.
    pub fn numerics_errors(&self) -> Vec<FieldError> {
        [
            scheme_error(
                &self.schemes.div_scheme,
                FieldId::DivScheme,
                "Divergence scheme",
                "Gauss upwind",
            ),
            scheme_error(
                &self.schemes.grad_scheme,
                FieldId::GradScheme,
                "Gradient scheme",
                "Gauss linear",
            ),
            scheme_error(
                &self.schemes.laplacian_scheme,
                FieldId::LaplacianScheme,
                "Laplacian scheme",
                "Gauss linear corrected",
            ),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Parses and validates every physical input; all failures are reported, in field order.
    pub fn physical_inputs(&self) -> Result<PhysicalInputs, Vec<FieldError>> {
        let velocity = parse_positive(
            &self.inlet_velocity_text,
            FieldId::InletVelocity,
            "Inlet velocity",
            "m/s",
            "10",
            None,
        );
        let intensity = parse_positive(
            &self.turbulence_intensity_text,
            FieldId::TurbulenceIntensity,
            "Turbulence intensity",
            "%",
            "5",
            Some(100.0),
        );
        let length = parse_positive(
            &self.turbulence_length_scale_text,
            FieldId::TurbulenceLengthScale,
            "Turbulence length scale",
            "m",
            "0.01",
            None,
        );
        let nu = parse_positive(
            &self.kinematic_viscosity_text,
            FieldId::KinematicViscosity,
            "Kinematic viscosity",
            "m^2/s",
            "1.5e-5",
            None,
        );
        match (velocity, intensity, length, nu) {
            (Ok(u), Ok(i), Ok(l), Ok(nu)) => Ok(PhysicalInputs {
                inlet_velocity_mps: u,
                turbulence_intensity_percent: i,
                turbulence_length_scale_m: l,
                kinematic_viscosity_m2ps: nu,
            }),
            (u, i, l, nu) => Err([u.err(), i.err(), l.err(), nu.err()]
                .into_iter()
                .flatten()
                .collect()),
        }
    }

    /// TOR-03-sQ3UyPe: every required field across every step, independent of which step is
    /// currently showing.
    pub fn all_errors(&self) -> Vec<FieldError> {
        let mut errors = self.patch_role_errors();
        errors.extend(self.boundary_condition_errors());
        errors.extend(self.numerics_errors());
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh_patches(names: &[(&str, &str)]) -> Vec<MeshPatch> {
        names
            .iter()
            .map(|(n, t)| MeshPatch {
                name: n.to_string(),
                patch_type: Some(t.to_string()),
            })
            .collect()
    }

    fn filled() -> WizardState {
        let mut state = WizardState::default();
        state.seed_patch_roles(&mesh_patches(&[("inlet", "patch")]));
        state.patch_roles[0].role = Some(PatchRole::Inlet);
        state.inlet_velocity_text = "20".into();
        state.turbulence_intensity_text = "5".into();
        state.turbulence_length_scale_text = "0.01".into();
        state.kinematic_viscosity_text = "1.5e-5".into();
        state
    }

    /// TOR-03-uvQrkP0: an unassigned patch role is named exactly — patch and field.
    #[test]
    fn test_tor_03_uvqrkp0_missing_patch_role_names_patch_and_field() {
        let mut state = WizardState::default();
        state.seed_patch_roles(&mesh_patches(&[
            ("inlet", "patch"),
            ("outlet", "patch"),
            ("walls", "wall"),
        ]));
        state.patch_roles[1].role = Some(PatchRole::Outlet);
        state.patch_roles[2].role = Some(PatchRole::Wall);

        let errors = state.patch_role_errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].location, ErrorLocation::Patch("inlet".into()));
        assert_eq!(
            errors[0].message,
            "Patch 'inlet' is missing a required field: Role. Choose Inlet, Outlet, Wall, or \
             Freestream."
        );
    }

    /// Constraint patches (`empty`, …) take no role; Wall on a non-wall mesh patch is rejected;
    /// an invalid OpenFOAM word is rejected before any dict is written.
    #[test]
    fn test_patch_role_rules_for_constraint_wall_and_invalid_names() {
        let mut state = WizardState::default();
        state.seed_patch_roles(&mesh_patches(&[
            ("frontAndBack", "empty"),
            ("domain", "patch"),
            ("bad;name", "wall"),
        ]));
        state.patch_roles[1].role = Some(PatchRole::Wall);
        state.patch_roles[2].role = Some(PatchRole::Wall);
        let errors = state.patch_role_errors();
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(errors[0].location, ErrorLocation::Patch("domain".into()));
        assert!(errors[0].message.contains("cannot use the Wall role"));
        assert!(errors[1].message.contains("not a valid OpenFOAM name"));
    }

    /// TOR-03-tJKl1WO: the exact required-field message for inlet velocity.
    #[test]
    fn test_tor_03_tjkl1wo_inlet_velocity_required_message() {
        let mut state = filled();
        state.inlet_velocity_text.clear();
        let errors = state.boundary_condition_errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].location,
            ErrorLocation::Field(FieldId::InletVelocity)
        );
        assert_eq!(
            errors[0].message,
            "Inlet velocity is required. Enter a value in m/s."
        );
    }

    /// No silent defaults: negative, zero, NaN, inf, non-numeric, and out-of-range values are
    /// each an explicit error naming the problem and the fix.
    #[test]
    fn test_physical_inputs_reject_invalid_values() {
        for (text, expected) in [
            (
                "abc",
                "Inlet velocity must be a number. Enter a number in m/s, e.g. 10.",
            ),
            (
                "NaN",
                "Inlet velocity must be a number. Enter a number in m/s, e.g. 10.",
            ),
            (
                "inf",
                "Inlet velocity must be a number. Enter a number in m/s, e.g. 10.",
            ),
            (
                "-3",
                "Inlet velocity must be greater than 0. Enter a positive value in m/s, e.g. 10.",
            ),
            (
                "0",
                "Inlet velocity must be greater than 0. Enter a positive value in m/s, e.g. 10.",
            ),
        ] {
            let mut state = filled();
            state.inlet_velocity_text = text.into();
            let errors = state.boundary_condition_errors();
            assert_eq!(errors.len(), 1, "{text}");
            assert_eq!(errors[0].message, expected, "{text}");
        }

        let mut state = filled();
        state.turbulence_intensity_text = "150".into();
        assert_eq!(
            state.boundary_condition_errors()[0].message,
            "Turbulence intensity must be at most 100 %. Enter a value between 0 and 100, e.g. 5."
        );

        let mut state = filled();
        state.kinematic_viscosity_text.clear();
        state.turbulence_length_scale_text.clear();
        let errors = state.boundary_condition_errors();
        assert_eq!(errors.len(), 2);
        assert_eq!(
            errors[0].message,
            "Turbulence length scale is required. Enter a value in m."
        );
        assert_eq!(
            errors[1].message,
            "Kinematic viscosity is required. Enter a value in m^2/s."
        );

        let inputs = filled().physical_inputs().expect("valid");
        assert_eq!(inputs.inlet_velocity_mps, 20.0);
        assert_eq!(inputs.kinematic_viscosity_m2ps, 1.5e-5);
    }

    /// TOR-03-sQ3UyPe: `all_errors` reports an earlier step's problem even while later fields
    /// are individually valid.
    #[test]
    fn test_all_errors_includes_earlier_step_problem() {
        let mut state = filled();
        state.patch_roles[0].role = None;
        assert!(!state.all_errors().is_empty());
        state.patch_roles[0].role = Some(PatchRole::Inlet);
        assert!(state.all_errors().is_empty());
    }

    /// Scheme text is written verbatim into fvSchemes, so dict syntax is rejected.
    #[test]
    fn test_scheme_text_with_dict_syntax_is_rejected() {
        let mut state = filled();
        state.schemes.div_scheme = "Gauss upwind; }".into();
        let errors = state.numerics_errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].location, ErrorLocation::Field(FieldId::DivScheme));
    }

    /// TOR-03-IKDRVS2: the default schemes are a fixed, named set.
    #[test]
    fn test_scheme_defaults_are_fixed() {
        let defaults = SchemeDefaults::default();
        assert_eq!(defaults.turbulence_model.name(), "kEpsilon");
        assert_eq!(defaults.div_scheme, "Gauss upwind");
    }
}
