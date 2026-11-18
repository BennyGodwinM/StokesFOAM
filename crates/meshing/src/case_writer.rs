//! Writes the minimal OpenFOAM case files `blockMesh`, `snappyHexMesh`, and `checkMesh` need to
//! run — no prior epic writes any OpenFOAM case file yet (`docs/architecture.md`: "Not built
//! yet: ... any OpenFOAM case-file reader or writer"). No `fvSchemes`/`fvSolution`: those are
//! solver-only dicts the meshing utilities never read; Case Setup Wizard's job.
//!
//! The exact dict text here is written from documented OpenFOAM dict syntax, not confirmed
//! against a real `blockMesh`/`snappyHexMesh` run in this session — that confirmation is the
//! project's own nightly/weekly validation gate (`CLAUDE.md`'s Verification & Quality Gates,
//! run against the real WSL2 backend), not a fast unit test. The tests here check the generator
//! writes the expected *values* into the files, not that OpenFOAM accepts the result.

use geometry::domain::{DomainBox, RefinementBox};
use geometry::mesh::TriangleMesh;
use geometry::patch::PatchSet;
use std::path::Path;

/// Background-block cell counts along each axis — fixed for now; a future epic can expose this
/// as a user setting once case setup needs finer control over mesh resolution.
const BACKGROUND_CELLS_PER_AXIS: u32 = 20;

/// A patch name becomes a bareword in `snappyHexMeshDict` (`refinementSurfaces { <name> { ... } }`)
/// with no quoting — an unchecked name containing `{`, `}`, `;`, or a newline could inject
/// arbitrary dict syntax into the generated file. Patch names are user input (typed into the
/// "Name as patch…" dialog) and, once a project round-trips through a save/load, untrusted file
/// input too, so this is checked here — the point that actually writes the dict — rather than
/// relying only on the caller to have validated it first. OpenFOAM's own word syntax is the
/// standard this follows: starts with a letter or underscore, then letters/digits/underscores.
pub fn is_valid_openfoam_word(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// User-adjustable snappyHexMesh settings — the values a Suggested Fix (TOR-02-tJ0k0k0) changes
/// before re-meshing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MeshSettings {
    /// `refinementSurfaces { geometryShape { level (<min> <max>); } }` — `min` is applied over
    /// the whole surface, `max` where the surface feature angle exceeds `resolveFeatureAngle`
    /// (i.e. at sharp features).
    pub surface_level_min: u32,
    pub surface_level_max: u32,
}

pub fn write_case(
    case_dir: &Path,
    mesh: &TriangleMesh,
    domain: &DomainBox,
    refinement_boxes: &[RefinementBox],
    patches: &PatchSet,
    settings: &MeshSettings,
    location_in_mesh: [f32; 3],
) -> std::io::Result<()> {
    // TOR-02-LHT4CV6: the material point becomes snappyHexMesh's `locationInMesh` — the region
    // around it is the one kept. A non-finite coordinate would write `NaN`/`inf` into the dict.
    if location_in_mesh.iter().any(|c| !c.is_finite()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the material point has a non-finite coordinate; set it to a point in the fluid \
             region on the Geometry Workspace",
        ));
    }
    for patch in &patches.patches {
        if !is_valid_openfoam_word(&patch.name) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "patch name '{}' is not a valid OpenFOAM word (letters, digits, underscore; \
                     must not start with a digit)",
                    patch.name
                ),
            ));
        }
    }

    std::fs::create_dir_all(case_dir.join("system"))?;
    std::fs::create_dir_all(case_dir.join("constant/triSurface"))?;

    let bbox = mesh.bounding_box();
    let chord = bbox.extent(0) as f64;
    let (upstream, downstream) = domain.dimensions(chord);

    std::fs::write(case_dir.join("system/controlDict"), control_dict_text())?;
    std::fs::write(
        case_dir.join("system/blockMeshDict"),
        block_mesh_dict_text(&bbox, upstream, downstream),
    )?;
    std::fs::write(
        case_dir.join("system/snappyHexMeshDict"),
        snappy_hex_mesh_dict_text(refinement_boxes, patches, settings, location_in_mesh),
    )?;

    geometry::stl::write(mesh, &case_dir.join("constant/triSurface/geometry.stl"))
        .map_err(|e| std::io::Error::other(e.to_string()))?;

    Ok(())
}

fn foam_file_header(object: &str) -> String {
    format!(
        "FoamFile\n{{\n    version     2.0;\n    format      ascii;\n    class       dictionary;\n    object      {object};\n}}\n\n"
    )
}

