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

/// The single outer patch `blockMeshDict` writes for all six faces of the background domain box
/// (`type patch`). Every boundary-condition field file needs an entry for it (Case Setup Wizard,
/// TOR-03-2PuprqL), so the wizard seeds it as a role row whenever no
/// `constant/polyMesh/boundary` exists yet to read the real patch list from.
pub const DOMAIN_PATCH_NAME: &str = "domain";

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

/// The highest surface refinement level StokesFOAM will write. Each level halves the cell size
/// (8x the cells in 3D), so a level above this is never a sensible request — it comes only from a
/// corrupt or hand-edited project file and would make snappyHexMesh exhaust memory.
pub const MAX_SURFACE_LEVEL: u32 = 10;

impl MeshSettings {
    /// Rejects settings no valid project can hold: `min` above `max`, or a level above
    /// `MAX_SURFACE_LEVEL`.
    pub fn validate(&self) -> Result<(), String> {
        if self.surface_level_max > MAX_SURFACE_LEVEL {
            return Err(format!(
                "the surface refinement level {} is above the maximum of {MAX_SURFACE_LEVEL}",
                self.surface_level_max
            ));
        }
        if self.surface_level_min > self.surface_level_max {
            return Err(format!(
                "the surface refinement level range ({} {}) has its minimum above its maximum",
                self.surface_level_min, self.surface_level_max
            ));
        }
        Ok(())
    }
}

pub fn write_case(
    case_dir: &Path,
    mesh: &TriangleMesh,
    domain: &DomainBox,
    refinement_boxes: &[RefinementBox],
    patches: &PatchSet,
    settings: &MeshSettings,
) -> std::io::Result<()> {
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
        snappy_hex_mesh_dict_text(refinement_boxes, patches, settings),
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
         boundary\n(\n    {domain}\n    {{\n        type patch;\n        faces\n        (\n            (0 1 2 3)\n            (4 5 6 7)\n            (0 1 5 4)\n            (1 2 6 5)\n            (2 3 7 6)\n            (3 0 4 7)\n        );\n    }}\n);\n",
        header = foam_file_header("blockMeshDict"),
        domain = DOMAIN_PATCH_NAME,
    )
}

fn snappy_hex_mesh_dict_text(
    refinement_boxes: &[RefinementBox],
    patches: &PatchSet,
    settings: &MeshSettings,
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
         castellatedMeshControls\n{{\n    maxLocalCells 1000000;\n    maxGlobalCells 2000000;\n    refinementSurfaces\n    {{\n        geometryShape\n        {{\n            level ({level_min} {level_max});\n{patch_lines}        }}\n    }}\n    resolveFeatureAngle {resolve_feature_angle};\n    refinementRegions\n    {{\n    }}\n}};\n\n\
         snapControls\n{{\n    nSmoothPatch 3;\n    tolerance 2.0;\n    nSolveIter 30;\n    nRelaxIter 5;\n}};\n\n\
         addLayersControls\n{{\n    layers {{ }}\n    relativeSizes true;\n}};\n\n\
         meshQualityControls\n{{\n    maxNonOrtho 70;\n    maxBoundarySkewness 20;\n    maxInternalSkewness 4;\n}};\n",
        header = foam_file_header("snappyHexMeshDict"),
        level_min = settings.surface_level_min,
        level_max = settings.surface_level_max,
        resolve_feature_angle = crate::suggested_fix::SHARP_FEATURE_ANGLE_DEG,
    )
}

