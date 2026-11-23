//! Real-solver validation for issue #81: the Mesh Check gate passes or fails a mesh on what
//! OpenFOAM itself treats as a mesh error. A good snappyHexMesh mesh passes, even though
//! `checkMesh -allGeometry` flags its refinement-transition cells as concave. A bad mesh still
//! fails. Everything is run on real OpenFOAM v2406 and OpenFOAM 11 in WSL2 `Ubuntu`, with
//! StokesFOAM's own runner (`runner::run_mesh_sequence`, on 4 cores at most) and parser.
//! Nothing is mocked.
//!
//! The good meshes are cross-checked against plain `checkMesh` (no `-allGeometry`), which must
//! say `Mesh OK.`. These tests need WSL2 with both OpenFOAM installs, so they are `#[ignore]`d:
//!
//! ```text
//! cargo test -p meshing --test real_mesh_gate -- --ignored --test-threads=1 --nocapture
//! ```

use geometry::domain::DomainBox;
use geometry::mesh::TriangleMesh;
use geometry::patch::{Patch, PatchSet};
use meshing::case_writer::{write_case, LengthUnit, MeshSettings, PatchLevels};
use meshing::quality_parser::{parse_checkmesh_output, OTHER_CHECKMESH_FAILURES};
use meshing::runner::{run_mesh_sequence, MeshRunOutcome, POLL_INTERVAL};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use wsl2_bridge::{Backend, OpenFoamInstallation, OpenFoamVersion, Wsl2Bridge};

const DISTRIBUTION: &str = "Ubuntu";
/// Several sessions share the validation machine: 4 cores at most.
const CORES: u32 = 4;

/// The two reference installations, each with the short name its scratch folders use and the
/// version's own motorBike tutorial folder.
fn installations() -> [(&'static str, OpenFoamInstallation, &'static str); 2] {
    [
        (
            "v2406",
            OpenFoamInstallation::new(
                DISTRIBUTION,
                "/usr/lib/openfoam/openfoam2406",
                OpenFoamVersion::V2406,
            ),
            "incompressible/simpleFoam/motorBike",
        ),
        (
            "of11",
            OpenFoamInstallation::new(DISTRIBUTION, "/opt/openfoam11", OpenFoamVersion::V11),
            "incompressibleFluid/motorBike/motorBike",
        ),
    ]
}

