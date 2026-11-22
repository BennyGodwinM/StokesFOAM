//! TOR-04-3mOGcaL against the real solvers (WSL2 "Ubuntu" with OpenFOAM v2406 at
//! /usr/lib/openfoam/openfoam2406 and OpenFOAM 11 at /opt/openfoam11 —
//! docs/implementation-plan.md §7.1 nightly validation). Run with
//! `cargo test -p app --test real_headless_pitzdaily -- --ignored --nocapture`.
//!
//! Debug builds only: the test points the run at its own empty app state with `--app-state`,
//! a debug-only flag (a release build has no test switches). In a release build this file
//! compiles to nothing, so `cargo test --release -- --ignored` skips it rather than failing.
#![cfg(debug_assertions)]

use std::path::{Path, PathBuf};
use wsl2_bridge::{OpenFoamInstallation, OpenFoamVersion};

/// Runs `script` in Ubuntu with `args` as positional parameters (never interpolated).
fn wsl_script(script: &str, args: &[&str]) -> std::process::Output {
    let mut cmd = std::process::Command::new("wsl.exe");
    cmd.args(["-d", "Ubuntu", "--exec", "bash", "-c", script, "sf-test"]);
    cmd.args(args);
    cmd.output().expect("wsl.exe runs")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// (latest time name, p, U flattened) of a case.
fn latest_p_u(case: &Path) -> (String, Vec<f64>, Vec<f64>) {
    let time = post_processing::field_reader::find_latest_time_dir(case).expect("a time dir");
    let cells = std::fs::read_to_string(case.join("constant/polyMesh/owner"))
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.split("nCells:").nth(1))
                .and_then(|r| r.split_whitespace().next())
                .and_then(|n| n.trim_matches('"').parse::<usize>().ok())
        })
        .expect("cell count in the owner header");
    let fields = post_processing::field_reader::read_result_fields(&time).expect("fields");
    let p = fields.scalar_values("p", cells).expect("p");
    let u = fields
        .vector_values("U", cells)
        .expect("U")
        .into_iter()
        .flatten()
        .collect();
    (
        time.file_name().unwrap().to_string_lossy().into_owned(),
        p,
        u,
    )
}

fn relative_l2(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    let diff: f64 = a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum();
    let norm: f64 = b.iter().map(|y| y * y).sum();
    (diff / norm).sqrt()
}

