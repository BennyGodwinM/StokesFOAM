//! The Case Setup Wizard (S-03) — assigns a boundary-condition role to every imported patch,
//! collects inlet velocity/turbulence values, applies documented scheme defaults unless
//! overridden, and writes a complete, solver-ready OpenFOAM case (Epic OD4mavv).

use case_writer::wizard_state::{FieldError, PatchRole, SchemeDefaults, SolverFamily, WizardState};
use geometry::patch::PatchSet;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenState {
    Empty,
    Error,
    Populated,
}

/// The wizard's steps, in order. No TOR names an exact step count; four is the minimal sequence
/// that satisfies all six of this epic's anchors (see the epic's Context).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WizardStep {
    PatchRoles,
    BoundaryConditions,
    Numerics,
    Review,
}

const STEPS: [WizardStep; 4] = [
    WizardStep::PatchRoles,
    WizardStep::BoundaryConditions,
    WizardStep::Numerics,
    WizardStep::Review,
];

impl WizardStep {
    fn label(&self) -> &'static str {
        match self {
            WizardStep::PatchRoles => "Patch Roles",
            WizardStep::BoundaryConditions => "Boundary Conditions",
            WizardStep::Numerics => "Numerics",
            WizardStep::Review => "Review",
        }
    }
}

pub struct CaseSetupWizard {
    pub state: ScreenState,
    pub wizard: WizardState,
    pub step_index: usize,
    /// The error a blocked "Next" shows, if any — cleared once the blocking field is fixed.
    pub step_error: Option<FieldError>,
    pub needs_focus: bool,
    pub case_dir: PathBuf,
    pub solved: bool,
}

impl Default for CaseSetupWizard {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            wizard: WizardState::default(),
            step_index: 0,
            step_error: None,
            needs_focus: false,
            case_dir: std::env::temp_dir().join("stokesfoam-case"),
            solved: false,
        }
    }
}

pub fn inlet_velocity_field_id() -> egui::Id {
    egui::Id::new("stokesfoam.case_setup.inlet_velocity_field")
}

impl CaseSetupWizard {
    fn current_step(&self) -> WizardStep {
        STEPS[self.step_index]
    }