fn scratch(version: &str, test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/real-solver")
        .join(version)
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn wsl_path(dir: &Path) -> String {
    wsl2_bridge::windows_to_wsl_path(dir).expect("case dir is on a Windows drive")
}

/// Runs one OpenFOAM program to completion; returns its exit code and output.
fn run(bridge: &mut Wsl2Bridge, program: &str, args: &[&str]) -> (i32, String) {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    bridge
        .start(DISTRIBUTION, program, &args)
        .unwrap_or_else(|e| panic!("{program} could not start: {e:?}"));
    let mut log = String::new();
    loop {
        for line in bridge.poll_output() {
            log.push_str(&line);
            log.push('\n');
        }
        if let Some(code) = bridge.try_wait() {
            for line in bridge.poll_output() {
                log.push_str(&line);
                log.push('\n');
            }
            return (code.unwrap_or(-1), log);
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Runs a fixed bash script in the distribution with the installation's environment loaded.
/// `args` reach it as `$2…` (`$1` is the environment file), never spliced into the script.
fn wsl_script(installation: &OpenFoamInstallation, script: &str, args: &[&str]) {
    let full = format!(r#"env_file="$1"; shift; . "$env_file"; {script}"#);
    let out = std::process::Command::new("wsl.exe")
        .args(["-d", DISTRIBUTION, "-e", "bash", "-c", &full, "bash"])
        .arg(installation.bashrc())
        .args(args)
        .output()
        .expect("wsl.exe");
    assert!(out.status.success(), "{script}: {out:?}");
}

/// What every good mesh must show: the runner's mesh passes the gate with no "Other checkMesh
/// checks" row, and plain `checkMesh` (OpenFOAM's own judgment, without `-allGeometry`) says
/// `Mesh OK.` for the same mesh. Returns the advisory `***` lines the `-allGeometry` run
/// printed.
fn assert_good_mesh_passes(
    version: &str,
    what: &str,
    installation: &OpenFoamInstallation,
    dir: &Path,
    outcome: &MeshRunOutcome,
) -> Vec<String> {
    std::fs::write(dir.join("stokesfoam-mesh.log"), &outcome.log_text).unwrap();
    assert_eq!(
        outcome.stage_failed, None,
        "{version} {what}: {:?}\n{}",
        outcome.failure_cause, outcome.log_text
    );
    assert!(
        outcome.passes_quality_gate(),
        "{version} {what}: the gate failed a good mesh: {:#?}",
        outcome.checks
    );
    assert!(!outcome
        .checks
        .iter()
        .any(|c| c.name == OTHER_CHECKMESH_FAILURES));
    // The four -allGeometry advisories stay visible as non-gating rows, concave cells past
    // its threshold (issue #81 review).
    let advisory: Vec<&str> = outcome
        .checks
        .iter()
        .filter(|c| c.advisory.is_some())
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(
        advisory,
        [
            "Face tets",
            "Cell determinant",
            "Concave cells",
            "Interpolation weight"
        ],
        "{version} {what}"
    );
    let concave = outcome
        .checks
        .iter()
        .find(|c| c.name == "Concave cells")
        .unwrap();
    assert_eq!(
        concave.advisory,
        Some(true),
        "{version} {what}: {concave:?}"
    );
    let mut bridge = Wsl2Bridge::for_installation(installation);
    let (code, plain) = run(&mut bridge, "checkMesh", &["-case", &wsl_path(dir)]);
    std::fs::write(dir.join("log.checkMesh.plain"), &plain).unwrap();
    assert_eq!(code, 0, "{version} {what}: plain checkMesh:\n{plain}");
    assert!(
        plain.contains("Mesh OK."),
        "{version} {what}: plain checkMesh does not say Mesh OK:\n{plain}"
    );
    let check_mesh = &outcome.log_text[outcome.log_text.rfind("=== checkMesh ===").unwrap()..];
    check_mesh
        .lines()
        .filter(|l| l.trim_start().starts_with("***"))
        .map(|l| l.trim().to_string())
        .collect()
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

/// Issue #81's failing case: the wing box reference case
/// (`docs/requirements/fixtures/wing-box.md`) through the full app pipeline (base 250 mm, `wing`
/// at 5/5, snap and the motorBike layer defaults, `checkMesh -allGeometry`) on 4 cores. Before
/// the fix the gate failed it on concave cells (and on v2406 also on small-determinant cells).
/// Now it passes, and plain checkMesh agrees the mesh is OK.
#[test]
#[ignore = "needs WSL2 with OpenFOAM v2406 and OpenFOAM 11"]
fn real_issue_81_wing_box_snappy_mesh_passes_the_gate_on_both_versions() {
    for (version, installation, _) in installations() {
        let dir = scratch(version, "gate-wing");
        let (mesh, patches, domain) = wing_box();
        let settings = MeshSettings {
            base_cell_size: Some(250.0),
            surface_levels: vec![PatchLevels {
                patch: "wing".to_string(),
                min: 5,
                max: 5,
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
        let mut bridge = Wsl2Bridge::for_installation(&installation);
        let outcome = run_mesh_sequence(
            &mut bridge,
            &installation,
            &dir,
            CORES,
            &AtomicBool::new(false),
        );
        let advisory = assert_good_mesh_passes(version, "wing box", &installation, &dir, &outcome);
        assert!(
            advisory.iter().any(|l| l.contains("Concave cells")),
            "{version}: expected -allGeometry's concave-cells advisory: {advisory:?}"
        );
        println!("{version} wing box: gate passed; -allGeometry advisories {advisory:?}");
    }
}

/// The motorBike reference case (implementation plan §7.1): each version's own tutorial
/// geometry and dicts, meshed by StokesFOAM's runner on 4 cores. The gate's verdict equals
/// plain checkMesh's verdict on the same mesh, and the `-allGeometry` advisories never decide
/// it: there is no "Other checkMesh checks" row, and every failed row is a named check that
/// plain checkMesh also flagged with `***`. (Seen on v2406: the tutorial mesh has 17 faces with
/// skewness up to 7.9, so plain checkMesh and the gate both fail it on Skewness alone.)
#[test]
#[ignore = "needs WSL2 with OpenFOAM v2406 and OpenFOAM 11"]
fn real_issue_81_motorbike_gate_agrees_with_plain_checkmesh_on_both_versions() {
    for (version, installation, tutorial) in installations() {
        let dir = scratch(version, "gate-motorbike");
        let case = wsl_path(&dir);
        // The tutorial's own setup steps before meshing: copy the case and the motorBike
        // surface, and (v2406) extract its feature edges, as the tutorial's Allrun does.
        wsl_script(
            &installation,
            r#"cp -r "$FOAM_TUTORIALS/$1/." "$2/" && \
               if [ -d "$2/constant/geometry" ]; then \
                 cp "$FOAM_TUTORIALS/resources/geometry/motorBike.obj.gz" "$2/constant/geometry/"; \
               else \
                 mkdir -p "$2/constant/triSurface" && \
                 cp "$FOAM_TUTORIALS/resources/geometry/motorBike.obj.gz" "$2/constant/triSurface/" && \
                 surfaceFeatureExtract -case "$2" > "$2/log.surfaceFeatureExtract" 2>&1; \
               fi"#,
            &[tutorial, &case],
        );
        let mut bridge = Wsl2Bridge::for_installation(&installation);
        let outcome = run_mesh_sequence(
            &mut bridge,
            &installation,
            &dir,
            CORES,
            &AtomicBool::new(false),
        );
        std::fs::write(dir.join("stokesfoam-mesh.log"), &outcome.log_text).unwrap();
        assert_eq!(
            outcome.stage_failed, None,
            "{version} motorBike: {:?}\n{}",
            outcome.failure_cause, outcome.log_text
        );
        let mut bridge = Wsl2Bridge::for_installation(&installation);
        let (code, plain) = run(&mut bridge, "checkMesh", &["-case", &case]);
        std::fs::write(dir.join("log.checkMesh.plain"), &plain).unwrap();
        assert_eq!(code, 0, "{version} motorBike: plain checkMesh:\n{plain}");
        let plain_ok = plain.contains("Mesh OK.");
        assert_eq!(
            outcome.passes_quality_gate(),
            plain_ok,
            "{version} motorBike: the gate disagrees with plain checkMesh:\n{:#?}\n{plain}",
            outcome.checks
        );
        assert!(!outcome
            .checks
            .iter()
            .any(|c| c.name == OTHER_CHECKMESH_FAILURES));
        let failed: Vec<&str> = outcome
            .checks
            .iter()
            .filter(|c| !c.passed)
            .map(|c| c.name.as_str())
            .collect();
        for name in &failed {
            let plain_marker = match *name {
                "Skewness" => "***Max skewness",
                "Aspect ratio" => "***High aspect ratio",
                "Min volume" => "***Zero or negative cell volume",
                // Non-orthogonality fails this gate above 70 degrees, where checkMesh only
                // warns (`*Number of severely non-orthogonal`).
                "Non-orthogonality" => "severely non-orthogonal",
                other => panic!("{version} motorBike: unexpected failed row {other}"),
            };
            assert!(
                plain.contains(plain_marker),
                "{version} motorBike: {name} failed but plain checkMesh has no `{plain_marker}`"
            );
        }
        let check_mesh = &outcome.log_text[outcome.log_text.rfind("=== checkMesh ===").unwrap()..];
        let advisory: Vec<&str> = check_mesh
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("***"))
            .collect();
        let cells = outcome
            .log_text
            .rsplit("=== checkMesh ===")
            .next()
            .and_then(|t| t.lines().find(|l| l.trim_start().starts_with("cells:")))
            .unwrap_or("?")
            .trim()
            .to_string();
        println!(
            "{version} motorBike ({cells}): gate {}, plain checkMesh {}; failed rows {failed:?}; \
             -allGeometry *** lines {advisory:?}",
            if outcome.passes_quality_gate() {
                "passes"
            } else {
                "fails"
            },
            if plain_ok { "Mesh OK" } else { "fails" },
        );
    }
}

/// A bad mesh still fails: a blockMesh hex block sheared 80 degrees (non-orthogonality about
/// 80 degrees between its cells, above the 70-degree limit), checked by real `checkMesh
/// -allGeometry` and read by StokesFOAM's parser, fails the Non-orthogonality row.
#[test]
#[ignore = "needs WSL2 with OpenFOAM v2406 and OpenFOAM 11"]
fn real_issue_81_a_bad_mesh_still_fails_the_gate_on_both_versions() {
    let header = |class: &str, object: &str| {
        format!(
            "FoamFile\n{{\n    format      ascii;\n    class       {class};\n    object      {object};\n}}\n"
        )
    };
    for (version, installation, _) in installations() {
        let dir = scratch(version, "gate-bad");
        std::fs::create_dir_all(dir.join("system")).unwrap();
        // checkMesh reads fvSchemes and fvSolution; empty dictionaries are enough for it.
        std::fs::write(
            dir.join("system/fvSchemes"),
            header("dictionary", "fvSchemes")
                + "ddtSchemes {}\ngradSchemes {}\ndivSchemes {}\nlaplacianSchemes {}\n\
                   interpolationSchemes {}\nsnGradSchemes {}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("system/fvSolution"),
            header("dictionary", "fvSolution"),
        )
        .unwrap();
        std::fs::write(
            dir.join("system/controlDict"),
            header("dictionary", "controlDict")
                + "application blockMesh;\nstartFrom startTime;\nstartTime 0;\nstopAt endTime;\n\
                   endTime 1;\ndeltaT 1;\nwriteControl timeStep;\nwriteInterval 1;\n",
        )
        .unwrap();
        // x shifts by 6 per unit of y: an 80.5-degree shear.
        std::fs::write(
            dir.join("system/blockMeshDict"),
            header("dictionary", "blockMeshDict")
                + "convertToMeters 1;\nvertices\n(\n    (0 0 0) (1 0 0) (7 1 0) (6 1 0)\n    \
                   (0 0 1) (1 0 1) (7 1 1) (6 1 1)\n);\nblocks\n(\n    hex (0 1 2 3 4 5 6 7) \
                   (4 4 1) simpleGrading (1 1 1)\n);\nboundary\n(\n    walls\n    {\n        \
                   type wall;\n        faces\n        (\n            (0 4 7 3) (1 2 6 5) \
                   (0 1 5 4) (3 7 6 2) (0 3 2 1) (4 5 6 7)\n        );\n    }\n);\n",
        )
        .unwrap();
        let case = wsl_path(&dir);
        let mut bridge = Wsl2Bridge::for_installation(&installation);
        let (code, log) = run(&mut bridge, "blockMesh", &["-case", &case]);
        assert_eq!(code, 0, "{version}: blockMesh:\n{log}");
        let (_, log) = run(&mut bridge, "checkMesh", &["-allGeometry", "-case", &case]);
        std::fs::write(dir.join("log.checkMesh"), &log).unwrap();
        let checks = parse_checkmesh_output(&log).unwrap_or_else(|e| panic!("{e}\n{log}"));
        let non_ortho = checks
            .iter()
            .find(|c| c.name == "Non-orthogonality")
            .expect("Non-orthogonality row");
        assert!(
            !non_ortho.passed,
            "{version}: sheared mesh passed non-orthogonality: {checks:?}"
        );
        assert!(checks.iter().any(|c| !c.passed));
        // Its zero cell determinant shows as an advisory past its threshold, without deciding
        // the verdict (the named rows do).
        let det = checks
            .iter()
            .find(|c| c.name == "Cell determinant")
            .expect("Cell determinant row");
        assert_eq!(det.advisory, Some(true), "{version}: {det:?}");
        println!(
            "{version} sheared block: gate fails, non-orthogonality {} (limit {})",
            non_ortho.value_text, non_ortho.limit
        );
    }
}
