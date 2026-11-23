//! PR #86 review: headless meshing (`cli::headless_mesh`, the shared mesher plus the Mesh
//! Workspace's quality gate) on the wing box reference case
//! (`docs/requirements/fixtures/wing-box.md`), on real OpenFOAM v2406 and OpenFOAM 11 in WSL2
//! `Ubuntu`. The case is written by `case_writer::write_case`; nothing is mocked. Run with:
//!
//! ```text
//! cargo test -p app --test real_headless_mesh -- --ignored --test-threads=1 --nocapture
//! ```
//!
//! Scratch cases go under `target/real-solver/<version>/headless-*/`.

use geometry::domain::DomainBox;
use geometry::mesh::TriangleMesh;
use geometry::patch::{Patch, PatchSet};
use meshing::case_writer::{write_case, LengthUnit, MeshSettings, PatchLevels, SI_LENGTHS_MARKER};
use meshing::patch_faces::{read_boundary, zero_faces_problem};
use std::path::{Path, PathBuf};
use wsl2_bridge::{OpenFoamInstallation, OpenFoamVersion, Wsl2Bridge};

fn installations() -> [(&'static str, OpenFoamInstallation); 2] {
    [
        (
            "v2406",
            OpenFoamInstallation::new(
                "Ubuntu",
                "/usr/lib/openfoam/openfoam2406",
                OpenFoamVersion::V2406,
            ),
        ),
        (
            "of11",
            OpenFoamInstallation::new("Ubuntu", "/opt/openfoam11", OpenFoamVersion::V11),
        ),
    ]
}

fn wing_box() -> (TriangleMesh, PatchSet, DomainBox) {
    let (x, y, z) = (1000.0f32, 100.0f32, 200.0f32);
    let mesh = TriangleMesh {
        vertices: vec![
            [0.0, 0.0, 0.0],
            [x, 0.0, 0.0],
            [x, y, 0.0],
            [0.0, y, 0.0],
            [0.0, 0.0, z],
            [x, 0.0, z],
            [x, y, z],
            [0.0, y, z],
        ],
        triangles: vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ],
    };
    let patches = PatchSet {
        patches: vec![Patch {
            name: "wing".to_string(),
            face_indices: (0..12).collect(),
        }],
    };
    let domain = DomainBox {
        upstream_chords: 10.0,
        downstream_chords: 20.0,
    };
    (mesh, patches, domain)
}

fn write_wing_case(version: &str, test: &str, base: f64, level: u32) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/real-solver")
        .join(version)
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let (mesh, patches, domain) = wing_box();
    let settings = MeshSettings {
        base_cell_size: Some(base),
        surface_levels: vec![PatchLevels {
            patch: "wing".to_string(),
            min: level,
            max: level,
            derived: false,
        }],
        ..MeshSettings::default()
    };
    write_case(
        &dir,
        &mesh,
        LengthUnit::Millimetre,
        &domain,
        &[],
        &patches,
        [-5000.0, 50.0, 100.0],
        &settings,
    )
    .expect("write_case");
    dir
}

/// A resolved wing: meshing completes, `wing` has faces, and any gate failure is not Named
/// patches. (`-allGeometry` concave cells may still fail the gate on these meshes: issue #81.)
#[test]
#[ignore = "needs WSL2 Ubuntu with OpenFOAM v2406 and 11"]
fn real_headless_mesh_resolved_wing_passes_named_patches() {
    for (version, installation) in installations() {
        let dir = write_wing_case(version, "headless-resolved", 250.0, 5);
        let mut bridge = Wsl2Bridge::for_installation(&installation);
        let result = app::cli::headless_mesh(&dir, &installation, &mut bridge);
        eprintln!("{version}: {result:?}");
        if let Err(why) = &result {
            assert!(!why.contains("Named patches"), "{version}: {why}");
            assert!(
                !why.contains("named patches could not be read"),
                "{version}: {why}"
            );
            assert!(
                why.starts_with("the mesh failed the quality check"),
                "{version}: {why}"
            );
        }
        let wing = read_boundary(&dir)
            .unwrap()
            .into_iter()
            .find(|p| p.name == "wing")
            .unwrap_or_else(|| panic!("{version}: no wing patch"));
        assert!(wing.n_faces > 0, "{version}");
        eprintln!("{version}: wing {} faces", wing.n_faces);
    }
}

/// Issue #55's failure mode headless: base 20000 mm, levels 0 — the wing is lost, and the case
/// fails with the Named patches problem.
#[test]
#[ignore = "needs WSL2 Ubuntu with OpenFOAM v2406 and 11"]
fn real_headless_mesh_unresolved_wing_fails_named_patches() {
    for (version, installation) in installations() {
        let dir = write_wing_case(version, "headless-unresolved", 20000.0, 0);
        let mut bridge = Wsl2Bridge::for_installation(&installation);
        let why = app::cli::headless_mesh(&dir, &installation, &mut bridge).unwrap_err();
        eprintln!("{version}: {why}");
        assert!(
            why.starts_with("the mesh failed the quality check 'Named patches' (see mesh.log): "),
            "{version}: {why}"
        );
        assert!(
            why.contains(&zero_faces_problem("wing")),
            "{version}: {why}"
        );
    }
}

/// The review's case: a snappy case the app did not write (no SI marker) has no S-01 named
/// patches, so it is never failed with "named patches could not be read".
#[test]
#[ignore = "needs WSL2 Ubuntu with OpenFOAM v2406 and 11"]
fn real_headless_mesh_case_not_written_by_the_app_skips_named_patches() {
    for (version, installation) in installations() {
        let dir = write_wing_case(version, "headless-foreign", 20000.0, 0);
        let dict = dir.join("system/blockMeshDict");
        let text = std::fs::read_to_string(&dict).unwrap();
        assert!(text.contains(SI_LENGTHS_MARKER));
        std::fs::write(&dict, text.replace(SI_LENGTHS_MARKER, "// a prepared case")).unwrap();
        let mut bridge = Wsl2Bridge::for_installation(&installation);
        let result = app::cli::headless_mesh(&dir, &installation, &mut bridge);
        eprintln!("{version}: {result:?}");
        if let Err(why) = &result {
            assert!(!why.contains("Named patches"), "{version}: {why}");
            assert!(
                !why.contains("named patches could not be read"),
                "{version}: {why}"
            );
        }
    }
}
