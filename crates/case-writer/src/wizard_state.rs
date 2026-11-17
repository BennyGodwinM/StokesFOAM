//! The Case Setup Wizard's state and validation. TOR-03-gpGbgWg / TOR-03-tJKl1WO /
//! TOR-03-IKDRVS2 / TOR-03-sQ3UyPe / TOR-03-uvQrkP0.

use geometry::patch::PatchSet;

/// The MVP's single solver family. An enum of one — the wireframe's selector lists a second
/// ("Transient incompressible") as wireframe content only; no TOR requires it to work, so it
/// isn't offered as a real choice (see this epic's Context in the implementation plan).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// TOR-03-uvQrkP0: every imported patch gets one of these roles — the "required field" the TOR
/// means is the role itself, not a per-patch numeric value (see this epic's Context).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchRole {
    Inlet,
    Outlet,
    Wall,
}

impl PatchRole {
    pub const ALL: [PatchRole; 3] = [PatchRole::Inlet, PatchRole::Outlet, PatchRole::Wall];

    pub fn label(&self) -> &'static str {
        match self {
            PatchRole::Inlet => "Inlet",
            PatchRole::Outlet => "Outlet",
            PatchRole::Wall => "Wall",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchAssignment {
    pub patch_name: String,
    pub role: Option<PatchRole>,
}

/// A small, documented, fixed set of simpleFoam-appropriate schemes — not a scheme-
/// recommendation engine computed from the mesh/flow regime (see this epic's Context).
/// TOR-03-IKDRVS2: these are what get written when the user doesn't override them.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemeDefaults {
    pub turbulence_model: String,
    pub div_scheme: String,
    pub grad_scheme: String,
    pub laplacian_scheme: String,
}

impl Default for SchemeDefaults {
    fn default() -> Self {
        Self {
            turbulence_model: "kEpsilon".to_string(),
            div_scheme: "Gauss upwind".to_string(),
            grad_scheme: "Gauss linear".to_string(),
            laplacian_scheme: "Gauss linear corrected".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldError {
    /// What the error is about — a field name, or a patch name for a missing role.
    pub location: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WizardState {
    pub solver_family: Option<SolverFamily>,
    pub patch_roles: Vec<PatchAssignment>,
    pub inlet_velocity_mps: Option<f64>,
    pub turbulence_intensity_percent: Option<f64>,
    pub schemes: SchemeDefaults,
}

impl WizardState {
    /// Seeds one `PatchAssignment` (role unset) per patch in the imported geometry's `PatchSet`.
    pub fn seed_patch_roles(&mut self, patches: &PatchSet) {
        self.patch_roles = patches
            .patches
            .iter()
            .map(|p| PatchAssignment {
                patch_name: p.name.clone(),
                role: None,
            })
            .collect();
    }

    /// TOR-03-uvQrkP0: every patch with no role assigned yet.
    pub fn missing_patch_roles(&self) -> Vec<&PatchAssignment> {
        self.patch_roles
            .iter()
            .filter(|p| p.role.is_none())
            .collect()
    }

    fn missing_patch_role_errors(&self) -> Vec<FieldError> {
        self.missing_patch_roles()
            .into_iter()
            .map(|p| FieldError {
                location: p.patch_name.clone(),
                message: format!(
                    "Patch '{}' has no boundary-condition role assigned.",
                    p.patch_name
                ),
            })
            .collect()
    }

    fn has_inlet_patch(&self) -> bool {
        self.patch_roles
            .iter()
            .any(|p| p.role == Some(PatchRole::Inlet))
    }

    /// TOR-03-tJKl1WO: the exact message and field this TOR names.
    pub fn validate_boundary_conditions(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        if self.has_inlet_patch() && self.inlet_velocity_mps.is_none() {
            errors.push(FieldError {
                location: "inlet_velocity".to_string(),
                message: "Inlet velocity is required. Enter a value in m/s.".to_string(),
            });
        }
        errors
    }

    /// TOR-03-sQ3UyPe: every required field across every step, independent of which step is
    /// currently showing.
    pub fn all_errors(&self) -> Vec<FieldError> {
        let mut errors = self.missing_patch_role_errors();
        errors.extend(self.validate_boundary_conditions());
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::patch::Patch;

    fn patches(names: &[&str]) -> PatchSet {
        PatchSet {
            patches: names
                .iter()
                .map(|n| Patch {
                    name: n.to_string(),
                    face_indices: vec![0],
                })
                .collect(),
        }
    }

    /// TOR-03-uvQrkP0: an unassigned patch role is named exactly.
    #[test]
    fn test_missing_patch_role_is_named() {
        let mut state = WizardState::default();
        state.seed_patch_roles(&patches(&["inlet", "outlet", "walls"]));
        state.patch_roles[1].role = Some(PatchRole::Outlet);
        state.patch_roles[2].role = Some(PatchRole::Wall);

        let missing = state.missing_patch_roles();
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].patch_name, "inlet");

        let errors = state.missing_patch_role_errors();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("inlet"));
    }

    /// TOR-03-tJKl1WO: the exact required-field message, only once an Inlet patch exists.
    #[test]
    fn test_inlet_velocity_required_only_when_inlet_patch_exists() {
        let mut state = WizardState::default();
        state.seed_patch_roles(&patches(&["walls"]));
        state.patch_roles[0].role = Some(PatchRole::Wall);
        assert!(state.validate_boundary_conditions().is_empty());

        state.seed_patch_roles(&patches(&["inlet"]));
        state.patch_roles[0].role = Some(PatchRole::Inlet);
        let errors = state.validate_boundary_conditions();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "Inlet velocity is required. Enter a value in m/s."
        );

        state.inlet_velocity_mps = Some(20.0);
        assert!(state.validate_boundary_conditions().is_empty());
    }

    /// TOR-03-sQ3UyPe: `all_errors` reports an earlier step's problem even while later fields
    /// are individually valid.
    #[test]
    fn test_all_errors_includes_earlier_step_problem() {
        let mut state = WizardState::default();
        state.seed_patch_roles(&patches(&["inlet", "outlet"]));
        state.patch_roles[1].role = Some(PatchRole::Outlet);
        // inlet role left unassigned — step 1 (Patch Roles) is invalid.
        state.inlet_velocity_mps = Some(20.0); // step 2 (Boundary Conditions) looks valid alone.

        assert!(!state.all_errors().is_empty());

        state.patch_roles[0].role = Some(PatchRole::Inlet);
        assert!(state.all_errors().is_empty());
    }

    /// TOR-03-IKDRVS2: the default schemes are a fixed, named set.
    #[test]
    fn test_scheme_defaults_are_fixed() {
        let defaults = SchemeDefaults::default();
        assert_eq!(defaults.turbulence_model, "kEpsilon");
        assert_eq!(defaults.div_scheme, "Gauss upwind");
    }
}
