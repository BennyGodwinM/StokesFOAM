//! The Case Setup Wizard (S-03) — assigns a boundary-condition role to every mesh patch,
//! collects the inflow and fluid values, applies documented scheme defaults unless overridden,
//! and writes a complete, solver-ready OpenFOAM case (Epic OD4mavv).
//!
//! Every field keeps the raw text the user typed (never silently erased or defaulted); its
//! validation error is shown in text next to it naming the problem and the fix, and a blocked
//! "Next" moves focus to the first invalid field (UX Baseline "Forms").
//!
//! Epic notBBDU (TOR-06-euXu5ZG): every committed field edit — a text field losing focus
//! (including Enter), a role/model selection, "Reset to defaults", Back/Next/Solve — is
//! recorded as a change-history entry (field, old value, new value, timestamp), never once per
//! keystroke. `gui.rs` drains them into the project's `.history.jsonl` each frame.

use case_writer::wizard_state::{
    depends_on_inflow_patch, ErrorLocation, FieldError, FieldId, MeshPatch, PatchRole,
    SchemeDefaults, SolverFamily, TurbulenceModel, WizardState, UNASSIGNED_ROLE,
};
use change_history::{ChangeEntry, FieldChange};
use geometry::patch::PatchSet;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScreenState {
    #[default]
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

    /// This step's own validation errors (none on Review, which only summarises).
    fn errors(&self, wizard: &WizardState) -> Vec<FieldError> {
        match self {
            WizardStep::PatchRoles => wizard.patch_role_errors(),
            WizardStep::BoundaryConditions => wizard.boundary_condition_errors(),
            WizardStep::Numerics => wizard.numerics_errors(),
            WizardStep::Review => Vec::new(),
        }
    }
}

#[derive(Default)]
pub struct CaseSetupWizard {
    pub state: ScreenState,
    pub wizard: WizardState,
    pub step_index: usize,
    /// Set by a blocked "Next": the current step's errors — "required" ones included — are then
    /// shown next to their fields. Errors for text the user has typed show regardless.
    pub show_step_errors: bool,
    /// Set by a blocked "Next": the next frame moves focus to the step's first invalid field.
    pub needs_focus: bool,
    pub solved: bool,
    /// The Error state's messages (each names the problem and the next action).
    pub error_messages: Vec<String>,
    /// The egui id of each patch row's role control, as last rendered.
    patch_role_ids: Vec<(String, egui::Id)>,
    /// The Review step's "Solve" button, as last rendered.
    pub solve_button_id: Option<egui::Id>,
    /// The geometry chord in metres when the wizard started (TOR-03-IKDRVS2 length-scale
    /// default); `None` when no geometry/project unit was available.
    pub chord_m: Option<f64>,
    /// TOR-06-euXu5ZG: every field's value as of the last committed edit — what the next
    /// commit diffs against. `None` until the wizard has started (or after a load, until the
    /// next frame re-baselines it).
    committed_values: Option<Vec<(String, String)>>,
    /// Set by an edit-completion event this frame (lost focus, a selection, a button).
    commit_requested: bool,
    /// Committed edits not yet appended to the project's change history (drained by `gui.rs`).
    pending_history: Vec<ChangeEntry>,
    /// Committed edits whose write to the change history failed; written ahead of the next.
    unsaved_history: Vec<ChangeEntry>,
}

/// What applying a History & Trust rebuild did to the written case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaseRebuild {
    /// The case had not been written yet; the wizard now holds the rebuilt values.
    WizardUpdated,
    /// The case had been written; its dictionaries were rewritten with the rebuilt values.
    CaseRewritten,
    /// The case had been written, but the rebuilt values do not validate: the wizard holds
    /// them and must be completed again before the case can be written (the message names the
    /// first problem).
    NeedsSetup(String),
}

/// The egui id of a wizard text field.
pub fn field_id(field: FieldId) -> egui::Id {
    egui::Id::new(("stokesfoam.case_setup.field", field))
}

pub fn inlet_velocity_field_id() -> egui::Id {
    field_id(FieldId::InletVelocity)
}

