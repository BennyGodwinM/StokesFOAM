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

/// Runs `program args` to completion through the bridge; returns its exit code and output.
fn run_program(
    installation: &OpenFoamInstallation,
    program: &str,
    args: &[String],
) -> (i32, String) {
    let mut bridge = Wsl2Bridge::for_installation(installation);
    bridge
        .start(&installation.distribution, program, args)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3600);
    let mut log = String::new();
    loop {
        for line in bridge.poll_output() {
            log.push_str(&line);
            log.push('\n');
        }
        if let Some(code) = bridge.try_wait() {
            std::thread::sleep(Duration::from_millis(200));
            for line in bridge.poll_output() {
                log.push_str(&line);
                log.push('\n');
            }
            return (code.unwrap(), log);
        }
        assert!(Instant::now() < deadline, "{program} timed out");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The time directories directly under `dir`, sorted by value.
fn time_dirs(dir: &std::path::Path) -> Vec<String> {
    let mut times: Vec<(f64, String)> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            Some((name.parse::<f64>().ok()?, name))
        })
        .collect();
    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    times.into_iter().map(|(_, n)| n).collect()
}

/// Copies a folder recursively (files only).
fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Issue #84 / TOR-04-RGQuJRC on OpenFOAM v2406 and OpenFOAM 11 — each version's steady
/// pitzDaily on 2 cores, writing every iteration (`writeInterval 1`, as the app's own cases do)
/// to iteration 150:
/// - the run's reconstruct stage rebuilds only the final time: the case root then holds `0` and
///   `150` and nothing in between, and the stage is named while it runs;
/// - reconstructing the unchanged case again (the run's own `reconstruct_args`) exits 0 and
///   reconstructs no time;
/// - the reconstructed `150` fields are byte-identical to the ones a plain `reconstructPar` (the
///   old every-time reconstruct, timed here for comparison) writes for a copy of the case.
#[test]
#[ignore = "needs WSL2 'Ubuntu' with OpenFOAM v2406 and OpenFOAM 11 (nightly validation)"]
fn test_issue_84_real_reconstruct_rebuilds_only_the_new_final_time_on_both_versions() {
    let mut report = String::new();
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
        let dir = case_dir(&format!("reconstruct-{label}"));
        prepare(&installation, tutorial, &dir);
        let case = dir.join("case");
        remove_residual_control(&case);
        let control = std::fs::read_to_string(case.join("system/controlDict")).unwrap();
        let control = run_control::sweep::set_top_level_entry(&control, "endTime", "150")
            .and_then(|c| run_control::sweep::set_top_level_entry(&c, "writeInterval", "1"))
            .expect("endTime and writeInterval set");
        std::fs::write(case.join("system/controlDict"), control).unwrap();

        let mut session = RunSession::start(
            &installation,
            &case,
            Box::new(Wsl2Bridge::for_installation(&installation)),
            2,
        )
        .expect("the parallel run starts");
        let deadline = Instant::now() + Duration::from_secs(1800);
        let mut reconstruct_started = None;
        while session.status == RunStatus::Running {
            if let RunEvent::Failed(f) = session.poll() {
                panic!("{label}: {f}\n{}", session.log_text());
            }
            if reconstruct_started.is_none()
                && session.stage_text() == Some("Reconstructing the final time")
            {
                reconstruct_started = Some(Instant::now());
            }
            assert!(Instant::now() < deadline, "{label}: run timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
        let reconstruct_secs = reconstruct_started
            .expect("the reconstruct stage was named while it ran")
            .elapsed()
            .as_secs_f64();
        assert_eq!(session.status, RunStatus::Finished, "{label}");
        assert_eq!(
            session.samples().last().map(|s| s.iteration),
            Some(150),
            "{label}"
        );
        let processor_times = time_dirs(&case.join("processor0"));
        assert_eq!(
            processor_times.len(),
            151,
            "{label}: every iteration written"
        );
        assert_eq!(
            time_dirs(&case),
            ["0", "150"],
            "{label}: only the final time is reconstructed"
        );

        // Reconstructing the unchanged case again does no work.
        let case_arg = wsl2_bridge::windows_to_wsl_path(&case).unwrap();
        let before = std::fs::metadata(case.join("150/U"))
            .unwrap()
            .modified()
            .unwrap();
        let started = Instant::now();
        let (code, again) = run_program(
            &installation,
            "reconstructPar",
            &run_control::session::reconstruct_args(case_arg.clone()),
        );
        let again_secs = started.elapsed().as_secs_f64();
        assert_eq!(code, 0, "{label}: second reconstruct\n{again}");
        assert!(
            !again.lines().any(|l| l.starts_with("Time = ")),
            "{label}: the second reconstruct reconstructed a time\n{again}"
        );
        let after = std::fs::metadata(case.join("150/U"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(before, after, "{label}: 150/U untouched");

        // The fields are those a plain (every-time) reconstructPar writes.
        let full = dir.join("full");
        copy_dir(&case, &full);
        std::fs::remove_dir_all(full.join("150")).unwrap();
        let full_arg = wsl2_bridge::windows_to_wsl_path(&full).unwrap();
        let started = Instant::now();
        let (code, full_log) = run_program(
            &installation,
            "reconstructPar",
            &["-case".to_string(), full_arg],
        );
        let full_secs = started.elapsed().as_secs_f64();
        assert_eq!(code, 0, "{label}: plain reconstructPar\n{full_log}");
        assert_eq!(time_dirs(&full).len(), 151, "{label}: every time rebuilt");
        let mut fields: Vec<String> = std::fs::read_dir(case.join("150"))
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        fields.sort();
        for field in ["U", "p", "k", "nut"] {
            assert!(fields.iter().any(|f| f == field), "{label}: {fields:?}");
        }
        for field in &fields {
            assert_eq!(
                std::fs::read(case.join("150").join(field)).unwrap(),
                std::fs::read(full.join("150").join(field)).unwrap(),
                "{label}: 150/{field} differs from a plain reconstructPar"
            );
        }
        let line = format!(
            "{label}: 151 written times; reconstruct stage {reconstruct_secs:.1} s for time 150 \
             only; second reconstruct {again_secs:.1} s, no time; plain reconstructPar of all \
             times {full_secs:.1} s; fields {fields:?} byte-identical\n"
        );
        eprint!("{line}");
        report.push_str(&line);
        let _ = std::fs::remove_dir_all(&dir);
    }
    eprintln!("{report}");
}

/// Polls `session` until it is no longer Running (bounded); fails on a run failure.
fn poll_until_done(session: &mut RunSession, label: &str, limit: Duration) {
    let deadline = Instant::now() + limit;
    while session.status == RunStatus::Running {
        if let RunEvent::Failed(f) = session.poll() {
            panic!("{label}: {f}\n{}", session.log_text());
        }
        assert!(Instant::now() < deadline, "{label}: timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Polls `session` until `n` residual samples have arrived.
fn poll_until_samples(session: &mut RunSession, label: &str, n: usize) {
    let deadline = Instant::now() + Duration::from_secs(600);
    while session.samples().len() < n {
        if let RunEvent::Failed(f) = session.poll() {
            panic!("{label}: {f}\n{}", session.log_text());
        }
        assert_eq!(session.status, RunStatus::Running, "{label}");
        assert!(Instant::now() < deadline, "{label}: no samples");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every time directory in the case's processor folders and at its root.
fn all_times(case: &std::path::Path) -> Vec<(String, Vec<String>)> {
    let mut out = vec![("root".to_string(), time_dirs(case))];
    for p in ["processor0", "processor1"] {
        if case.join(p).is_dir() {
            out.push((p.to_string(), time_dirs(&case.join(p))));
        }
    }
    out
}

/// Whether any Linux process still has the case path on its command line (`pgrep -f`; the
/// `pgrep` itself is never listed).
fn solver_processes_left(installation: &OpenFoamInstallation, case_arg: &str) -> String {
    let (code, out) = run_program(
        installation,
        "pgrep",
        &["-a".to_string(), "-f".to_string(), case_arg.to_string()],
    );
    if code == 1 {
        String::new()
    } else {
        format!("pgrep exit {code}: {out}")
    }
}

/// Issue #101 on OpenFOAM v2406 and OpenFOAM 11 — each version's steady pitzDaily on 2 cores
/// (`mpirun`), writing every iteration, stopped mid-run with the app's own Stop
/// (`RunSession::cancel`):
/// - the run shows the Stopping stage and becomes Stopped only once the solver has ended: at
///   that moment no process of the case is left (`pgrep`), and no time directory appears in the
///   case or its processor folders afterwards;
/// - Resume started at once (no waiting) continues from the stopped run's last time;
/// - a solver that has not ended within `stop_timeout` (here zero) is killed with all its
///   `mpirun` ranks (`pkill -KILL -s`), and the run says so.
#[test]
#[ignore = "needs WSL2 'Ubuntu' with OpenFOAM v2406 and OpenFOAM 11 (nightly validation)"]
fn test_issue_101_real_stop_waits_for_the_solver_to_end_on_both_versions() {
    let mut report = String::new();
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
        let dir = case_dir(&format!("stop-wait-{label}"));
        prepare(&installation, tutorial, &dir);
        let case = dir.join("case");
        let case_arg = wsl2_bridge::windows_to_wsl_path(&case).unwrap();
        remove_residual_control(&case);
        let control = std::fs::read_to_string(case.join("system/controlDict")).unwrap();
        let control = run_control::sweep::set_top_level_entry(&control, "endTime", "100000")
            .and_then(|c| run_control::sweep::set_top_level_entry(&c, "writeInterval", "1"))
            .expect("endTime and writeInterval set");
        std::fs::write(case.join("system/controlDict"), control).unwrap();
        let start = || {
            RunSession::start(
                &installation,
                &case,
                Box::new(Wsl2Bridge::for_installation(&installation)),
                2,
            )
            .expect("the parallel run starts")
        };

        // Stop, and wait for the run itself to say Stopped.
        let mut session = start();
        poll_until_samples(&mut session, label, 20);
        let asked = Instant::now();
        assert_eq!(session.cancel(), Ok(()), "{label}");
        assert!(session.is_stopping(), "{label}");
        assert_eq!(session.stage_text(), Some("Stopping the solver"), "{label}");
        poll_until_done(&mut session, label, Duration::from_secs(120));
        let stop_secs = asked.elapsed().as_secs_f64();
        assert_eq!(session.status, RunStatus::Stopped, "{label}");
        assert_eq!(session.stop_note, None, "{label}: a clean stop");
        let left = solver_processes_left(&installation, &case_arg);
        assert!(
            left.is_empty(),
            "{label}: still running after Stopped: {left}"
        );
        let at_stop = all_times(&case);
        std::thread::sleep(Duration::from_secs(15));
        assert_eq!(all_times(&case), at_stop, "{label}: written after Stopped");
        let stopped_at: u32 = at_stop
            .iter()
            .flat_map(|(_, t)| t.iter())
            .filter_map(|t| t.parse().ok())
            .max()
            .expect("times written");

        // Resume at once: it continues from the stopped run's last time.
        let control = std::fs::read_to_string(case.join("system/controlDict")).unwrap();
        assert!(control.contains("latestTime"), "{label}: resumable");
        let control = run_control::sweep::set_top_level_entry(
            &control,
            "endTime",
            &(stopped_at + 5).to_string(),
        )
        .unwrap();
        std::fs::write(case.join("system/controlDict"), control).unwrap();
        let mut resumed = start();
        poll_until_done(&mut resumed, label, Duration::from_secs(600));
        assert_eq!(resumed.status, RunStatus::Finished, "{label}");
        assert_eq!(
            resumed.samples().first().map(|s| s.iteration),
            Some(stopped_at + 1),
            "{label}: resumed from {stopped_at}"
        );

        // A solver that does not end within the stop timeout is killed with its ranks.
        let control = std::fs::read_to_string(case.join("system/controlDict")).unwrap();
        let control =
            run_control::sweep::set_top_level_entry(&control, "endTime", "100000").unwrap();
        std::fs::write(case.join("system/controlDict"), control).unwrap();
        let mut killed = start();
        poll_until_samples(&mut killed, label, 5);
        killed.stop_timeout = Duration::ZERO;
        let asked = Instant::now();
        assert_eq!(killed.cancel(), Ok(()), "{label}");
        poll_until_done(&mut killed, label, Duration::from_secs(120));
        let kill_secs = asked.elapsed().as_secs_f64();
        assert_eq!(killed.status, RunStatus::Stopped, "{label}");
        let note = killed.stop_note.clone().unwrap_or_default();
        assert!(note.contains("did not stop within 0 s"), "{label}: {note}");
        let left = solver_processes_left(&installation, &case_arg);
        assert!(
            left.is_empty(),
            "{label}: still running after the kill: {left}"
        );

        let line = format!(
            "{label}: Stop -> Stopped in {stop_secs:.1} s, no process left, nothing written in \
             the 15 s after; immediate Resume continued from {stopped_at} + 1; killed run \
             Stopped in {kill_secs:.1} s with no process left\n"
        );
        eprint!("{line}");
        report.push_str(&line);
        let _ = std::fs::remove_dir_all(&dir);
    }
    eprintln!("{report}");
}
