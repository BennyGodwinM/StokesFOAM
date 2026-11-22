//! Epic 5VCJdAl review: live residual monitoring and convergence auto-detection against the
//! real solvers of both versions (WSL2 "Ubuntu" with OpenFOAM v2406 and OpenFOAM 11 —
//! docs/implementation-plan.md §7.1 nightly validation). Each version's own steady pitzDaily
//! tutorial is meshed and solved through the real `Wsl2Bridge` and `RunSession`, the code S-04
//! drives. Run with `cargo test -p run-control --test real_solvers -- --ignored`.

use run_control::session::{RunEvent, RunSession, RunStatus};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use wsl2_bridge::{Backend, OpenFoamInstallation, OpenFoamVersion, Wsl2Bridge};

/// A fresh Windows folder for one case.
fn case_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "stokesfoam-real-solvers-{label}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Copies `tutorial` (inside WSL2) to `dir` and meshes it with blockMesh, all through the bridge.
fn prepare(installation: &OpenFoamInstallation, tutorial: &str, dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    let case = wsl2_bridge::windows_to_wsl_path(dir).unwrap();
    for (program, args) in [
        (
            "foamCloneCase",
            vec![tutorial.to_string(), format!("{case}/case")],
        ),
        (
            "blockMesh",
            vec!["-case".to_string(), format!("{case}/case")],
        ),
    ] {
        let mut bridge = Wsl2Bridge::for_installation(installation);
        bridge
            .start(&installation.distribution, program, &args)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(300);
        let code = loop {
            let _ = bridge.poll_output();
            if let Some(code) = bridge.try_wait() {
                break code.unwrap();
            }
            assert!(Instant::now() < deadline, "{program} timed out");
            std::thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(code, 0, "{program} failed");
    }
}

/// TOR-04-alxx3vv / TOR-04-TOXhzlQ on OpenFOAM v2406 and OpenFOAM 11 — each version's steady
/// pitzDaily: a residual sample (Ux, p, …) arrives for every iteration — OpenFOAM 11's
/// `Time = 1s` lines included — and the run is detected Converged when the solver's own
/// residualControl stops it, before its endTime of 2000.
#[test]
#[ignore = "needs WSL2 'Ubuntu' with OpenFOAM v2406 and OpenFOAM 11 (nightly validation)"]
fn test_tor_04_alxx3vv_toxhzlq_real_live_residuals_and_convergence_on_both_versions() {
    for (installation, tutorial) in [
        (
            OpenFoamInstallation::new(
                "Ubuntu",
                "/usr/lib/openfoam/openfoam2406",
                OpenFoamVersion::V2406,
            ),
            "/usr/lib/openfoam/openfoam2406/tutorials/incompressible/simpleFoam/pitzDaily",
        ),
        (
            OpenFoamInstallation::new("Ubuntu", "/opt/openfoam11", OpenFoamVersion::V11),
            "/opt/openfoam11/tutorials/incompressibleFluid/pitzDailySteady",
        ),
    ] {
        let label = installation.version.label();
        let dir = case_dir(label);
        prepare(&installation, tutorial, &dir);
        let case = dir.join("case");
        let mut session = RunSession::start(
            &installation,
            &case,
            Box::new(Wsl2Bridge::for_installation(&installation)),
            1,
        )
        .expect("the solver starts");
        let deadline = Instant::now() + Duration::from_secs(1200);
        let mut progress_events = 0;
        while session.status == RunStatus::Running {
            match session.poll() {
                RunEvent::Progress => progress_events += 1,
                RunEvent::Failed(f) => panic!("{label}: {f}\n{}", session.log_text()),
                _ => {}
            }
            assert!(Instant::now() < deadline, "{label}: solve timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
        let samples = session.samples();
        let last = samples.last().expect("samples recorded").iteration;
        assert_eq!(
            samples.len() as u32,
            last,
            "{label}: one sample per iteration"
        );
        assert!(
            samples[0].fields.contains_key("Ux"),
            "{label}: {:?}",
            samples[0]
        );
        assert!(
            samples[0].fields.contains_key("p"),
            "{label}: {:?}",
            samples[0]
        );
        assert!(progress_events > 1, "{label}: samples arrived while it ran");
        assert_eq!(
            session.status,
            RunStatus::Converged,
            "{label}: detected converged (last sample {:?})",
            samples.last()
        );
        assert!(
            last < 2000,
            "{label}: stopped by its residualControl at {last}"
        );
        eprintln!(
            "{label}: {} samples, converged at iteration {last}",
            samples.len()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