/// Every boundary patch of the case's mesh: read from the real `constant/polyMesh/boundary` when
/// the mesh exists; otherwise the patches meshing will create — one `wall` patch per Geometry
/// Workspace patch (snappyHexMesh writes them as `type wall`) plus blockMesh's outer
/// `domain` patch. A boundary file that exists but cannot be read is an error, never skipped.
pub fn mesh_patches(case_dir: &Path, geometry: &PatchSet) -> Result<Vec<MeshPatch>, String> {
    let boundary_path = case_dir.join("constant/polyMesh/boundary");
    match std::fs::read_to_string(&boundary_path) {
        Ok(text) => post_processing::poly_mesh::parse_boundary(&text)
            .map(|patches| {
                patches
                    .into_iter()
                    .map(|p| MeshPatch {
                        name: p.name,
                        patch_type: Some(p.patch_type),
                    })
                    .collect()
            })
            .map_err(|_| {
                "The mesh's patch list (constant/polyMesh/boundary) could not be read. \
                 Re-run meshing on the Mesh Workspace, then click Retry."
                    .to_string()
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut patches: Vec<MeshPatch> = geometry
                .patches
                .iter()
                .map(|p| MeshPatch {
                    name: p.name.clone(),
                    patch_type: Some("wall".to_string()),
                })
                .collect();
            patches.push(MeshPatch {
                name: meshing::case_writer::DOMAIN_PATCH_NAME.to_string(),
                patch_type: Some("patch".to_string()),
            });
            Ok(patches)
        }
        Err(e) => Err(format!(
            "The mesh's patch list (constant/polyMesh/boundary) could not be opened: {e}. \
             Check the project folder is readable, then click Retry."
        )),
    }
}

/// A labelled single-line text field with its validation error (if any) directly beneath it.
/// Returns `true` when the edit was completed this frame (the field lost focus — which Enter
/// also does on a single-line field).
fn text_field(
    ui: &mut egui::Ui,
    label: &str,
    text: &mut String,
    id: egui::Id,
    error: Option<&str>,
    focus: bool,
) -> bool {
    let label = ui.label(label);
    let response = ui
        .add(egui::TextEdit::singleline(text).id(id))
        .labelled_by(label.id);
    if focus {
        response.request_focus();
    }
    if let Some(error) = error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    response.lost_focus()
}

impl CaseSetupWizard {
    fn current_step(&self) -> WizardStep {
        STEPS[self.step_index]
    }

    /// The role control's egui id for the named patch row, as last rendered.
    pub fn patch_role_control_id(&self, patch_name: &str) -> Option<egui::Id> {
        self.patch_role_ids
            .iter()
            .find(|(name, _)| name == patch_name)
            .map(|(_, id)| *id)
    }

    /// The whole S-03 body for its current state — what `gui.rs` renders in the tab.
    /// `case_dir` is the meshed case the wizard completes; `geometry` the named patches.
    /// `chord_m` is the geometry chord in metres, if known (declared length-scale default).
    pub fn render_screen(
        &mut self,
        ui: &mut egui::Ui,
        case_dir: &Path,
        geometry: &PatchSet,
        chord_m: Option<f64>,
    ) {
        match self.state {
            ScreenState::Empty => {
                if let Some(family) = Self::render_empty_state(ui) {
                    match mesh_patches(case_dir, geometry) {
                        Ok(patches) => {
                            self.chord_m = chord_m;
                            self.start(family, &patches);
                        }
                        Err(message) => {
                            tracing::error!("case setup: {message}");
                            self.error_messages = vec![message];
                            self.state = ScreenState::Error;
                        }
                    }
                }
            }
            ScreenState::Error => self.render_error_state(ui),
            ScreenState::Populated => {
                if self.solved {
                    ui.label("Case written — no manual dictionary edit required.");
                    return;
                }
                if self.committed_values.is_none() {
                    self.rebaseline_history();
                }
                let solve = self.render_populated_state(ui);
                if self.commit_requested || solve {
                    self.commit_edits();
                }
                if solve {
                    match case_writer::dict_writer::write_case(case_dir, &self.wizard) {
                        Ok(()) => {
                            tracing::info!("case setup: case written");
                            self.solved = true;
                        }
                        Err(errors) => {
                            for error in &errors {
                                tracing::error!("case setup: {}", error.message);
                            }
                            self.error_messages = errors.into_iter().map(|e| e.message).collect();
                            self.state = ScreenState::Error;
                        }
                    }
                }
            }
        }
    }

    /// The Error state: what went wrong and what to do next, then Retry.
    fn render_error_state(&mut self, ui: &mut egui::Ui) {
        ui.colored_label(ui.visuals().error_fg_color, "Could not set up the case.");
        for message in &self.error_messages {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        if ui.button("Retry").clicked() {
            self.error_messages.clear();
            self.state = if self.wizard.solver_family.is_some() {
                ScreenState::Populated
            } else {
                ScreenState::Empty
            };
        }
    }

    /// TOR-03-gpGbgWg: the Empty state's text and family selector. Choosing a family in the
    /// selector is what starts the wizard — nothing is pre-chosen.
    pub fn render_empty_state(ui: &mut egui::Ui) -> Option<SolverFamily> {
        ui.label("Choose a solver family to begin.");
        let mut chosen = None;
        let label = ui.label("Solver family");
        egui::ComboBox::from_id_source("case_setup_solver_family")
            .selected_text("Select a solver family")
            .show_ui(ui, |ui| {
                let family = SolverFamily::SteadyIncompressibleRans;
                if crate::widgets::selectable::selectable_label(ui, false, family.label()).clicked()
                {
                    chosen = Some(family);
                }
            })
            .response
            .labelled_by(label.id);
        chosen
    }

    /// TOR-03-gpGbgWg: starts the wizard once a family is chosen, seeding one role-assignment
    /// row per boundary patch of the mesh.
    pub fn start(&mut self, family: SolverFamily, patches: &[MeshPatch]) {
        self.wizard.solver_family = Some(family);
        self.wizard.seed_patch_roles(patches);
        // TOR-03-IKDRVS2: declared, visible defaults (never inlet velocity/intensity).
        self.wizard.prefill_declared_defaults(self.chord_m);
        self.step_index = 0;
        self.show_step_errors = false;
        self.needs_focus = false;
        self.solved = false;
        self.state = ScreenState::Populated;
        // The seeded roles and declared defaults are the starting point, not user edits.
        self.rebaseline_history();
    }

    /// Takes the current values as the committed baseline without recording anything — after
    /// the wizard starts, a project load/recovery, or a History & Trust rebuild (which records
    /// its own suppression/restoration entry).
    pub fn rebaseline_history(&mut self) {
        self.committed_values = Some(self.wizard.history_field_values());
        self.commit_requested = false;
    }

    /// TOR-06-euXu5ZG: records one field-edit entry (field, old, new, timestamp) per field whose
    /// value differs from the last committed baseline, in on-screen order, then re-baselines.
    /// A patch-role edit defines that patch (`patch_created`); an inflow value edit references
    /// the patch it is applied to (`patch_referenced`), so suppressing the role assignment it
    /// depends on is detected (TOR-06-XJQfbcf). Called on edit completion, never per keystroke.
    pub fn commit_edits(&mut self) {
        self.commit_requested = false;
        let current = self.wizard.history_field_values();
        let Some(baseline) = self.committed_values.replace(current.clone()) else {
            return;
        };
        let inflow_patch = self.wizard.inflow_patch().map(str::to_string);
        for (field, new_value) in current {
            let old_value = match baseline.iter().find(|(f, _)| *f == field) {
                Some((_, old)) => old.clone(),
                // A patch the baseline did not have starts unassigned (how rows are seeded).
                None if field.starts_with("Patch role (") => UNASSIGNED_ROLE.to_string(),
                None => String::new(),
            };
            if old_value == new_value {
                continue;
            }
            let mut entry = ChangeEntry::field_edit(field.clone(), old_value, new_value);
            if let Some(patch) = field
                .strip_prefix("Patch role (")
                .and_then(|rest| rest.strip_suffix(')'))
            {
                entry.patch_created = Some(patch.to_string());
            } else if depends_on_inflow_patch(&field) {
                entry.patch_referenced = inflow_patch.clone();
            }
            self.pending_history.push(entry);
        }
    }

    /// The committed edits not yet written to the change history, oldest first — empty until
    /// a new edit is committed (so edits whose write failed are retried with the next edit,
    /// not on every frame).
    pub fn take_pending_history(&mut self) -> Vec<ChangeEntry> {
        if self.pending_history.is_empty() {
            return Vec::new();
        }
        let mut entries = std::mem::take(&mut self.unsaved_history);
        entries.append(&mut self.pending_history);
        entries
    }

    /// Puts edits whose write failed back, ahead of whatever is committed next.
    pub fn requeue_pending_history(&mut self, entries: Vec<ChangeEntry>) {
        self.unsaved_history = entries;
    }

    /// TOR-06-iTPXv3J: the wizard state a History & Trust rebuild would produce — every changed
    /// field set to its rebuilt value — without changing anything. All-or-nothing: any
    /// Case Setup field that cannot take its value is an error naming it. A field no Case Setup
    /// control owns is not this screen's to rebuild and is left out (logged).
    pub fn rebuilt_wizard(&self, changes: &[FieldChange]) -> Result<WizardState, String> {
        let mut wizard = self.wizard.clone();
        for change in changes {
            let Some(value) = &change.after else {
                if wizard.apply_history_field(&change.field, "")? {
                    return Err(format!(
                        "{} would have no recorded value after the rebuild",
                        change.field
                    ));
                }
                continue;
            };
            match wizard.apply_history_field(&change.field, value) {
                Ok(true) => {}
                Ok(false) => tracing::warn!(
                    "change history: '{}' is not a Case Setup field; nothing to rebuild for it",
                    change.field
                ),
                Err(problem) => return Err(format!("{}: {problem}", change.field)),
            }
        }
        Ok(wizard)
    }

    /// TOR-06-iTPXv3J: applies a rebuilt wizard state (from `rebuilt_wizard`) to the live case
    /// setup without recording it as new field edits (the suppression/restoration entry is the
    /// record). If the case had already been written, its dictionaries are rewritten from the
    /// rebuilt values so the next run uses them; if those values no longer validate, the case
    /// is marked unwritten and the wizard reopens on its first step, so the user completes it
    /// again instead of running a case that disagrees with its history.
    pub fn apply_rebuilt_wizard(&mut self, wizard: WizardState, case_dir: &Path) -> CaseRebuild {
        self.wizard = wizard;
        self.rebaseline_history();
        if !self.solved {
            return CaseRebuild::WizardUpdated;
        }
        if let Some(first) = self.wizard.all_errors().into_iter().next() {
            self.solved = false;
            self.step_index = 0;
            self.show_step_errors = false;
            return CaseRebuild::NeedsSetup(first.message);
        }
        match case_writer::dict_writer::write_case(case_dir, &self.wizard) {
            Ok(()) => {
                tracing::info!("case setup: case rewritten from the rebuilt change history");
                CaseRebuild::CaseRewritten
            }
            Err(errors) => {
                self.solved = false;
                self.step_index = 0;
                CaseRebuild::NeedsSetup(
                    errors
                        .into_iter()
                        .next()
                        .map(|e| e.message)
                        .unwrap_or_else(|| "the case could not be written".to_string()),
                )
            }
        }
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

    /// The error to show next to `location`, if any: always for text the user typed, and for
    /// a still-empty required field only after a blocked "Next".
    fn visible_error<'a>(
        &self,
        errors: &'a [FieldError],
        location: &ErrorLocation,
        typed: bool,
    ) -> Option<&'a str> {
        errors
            .iter()
            .find(|e| &e.location == location)
            .filter(|_| self.show_step_errors || typed)
            .map(|e| e.message.as_str())
    }

    /// `true` once (then cleared) if `location` is the step's first invalid field and a blocked
    /// "Next" asked for focus.
    fn take_focus(&mut self, errors: &[FieldError], location: &ErrorLocation) -> bool {
        let first = errors.first().map(|e| &e.location);
        if self.needs_focus && first == Some(location) {
            self.needs_focus = false;
            return true;
        }
        false
    }

    /// TOR-03-uvQrkP0: one row per mesh patch — name, role control (labelled by the name), and
    /// that row's validation error beside it.
    fn render_patch_roles_step(&mut self, ui: &mut egui::Ui) {
        let errors = WizardStep::PatchRoles.errors(&self.wizard);
        let mut ids = Vec::new();
        let rows: Vec<(String, Option<String>)> = self
            .wizard
            .patch_roles
            .iter()
            .map(|p| {
                (
                    p.patch_name.clone(),
                    p.constraint_type().map(str::to_string),
                )
            })
            .collect();
        egui::Grid::new("case_setup_patch_roles").show(ui, |ui| {
            ui.label("Patch");
            ui.label("Role");
            ui.end_row();
            for (index, (name, constraint)) in rows.iter().enumerate() {
                let location = ErrorLocation::Patch(name.clone());
                let name_label = ui.label(name);
                if let Some(constraint) = constraint {
                    ui.label(format!("{constraint} (set by the mesh)"));
                } else {
                    let assignment = &mut self.wizard.patch_roles[index];
                    let mut selected = false;
                    let response = egui::ComboBox::from_id_source(("patch_role", name))
                        .selected_text(assignment.role.map(|r| r.label()).unwrap_or("—"))
                        .show_ui(ui, |ui| {
                            for role in PatchRole::ALL {
                                selected |= crate::widgets::selectable::selectable_value(
                                    ui,
                                    &mut assignment.role,
                                    Some(role),
                                    role.label(),
                                )
                                .changed();
                            }
                        })
                        .response
                        .labelled_by(name_label.id);
                    self.commit_requested |= selected;
                    ids.push((name.clone(), response.id));
                    if self.take_focus(&errors, &location) {
                        response.request_focus();
                    }
                }
                match self.visible_error(&errors, &location, false) {
                    Some(message) => {
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    }
                    None => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
        self.patch_role_ids = ids;
    }

    /// TOR-03-tJKl1WO: the inflow and fluid values, each required, with inline errors.
    fn render_boundary_conditions_step(&mut self, ui: &mut egui::Ui) {
        let errors = WizardStep::BoundaryConditions.errors(&self.wizard);
        let fields = [
            (FieldId::InletVelocity, "Inlet velocity (m/s)"),
            (FieldId::TurbulenceIntensity, "Turbulence intensity (%)"),
            (
                FieldId::TurbulenceLengthScale,
                "Turbulence length scale (m)",
            ),
            (FieldId::KinematicViscosity, "Kinematic viscosity (m^2/s)"),
        ];
        for (id, label) in fields {
            let location = ErrorLocation::Field(id);
            let focus = self.take_focus(&errors, &location);
            let typed = !self.text_of(id).trim().is_empty();
            let error = self
                .visible_error(&errors, &location, typed)
                .map(str::to_string);
            self.commit_requested |= text_field(
                ui,
                label,
                self.text_of_mut(id),
                field_id(id),
                error.as_deref(),
                focus,
            );
            // TOR-03-IKDRVS2: a prefilled declared default says so while it is unchanged.
            if let Some(hint) = self.default_hint(id) {
                ui.weak(hint);
            }
        }

        // TOR-04-PAzJ5Rl: the force coefficients' reference values, needed once a patch is a
        // Wall (the forceCoeffs function object integrates over the Wall patches).
        if self.wizard.has_wall_patch() {
            ui.label("Force coefficients (Wall patches)");
            for (id, label) in [
                (FieldId::ReferenceLength, "Reference length (m)"),
                (FieldId::ReferenceArea, "Reference area (m^2)"),
            ] {
                let location = ErrorLocation::Field(id);
                let focus = self.take_focus(&errors, &location);
                let typed = !self.text_of(id).trim().is_empty();
                let error = self
                    .visible_error(&errors, &location, typed)
                    .map(str::to_string);
                self.commit_requested |= text_field(
                    ui,
                    label,
                    self.text_of_mut(id),
                    field_id(id),
                    error.as_deref(),
                    focus,
                );
                if let Some(hint) = self.default_hint(id) {
                    ui.weak(hint);
                }
            }
        }

        let label = ui.label("Turbulence model");
        let model = &mut self.wizard.schemes.turbulence_model;
        let mut selected = false;
        egui::ComboBox::from_id_source("case_setup_turbulence_model")
            .selected_text(model.name())
            .show_ui(ui, |ui| {
                for candidate in TurbulenceModel::ALL {
                    selected |= crate::widgets::selectable::selectable_value(
                        ui,
                        model,
                        candidate,
                        candidate.name(),
                    )
                    .changed();
                }
            })
            .response
            .labelled_by(label.id);
        self.commit_requested |= selected;
    }

    fn render_numerics_step(&mut self, ui: &mut egui::Ui) {
        let errors = WizardStep::Numerics.errors(&self.wizard);
        for (id, label) in [
            (FieldId::DivScheme, "Divergence scheme"),
            (FieldId::GradScheme, "Gradient scheme"),
            (FieldId::LaplacianScheme, "Laplacian scheme"),
        ] {
            let location = ErrorLocation::Field(id);
            let focus = self.take_focus(&errors, &location);
            let error = self
                .visible_error(&errors, &location, true)
                .map(str::to_string);
            self.commit_requested |= text_field(
                ui,
                label,
                self.text_of_mut(id),
                field_id(id),
                error.as_deref(),
                focus,
            );
        }
        if ui.button("Reset to defaults").clicked() {
            self.wizard.schemes = SchemeDefaults::default();
            self.commit_requested = true;
        }
    }

    /// The hint shown under a field still holding its declared default (TOR-03-IKDRVS2).
    fn default_hint(&self, id: FieldId) -> Option<String> {
        let text = self.text_of(id).trim();
        match id {
            FieldId::KinematicViscosity
                if text == WizardState::kinematic_viscosity_default_text() =>
            {
                Some("Default: air at 20 °C".to_string())
            }
            FieldId::ReferenceLength => {
                let chord = self.chord_m?;
                (Some(text.to_string()) == WizardState::reference_length_default_text(Some(chord)))
                    .then(|| "Default: the chord (geometry X-extent)".to_string())
            }
            FieldId::TurbulenceLengthScale => {
                let chord = self.chord_m?;
                (Some(text.to_string()) == WizardState::length_scale_default_text(Some(chord)))
                    .then(|| {
                        format!(
                            "Default: 0.07 × chord ({} m)",
                            case_writer::wizard_state::default_text(chord)
                        )
                    })
            }
            _ => None,
        }
    }

    fn text_of(&self, id: FieldId) -> &str {
        let w = &self.wizard;
        match id {
            FieldId::InletVelocity => &w.inlet_velocity_text,
            FieldId::TurbulenceIntensity => &w.turbulence_intensity_text,
            FieldId::TurbulenceLengthScale => &w.turbulence_length_scale_text,
            FieldId::KinematicViscosity => &w.kinematic_viscosity_text,
            FieldId::ReferenceLength => &w.reference_length_text,
            FieldId::ReferenceArea => &w.reference_area_text,
            FieldId::DivScheme => &w.schemes.div_scheme,
            FieldId::GradScheme => &w.schemes.grad_scheme,
            FieldId::LaplacianScheme => &w.schemes.laplacian_scheme,
        }
    }

    fn text_of_mut(&mut self, id: FieldId) -> &mut String {
        let w = &mut self.wizard;
        match id {
            FieldId::InletVelocity => &mut w.inlet_velocity_text,
            FieldId::TurbulenceIntensity => &mut w.turbulence_intensity_text,
            FieldId::TurbulenceLengthScale => &mut w.turbulence_length_scale_text,
            FieldId::KinematicViscosity => &mut w.kinematic_viscosity_text,
            FieldId::ReferenceLength => &mut w.reference_length_text,
            FieldId::ReferenceArea => &mut w.reference_area_text,
            FieldId::DivScheme => &mut w.schemes.div_scheme,
            FieldId::GradScheme => &mut w.schemes.grad_scheme,
            FieldId::LaplacianScheme => &mut w.schemes.laplacian_scheme,
        }
    }

    /// TOR-03-sQ3UyPe: the review step's "Solve" button, disabled until every step's fields
    /// validate — checked against all of them, not just the currently visible step.
    fn render_review_step(&mut self, ui: &mut egui::Ui) -> bool {
        for assignment in &self.wizard.patch_roles {
            let role = match (assignment.constraint_type(), assignment.role) {
                (Some(constraint), _) => constraint.to_string(),
                (None, Some(role)) => role.label().to_string(),
                (None, None) => "not assigned".to_string(),
            };
            ui.label(format!("{} — {role}", assignment.patch_name));
        }
        for (id, label, unit) in [
            (FieldId::InletVelocity, "Inlet velocity", "m/s"),
            (FieldId::TurbulenceIntensity, "Turbulence intensity", "%"),
            (
                FieldId::TurbulenceLengthScale,
                "Turbulence length scale",
                "m",
            ),
            (FieldId::KinematicViscosity, "Kinematic viscosity", "m^2/s"),
        ] {
            let text = self.text_of(id).trim();
            let text = if text.is_empty() { "—" } else { text };
            ui.label(format!("{label}: {text} {unit}"));
        }
        ui.label(format!(
            "Turbulence model: {}",
            self.wizard.schemes.turbulence_model.name()
        ));
        // TOR-04-PAzJ5Rl: what the forceCoeffs function object will use, declared in full.
        if self.wizard.has_wall_patch() {
            let text = |id| {
                let t = self.text_of(id).trim();
                if t.is_empty() {
                    "—".to_string()
                } else {
                    t.to_string()
                }
            };
            let [cx, cy, cz] = case_writer::dict_writer::MOMENT_CENTRE;
            ui.label(format!(
                "Force coefficients: lRef {} m, Aref {} m^2, magUInf = inlet velocity; drag +x, \
                 lift +y, pitch axis +z, moment centre ({cx}, {cy}, {cz})",
                text(FieldId::ReferenceLength),
                text(FieldId::ReferenceArea)
            ));
        }

        let errors = self.wizard.all_errors();
        let all_valid = errors.is_empty();
        if !all_valid {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "Solve is unavailable until every step is valid. Go Back and fix:",
            );
            for error in &errors {
                ui.colored_label(ui.visuals().error_fg_color, &error.message);
            }
        }
        let solve = ui.add_enabled(all_valid, egui::Button::new("Solve"));
        self.solve_button_id = Some(solve.id);
        solve.clicked() && all_valid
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
                if ui.button("Back").clicked() {
                    self.go_back();
                }
                return solve_clicked;
            }
        }

        ui.separator();
        ui.horizontal(|ui| {
            if self.step_index > 0 && ui.button("Back").clicked() {
                self.go_back();
            }
            if ui.button("Next").clicked() {
                self.try_advance();
            }
        });
        false
    }

    fn go_back(&mut self) {
        self.commit_requested = true;
        self.step_index -= 1;
        self.show_step_errors = false;
    }

    /// Blocks "Next" while this step has an invalid field; leaving the Boundary Conditions step
    /// also re-checks the patch roles, since a patch's role is its boundary-condition field
    /// (TOR-03-uvQrkP0 — e.g. a patch the mesh gained after roles were assigned). The wizard
    /// shows the first invalid step with its errors beside their fields and moves focus to the
    /// first one. Nothing is written. Other earlier-step problems are caught by the Review
    /// step's disabled "Solve" (TOR-03-sQ3UyPe).
    fn try_advance(&mut self) {
        self.commit_requested = true;
        let first_checked = match self.current_step() {
            WizardStep::BoundaryConditions => 0,
            _ => self.step_index,
        };
        let checked = STEPS
            .iter()
            .enumerate()
            .take(self.step_index + 1)
            .skip(first_checked);
        for (index, step) in checked {
            if !step.errors(&self.wizard).is_empty() {
                self.step_index = index;
                self.show_step_errors = true;
                self.needs_focus = true;
                return;
            }
        }
        self.show_step_errors = false;
        self.needs_focus = false;
        if self.step_index + 1 < STEPS.len() {
            self.step_index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::patch::Patch;
    use std::path::PathBuf;

    const SCREEN: egui::Vec2 = egui::vec2(1024.0, 768.0);

    fn unique_dir(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-case-setup-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// A case as the Mesh Workspace leaves it once the mesh passed the quality gate: the real
    /// `meshing::case_writer` dicts (controlDict included) plus the stub backend's real
    /// `constant/polyMesh` fixture (one `domain` patch, `type patch`).
    fn meshed_case_dir(label: &str) -> PathBuf {
        let dir = unique_dir(label);
        meshing::case_writer::write_case(
            &dir,
            &geometry::mesh::TriangleMesh {
                vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                triangles: vec![[0, 1, 2]],
            },
            meshing::case_writer::LengthUnit::Metre,
            &geometry::domain::DomainBox {
                upstream_chords: 1.0,
                downstream_chords: 1.0,
            },
            &[],
            &PatchSet::default(),
            [-0.5, 0.5, 0.0],
            &meshing::resolution_defaults::default_settings(
                &geometry::mesh::TriangleMesh {
                    vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                    triangles: vec![[0, 1, 2]],
                },
                &PatchSet::default(),
            ),
        )
        .expect("meshing case files");
        for (relative, text) in stub_backend::fixtures::block_row_polymesh_files(2) {
            let path = dir.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn files_under(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    out.extend(files_under(&path));
                } else {
                    out.push(path);
                }
            }
        }
        out.sort();
        out
    }

    fn geometry_patches(names: &[&str]) -> PatchSet {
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

    fn mesh(names: &[(&str, &str)]) -> Vec<MeshPatch> {
        names
            .iter()
            .map(|(n, t)| MeshPatch {
                name: n.to_string(),
                patch_type: Some(t.to_string()),
            })
            .collect()
    }

    fn fill_valid_values(wizard: &mut CaseSetupWizard) {
        wizard.wizard.inlet_velocity_text = "20".into();
        wizard.wizard.turbulence_intensity_text = "5".into();
        wizard.wizard.turbulence_length_scale_text = "0.01".into();
        wizard.wizard.kinematic_viscosity_text = "1.5e-5".into();
    }

    fn raw_input(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            events,
            ..Default::default()
        }
    }

    /// The test's view of the S-03 tab, laid out exactly as `gui.rs` does it: the body in the
    /// central panel's vertical ScrollArea.
    struct Harness {
        ctx: egui::Context,
        wizard: CaseSetupWizard,
        case_dir: PathBuf,
        geometry: PatchSet,
        /// The chord the app passes from `GeometryWorkspace::chord_meters()`.
        chord_m: Option<f64>,
    }

    impl Harness {
        fn new(wizard: CaseSetupWizard, case_dir: PathBuf) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            Self {
                ctx,
                wizard,
                case_dir,
                geometry: PatchSet::default(),
                chord_m: None,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            let Self {
                ctx,
                wizard,
                case_dir,
                geometry,
                chord_m,
            } = self;
            ctx.run(raw_input(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            wizard.render_screen(ui, case_dir, geometry, *chord_m)
                        });
                });
            })
        }

        /// Two idle frames (grids lay out on their first frame and paint from the second).
        fn settle(&mut self) -> egui::FullOutput {
            self.frame(vec![]);
            self.frame(vec![])
        }

        fn click_at(&mut self, pos: egui::Pos2) -> egui::FullOutput {
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            self.frame(vec![pointer(pos, true)]);
            self.frame(vec![pointer(pos, false)]);
            self.settle()
        }

        /// Clicks the on-screen text `label` in the latest frame, then settles.
        fn click_text(&mut self, label: &str) -> egui::FullOutput {
            let output = self.settle();
            self.click_at(rect_of(&output, label).center())
        }

        /// Clicks the text field `id` and types `text` into it.
        fn type_into(&mut self, id: egui::Id, text: &str) -> egui::FullOutput {
            self.settle();
            let rect = self.ctx.read_response(id).expect("field on screen").rect;
            self.click_at(rect.center());
            self.frame(vec![egui::Event::Text(text.to_string())]);
            self.settle()
        }

        fn focused(&self) -> Option<egui::Id> {
            self.ctx.memory(|m| m.focused())
        }
    }

    fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, out)),
            _ => {}
        }
    }

    fn texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        let mut out = Vec::new();
        for clipped in &output.shapes {
            collect_texts(&clipped.shape, &mut out);
        }
        out
    }

    fn text_list(output: &egui::FullOutput) -> Vec<String> {
        texts(output).into_iter().map(|(t, _)| t).collect()
    }

    /// The rect of the last painted text exactly equal to `text` (popups paint last).
    fn rect_of(output: &egui::FullOutput, text: &str) -> egui::Rect {
        texts(output)
            .into_iter()
            .rev()
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("{text:?} is not on screen: {:?}", text_list(output)))
            .1
    }

    /// The accesskit node of the button named `name`.
    fn button_node<'a>(output: &'a egui::FullOutput, name: &str) -> &'a egui::accesskit::Node {
        let update = output
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit tree");
        &update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == egui::accesskit::Role::Button && n.name() == Some(name))
            .unwrap_or_else(|| panic!("no {name:?} button"))
            .1
    }

    /// The names of the labels a widget's accesskit node is labelled by.
    fn label_names(output: &egui::FullOutput, id: egui::Id) -> Vec<String> {
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let node_id = egui::accesskit::NodeId::from(id.value());
        let node = &update
            .nodes
            .iter()
            .find(|(n, _)| *n == node_id)
            .expect("widget node")
            .1;
        node.labelled_by()
            .iter()
            .filter_map(|label| {
                update
                    .nodes
                    .iter()
                    .find(|(n, _)| n == label)
                    .and_then(|(_, n)| n.name().map(str::to_string))
            })
            .collect()
    }

    // ---- TOR-03-gpGbgWg -----------------------------------------------------------------

    /// TOR-03-gpGbgWg: Given S-03 has no solver family chosen, When the user opens the wizard,
    /// Then it displays "Choose a solver family to begin." And a solver-family selector is
    /// visible — and usable: choosing the family in it starts the wizard on step 1 with one
    /// role row per mesh patch.
    #[test]
    fn test_tor_03_gpgbgwg_empty_state_shows_prompt_and_family_selector() {
        let dir = unique_dir("empty");
        let mut h = Harness::new(CaseSetupWizard::default(), dir.clone());
        h.geometry = geometry_patches(&["wing"]);
        assert_eq!(h.wizard.wizard.solver_family, None);

        let output = h.settle();

        let shown = text_list(&output);
        assert!(shown.contains(&"Choose a solver family to begin.".to_string()));
        assert!(shown.contains(&"Select a solver family".to_string()));
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let (_, selector) = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == egui::accesskit::Role::ComboBox)
            .expect("solver-family selector node");
        assert!(!selector.is_disabled());
        let selector_labels: Vec<Option<&str>> = selector
            .labelled_by()
            .iter()
            .map(|l| {
                update
                    .nodes
                    .iter()
                    .find(|(id, _)| id == l)
                    .and_then(|(_, n)| n.name())
            })
            .collect();
        assert_eq!(selector_labels, vec![Some("Solver family")]);

        h.click_text("Select a solver family");
        let output = h.click_text("Steady incompressible RANS (simpleFoam)");

        assert_eq!(h.wizard.state, ScreenState::Populated);
        assert_eq!(
            h.wizard.wizard.solver_family,
            Some(SolverFamily::SteadyIncompressibleRans)
        );
        assert!(text_list(&output).contains(
            &"Step 1 of 4 · Patch Roles · Steady incompressible RANS (simpleFoam)".to_string()
        ));
        let rows: Vec<&str> = h
            .wizard
            .wizard
            .patch_roles
            .iter()
            .map(|p| p.patch_name.as_str())
            .collect();
        assert_eq!(rows, vec!["wing", "domain"]);
    }

    // ---- TOR-03-tJKl1WO -----------------------------------------------------------------

    /// TOR-03-tJKl1WO: Given the wizard is on the boundary-conditions step, When the user leaves
    /// "Inlet velocity" empty and clicks "Next", Then the field shows "Inlet velocity is
    /// required. Enter a value in m/s." (directly beneath it), And focus moves to the Inlet
    /// velocity field.
    #[test]
    fn test_tor_03_tjkl1wo_empty_inlet_velocity_next_shows_message_and_focuses_field() {
        let dir = unique_dir("tjkl1wo");
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("inlet", "patch"), ("outlet", "patch")]),
        );
        wizard.wizard.patch_roles[0].role = Some(PatchRole::Inlet);
        wizard.wizard.patch_roles[1].role = Some(PatchRole::Outlet);
        let mut h = Harness::new(wizard, dir);
        h.click_text("Next");
        assert_eq!(h.wizard.current_step(), WizardStep::BoundaryConditions);
        h.type_into(field_id(FieldId::TurbulenceIntensity), "5");
        h.type_into(field_id(FieldId::TurbulenceLengthScale), "0.01");
        // Kinematic viscosity keeps its prefilled declared default.
        assert!(h.wizard.wizard.inlet_velocity_text.is_empty());

        let output = h.click_text("Next");

        assert_eq!(h.wizard.current_step(), WizardStep::BoundaryConditions);
        let message = "Inlet velocity is required. Enter a value in m/s.";
        let message_rect = rect_of(&output, message);
        let field_rect = h.ctx.read_response(inlet_velocity_field_id()).unwrap().rect;
        assert!(
            message_rect.top() >= field_rect.bottom() - 1.0
                && message_rect.top() - field_rect.bottom() < 20.0,
            "the message sits directly beneath the field: {message_rect:?} vs {field_rect:?}"
        );
        assert_eq!(h.focused(), Some(inlet_velocity_field_id()));
    }

    // ---- TOR-03-sQ3UyPe -----------------------------------------------------------------

    /// TOR-03-sQ3UyPe: Given the wizard has one invalid field on an earlier step (inlet velocity
    /// emptied — arranged directly, since "Next" itself never lets an invalid step be left),
    /// When the user navigates to the final step, Then "Solve" stays disabled (accesskit) and
    /// clicking it writes nothing, And it becomes enabled only once every required field
    /// validates — after going Back, typing the value, and returning.
    #[test]
    fn test_tor_03_sq3uype_solve_disabled_until_every_step_validates() {
        let dir = meshed_case_dir("sq3uype");
        let before = files_under(&dir);
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("domain", "patch")]),
        );
        wizard.wizard.patch_roles[0].role = Some(PatchRole::Freestream);
        fill_valid_values(&mut wizard);
        wizard.step_index = 2; // Numerics
        wizard.wizard.inlet_velocity_text.clear(); // the earlier step's invalid field
        let mut h = Harness::new(wizard, dir.clone());

        let output = h.click_text("Next");

        assert_eq!(h.wizard.current_step(), WizardStep::Review);
        assert!(button_node(&output, "Solve").is_disabled());
        assert!(text_list(&output)
            .contains(&"Inlet velocity is required. Enter a value in m/s.".to_string()));
        h.click_text("Solve");
        assert!(!h.wizard.solved);
        assert_eq!(files_under(&dir), before, "a disabled Solve writes nothing");

        h.click_text("Back");
        h.click_text("Back");
        assert_eq!(h.wizard.current_step(), WizardStep::BoundaryConditions);
        h.type_into(inlet_velocity_field_id(), "20");
        h.click_text("Next");
        let output = h.click_text("Next");

        assert_eq!(h.wizard.current_step(), WizardStep::Review);
        assert!(!button_node(&output, "Solve").is_disabled());
        h.click_text("Solve");
        assert!(h.wizard.solved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- TOR-03-uvQrkP0 -----------------------------------------------------------------

    /// TOR-03-uvQrkP0: Given a case with one boundary patch ("inlet") missing its required
    /// Role, When the user attempts to proceed past the boundary-conditions step, Then the
    /// wizard returns to that patch's row and displays the patch name and the field name
    /// beside it, with focus on the row's role control, And no case file is written.
    #[test]
    fn test_tor_03_uvqrkp0_missing_patch_role_blocks_next_names_patch_and_field() {
        let dir = meshed_case_dir("uvqrkp0");
        let before = files_under(&dir);
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("inlet", "patch"), ("outlet", "patch")]),
        );
        wizard.wizard.patch_roles[1].role = Some(PatchRole::Outlet);
        fill_valid_values(&mut wizard);
        wizard.step_index = 1; // Boundary Conditions; "inlet" has no role
        let mut h = Harness::new(wizard, dir.clone());

        let output = h.click_text("Next");

        let message =
            "Patch 'inlet' is missing a required field: Role. Choose Inlet, Outlet, Wall, or Freestream.";
        assert_eq!(h.wizard.current_step(), WizardStep::PatchRoles);
        let message_rect = rect_of(&output, message);
        let row_rect = rect_of(&output, "inlet");
        assert!(
            message_rect.center().y > row_rect.top() && message_rect.center().y < row_rect.bottom(),
            "the message is on the 'inlet' row: {message_rect:?} vs {row_rect:?}"
        );
        assert_eq!(h.focused(), h.wizard.patch_role_control_id("inlet"));
        assert!(h.focused().is_some());

        // Still blocked on the Patch Roles step itself; nothing is ever written.
        let output = h.click_text("Next");
        assert_eq!(h.wizard.current_step(), WizardStep::PatchRoles);
        assert!(text_list(&output).contains(&message.to_string()));
        assert_eq!(files_under(&dir), before, "no case file written");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- TOR-03-2PuprqL -----------------------------------------------------------------

    /// TOR-03-2PuprqL: Given a mesh that has passed the quality gate (real meshing dicts + the
    /// stub backend's real polyMesh, one `domain` patch), When the user completes the wizard
    /// for a steady incompressible RANS case through the UI and clicks "Solve", Then the case
    /// directory has the controlDict, fvSchemes, fvSolution, and boundary-condition files, each
    /// field file covering every mesh patch, And the screen confirms no manual edit is needed.
    /// (Per-file keyword completeness: `case_writer::dict_writer::tests::
    /// test_tor_03_2puprql_written_case_is_complete_for_each_turbulence_model`; a real
    /// simpleFoam run is the nightly WSL2 gate.)
    #[test]
    fn test_tor_03_2puprql_completing_wizard_and_solve_writes_runnable_case() {
        let dir = meshed_case_dir("2puprql");
        let mut h = Harness::new(CaseSetupWizard::default(), dir.clone());
        h.geometry = geometry_patches(&["wing"]);

        h.click_text("Select a solver family");
        h.click_text("Steady incompressible RANS (simpleFoam)");
        // Seeded from the real mesh, not the geometry patch list.
        assert_eq!(h.wizard.wizard.patch_roles.len(), 1);
        assert_eq!(h.wizard.wizard.patch_roles[0].patch_name, "domain");
        h.click_text("—");
        h.click_text("Freestream");
        h.click_text("Next");
        h.type_into(inlet_velocity_field_id(), "20");
        h.type_into(field_id(FieldId::TurbulenceIntensity), "5");
        h.type_into(field_id(FieldId::TurbulenceLengthScale), "0.01");
        // Kinematic viscosity keeps its prefilled declared default.
        h.click_text("Next");
        h.click_text("Next");
        assert_eq!(h.wizard.current_step(), WizardStep::Review);
        let output = h.click_text("Solve");

        assert!(h.wizard.solved, "{:?}", h.wizard.error_messages);
        assert!(text_list(&output)
            .contains(&"Case written — no manual dictionary edit required.".to_string()));
        for file in [
            "system/controlDict",
            "system/fvSchemes",
            "system/fvSolution",
            "constant/transportProperties",
            "constant/turbulenceProperties",
            "constant/physicalProperties",
            "constant/momentumTransport",
        ] {
            assert!(dir.join(file).is_file(), "{file}");
        }
        for field in ["U", "p", "k", "epsilon", "nut"] {
            let text = std::fs::read_to_string(dir.join("0").join(field)).unwrap();
            assert!(
                text.contains("\n    domain\n    {\n"),
                "0/{field} has no entry for mesh patch 'domain'"
            );
        }
        let u = std::fs::read_to_string(dir.join("0/U")).unwrap();
        assert!(u.contains("type freestreamVelocity;"));
        assert!(u.contains("freestreamValue uniform (20 0 0);"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- TOR-03-IKDRVS2 -----------------------------------------------------------------

    /// TOR-03-IKDRVS2: Given the user has set only the inlet velocity and turbulence intensity
    /// (geometry imported: a 200 mm chord in a millimetre project, so viscosity and length
    /// scale show their visible declared defaults), When the user clicks "Solve" without
    /// changing the scheme defaults, Then the written case uses the wizard's declared default
    /// schemes and turbulence model — plus nu = 1.5e-5 and the 0.07 × chord length scale.
    #[test]
    fn test_tor_03_ikdrvs2_solve_with_untouched_defaults_writes_declared_defaults() {
        use case_writer::wizard_state::{
            AIR_20C_KINEMATIC_VISCOSITY_M2PS, LENGTH_SCALE_CHORD_FRACTION,
        };
        let geometry = crate::screens::geometry_workspace::GeometryWorkspace {
            project: Some(crate::project::Project {
                name: "wing".to_string(),
                units: crate::project::Units::Millimeters,
            }),
            imported_mesh: Some(geometry::mesh::TriangleMesh {
                vertices: vec![[0.0, 0.0, 0.0], [200.0, 0.0, 0.0], [0.0, 20.0, 0.0]],
                triangles: vec![[0, 1, 2]],
            }),
            ..Default::default()
        };
        let chord_m = geometry.chord_meters().expect("chord known");
        assert!((chord_m - 0.2).abs() < 1e-9);

        let dir = meshed_case_dir("ikdrvs2");
        let mut h = Harness::new(CaseSetupWizard::default(), dir.clone());
        h.chord_m = Some(chord_m);
        h.click_text("Select a solver family");
        h.click_text("Steady incompressible RANS (simpleFoam)");
        h.click_text("—");
        h.click_text("Freestream");
        let output = h.click_text("Next");
        assert_eq!(h.wizard.current_step(), WizardStep::BoundaryConditions);
        let shown = text_list(&output);
        assert!(
            shown.contains(&"Default: air at 20 °C".to_string()),
            "{shown:?}"
        );
        assert!(shown.contains(&"Default: 0.07 × chord (0.2 m)".to_string()));
        assert_eq!(h.wizard.wizard.kinematic_viscosity_text, "0.000015");
        assert_eq!(h.wizard.wizard.turbulence_length_scale_text, "0.014");

        // Only these two are entered; schemes and turbulence model are left untouched.
        h.type_into(inlet_velocity_field_id(), "20");
        h.type_into(field_id(FieldId::TurbulenceIntensity), "5");
        h.click_text("Next");
        h.click_text("Next");
        let output = h.settle();
        assert_eq!(h.wizard.current_step(), WizardStep::Review);
        assert_eq!(h.wizard.wizard.schemes, SchemeDefaults::default());
        assert!(
            !button_node(&output, "Solve").is_disabled(),
            "Solve enabled"
        );
        h.click_text("Solve");
        assert!(h.wizard.solved, "{:?}", h.wizard.error_messages);

        let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
        let schemes = read("system/fvSchemes");
        assert!(schemes.contains("div(phi,U) bounded Gauss upwind;"));
        assert!(schemes.contains("gradSchemes\n{\n    default Gauss linear;"));
        assert!(schemes.contains("laplacianSchemes\n{\n    default Gauss linear corrected;"));
        assert!(read("system/fvSolution").contains("\n    epsilon\n    {\n"));
        assert!(read("constant/turbulenceProperties").contains("RASModel kEpsilon;"));
        assert!(read("constant/momentumTransport").contains("model kEpsilon;"));
        for file in [
            "constant/transportProperties",
            "constant/physicalProperties",
        ] {
            assert!(
                read(file).contains("nu [0 2 -1 0 0 0 0] 0.000015;"),
                "{file}"
            );
        }
        assert_eq!(AIR_20C_KINEMATIC_VISCOSITY_M2PS, 1.5e-5);

        // Inflow values derived from the defaulted length scale L = 0.07 × 0.2 m.
        let internal = |f: &str| -> f64 {
            read(f)
                .lines()
                .find_map(|l| l.strip_prefix("internalField uniform "))
                .unwrap()
                .trim_end_matches(';')
                .parse()
                .unwrap()
        };
        let l = LENGTH_SCALE_CHORD_FRACTION * 0.2;
        let k = 1.5 * (20.0_f64 * 0.05).powi(2);
        let epsilon = 0.09_f64.powf(0.75) * k.powf(1.5) / l;
        assert!((internal("0/k") - k).abs() / k < 1e-9);
        assert!((internal("0/epsilon") - epsilon).abs() / epsilon < 1e-9);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-03-IKDRVS2 counterpart: with no geometry chord, the length scale is NOT defaulted —
    /// it stays empty and required (an explicit missing input).
    #[test]
    fn test_tor_03_ikdrvs2_no_chord_leaves_length_scale_required() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("domain", "patch")]),
        );
        assert_eq!(wizard.wizard.turbulence_length_scale_text, "");
        assert_eq!(wizard.wizard.kinematic_viscosity_text, "0.000015");
        assert_eq!(wizard.wizard.inlet_velocity_text, "");
        assert_eq!(wizard.wizard.turbulence_intensity_text, "");
        assert!(wizard
            .wizard
            .boundary_condition_errors()
            .iter()
            .any(|e| e.message == "Turbulence length scale is required. Enter a value in m."));
    }

    // ---- UX Baseline: Forms / Error state ----------------------------------------------

    /// UX Baseline Forms (S-03): every field is programmatically labelled, and invalid numeric
    /// text is kept as typed (never erased) with an inline "Enter a number" error beside it.
    #[test]
    fn test_fields_labelled_and_invalid_number_kept_with_inline_error() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("domain", "patch")]),
        );
        wizard.step_index = 1;
        let mut h = Harness::new(wizard, unique_dir("forms"));
        let output = h.settle();
        for (id, label) in [
            (FieldId::InletVelocity, "Inlet velocity (m/s)"),
            (FieldId::TurbulenceIntensity, "Turbulence intensity (%)"),
            (
                FieldId::TurbulenceLengthScale,
                "Turbulence length scale (m)",
            ),
            (FieldId::KinematicViscosity, "Kinematic viscosity (m^2/s)"),
        ] {
            assert_eq!(label_names(&output, field_id(id)), vec![label.to_string()]);
        }
        assert!(
            !text_list(&output)
                .contains(&"Inlet velocity is required. Enter a value in m/s.".to_string()),
            "a required-field error waits for Next"
        );

        let output = h.type_into(inlet_velocity_field_id(), "abc");

        assert_eq!(h.wizard.wizard.inlet_velocity_text, "abc", "never erased");
        assert!(text_list(&output).contains(
            &"Inlet velocity must be a number. Enter a number in m/s, e.g. 10.".to_string()
        ));
    }

    /// The patch-role controls are labelled by their patch name.
    #[test]
    fn test_patch_role_control_labelled_by_patch_name() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("inlet", "patch")]),
        );
        let mut h = Harness::new(wizard, unique_dir("role-label"));
        let output = h.settle();
        let id = h.wizard.patch_role_control_id("inlet").unwrap();
        assert_eq!(label_names(&output, id), vec!["inlet".to_string()]);
    }

    /// A failed case write is not discarded: the Error state names the problem and the next
    /// action, and Retry returns to the wizard.
    #[test]
    fn test_failed_case_write_shows_problem_and_next_action() {
        let dir = unique_dir("no-mesh"); // no controlDict: the mesh was never generated
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("domain", "patch")]),
        );
        wizard.wizard.patch_roles[0].role = Some(PatchRole::Freestream);
        fill_valid_values(&mut wizard);
        wizard.step_index = 3;
        let mut h = Harness::new(wizard, dir.clone());

        let output = h.click_text("Solve");

        assert_eq!(h.wizard.state, ScreenState::Error);
        let shown = text_list(&output);
        assert!(shown.contains(&"Could not set up the case.".to_string()));
        assert!(shown.contains(
            &"The case has no system/controlDict. Generate the mesh on the Mesh Workspace \
              first, then click Solve again."
                .to_string()
        ));
        h.click_text("Retry");
        assert_eq!(h.wizard.state, ScreenState::Populated);
        assert!(!dir.exists(), "nothing written");
    }

    // ---- TOR-06-euXu5ZG: recording committed edits ---------------------------------------

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// TOR-06-euXu5ZG (the wizard's half): choosing a patch role records one field edit that
    /// defines the patch; typing into a field records nothing per keystroke, and pressing Enter
    /// records exactly one edit (field, old value, new value, timestamp) that references the
    /// inflow patch it is applied to (the dependency TOR-06-XJQfbcf detects).
    #[test]
    fn test_tor_06_euxu5zg_wizard_records_committed_edits_not_keystrokes() {
        let mut wizard = CaseSetupWizard::default();
        wizard.start(
            SolverFamily::SteadyIncompressibleRans,
            &mesh(&[("inlet", "patch")]),
        );
        let mut h = Harness::new(wizard, unique_dir("record"));
        assert!(
            h.wizard.take_pending_history().is_empty(),
            "start is no edit"
        );

        h.click_text("—");
        h.click_text("Inlet");
        let role = h.wizard.take_pending_history();
        assert_eq!(role.len(), 1);
        assert_eq!(role[0].field.as_deref(), Some("Patch role (inlet)"));
        assert_eq!(role[0].old_value.as_deref(), Some("Unassigned"));
        assert_eq!(role[0].new_value.as_deref(), Some("Inlet"));
        assert_eq!(role[0].patch_created.as_deref(), Some("inlet"));

        h.click_text("Next");
        assert_eq!(h.wizard.current_step(), WizardStep::BoundaryConditions);
        h.type_into(inlet_velocity_field_id(), "2");
        h.frame(vec![egui::Event::Text("0".to_string())]);
        h.settle();
        assert_eq!(h.wizard.wizard.inlet_velocity_text, "20");
        assert!(
            h.wizard.take_pending_history().is_empty(),
            "nothing is recorded while the field is still being edited"
        );

        h.frame(vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
        h.settle();
        let edits = h.wizard.take_pending_history();
        assert_eq!(edits.len(), 1, "{edits:?}");
        assert_eq!(edits[0].kind, "field_edit");
        assert_eq!(edits[0].field.as_deref(), Some("Inlet velocity (m/s)"));
        assert_eq!(edits[0].old_value.as_deref(), Some(""));
        assert_eq!(edits[0].new_value.as_deref(), Some("20"));
        assert_eq!(edits[0].patch_referenced.as_deref(), Some("inlet"));
        assert_eq!(edits[0].timestamp.len(), "2026-01-01T00:00:00Z".len());
        assert!(h.focused().is_none(), "Enter completed the edit");
    }
}
