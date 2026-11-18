//! The full persisted/undo-able project state — everything a "save and reopen" or an undo/redo
//! step must reproduce exactly. TOR-08-YN7t1Kz / TOR-08-DCa18VD.
//!
//! Lives in `crates/app` (not `crates/project-store`, which is generic over any `T` and must not
//! depend on `app` to avoid a dependency cycle) because it names `app::project::Project` and the
//! screen state types directly.

use crate::project::Project;
use crate::screens::geometry_workspace::GeometryWorkspace;
use crate::screens::mesh_workspace::MeshWorkspace;
use geometry::domain::{DomainBox, RefinementBox};
use geometry::mesh::TriangleMesh;
use geometry::patch::PatchSet;
use geometry::repair::RepairReport;
use meshing::runner::MeshRunOutcome;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GeometryState {
    pub imported_mesh: Option<TriangleMesh>,
    pub imported_file_name: Option<String>,
    pub watertight_loop_count: usize,
    pub repair_report: Option<RepairReport>,
    pub patches: PatchSet,
    pub domain: DomainBox,
    pub refinement_boxes: Vec<RefinementBox>,
    /// TOR-02-LHT4CV6: the point snappyHexMesh keeps the mesh region around
    /// (`locationInMesh`). A file saved before it was persisted reads it as the origin — what a
    /// new project starts with — and the pre-mesh check still rejects it if it is inside the
    /// geometry or outside the domain.
    #[serde(default)]
    pub material_point: [f32; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshState {
    pub last_outcome: Option<MeshRunOutcome>,
    pub override_recorded: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectState {
    pub project: Option<Project>,
    pub geometry: GeometryState,
    pub mesh: MeshState,
}

impl ProjectState {
    /// Checked after loading from disk (an `Open Project…` pick, or a recovery read) and before
    /// `apply` — a project file or recovery segment is untrusted input (hand-edited, corrupted,
    /// or crafted), and `apply`'s callers (rendering, `triangle_centroid`, `faces_in_box`, …) all
    /// index `vertices`/`triangles` directly without bounds checks, so an out-of-range index or
    /// a non-finite coordinate here would panic deep inside a later frame instead of being
    /// rejected up front with a named problem.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(project) = &self.project {
            if let Some(problem) = crate::project::name_problem(&project.name) {
                return Err(problem);
            }
        }
        for patch in &self.geometry.patches.patches {
            if !meshing::case_writer::is_valid_openfoam_word(&patch.name) {
                return Err(format!(
                    "patch name '{}' is not a valid name (letters, digits, underscore; must not \
                     start with a digit)",
                    patch.name
                ));
            }
        }

        if let Some(mesh) = &self.geometry.imported_mesh {
            for v in &mesh.vertices {
                if v.iter().any(|c| !c.is_finite()) {
                    return Err(
                        "the imported mesh contains a non-finite vertex coordinate".to_string()
                    );
                }
            }
            for tri in &mesh.triangles {
                for &idx in tri {
                    if idx as usize >= mesh.vertices.len() {
                        return Err(format!(
                            "the imported mesh has a triangle referencing vertex {idx}, but only {} vertices exist",
                            mesh.vertices.len()
                        ));
                    }
                }
            }
            for patch in &self.geometry.patches.patches {
                for &idx in &patch.face_indices {
                    if idx as usize >= mesh.triangles.len() {
                        return Err(format!(
                            "patch '{}' references face {idx}, but the mesh has only {} triangles",
                            patch.name,
                            mesh.triangles.len()
                        ));
                    }
                }
            }
        } else if !self.geometry.patches.patches.is_empty() {
            return Err("patches are recorded but no mesh was imported".to_string());
        }

        for rb in &self.geometry.refinement_boxes {
            if rb
                .center
                .iter()
                .chain(rb.half_extents.iter())
                .any(|c| !c.is_finite())
            {
                return Err("a refinement box contains a non-finite value".to_string());
            }
        }
        if !self.geometry.domain.upstream_chords.is_finite()
            || !self.geometry.domain.downstream_chords.is_finite()
        {
            return Err("the domain box contains a non-finite value".to_string());
        }
        if self.geometry.material_point.iter().any(|c| !c.is_finite()) {
            return Err("the material point contains a non-finite coordinate".to_string());
        }

        if let Some(outcome) = &self.mesh.last_outcome {
            for check in &outcome.checks {
                if !check.value.is_finite() {
                    return Err(format!(
                        "mesh check '{}' has a non-finite measured value",
                        check.name
                    ));
                }
            }
        }

        Ok(())
    }

    /// Captures the current, live state of both screens — the snapshot `save`, autosave, and
    /// `UndoStack::push` all work from.
    pub fn capture(geometry: &GeometryWorkspace, mesh: &MeshWorkspace) -> Self {
        Self {
            project: geometry.project.clone(),
            geometry: GeometryState {
                imported_mesh: geometry.imported_mesh.clone(),
                imported_file_name: geometry.imported_file_name.clone(),
                watertight_loop_count: geometry.watertight_loop_count,
                repair_report: geometry.repair_report,
                patches: geometry.patches.clone(),
                domain: geometry.domain,
                refinement_boxes: geometry.refinement_boxes.clone(),
                material_point: geometry.material_point,
            },
            mesh: MeshState {
                last_outcome: mesh.last_outcome.clone(),
                override_recorded: mesh.override_recorded,
            },
        }
    }

    /// The inverse of `capture`: writes this snapshot's fields back onto the live screens — used
    /// by project load, recovery, and undo/redo.
    pub fn apply(&self, geometry: &mut GeometryWorkspace, mesh: &mut MeshWorkspace) {
        geometry.project = self.project.clone();
        geometry.imported_mesh = self.geometry.imported_mesh.clone();
        geometry.imported_file_name = self.geometry.imported_file_name.clone();
        geometry.watertight_loop_count = self.geometry.watertight_loop_count;
        geometry.repair_report = self.geometry.repair_report;
        geometry.patches = self.geometry.patches.clone();
        geometry.domain = self.geometry.domain;
        geometry.material_point = self.geometry.material_point;
        geometry.refinement_boxes = self.geometry.refinement_boxes.clone();

        mesh.last_outcome = self.mesh.last_outcome.clone();
        mesh.override_recorded = self.mesh.override_recorded;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Units;
    use meshing::quality_parser::QualityCheck;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_path(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-project-state-test-{label}-{}-{n}.stokesfoam.json",
            std::process::id()
        ))
    }

    fn non_trivial_state() -> ProjectState {
        let mesh = TriangleMesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        };
        let mut patches = PatchSet::default();
        patches.name_patch(&[0], "inlet");
        ProjectState {
            project: Some(Project {
                name: "Wing Study".to_string(),
                units: Units::Meters,
            }),
            geometry: GeometryState {
                imported_mesh: Some(mesh),
                imported_file_name: Some("wing.stl".to_string()),
                watertight_loop_count: 2,
                repair_report: Some(RepairReport {
                    loops_fixed: 2,
                    volume_before: 1.0,
                    volume_after: 1.001,
                    remaining_open_loops: 0,
                }),
                patches,
                domain: DomainBox {
                    upstream_chords: 10.0,
                    downstream_chords: 20.0,
                },
                refinement_boxes: vec![RefinementBox {
                    center: [0.5, 0.5, 0.0],
                    half_extents: [0.5, 0.5, 0.1],
                }],
                material_point: [-0.5, 0.25, 0.75],
            },
            mesh: MeshState {
                last_outcome: Some(MeshRunOutcome {
                    stage_failed: None,
                    failure_cause: None,
                    log_text: "=== blockMesh ===\nok\n".to_string(),
                    checks: vec![QualityCheck {
                        name: "Skewness".to_string(),
                        value: 2.0,
                        value_text: "2".to_string(),
                        limit: "max 4".to_string(),
                        passed: true,
                        failed_cells: vec![],
                        failed_cells_problem: None,
                    }],
                    layer_coverage: vec![],
                    cancelled: false,
                }),
                override_recorded: false,
            },
        }
    }

    /// TOR-08-YN7t1Kz: a non-trivial project (case, change history via the mesh run outcome)
    /// saved and reloaded is byte-for-byte equal to the original — zero differences.
    #[test]
    fn test_save_then_load_round_trips_full_state() {
        let path = unique_path("round-trip");
        let original = non_trivial_state();

        project_store::atomic_write::save_json(&path, &original).unwrap();
        let loaded: ProjectState = project_store::atomic_write::load_json(&path).unwrap();

        assert_eq!(loaded, original);
        let _ = std::fs::remove_file(&path);
    }

    /// TOR-08-YN7t1Kz: a project file saved before the material point and the mesh run's layer
    /// coverage were persisted (no `material_point`, no `layer_coverage` key) still opens; the
    /// missing values come back as a new project's (origin) and as "no coverage rows".
    #[test]
    fn test_project_saved_before_layer_coverage_still_loads() {
        let mut json = serde_json::to_value(non_trivial_state()).unwrap();
        json["geometry"]
            .as_object_mut()
            .unwrap()
            .remove("material_point");
        json["mesh"]["last_outcome"]
            .as_object_mut()
            .unwrap()
            .remove("layer_coverage");
        let path = unique_path("legacy");
        std::fs::write(&path, serde_json::to_string(&json).unwrap()).unwrap();

        let loaded: ProjectState = project_store::atomic_write::load_json(&path)
            .expect("an older project file must still load");

        assert_eq!(loaded.geometry.material_point, [0.0, 0.0, 0.0]);
        assert!(loaded
            .mesh
            .last_outcome
            .as_ref()
            .unwrap()
            .layer_coverage
            .is_empty());
        assert_eq!(loaded.validate(), Ok(()));
        let _ = std::fs::remove_file(&path);
    }

    /// TOR-08-YN7t1Kz: the material point is part of the saved state and survives
    /// save → load → apply onto the Geometry Workspace.
    #[test]
    fn test_material_point_survives_save_load_and_apply() {
        let path = unique_path("material-point");
        let mut original = non_trivial_state();
        original.geometry.material_point = [1.5, 2.0, -3.0];

        project_store::atomic_write::save_json(&path, &original).unwrap();
        let loaded: ProjectState = project_store::atomic_write::load_json(&path).unwrap();
        assert_eq!(loaded, original);

        let mut geometry = GeometryWorkspace::default();
        let mut mesh = MeshWorkspace::default();
        loaded.apply(&mut geometry, &mut mesh);
        assert_eq!(geometry.material_point, [1.5, 2.0, -3.0]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_validate_rejects_non_finite_material_point() {
        let mut state = non_trivial_state();
        state.geometry.material_point = [0.0, f32::NAN, 0.0];
        assert!(state.validate().is_err());
    }

    /// `capture`/`apply` round-trip through the real screen structs, not just the DTO.
    #[test]
    fn test_capture_then_apply_restores_screens_exactly() {
        let mut geometry = GeometryWorkspace::default();
        let mut mesh = MeshWorkspace::default();
        let state = non_trivial_state();
        state.apply(&mut geometry, &mut mesh);

        let recaptured = ProjectState::capture(&geometry, &mesh);
        assert_eq!(recaptured, state);
    }

    /// A well-formed state (this fixture) must validate.
    #[test]
    fn test_validate_accepts_non_trivial_state() {
        assert_eq!(non_trivial_state().validate(), Ok(()));
    }

    /// Security: an out-of-range triangle vertex index must be rejected, not reach `apply` where
    /// `vertices[idx]` would panic.
    #[test]
    fn test_validate_rejects_out_of_range_triangle_index() {
        let mut state = non_trivial_state();
        state.geometry.imported_mesh.as_mut().unwrap().triangles[0][0] = 999;
        assert!(state.validate().is_err());
    }

    /// Security: a patch referencing a face index beyond the mesh's triangle count must be
    /// rejected, not reach `apply` where later face lookups would panic.
    #[test]
    fn test_validate_rejects_out_of_range_patch_face_index() {
        let mut state = non_trivial_state();
        state.geometry.patches.patches[0].face_indices = vec![999];
        assert!(state.validate().is_err());
    }

    /// Security: a non-finite vertex coordinate must be rejected.
    #[test]
    fn test_validate_rejects_non_finite_vertex() {
        let mut state = non_trivial_state();
        state.geometry.imported_mesh.as_mut().unwrap().vertices[0] = [f32::NAN, 0.0, 0.0];
        assert!(state.validate().is_err());
    }

    /// Security: a patch name that would inject dict syntax into a generated
    /// `snappyHexMeshDict` (via `meshing::case_writer`) must be rejected before `apply`, not
    /// just at the point `write_case` happens to run.
    #[test]
    fn test_validate_rejects_dict_injection_patch_name() {
        let mut state = non_trivial_state();
        state.geometry.patches.patches[0].name = "inlet } }; patch { type wall".to_string();
        assert!(state.validate().is_err());
    }

    /// Security: a project name containing path-traversal characters must be rejected, even
    /// though it only ever reaches `validate` via a loaded/recovered file, not the New Project
    /// dialog's own `name_problem` check.
    #[test]
    fn test_validate_rejects_path_traversal_project_name() {
        let mut state = non_trivial_state();
        state.project.as_mut().unwrap().name = "../../escape".to_string();
        assert!(state.validate().is_err());
    }
}
