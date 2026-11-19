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
    /// TOR-04-PAzJ5Rl: the force coefficients' reference length `lRef`, m.
    ReferenceLength,
    /// TOR-04-PAzJ5Rl: the force coefficients' reference area `Aref`, m^2.
    ReferenceArea,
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
    /// TOR-04-PAzJ5Rl: raw text as typed, m — the force coefficients' `lRef` (required when a
    /// patch has the Wall role; prefilled with the chord as a declared default).
    #[serde(default)]
    pub reference_length_text: String,
    /// TOR-04-PAzJ5Rl: raw text as typed, m^2 — the force coefficients' `Aref` (required when
    /// a patch has the Wall role; no default).
    #[serde(default)]
    pub reference_area_text: String,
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

    /// TOR-04-PAzJ5Rl: the prefilled reference-length text — the chord itself (the geometry's
    /// bounding-box X-extent in metres), the standard `lRef` for a lifting surface; `None` with
    /// no usable chord.
    pub fn reference_length_default_text(chord_m: Option<f64>) -> Option<String> {
        chord_m
            .filter(|c| c.is_finite() && *c > 0.0)
            .map(default_text)
    }

    /// TOR-03-IKDRVS2: prefills the declared, visible defaults for viscosity and (when the
    /// chord is known) the turbulence length scale. Never inlet velocity or intensity.
    pub fn prefill_declared_defaults(&mut self, chord_m: Option<f64>) {
        self.kinematic_viscosity_text = Self::kinematic_viscosity_default_text();
        self.turbulence_length_scale_text =
            Self::length_scale_default_text(chord_m).unwrap_or_default();
        self.reference_length_text =
            Self::reference_length_default_text(chord_m).unwrap_or_default();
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

    /// TOR-03-tJKl1WO / TOR-04-PAzJ5Rl: the Boundary Conditions step's errors, in on-screen
    /// field order — the physical inputs, then (with a Wall patch) the force-coefficient
    /// reference values.
    pub fn boundary_condition_errors(&self) -> Vec<FieldError> {
        let mut errors = self.physical_inputs().err().unwrap_or_default();
        errors.extend(
            self.force_coefficient_references()
                .err()
                .unwrap_or_default(),
        );
        errors
    }

    /// TOR-04-PAzJ5Rl: whether any non-constraint patch has the Wall role — the patches the
    /// `forceCoeffs` function object integrates over.
    pub fn has_wall_patch(&self) -> bool {
        self.patch_roles
            .iter()
            .any(|p| p.constraint_type().is_none() && p.role == Some(PatchRole::Wall))
    }

    /// TOR-04-PAzJ5Rl: the validated force-coefficient reference length `lRef` (m) and area
    /// `Aref` (m^2) — `Ok(None)` when no patch is a Wall (no forceCoeffs is written then);
    /// both required and strictly positive otherwise, never defaulted silently.
    pub fn force_coefficient_references(&self) -> Result<Option<(f64, f64)>, Vec<FieldError>> {
        if !self.has_wall_patch() {
            return Ok(None);
        }
        let length = parse_positive(
            &self.reference_length_text,
            FieldId::ReferenceLength,
            "Reference length",
            "m",
            "0.5",
            None,
        );
        let area = parse_positive(
            &self.reference_area_text,
            FieldId::ReferenceArea,
            "Reference area",
            "m^2",
            "0.25",
            None,
        );
        match (length, area) {
            (Ok(l), Ok(a)) => Ok(Some((l, a))),
            (l, a) => Err([l.err(), a.err()].into_iter().flatten().collect()),
        }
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

// ---- Change-history field names (Epic notBBDU, TOR-06-euXu5ZG / TOR-06-iTPXv3J) ------------

/// The change-history name of each user-editable, non-patch wizard field, in on-screen order.
/// These are the `field` of every recorded edit and what a replayed case is applied back by.
pub const HISTORY_FIELDS: [(FieldId, &str); 9] = [
    (FieldId::InletVelocity, "Inlet velocity (m/s)"),
    (FieldId::TurbulenceIntensity, "Turbulence intensity (%)"),
    (
        FieldId::TurbulenceLengthScale,
        "Turbulence length scale (m)",
    ),
    (FieldId::KinematicViscosity, "Kinematic viscosity (m^2/s)"),
    (FieldId::ReferenceLength, "Reference length (m)"),
    (FieldId::ReferenceArea, "Reference area (m^2)"),
    (FieldId::DivScheme, "Divergence scheme"),
    (FieldId::GradScheme, "Gradient scheme"),
    (FieldId::LaplacianScheme, "Laplacian scheme"),
];

/// The change-history name of the turbulence-model selection.
pub const TURBULENCE_MODEL_FIELD: &str = "Turbulence model";

/// How an unassigned patch role is written in the change history.
pub const UNASSIGNED_ROLE: &str = "Unassigned";

/// The change-history name of one patch's role field.
pub fn patch_role_field(patch_name: &str) -> String {
    format!("Patch role ({patch_name})")
}

/// The inflow boundary-condition values: their validity depends on the patch that receives
/// them (the Inlet/Freestream-role patch), so their recorded edits reference that patch.
pub fn depends_on_inflow_patch(field: &str) -> bool {
    HISTORY_FIELDS[..3].iter().any(|(_, name)| *name == field)
}

impl PatchRole {
    /// The role whose `label()` is `label`.
    pub fn from_label(label: &str) -> Option<PatchRole> {
        PatchRole::ALL.into_iter().find(|r| r.label() == label)
    }
}

impl TurbulenceModel {
    /// The model whose OpenFOAM `name()` is `name`.
    pub fn from_name(name: &str) -> Option<TurbulenceModel> {
        TurbulenceModel::ALL.into_iter().find(|m| m.name() == name)
    }
}

impl WizardState {
    /// Every user-editable field as (change-history field name, value), in on-screen order:
    /// each non-constraint patch's role, the inflow/fluid values (raw text as typed), the
    /// turbulence model, and the three schemes.
    pub fn history_field_values(&self) -> Vec<(String, String)> {
        let mut values: Vec<(String, String)> = self
            .patch_roles
            .iter()
            .filter(|p| p.constraint_type().is_none())
            .map(|p| {
                (
                    patch_role_field(&p.patch_name),
                    p.role
                        .map(|r| r.label())
                        .unwrap_or(UNASSIGNED_ROLE)
                        .to_string(),
                )
            })
            .collect();
        for (id, name) in &HISTORY_FIELDS[..6] {
            values.push((name.to_string(), self.text_of(*id).to_string()));
        }
        values.push((
            TURBULENCE_MODEL_FIELD.to_string(),
            self.schemes.turbulence_model.name().to_string(),
        ));
        for (id, name) in &HISTORY_FIELDS[6..] {
            values.push((name.to_string(), self.text_of(*id).to_string()));
        }
        values
    }

    /// The patch an inflow value is applied to: the first patch whose role is Inlet or
    /// Freestream, if any.
    pub fn inflow_patch(&self) -> Option<&str> {
        self.patch_roles
            .iter()
            .find(|p| matches!(p.role, Some(PatchRole::Inlet | PatchRole::Freestream)))
            .map(|p| p.patch_name.as_str())
    }

    /// Sets one field by its change-history name (the inverse of `history_field_values`).
    /// `Ok(true)` once applied; `Ok(false)` when `field` is not a wizard field (an edit some
    /// other screen owns); `Err` naming the problem when it is a wizard field but `value`
    /// cannot be applied (an unknown role/model, or a patch this mesh does not have) — never
    /// silently skipped or defaulted.
    pub fn apply_history_field(&mut self, field: &str, value: &str) -> Result<bool, String> {
        if let Some((id, _)) = HISTORY_FIELDS.iter().find(|(_, name)| *name == field) {
            *self.text_of_mut(*id) = value.to_string();
            return Ok(true);
        }
        if field == TURBULENCE_MODEL_FIELD {
            self.schemes.turbulence_model = TurbulenceModel::from_name(value)
                .ok_or_else(|| format!("'{value}' is not a turbulence model this wizard offers"))?;
            return Ok(true);
        }
        if let Some(patch) = field
            .strip_prefix("Patch role (")
            .and_then(|rest| rest.strip_suffix(')'))
        {
            let role = if value == UNASSIGNED_ROLE {
                None
            } else {
                Some(
                    PatchRole::from_label(value)
                        .ok_or_else(|| format!("'{value}' is not a patch role"))?,
                )
            };
            let assignment = self
                .patch_roles
                .iter_mut()
                .find(|p| p.patch_name == patch)
                .ok_or_else(|| format!("the mesh has no patch '{patch}'"))?;
            assignment.role = role;
            return Ok(true);
        }
        Ok(false)
    }

    fn text_of(&self, id: FieldId) -> &str {
        match id {
            FieldId::InletVelocity => &self.inlet_velocity_text,
            FieldId::TurbulenceIntensity => &self.turbulence_intensity_text,
            FieldId::TurbulenceLengthScale => &self.turbulence_length_scale_text,
            FieldId::KinematicViscosity => &self.kinematic_viscosity_text,
            FieldId::ReferenceLength => &self.reference_length_text,
            FieldId::ReferenceArea => &self.reference_area_text,
            FieldId::DivScheme => &self.schemes.div_scheme,
            FieldId::GradScheme => &self.schemes.grad_scheme,
            FieldId::LaplacianScheme => &self.schemes.laplacian_scheme,
        }
    }

    fn text_of_mut(&mut self, id: FieldId) -> &mut String {
        match id {
            FieldId::InletVelocity => &mut self.inlet_velocity_text,
            FieldId::TurbulenceIntensity => &mut self.turbulence_intensity_text,
            FieldId::TurbulenceLengthScale => &mut self.turbulence_length_scale_text,
            FieldId::KinematicViscosity => &mut self.kinematic_viscosity_text,
            FieldId::ReferenceLength => &mut self.reference_length_text,
            FieldId::ReferenceArea => &mut self.reference_area_text,
            FieldId::DivScheme => &mut self.schemes.div_scheme,
            FieldId::GradScheme => &mut self.schemes.grad_scheme,
            FieldId::LaplacianScheme => &mut self.schemes.laplacian_scheme,
        }
    }
}

#[cfg(test)]
mod history_field_tests {
    use super::*;

    /// Every value `history_field_values` reports applies back onto a fresh copy exactly.
    #[test]
    fn test_history_field_values_round_trip_through_apply() {
        let mut state = WizardState::default();
        state.seed_patch_roles(&[
            MeshPatch {
                name: "inlet".into(),
                patch_type: Some("patch".into()),
            },
            MeshPatch {
                name: "frontAndBack".into(),
                patch_type: Some("empty".into()),
            },
        ]);
        state.patch_roles[0].role = Some(PatchRole::Inlet);
        state.inlet_velocity_text = "20".into();
        state.schemes.turbulence_model = TurbulenceModel::KOmegaSst;
        state.schemes.div_scheme = "Gauss linearUpwind grad(U)".into();

        let values = state.history_field_values();
        assert!(values.contains(&("Patch role (inlet)".to_string(), "Inlet".to_string())));
        assert!(
            !values.iter().any(|(f, _)| f == "Patch role (frontAndBack)"),
            "a constraint patch has no editable role"
        );
        let mut copy = WizardState::default();
        copy.seed_patch_roles(&[
            MeshPatch {
                name: "inlet".into(),
                patch_type: Some("patch".into()),
            },
            MeshPatch {
                name: "frontAndBack".into(),
                patch_type: Some("empty".into()),
            },
        ]);
        for (field, value) in &values {
            assert_eq!(copy.apply_history_field(field, value), Ok(true), "{field}");
        }
        assert_eq!(copy, state);
        assert_eq!(state.inflow_patch(), Some("inlet"));
    }

    /// Unknown values for a wizard field are explicit errors; another screen's field is not
    /// the wizard's to apply.
    #[test]
    fn test_apply_history_field_rejects_unknown_values() {
        let mut state = WizardState::default();
        assert!(state
            .apply_history_field(TURBULENCE_MODEL_FIELD, "laminar")
            .is_err());
        assert_eq!(
            state.apply_history_field("Patch role (wing)", "Inlet"),
            Err("the mesh has no patch 'wing'".to_string())
        );
        assert_eq!(state.apply_history_field("Core count", "4"), Ok(false));
        assert!(depends_on_inflow_patch("Inlet velocity (m/s)"));
        assert!(!depends_on_inflow_patch("Kinematic viscosity (m^2/s)"));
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