/// TOR-04-3mOGcaL — Given a base case "pitzDaily" holding that version's own pitzDaily tutorial
/// ("incompressible/simpleFoam/pitzDaily" for OpenFOAM v2406, "incompressibleFluid/pitzDailySteady"
/// for OpenFOAM 11) meshed by hand with that version's own blockMesh (the run meshes nothing),
/// And a sweep script "sweep.toml" with exactly one combination row that sets no parameter, When the Tool is Run with 'run-script sweep.toml --headless --openfoam
/// Ubuntu:v2406' on the v2406 tutorial and again with '--openfoam Ubuntu:11' on the 11
/// tutorial, Then each run exits 0 and prints "case-0001: completed", each case's solver log ends
/// with "End", And each run's p and U differ from the same tutorial run by hand with that
/// version's own solver at the same iteration by at most 1e-6 relative L2.
#[test]
#[ignore = "needs WSL2 'Ubuntu' with OpenFOAM v2406 and OpenFOAM 11 (nightly validation)"]
fn test_tor_04_3mogcal_real_headless_pitzdaily_on_both_versions() {
    let root = std::env::temp_dir().join(format!(
        "stokesfoam-real-headless-pitzdaily-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    for (installation, tutorial, block_mesh_dict) in [
        (
            OpenFoamInstallation::new(
                "Ubuntu",
                "/usr/lib/openfoam/openfoam2406",
                OpenFoamVersion::V2406,
            ),
            "incompressible/simpleFoam/pitzDaily",
            "",
        ),
        (
            OpenFoamInstallation::new("Ubuntu", "/opt/openfoam11", OpenFoamVersion::V11),
            "incompressibleFluid/pitzDailySteady",
            // OpenFOAM 11's own Allrun meshes it from the shared resources dictionary.
            "resources/blockMesh/pitzDaily",
        ),
    ] {
        let label = installation.version.label();
        let dir = root.join(label);
        let base = dir.join("pitzDaily");
        std::fs::create_dir_all(&dir).unwrap();
        // The tutorial, meshed with its own blockMesh step (as its Allrun does).
        let base_wsl = wsl2_bridge::windows_to_wsl_path(&base).unwrap();
        let bashrc = installation.bashrc();
        let setup = wsl_script(
            r#"env_file="$1"; tut="$2"; case="$3"; dict="$4"; set --; . "$env_file" >/dev/null 2>&1 && cp -r "$FOAM_TUTORIALS/$tut" "$case" && if [ -n "$dict" ]; then blockMesh -case "$case" -dict "$FOAM_TUTORIALS/$dict"; else blockMesh -case "$case"; fi > "$case/log.blockMesh" 2>&1"#,
            &[&bashrc, tutorial, &base_wsl, block_mesh_dict],
        );
        assert!(setup.status.success(), "{label}: {setup:?}");

        // The same tutorial, run by hand with this version's own solver.
        let hand = dir.join("hand");
        copy_dir(&base, &hand);
        let hand_wsl = wsl2_bridge::windows_to_wsl_path(&hand).unwrap();
        let solver = installation.version.solver_command();
        let mut argv = vec![bashrc.clone(), solver.program.to_string()];
        argv.extend(solver.args.iter().cloned());
        argv.extend(["-case".to_string(), hand_wsl]);
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        let by_hand = wsl_script(
            r#"env_file="$1"; shift; argv=("$@"); set --; . "$env_file" >/dev/null 2>&1; "${argv[@]}" > "${argv[-1]}/log.hand" 2>&1"#,
            &argv,
        );
        assert!(by_hand.status.success(), "{label}: hand run {by_hand:?}");

        // `run-script sweep.toml --headless --openfoam Ubuntu:<version>`.
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let sweep = dir.join("sweep.toml");
        std::fs::write(
            &sweep,
            // Pinned: exactly one combination row that sets no parameter — the variant is the
            // tutorial unchanged.
            "project = \"project/PitzDaily.stokesfoam.json\"\nbase_case = \"pitzDaily\"\n\
             concurrency = 1\n\n[[combinations]]\n",
        )
        .unwrap();
        // No saved choice: the installation is the one `--openfoam` names.
        let state = dir.join("app-state.json");
        std::fs::write(&state, "{}").unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_stokesfoam"))
            .current_dir(&dir)
            .args(["run-script", "sweep.toml", "--headless", "--openfoam"])
            .arg(format!("Ubuntu:{label}"))
            .arg("--app-state")
            .arg(&state)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{label}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(stdout.trim(), "case-0001: completed", "{label}: stdout");
        let variant: PathBuf = dir.join("sweep-variants/case-0001");
        let history = std::fs::read_to_string(dir.join("project/PitzDaily.runs.json"))
            .expect("run history written");
        assert!(!history.contains("\"Failed\""), "{label}: {history}");
        let log = std::fs::read_to_string(variant.join("run.log")).expect("solver log");
        assert_eq!(
            log.lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(str::trim),
            Some("End"),
            "{label}: the solver log ends with End"
        );
        assert!(log.contains(solver.program), "{label}");

        let (app_time, app_p, app_u) = latest_p_u(&variant);
        let (hand_time, hand_p, hand_u) = latest_p_u(&hand);
        assert_eq!(app_time, hand_time, "{label}: the same iteration");
        let (p_err, u_err) = (relative_l2(&app_p, &hand_p), relative_l2(&app_u, &hand_u));
        eprintln!(
            "{label}: {tutorial}, {} cells, iteration {app_time}, relL2(p) {p_err:e}, relL2(U) \
             {u_err:e}",
            app_p.len()
        );
        assert!(p_err <= 1e-6, "{label}: p {p_err:e}");
        assert!(u_err <= 1e-6, "{label}: U {u_err:e}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