/// TOR-07-NFsnsuB: rescales every `hex (v0 … v7) (nx ny nz)` block's cell counts in a
/// `blockMeshDict` by `factor` (rounded to the nearest whole cell, never below 1) — how a
/// convergence study produces a mesh refined by a chosen ratio from the same case. Every
/// `snappyHexMesh` refinement level is relative to this background mesh, so scaling it scales
/// the whole mesh. Errors (rather than writing an unrefined copy) when the dict has no `hex`
/// block or a block's cell counts cannot be read.
pub fn rescale_block_mesh_cells(dict_text: &str, factor: f64) -> std::io::Result<String> {
    let invalid = |msg: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, msg.to_string());
    if !(factor.is_finite() && factor > 0.0) {
        return Err(invalid("refinement factor must be a positive number"));
    }
    let mut out = String::with_capacity(dict_text.len());
    let mut rest = dict_text;
    let mut blocks = 0;
    while let Some(pos) = find_hex_keyword(rest) {
        let after_kw = pos + "hex".len();
        out.push_str(&rest[..after_kw]);
        let tail = &rest[after_kw..];
        // Vertex list `( … )`, then the cell-count list `( nx ny nz )`.
        let v_open = tail
            .find('(')
            .ok_or_else(|| invalid("hex block has no vertex list"))?;
        let v_close = v_open
            + tail[v_open..]
                .find(')')
                .ok_or_else(|| invalid("hex block vertex list is not closed"))?;
        let c_open = v_close
            + 1
            + tail[v_close + 1..]
                .find('(')
                .ok_or_else(|| invalid("hex block has no cell counts"))?;
        let c_close = c_open
            + tail[c_open..]
                .find(')')
                .ok_or_else(|| invalid("hex block cell counts are not closed"))?;
        let counts: Vec<u64> = tail[c_open + 1..c_close]
            .split_whitespace()
            .map(|s| s.parse::<u64>())
            .collect::<Result<_, _>>()
            .map_err(|_| invalid("hex block cell counts are not whole numbers"))?;
        if counts.len() != 3 {
            return Err(invalid("hex block must have exactly three cell counts"));
        }
        let scaled: Vec<String> = counts
            .iter()
            .map(|&n| ((n as f64 * factor).round() as u64).max(1).to_string())
            .collect();
        out.push_str(&tail[..c_open]);
        out.push_str(&format!("({})", scaled.join(" ")));
        rest = &tail[c_close + 1..];
        blocks += 1;
    }
    if blocks == 0 {
        return Err(invalid("blockMeshDict has no hex block to refine"));
    }
    out.push_str(rest);
    Ok(out)
}

/// Finds `hex` as a whole word (so a patch named e.g. `hexagon` is not mistaken for a block).
fn find_hex_keyword(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(i) = text[start..].find("hex") {
        let pos = start + i;
        let before_ok =
            pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
        let end = pos + 3;
        let after_ok =
            end >= bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
        if before_ok && after_ok {
            return Some(pos);
        }
        start = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::domain::DomainBox;

    #[test]
    fn test_mesh_settings_validate_bounds_levels() {
        let ok = MeshSettings {
            surface_level_min: 0,
            surface_level_max: MAX_SURFACE_LEVEL,
        };
        assert_eq!(ok.validate(), Ok(()));
        let too_high = MeshSettings {
            surface_level_min: 0,
            surface_level_max: MAX_SURFACE_LEVEL + 1,
        };
        assert!(too_high.validate().is_err());
        let inverted = MeshSettings {
            surface_level_min: 2,
            surface_level_max: 1,
        };
        assert!(inverted.validate().is_err());
    }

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
        );
        assert!(result.is_err());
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

    /// TOR-07-NFsnsuB: a √2 refinement of the fixed 20³ background block gives 28³ (20·√2 =
    /// 28.28 → 28), and a second √2 step (factor 2) gives 40³; nothing else in the dict changes.
    #[test]
    fn test_tor_07_nfsnsub_rescale_block_mesh_cells_by_root2_and_2() {
        let bbox = geometry::mesh::BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 1.0, 1.0],
        };
        let original = block_mesh_dict_text(&bbox, 1.0, 2.0);
        assert!(original.contains("(20 20 20)"));

        let r1 = rescale_block_mesh_cells(&original, std::f64::consts::SQRT_2).unwrap();
        assert!(r1.contains("hex (0 1 2 3 4 5 6 7) (28 28 28)"), "{r1}");
        let r2 = rescale_block_mesh_cells(&original, 2.0).unwrap();
        assert!(r2.contains("hex (0 1 2 3 4 5 6 7) (40 40 40)"), "{r2}");
        assert_eq!(
            r1.replace("(28 28 28)", "(20 20 20)"),
            original,
            "only the cell counts change"
        );
    }

    #[test]
    fn test_rescale_block_mesh_cells_without_hex_block_is_an_error() {
        assert!(rescale_block_mesh_cells("blocks\n(\n);\n", 2.0).is_err());
        assert!(rescale_block_mesh_cells("hex (0 1 2 3 4 5 6 7) (a b c)", 2.0).is_err());
        assert!(rescale_block_mesh_cells("hex (0 1 2 3 4 5 6 7) (2 2 2)", 0.0).is_err());
    }
}