fn control_dict_text() -> String {
    // `endTime` is 1000, not 1: `blockMesh`/`snappyHexMesh`/`checkMesh` (this crate's own job)
    // never read it, but Epic YptOlU9's `simpleFoam` run does — residualControl (written by
    // `case-writer::dict_writer`) makes it exit on its own once converged, well before 1000.
    format!(
        "{}startFrom       latestTime;\nstopAt          endTime;\nendTime         1000;\ndeltaT          1;\nwriteControl    timeStep;\nwriteInterval   1;\n",
        foam_file_header("controlDict")
    )
}

fn block_mesh_dict_text(
    bbox: &geometry::mesh::BoundingBox,
    upstream: f64,
    downstream: f64,
) -> String {
    let n = BACKGROUND_CELLS_PER_AXIS;
    // Expand the mesh's own bounding box upstream/downstream along X (the chord axis) and give
    // Y/Z a flat margin equal to the upstream distance, so the domain box fully contains the
    // geometry plus its named clearance.
    let x_min = bbox.min[0] as f64 - upstream;
    let x_max = bbox.max[0] as f64 + downstream;
    let y_min = bbox.min[1] as f64 - upstream;
    let y_max = bbox.max[1] as f64 + upstream;
    let z_min = bbox.min[2] as f64 - upstream;
    let z_max = bbox.max[2] as f64 + upstream;

    format!(
        "{header}scale   1;\n\n\
         vertices\n(\n    ({x_min} {y_min} {z_min})\n    ({x_max} {y_min} {z_min})\n    ({x_max} {y_max} {z_min})\n    ({x_min} {y_max} {z_min})\n    ({x_min} {y_min} {z_max})\n    ({x_max} {y_min} {z_max})\n    ({x_max} {y_max} {z_max})\n    ({x_min} {y_max} {z_max})\n);\n\n\
         blocks\n(\n    hex (0 1 2 3 4 5 6 7) ({n} {n} {n}) simpleGrading (1 1 1)\n);\n\n\
         edges\n(\n);\n\n\
         boundary\n(\n    domain\n    {{\n        type patch;\n        faces\n        (\n            (0 1 2 3)\n            (4 5 6 7)\n            (0 1 5 4)\n            (1 2 6 5)\n            (2 3 7 6)\n            (3 0 4 7)\n        );\n    }}\n);\n",
        header = foam_file_header("blockMeshDict"),
    )
}

