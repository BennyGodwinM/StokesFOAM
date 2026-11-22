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

/// Removes the `residualControl { … }` block from `system/fvSolution`, so the solver never
/// stops itself on its residuals.
fn remove_residual_control(case: &std::path::Path) {
    let path = case.join("system/fvSolution");
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text
        .find("residualControl")
        .expect("the tutorial has residualControl");
    let open = start + text[start..].find('{').unwrap();
    let mut depth = 0;
    let mut end = open;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = open + i + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    let text = format!("{}{}", &text[..start], &text[end..]);
    assert!(!text.contains("residualControl"));
    std::fs::write(&path, text).unwrap();
}

/// TOR-04-vLvHbD1 on OpenFOAM v2406 and OpenFOAM 11 — the app's own convergence stop, with no
/// `residualControl` in the case (the solver would otherwise run to its endTime of 100000): the
/// live forceCoeffs output (the app's own `forceCoeffs1` function object on `lowerWall` —
/// `coefficient.dat` on v2406, `forceCoeffs.dat` on 11) is tailed, the monitored Cd criterion
/// is met, and the app stops the solver itself long before endTime — ending Converged, with
/// `stopAt` restored and the case resumable. The app asks for a final write (`stopAt writeNow`)
/// first, but on real WSL2 today neither version acts on that edit to `controlDict` on
/// `/mnt/c` (issue #89), so the stop comes from the app's FINAL_WRITE_TIMEOUT fallback, which
/// stops the process. The test records which path stopped each run and does not require a
/// clean final write until #89 is fixed.
#[test]
#[ignore = "needs WSL2 'Ubuntu' with OpenFOAM v2406 and OpenFOAM 11 (nightly validation)"]
fn test_tor_04_vlvhbd1_real_app_stops_the_solver_on_its_own_criterion_on_both_versions() {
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
        let dir = case_dir(&format!("stop-{label}"));
        prepare(&installation, tutorial, &dir);
        let case = dir.join("case");
        remove_residual_control(&case);
        // A far-off endTime: OpenFOAM acts on a modified controlDict only after its
        // file-modification skew (about 10 s), and pitzDaily reaches 2000 iterations in well
        // under a minute, so only a long run shows the app's stop really stopping it.
        let control = std::fs::read_to_string(case.join("system/controlDict")).unwrap();
        let control = run_control::sweep::set_top_level_entry(&control, "endTime", "100000")
            .expect("endTime set");
        std::fs::write(case.join("system/controlDict"), control).unwrap();
        case_writer::dict_writer::append_force_coeffs_function_object(
            &case,
            &case_writer::dict_writer::ForceCoeffsConfig {
                patches: vec!["lowerWall".to_string()],
                lift_dir: [0.0, 1.0, 0.0],
                drag_dir: [1.0, 0.0, 0.0],
                pitch_axis: [0.0, 0.0, 1.0],
                mag_u_inf: 10.0,
                rho_inf: 1.0,
                l_ref: 0.1,
                a_ref: 0.001,
                cof_r: [0.0, 0.0, 0.0],
            },
        )
        .unwrap();
        let mut session = RunSession::start(
            &installation,
            &case,
            Box::new(Wsl2Bridge::for_installation(&installation)),
            1,
        )
        .expect("the solver starts");
        // Converged once 10 Cd samples spread less than 50 % — reached within a few dozen
        // iterations, far before the solver's own endTime.
        session.convergence_criterion = Some(run_control::convergence::ConvergenceCriterion {
            quantity: run_control::force_coeffs::MonitoredQuantity::Cd,
            tolerance_percent: 50.0,
            window: 10,
        });
        let deadline = Instant::now() + Duration::from_secs(1200);
        while session.status == RunStatus::Running {
            if let RunEvent::Failed(f) = session.poll() {
                panic!("{label}: {f}\n{}", session.log_text());
            }
            assert!(Instant::now() < deadline, "{label}: timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
        let forces = session.force_coeff_samples().len();
        let last = session.samples().last().map(|s| s.iteration).unwrap_or(0);
        assert!(forces >= 10, "{label}: forceCoeffs tailed live: {forces}");
        assert_eq!(session.status, RunStatus::Converged, "{label}");
        assert_eq!(
            session.converged_criterion_name.as_deref(),
            Some("Cd"),
            "{label}"
        );
        assert!(
            session
                .log_text()
                .contains("converged; requested a final write (stopAt writeNow)"),
            "{label}"
        );
        // How the solver stopped: its own final write, or — when it did not act on the request
        // within FINAL_WRITE_TIMEOUT — the app stopping the process (the note says which).
        let how = session
            .final_write_note
            .clone()
            .unwrap_or_else(|| "the solver wrote its final time and stopped".to_string());
        assert!(last < 100_000, "{label}: stopped by the app at {last}");
        let control = std::fs::read_to_string(case.join("system/controlDict")).unwrap();
        assert!(!control.contains("writeNow"), "{label}: stopAt restored");
        assert!(control.contains("latestTime"), "{label}: resumable");
        eprintln!(
            "{label}: the app stopped the solver at iteration {last} ({forces} Cd samples): {how}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