    /// TOR-03-gpGbgWg: the Empty state's text and family selector.
    pub fn render_empty_state(ui: &mut egui::Ui) -> Option<SolverFamily> {
        ui.label("Choose a solver family to begin.");
        let mut chosen = None;
        egui::ComboBox::from_id_source("case_setup_solver_family")
            .selected_text(SolverFamily::SteadyIncompressibleRans.label())
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(true, SolverFamily::SteadyIncompressibleRans.label())
                    .clicked()
                {
                    chosen = Some(SolverFamily::SteadyIncompressibleRans);
                }
            });
        if ui.button("Start").clicked() {
            chosen = Some(SolverFamily::SteadyIncompressibleRans);
        }
        chosen
    }

    /// TOR-03-gpGbgWg: starts the wizard once a family is chosen, seeding one role-assignment
    /// row per patch already named in the Geometry Workspace.
    pub fn start(&mut self, family: SolverFamily, patches: &PatchSet) {
        self.wizard.solver_family = Some(family);
        self.wizard.seed_patch_roles(patches);
        self.step_index = 0;
        self.step_error = None;
        self.solved = false;
        self.state = ScreenState::Populated;
    }

    fn render_step_meta(&self, ui: &mut egui::Ui) {
        ui.label(format!(
            "Step {} of {} · {} · {}",
            self.step_index + 1,
            STEPS.len(),
            self.current_step().label(),
            self.wizard
                .solver_family
                .map(|f| f.label())
                .unwrap_or_default()
        ));
    }

    fn render_patch_roles_step(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("case_setup_patch_roles").show(ui, |ui| {
            ui.label("Patch");
            ui.label("Role");
            ui.end_row();
            for assignment in &mut self.wizard.patch_roles {
                ui.label(&assignment.patch_name);
                egui::ComboBox::from_id_source(("patch_role", &assignment.patch_name))
                    .selected_text(assignment.role.map(|r| r.label()).unwrap_or("—"))
                    .show_ui(ui, |ui| {
                        for role in PatchRole::ALL {
                            ui.selectable_value(&mut assignment.role, Some(role), role.label());
                        }
                    });
                ui.end_row();
            }
        });
    }

    fn render_boundary_conditions_step(&mut self, ui: &mut egui::Ui) {
        ui.label("Inlet velocity (m/s)");
        let mut velocity_text = self
            .wizard
            .inlet_velocity_mps
            .map(|v| v.to_string())
            .unwrap_or_default();
        let velocity_field =
            ui.add(egui::TextEdit::singleline(&mut velocity_text).id(inlet_velocity_field_id()));
        self.wizard.inlet_velocity_mps = velocity_text.trim().parse::<f64>().ok();
        if let Some(error) = &self.step_error {
            if error.location == "inlet_velocity" {
                ui.colored_label(egui::Color32::from_rgb(0xC0, 0x40, 0x40), &error.message);
                if self.needs_focus {
                    velocity_field.request_focus();
                    self.needs_focus = false;
                }
            }
        }

        ui.label("Turbulence intensity (%)");
        let mut intensity_text = self
            .wizard
            .turbulence_intensity_percent
            .map(|v| v.to_string())
            .unwrap_or_default();
        ui.text_edit_singleline(&mut intensity_text);
        self.wizard.turbulence_intensity_percent = intensity_text.trim().parse::<f64>().ok();

        ui.label("Turbulence model");
        egui::ComboBox::from_id_source("case_setup_turbulence_model")
            .selected_text(&self.wizard.schemes.turbulence_model)
            .show_ui(ui, |ui| {
                for model in ["kEpsilon", "kOmegaSST"] {
                    ui.selectable_value(
                        &mut self.wizard.schemes.turbulence_model,
                        model.to_string(),
                        model,
                    );
                }
            });
    }

    fn render_numerics_step(&mut self, ui: &mut egui::Ui) {
        ui.label("Divergence scheme");
        ui.text_edit_singleline(&mut self.wizard.schemes.div_scheme);
        ui.label("Gradient scheme");
        ui.text_edit_singleline(&mut self.wizard.schemes.grad_scheme);
        ui.label("Laplacian scheme");
        ui.text_edit_singleline(&mut self.wizard.schemes.laplacian_scheme);
        if ui.button("Reset to defaults").clicked() {
            self.wizard.schemes = SchemeDefaults::default();
        }
    }

    /// TOR-03-sQ3UyPe: the review step's "Solve" button, disabled until every step's fields
    /// validate — checked against all of them, not just the currently visible step.
    fn render_review_step(&mut self, ui: &mut egui::Ui) -> bool {
        for assignment in &self.wizard.patch_roles {
            ui.label(format!(
                "{} — {}",
                assignment.patch_name,
                assignment.role.map(|r| r.label()).unwrap_or("not assigned")
            ));
        }
        ui.label(format!(
            "Inlet velocity: {} m/s",
            self.wizard
                .inlet_velocity_mps
                .map(|v| v.to_string())
                .unwrap_or_else(|| "—".to_string())
        ));
        let all_valid = self.wizard.all_errors().is_empty();
        ui.add_enabled(all_valid, egui::Button::new("Solve"))
            .clicked()
            && all_valid
    }

    /// Renders the current step and the Back/Next navigation; returns `true` once "Solve" is
    /// clicked on the Review step with everything valid.
    pub fn render_populated_state(&mut self, ui: &mut egui::Ui) -> bool {
        self.render_step_meta(ui);
        ui.separator();

        match self.current_step() {
            WizardStep::PatchRoles => self.render_patch_roles_step(ui),
            WizardStep::BoundaryConditions => self.render_boundary_conditions_step(ui),
            WizardStep::Numerics => self.render_numerics_step(ui),
            WizardStep::Review => {
                let solve_clicked = self.render_review_step(ui);
                ui.separator();
                if self.step_index > 0 && ui.button("Back").clicked() {
                    self.step_index -= 1;
                }
                return solve_clicked;
            }
        }

        ui.separator();
        ui.horizontal(|ui| {
            if self.step_index > 0 && ui.button("Back").clicked() {
                self.step_index -= 1;
            }
            if ui.button("Next").clicked() {
                self.try_advance();
            }
        });
        false
    }

    /// Blocks the Next transition on the Patch Roles / Boundary Conditions steps when this
    /// step's own fields are invalid, naming the problem and moving focus to it.
    fn try_advance(&mut self) {
        let blocking_error = match self.current_step() {
            WizardStep::PatchRoles => {
                self.wizard
                    .missing_patch_roles()
                    .first()
                    .map(|p| FieldError {
                        location: p.patch_name.clone(),
                        message: format!(
                            "Patch '{}' has no boundary-condition role assigned.",
                            p.patch_name
                        ),
                    })
            }
            WizardStep::BoundaryConditions => self
                .wizard
                .validate_boundary_conditions()
                .into_iter()
                .next(),
            WizardStep::Numerics | WizardStep::Review => None,
        };

        match blocking_error {
            Some(error) => {
                self.step_error = Some(error);
                self.needs_focus = true;
            }
            None => {
                self.step_error = None;
                if self.step_index + 1 < STEPS.len() {
                    self.step_index += 1;
                }
            }
        }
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

    /// TOR-03-gpGbgWg: starting the wizard seeds one role-assignment row per patch and enters
    /// the Populated state at step 0.
    #[test]
    fn test_start_seeds_patch_roles_and_enters_populated() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &patches(&["inlet", "outlet", "walls"]),
        );
        assert_eq!(wizard.state, ScreenState::Populated);
        assert_eq!(wizard.step_index, 0);
        assert_eq!(wizard.wizard.patch_roles.len(), 3);
        assert!(wizard.wizard.patch_roles.iter().all(|p| p.role.is_none()));
    }

    /// TOR-03-uvQrkP0: advancing past Patch Roles with one unassigned blocks and names it.
    #[test]
    fn test_advancing_with_unassigned_patch_role_names_patch_and_blocks() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &patches(&["inlet", "outlet"]),
        );
        wizard.wizard.patch_roles[1].role = Some(PatchRole::Outlet);
        // "inlet" left unassigned.

        wizard.try_advance();

        assert_eq!(wizard.step_index, 0, "should not have advanced");
        let error = wizard.step_error.expect("should name the missing patch");
        assert!(error.message.contains("inlet"));
    }

    /// TOR-03-tJKl1WO: leaving inlet velocity empty on the Boundary Conditions step shows the
    /// exact message and sets the focus flag.
    #[test]
    fn test_leaving_inlet_velocity_empty_shows_exact_message_and_moves_focus() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(SolverFamily::SteadyIncompressibleRans, &patches(&["inlet"]));
        wizard.wizard.patch_roles[0].role = Some(PatchRole::Inlet);
        wizard.try_advance(); // Patch Roles -> Boundary Conditions
        assert_eq!(wizard.step_index, 1);

        wizard.try_advance(); // blocked: inlet velocity still empty

        assert_eq!(wizard.step_index, 1, "should not have advanced");
        assert_eq!(
            wizard.step_error.unwrap().message,
            "Inlet velocity is required. Enter a value in m/s."
        );
        assert!(wizard.needs_focus);
    }

    /// TOR-03-sQ3UyPe: Solve stays disallowed while an earlier step is invalid, and becomes
    /// allowed once every step validates — checked via the same `all_errors` the Solve button's
    /// `add_enabled` reads, not a separate duplicated check.
    #[test]
    fn test_solve_disabled_with_earlier_step_invalid_enabled_once_all_valid() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(SolverFamily::SteadyIncompressibleRans, &patches(&["inlet"]));
        // Patch role left unassigned — all_errors must be non-empty even though no boundary
        // field has been touched yet.
        assert!(!wizard.wizard.all_errors().is_empty());

        wizard.wizard.patch_roles[0].role = Some(PatchRole::Inlet);
        wizard.wizard.inlet_velocity_mps = Some(20.0);
        assert!(wizard.wizard.all_errors().is_empty());
    }
}
