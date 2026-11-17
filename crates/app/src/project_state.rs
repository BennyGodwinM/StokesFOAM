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
            },
            mesh: MeshState {
                last_outcome: Some(MeshRunOutcome {
                    stage_failed: None,
                    log_text: "=== blockMesh ===\nok\n".to_string(),
                    checks: vec![QualityCheck {
                        name: "Skewness".to_string(),
                        value: 2.0,
                        limit: "4".to_string(),
                        passed: true,
                        failed_cells: vec![],
                    }],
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
}