fn snappy_hex_mesh_dict_text(
    refinement_boxes: &[RefinementBox],
    patches: &PatchSet,
    settings: &MeshSettings,
    location_in_mesh: [f32; 3],
) -> String {
    let mut regions = String::new();
    for (i, rb) in refinement_boxes.iter().enumerate() {
        let min = [
            rb.center[0] - rb.half_extents[0],
            rb.center[1] - rb.half_extents[1],
            rb.center[2] - rb.half_extents[2],
        ];
        let max = [
            rb.center[0] + rb.half_extents[0],
            rb.center[1] + rb.half_extents[1],
            rb.center[2] + rb.half_extents[2],
        ];
        regions.push_str(&format!(
            "    refinementBox{i}\n    {{\n        type searchableBox;\n        min ({} {} {});\n        max ({} {} {});\n    }}\n",
            min[0], min[1], min[2], max[0], max[1], max[2],
        ));
    }

    let mut patch_lines = String::new();
    for patch in &patches.patches {
        patch_lines.push_str(&format!("        {} {{ type wall; }}\n", patch.name));
    }

    format!(
        "{header}geometry\n{{\n    geometry.stl\n    {{\n        type triSurfaceMesh;\n        name geometryShape;\n    }}\n{regions}}};\n\n\
         castellatedMeshControls\n{{\n    maxLocalCells 1000000;\n    maxGlobalCells 2000000;\n    refinementSurfaces\n    {{\n        geometryShape\n        {{\n            level ({level_min} {level_max});\n{patch_lines}        }}\n    }}\n    resolveFeatureAngle {resolve_feature_angle};\n    refinementRegions\n    {{\n    }}\n    locationInMesh ({loc_x} {loc_y} {loc_z});\n}};\n\n\
         snapControls\n{{\n    nSmoothPatch 3;\n    tolerance 2.0;\n    nSolveIter 30;\n    nRelaxIter 5;\n}};\n\n\
         addLayersControls\n{{\n    layers {{ }}\n    relativeSizes true;\n}};\n\n\
         meshQualityControls\n{{\n    maxNonOrtho 70;\n    maxBoundarySkewness 20;\n    maxInternalSkewness 4;\n}};\n",
        header = foam_file_header("snappyHexMeshDict"),
        level_min = settings.surface_level_min,
        level_max = settings.surface_level_max,
        resolve_feature_angle = crate::suggested_fix::SHARP_FEATURE_ANGLE_DEG,
        loc_x = location_in_mesh[0],
        loc_y = location_in_mesh[1],
        loc_z = location_in_mesh[2],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::domain::DomainBox;

    fn test_mesh() -> TriangleMesh {
        TriangleMesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        }
    }

    /// Required plumbing for TOR-02-yyvFKQN: `write_case` produces the files `blockMesh` and
    /// `snappyHexMesh` need, with the domain box's margins and each refinement box reflected in
    /// the generated dict text.
    #[test]
    fn test_write_case_produces_expected_dict_content() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let mesh = test_mesh();
        let domain = DomainBox {
            upstream_chords: 10.0,
            downstream_chords: 20.0,
        };
        let refinement_boxes = vec![RefinementBox {
            center: [0.5, 0.5, 0.0],
            half_extents: [0.5, 0.5, 0.1],
        }];
        let patches = PatchSet::default();

        write_case(
            &dir,
            &mesh,
            &domain,
            &refinement_boxes,
            &patches,
            &MeshSettings::default(),
            [0.25, -1.5, 3.0],
        )
        .expect("write_case");

        let block_mesh_dict =
            std::fs::read_to_string(dir.join("system/blockMeshDict")).expect("blockMeshDict");
        assert!(block_mesh_dict.contains(&format!(
            "({BACKGROUND_CELLS_PER_AXIS} {BACKGROUND_CELLS_PER_AXIS} {BACKGROUND_CELLS_PER_AXIS})"
        )));

        let snappy_dict = std::fs::read_to_string(dir.join("system/snappyHexMeshDict"))
            .expect("snappyHexMeshDict");
        assert!(snappy_dict.contains("geometry.stl"));
        assert!(snappy_dict.contains("refinementBox0"));
        // TOR-02-LHT4CV6: the material point is written as snappyHexMesh's locationInMesh,
        // inside castellatedMeshControls.
        let castellated = snappy_dict
            .split("castellatedMeshControls")
            .nth(1)
            .and_then(|rest| rest.split("snapControls").next())
            .expect("castellatedMeshControls block");
        assert!(castellated.contains("    locationInMesh (0.25 -1.5 3);\n"));

        assert!(dir.join("constant/triSurface/geometry.stl").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A patch name becomes a bareword in the generated `snappyHexMeshDict` with no quoting —
    /// a name carrying dict-breaking characters (here, one that would close the enclosing block
    /// early and open a new one) must be rejected before anything is written, not interpolated.
    #[test]
    fn test_write_case_rejects_patch_name_with_dict_injection_characters() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-injection-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let mesh = test_mesh();
        let domain = DomainBox {
            upstream_chords: 1.0,
            downstream_chords: 1.0,
        };
        let mut patches = PatchSet::default();
        patches.name_patch(&[0], "inlet } }; patch { type wall");

        let result = write_case(
            &dir,
            &mesh,
            &domain,
            &[],
            &patches,
            &MeshSettings::default(),
            [0.0, 0.0, 0.0],
        );
        assert!(result.is_err());
        assert!(!dir.join("system/snappyHexMeshDict").exists());
    }

    /// A non-finite material point would put `NaN`/`inf` into `locationInMesh`; it is rejected
    /// before anything is written.
    #[test]
    fn test_write_case_rejects_non_finite_location_in_mesh() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-nan-location-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let result = write_case(
            &dir,
            &test_mesh(),
            &DomainBox {
                upstream_chords: 1.0,
                downstream_chords: 1.0,
            },
            &[],
            &PatchSet::default(),
            &MeshSettings::default(),
            [0.0, f32::INFINITY, 0.0],
        );
        let err = result.expect_err("a non-finite location must be rejected");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(!dir.join("system/snappyHexMeshDict").exists());
    }

    /// TOR-02-tJ0k0k0: the surface refinement levels and feature angle come from the settings a
    /// Suggested Fix changes.
    #[test]
    fn test_snappy_dict_reflects_mesh_settings() {
        let text = snappy_hex_mesh_dict_text(
            &[],
            &PatchSet::default(),
            &MeshSettings {
                surface_level_min: 0,
                surface_level_max: 1,
            },
            [0.0, 0.0, 0.0],
        );
        assert!(text.contains("            level (0 1);\n"));
        assert!(text.contains("    resolveFeatureAngle 30;\n"));
    }

    #[test]
    fn test_is_valid_openfoam_word() {
        assert!(is_valid_openfoam_word("inlet"));
        assert!(is_valid_openfoam_word("_inlet_1"));
        assert!(!is_valid_openfoam_word("1inlet"));
        assert!(!is_valid_openfoam_word("inlet;patch"));
        assert!(!is_valid_openfoam_word("inlet}"));
        assert!(!is_valid_openfoam_word(""));
    }
}
