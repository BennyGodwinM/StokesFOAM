//! The help, preset and expert additions each screen shows, kept here so the screens and the
//! app shell each need one call: the Mesh Workspace's preset row and advanced section, Case
//! Setup's and Run & Monitor's advanced sections (written OpenFOAM entries and the dictionary
//! preview).

use super::preview::{self, DictPreview};
use super::{dict_rows, ui_text};
use crate::hid;
use crate::presets::apply::MeshTarget;
use crate::screens::geometry_workspace::GeometryWorkspace;
use crate::screens::mesh_workspace::MeshWorkspace;
use std::hash::{Hash, Hasher};
use std::path::Path;

/// A fingerprint of the preview's inputs, to say when the screen changed since Generate.
fn fingerprint(parts: &[&dyn std::fmt::Debug]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for part in parts {
        format!("{part:?}").hash(&mut hasher);
    }
    hasher.finish()
}

/// Mesh Workspace: the preset row (above the resolution fields).
pub fn mesh_presets(ui: &mut egui::Ui, mesh: &mut MeshWorkspace, geometry: &GeometryWorkspace) {
    let unit = mesh
        .length_unit
        .map(|u| u.label().to_string())
        .unwrap_or_default();
    let defaults = mesh.geometry_defaults(
        geometry.imported_mesh.as_deref(),
        geometry.mesh_revision,
        &geometry.patches,
    );
    let mut target = MeshTarget {
        mesh,
        defaults,
        unit,
    };
    crate::presets::picker(ui, &mut target, hid!("presets"));
}

/// Mesh Workspace: the advanced snappyHexMesh entries StokesFOAM writes, and the meshing
/// dictionary preview.
pub fn mesh_advanced(
    ui: &mut egui::Ui,
    preview_state: &mut DictPreview,
    mesh: &MeshWorkspace,
    geometry: &GeometryWorkspace,
) {
    super::advanced_section(ui, "mesh", |ui| {
        ui.label(
            egui::RichText::new(ui_text("expert.advanced_note"))
                .small()
                .color(super::components::muted(ui)),
        );
        dict_rows(
            ui,
            "help_mesh_advanced",
            &[
                (
                    hid!("mesh.max_global_cells"),
                    meshing::refinement_shells::MAX_GLOBAL_CELLS.to_string(),
                ),
                (hid!("mesh.max_local_cells"), "10000000".to_string()),
                (
                    hid!("mesh.n_cells_between_levels"),
                    meshing::case_writer::N_CELLS_BETWEEN_LEVELS.to_string(),
                ),
                (
                    hid!("mesh.resolve_feature_angle"),
                    meshing::suggested_fix::SHARP_FEATURE_ANGLE_DEG.to_string(),
                ),
                (hid!("mesh.max_non_ortho_snappy"), "70".to_string()),
            ],
        );
        let settings = mesh.settings_for_save();
        let inputs = fingerprint(&[
            &settings,
            &geometry.mesh_revision,
            &geometry.domain,
            &geometry.refinement_boxes,
            &geometry.patches,
            &geometry.material_point,
            &mesh.length_unit,
        ]);
        preview_state.ui(ui, "mesh", inputs, || {
            let surface = geometry
                .imported_mesh
                .as_ref()
                .ok_or_else(|| ui_text("preview.no_geometry").to_string())?;
            let unit = mesh
                .length_unit
                .or_else(|| geometry.length_units().map(Into::into))
                .ok_or_else(|| ui_text("preview.no_geometry").to_string())?;
            preview::mesh_files(
                surface,
                unit,
                &geometry.domain,
                &geometry.refinement_boxes,
                &geometry.patches,
                geometry.material_point,
                &settings,
            )
        });
    });
}

/// Case Setup: the dictionaries Solve would write.
pub fn case_advanced(
    ui: &mut egui::Ui,
    preview_state: &mut DictPreview,
    case_dir: &Path,
    wizard: &case_writer::wizard_state::WizardState,
    unit: Option<case_writer::units::LengthUnit>,
) {
    super::advanced_section(ui, "case", |ui| {
        let inputs = fingerprint(&[wizard, &unit, &case_dir]);
        preview_state.ui(ui, "case", inputs, || {
            preview::case_files(case_dir, wizard, unit)
        });
    });
}

/// Run & Monitor: the solver controls the written case holds (read from its files), and the
/// files the run reads.
pub fn run_advanced(
    ui: &mut egui::Ui,
    preview_state: &mut DictPreview,
    case_dir: &Path,
    num_cores: Option<u32>,
) {
    super::advanced_section(ui, "run", |ui| {
        let read = |file: &str, key: &str| {
            std::fs::read_to_string(case_dir.join(file))
                .ok()
                .and_then(|text| preview::dict_value(&text, key))
                .unwrap_or_else(|| "—".to_string())
        };
        dict_rows(
            ui,
            "help_run_advanced",
            &[
                (hid!("run.end_time"), read("system/controlDict", "endTime")),
                (
                    hid!("run.write_interval"),
                    read("system/controlDict", "writeInterval"),
                ),
                (
                    hid!("run.residual_control"),
                    read("system/fvSolution", "residualControl"),
                ),
                (
                    hid!("run.relaxation"),
                    read("system/fvSolution", "relaxationFactors"),
                ),
                (
                    hid!("run.linear_solvers"),
                    read("system/fvSolution", "solvers"),
                ),
            ],
        );
        let inputs = fingerprint(&[&case_dir, &num_cores]);
        preview_state.ui(ui, "run", inputs, || {
            preview::run_files(case_dir, num_cores)
        });
    });
}
