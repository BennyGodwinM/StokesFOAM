//! Drives `simpleFoam` over the `Backend` trait with no extra background thread — unlike
//! `meshing::runner::run_mesh_sequence`, `poll` never blocks internally (it is called once per
//! UI frame), because `Backend::poll_output`/`try_wait` are already non-blocking.
//!
//! TOR-04-RGQuJRC: when `num_cores > 1`, the run instead goes through `decomposePar` →
//! `simpleFoam -parallel` (via `mpirun`) → `reconstructPar`, each its own polled stage — so a
//! `num_cores` of 1 is the exact single-process path this module always had, with no new stage
//! machinery in its way.

use crate::convergence::{self, ConvergenceCriterion};
use crate::force_coeffs::{self, ForceCoeffSample};
use crate::residual::{is_converged, ResidualAccumulator, ResidualSample};
use std::path::{Path, PathBuf};
use wsl2_bridge::{Backend, BackendError};

/// Defense in depth for a case/sweep path that ultimately reaches `wsl.exe` as an argument: even
/// though `Backend::start` passes it via a separate `.arg()` call (never a concatenated shell
/// string), WSL's own command invocation can run through the distribution's default shell —
/// reject a path containing characters that shell could reinterpret.
fn contains_shell_metacharacters(s: &str) -> bool {
    // Backslash is excluded: it's the normal Windows path separator in `case_dir`'s string form.
    s.contains([';', '&', '|', '$', '`', '"', '\'', '<', '>', '\n'])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    Running,
    /// Exited 0 and the last sample met the convergence criteria.
    Converged,
    /// Exited 0 but never met the convergence criteria (e.g. reached `endTime` first).
    Finished,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RunEvent {
    /// New residual samples arrived; nothing else changed.
    Progress,
    Converged,
    FinishedNotConverged,
    Failed(String),
    NoChange,
}

/// TOR-04-RGQuJRC: which parallel stage the run is currently in. Only used when `num_cores > 1`
/// — a single-core run never leaves `Solving`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Decomposing,
    Solving,
    Reconstructing,
}

pub struct RunSession {
    backend: Box<dyn Backend + Send>,
    distribution: String,
    case_dir: PathBuf,
    num_cores: u32,
    stage: Stage,
    accumulator: ResidualAccumulator,
    samples: Vec<ResidualSample>,
    force_coeff_samples: Vec<ForceCoeffSample>,
    log_text: String,
    pub status: RunStatus,
    /// TOR-04-vLvHbD1: the monitored-quantity convergence criterion, if the user set one. Set
    /// directly after `start()` returns, before the first `poll()`.
    pub convergence_criterion: Option<ConvergenceCriterion>,
    /// The name of the criterion that triggered a monitored-quantity convergence, once one has.
    pub converged_criterion_name: Option<String>,
}

impl RunSession {
    /// TOR-04-g5MAzhl: a backend whose `start` fails (e.g. `BackendError::Unreachable`) never
    /// produces a `RunSession` — the caller surfaces the error directly, the same shape REIorbV
    /// established for an unreachable distribution at the start of a mesh stage.
    ///
    /// TOR-04-RGQuJRC: `num_cores` of 1 starts `simpleFoam` directly, exactly as before; a
    /// greater core count decomposes the case first and starts `simpleFoam -parallel` instead,
    /// moving through `Stage::Decomposing` on later `poll()` calls.
    pub fn start(
        distribution: &str,
        case_dir: &Path,
        mut backend: Box<dyn Backend + Send>,
        num_cores: u32,
    ) -> Result<Self, BackendError> {
        let num_cores = num_cores.max(1);
        let case_dir_arg = case_dir.to_string_lossy().into_owned();
        if contains_shell_metacharacters(&case_dir_arg) {
            return Err(BackendError::ProcessError(format!(
                "case path '{case_dir_arg}' contains characters that are not safe to pass to the \
                 WSL2 distribution; rename the project folder and try again."
            )));
        }

        let stage = if num_cores > 1 {
            case_writer::dict_writer::write_decompose_par_dict(case_dir, num_cores).map_err(
                |e| BackendError::ProcessError(format!("could not write decomposeParDict: {e}")),
            )?;
            backend.start(
                distribution,
                "decomposePar",
                &["-case".to_string(), case_dir_arg.clone()],
            )?;
            Stage::Decomposing
        } else {
            backend.start(
                distribution,
                "simpleFoam",
                &["-case".to_string(), case_dir_arg.clone()],
            )?;
            Stage::Solving
        };

        Ok(Self {
            backend,
            distribution: distribution.to_string(),
            case_dir: case_dir.to_path_buf(),
            num_cores,
            stage,
            accumulator: ResidualAccumulator::default(),
            samples: Vec::new(),
            force_coeff_samples: Vec::new(),
            log_text: String::new(),
            status: RunStatus::Running,
            convergence_criterion: None,
            converged_criterion_name: None,
        })
    }

    /// Re-reads the forceCoeffs output file (if any) and returns `true` if a new sample arrived
    /// since the last check. TOR-04-PAzJ5Rl: this is the whole "tail" — the file is small enough
    /// that re-reading it in full each poll is simpler than a byte-offset tail, and is still well
    /// under the TOR's 1-second-per-iteration bound.
    fn poll_force_coeffs(&mut self) -> bool {
        let Some(path) = force_coeffs::find_force_coeffs_file(&self.case_dir) else {
            return false;
        };
        let Some(samples) = force_coeffs::read_force_coeffs_samples(&path) else {
            return false;
        };
        if samples.len() != self.force_coeff_samples.len() {
            self.force_coeff_samples = samples;
            return true;
        }
        false
    }

    /// TOR-04-vLvHbD1: checks the monitored-quantity convergence criterion, if one is set, and
    /// stops the run with it if its window has filled and its spread has fallen under
    /// tolerance. Checked ahead of (and independent of) the residual-based criterion, so it can
    /// fire even while residuals are still above their own convergence criterion.
    fn check_monitored_convergence(&mut self) -> bool {
        let Some(criterion) = self.convergence_criterion else {
            return false;
        };
        let values: Vec<f64> = self
            .force_coeff_samples
            .iter()
            .map(|s| criterion.quantity.value(s))
            .collect();
        if convergence::is_converged(&values, &criterion) {
            // TOR-04-vLvHbD1: "stop it with a final write" — `cancel` sends the process a kill,
            // but the case's `controlDict` (`writeControl timeStep; writeInterval 1;`, written
            // by `meshing::case_writer`) already checkpoints every iteration to disk, so no
            // explicit extra "final write" step is needed for the run to stay resumable from its
            // last written time directory — the same property `cancel`'s own doc comment below
            // already relies on for TOR-04-J9U9MFT.
            let _ = self.backend.cancel();
            self.status = RunStatus::Converged;
            self.converged_criterion_name = Some(criterion.quantity.label().to_string());
            true
        } else {
            false
        }
    }

    /// TOR-04-alxx3vv: drains whatever output has arrived since the last call, finalizing a
    /// `ResidualSample` per iteration boundary; TOR-04-TOXhzlQ: on exit, marks the run Converged
    /// or Finished depending on the last sample's residuals. TOR-04-PAzJ5Rl / TOR-04-vLvHbD1:
    /// also tails the forceCoeffs file and checks the monitored-quantity convergence criterion.
    /// TOR-04-RGQuJRC: while `num_cores > 1`, residual/force-coeff handling only applies in the
    /// `Solving` stage — `Decomposing`/`Reconstructing` just wait for their own process to exit.
    pub fn poll(&mut self) -> RunEvent {
        if self.status != RunStatus::Running {
            return RunEvent::NoChange;
        }

        match self.stage {
            Stage::Decomposing => self.poll_decomposing(),
            Stage::Reconstructing => self.poll_reconstructing(),
            Stage::Solving => self.poll_solving(),
        }
    }

    fn poll_decomposing(&mut self) -> RunEvent {
        for line in self.backend.poll_output() {
            self.log_text.push_str(&line);
            self.log_text.push('\n');
        }
        match self.backend.try_wait() {
            Some(Ok(0)) => {
                let case_dir_arg = self.case_dir.to_string_lossy().into_owned();
                self.log_text.push_str(&format!(
                    "Running simpleFoam in parallel on {} processes\n",
                    self.num_cores
                ));
                let start_result = self.backend.start(
                    &self.distribution,
                    "mpirun",
                    &[
                        "-np".to_string(),
                        self.num_cores.to_string(),
                        "simpleFoam".to_string(),
                        "-parallel".to_string(),
                        "-case".to_string(),
                        case_dir_arg,
                    ],
                );
                match start_result {
                    Ok(()) => {
                        self.stage = Stage::Solving;
                        RunEvent::Progress
                    }
                    Err(e) => {
                        self.status = RunStatus::Failed;
                        RunEvent::Failed(format!("{e:?}"))
                    }
                }
            }
            Some(Ok(code)) => {
                self.status = RunStatus::Failed;
                RunEvent::Failed(format!("decomposePar exited with code {code}"))
            }
            Some(Err(e)) => {
                self.status = RunStatus::Failed;
                RunEvent::Failed(format!("{e:?}"))
            }
            None => RunEvent::NoChange,
        }
    }

    fn poll_reconstructing(&mut self) -> RunEvent {
        for line in self.backend.poll_output() {
            self.log_text.push_str(&line);
            self.log_text.push('\n');
        }
        match self.backend.try_wait() {
            Some(Ok(0)) => {
                self.finish_after_solve();
                match self.status {
                    RunStatus::Converged => RunEvent::Converged,
                    _ => RunEvent::FinishedNotConverged,
                }
            }
            Some(Ok(code)) => {
                self.status = RunStatus::Failed;
                RunEvent::Failed(format!("reconstructPar exited with code {code}"))
            }
            Some(Err(e)) => {
                self.status = RunStatus::Failed;
                RunEvent::Failed(format!("{e:?}"))
            }
            None => RunEvent::NoChange,
        }
    }

    fn poll_solving(&mut self) -> RunEvent {
        let lines = self.backend.poll_output();
        let mut progressed = !lines.is_empty();
        for line in &lines {
            self.log_text.push_str(line);
            self.log_text.push('\n');
        }
        let finished = self.accumulator.feed(&lines);
        progressed |= !finished.is_empty();
        self.samples.extend(finished);
        progressed |= self.poll_force_coeffs();

        if self.check_monitored_convergence() {
            return RunEvent::Converged;
        }

        match self.backend.try_wait() {
            Some(Ok(code)) => {
                if let Some(last) = self.accumulator.finish() {
                    self.samples.push(last);
                }
                if code != 0 {
                    self.status = RunStatus::Failed;
                    return RunEvent::Failed(format!("solver exited with code {code}"));
                }
                if self.num_cores > 1 {
                    let case_dir_arg = self.case_dir.to_string_lossy().into_owned();
                    let start_result = self.backend.start(
                        &self.distribution,
                        "reconstructPar",
                        &["-case".to_string(), case_dir_arg],
                    );
                    match start_result {
                        Ok(()) => {
                            self.stage = Stage::Reconstructing;
                            RunEvent::Progress
                        }
                        Err(e) => {
                            self.status = RunStatus::Failed;
                            RunEvent::Failed(format!("{e:?}"))
                        }
                    }
                } else {
                    self.finish_after_solve();
                    match self.status {
                        RunStatus::Converged => RunEvent::Converged,
                        _ => RunEvent::FinishedNotConverged,
                    }
                }
            }
            Some(Err(e)) => {
                self.status = RunStatus::Failed;
                RunEvent::Failed(format!("{e:?}"))
            }
            None if progressed => RunEvent::Progress,
            None => RunEvent::NoChange,
        }
    }

    /// Sets the final status once the solver (and, for a parallel run, its reconstruct stage)
    /// has exited 0 — Converged if the last residual sample met criteria, Finished otherwise. A
    /// monitored-quantity convergence (`check_monitored_convergence`) already sets `Converged`
    /// and returns before this is ever reached for that path.
    fn finish_after_solve(&mut self) {
        if self.status != RunStatus::Running {
            return; // already finalized by check_monitored_convergence
        }
        if self.samples.last().is_some_and(is_converged) {
            self.status = RunStatus::Converged;
        } else {
            self.status = RunStatus::Finished;
        }
    }

    /// TOR-04-J9U9MFT: stops the backend process. Touches nothing in the case directory — the
    /// time directories `simpleFoam` already wrote stay on disk, so a later `startFrom
    /// latestTime` (already written by `meshing::case_writer`) resumes from them.
    pub fn cancel(&mut self) {
        let _ = self.backend.cancel();
        self.status = RunStatus::Stopped;
    }

    pub fn samples(&self) -> &[ResidualSample] {
        &self.samples
    }

    /// TOR-04-PAzJ5Rl: every Cl/Cd/Cm sample tailed from the forceCoeffs output file so far.
    pub fn force_coeff_samples(&self) -> &[ForceCoeffSample] {
        &self.force_coeff_samples
    }

    pub fn log_text(&self) -> &str {
        &self.log_text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stub_backend::StubBackend;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(|l| l.to_string()).collect()
    }

    /// TOR-04-alxx3vv: a new sample is added each time a batch of output arrives — the
    /// structural proof a new plot point appears per iteration, since `poll` is called every UI
    /// frame, far under the 1-second bound the TOR names.
    #[test]
    fn test_poll_adds_a_new_sample_as_each_iterations_lines_arrive() {
        let backend = StubBackend::new()
            .with_output_per_poll(vec![
                lines("Time = 1\nsmoothSolver:  Solving for Ux, Initial residual = 0.5, Final residual = 0.1, No Iterations 3"),
                lines("Time = 2\nsmoothSolver:  Solving for Ux, Initial residual = 0.1, Final residual = 0.05, No Iterations 2"),
                lines("Time = 3\nsmoothSolver:  Solving for Ux, Initial residual = 0.05, Final residual = 0.02, No Iterations 2"),
                Vec::new(), // trailing empty batch so the 3rd poll above doesn't also see the exit
            ])
            .with_exit_code(0);
        let mut session = RunSession::start(
            "Ubuntu",
            std::path::Path::new("/tmp/case"),
            Box::new(backend),
            1,
        )
        .expect("stub backend should start");

        let e1 = session.poll();
        assert_eq!(e1, RunEvent::Progress);
        assert_eq!(session.samples().len(), 0, "iteration 1 is still open");

        let e2 = session.poll();
        assert_eq!(e2, RunEvent::Progress);
        assert_eq!(session.samples().len(), 1, "Time=2 finalized iteration 1");

        let e3 = session.poll();
        assert_eq!(e3, RunEvent::Progress);
        assert_eq!(session.samples().len(), 2, "Time=3 finalized iteration 2");
    }

    /// TOR-04-J9U9MFT: cancelling calls the backend's cancel and marks the run Stopped
    /// immediately, without touching the case directory.
    #[test]
    fn test_cancel_stops_backend_without_touching_case_directory_contents() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-run-control-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join("100")).unwrap();
        std::fs::write(dir.join("100/U"), b"fake time directory").unwrap();

        let backend = StubBackend::new().with_delay_polls(1_000_000);
        let mut session = RunSession::start("Ubuntu", &dir, Box::new(backend), 1)
            .expect("stub backend should start");

        session.cancel();
        assert_eq!(session.status, RunStatus::Stopped);
        assert!(
            dir.join("100/U").exists(),
            "cancel must not touch the case directory's time directories"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-TOXhzlQ: once residuals cross the written `fvSolution` criteria on a successful
    /// exit, the run is marked Converged.
    #[test]
    fn test_poll_marks_converged_once_residuals_cross_criteria() {
        let backend = StubBackend::new()
            .with_output_per_poll(vec![lines(
                "Time = 1
smoothSolver:  Solving for Ux, Initial residual = 0.5, Final residual = 0.00005, No Iterations 3
smoothSolver:  Solving for Uy, Initial residual = 0.5, Final residual = 0.00005, No Iterations 3
smoothSolver:  Solving for Uz, Initial residual = 0.5, Final residual = 0.00005, No Iterations 3
GAMG:  Solving for p, Initial residual = 0.5, Final residual = 0.0005, No Iterations 5",
            )])
            .with_exit_code(0);
        let mut session = RunSession::start(
            "Ubuntu",
            std::path::Path::new("/tmp/case"),
            Box::new(backend),
            1,
        )
        .expect("stub backend should start");

        // The single batch both delivers the converging residuals and empties the backend's
        // queue, so this one `poll` call both parses them and detects the exit.
        let event = session.poll();
        assert_eq!(event, RunEvent::Converged);
        assert_eq!(session.status, RunStatus::Converged);
    }

    /// TOR-04-g5MAzhl: a backend unreachable at start never produces a session — the caller
    /// gets the error directly, the same shape REIorbV used for an unreachable mesh stage.
    #[test]
    fn test_unreachable_backend_fails_to_start() {
        let backend = StubBackend::forced_unreachable("Ubuntu");
        let result = RunSession::start(
            "Ubuntu",
            std::path::Path::new("/tmp/case"),
            Box::new(backend),
            1,
        );
        assert_eq!(
            result.err(),
            Some(BackendError::Unreachable {
                distribution: "Ubuntu".to_string()
            })
        );
    }

    /// Security hardening: a case path containing a shell metacharacter is refused before ever
    /// reaching the backend, rather than passed through to `wsl.exe`/the distribution's shell.
    #[test]
    fn test_start_rejects_case_path_with_shell_metacharacters() {
        let backend = StubBackend::new();
        let result = RunSession::start(
            "Ubuntu",
            std::path::Path::new("/tmp/case; rm -rf ~"),
            Box::new(backend),
            1,
        );
        assert!(
            result.is_err(),
            "a path with a shell metacharacter must be rejected"
        );
    }

    fn unique_dir(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-session-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// TOR-04-RGQuJRC: starting with a core count above 1 decomposes the case before the solver
    /// starts, and reconstructs the final time directory once the solver (run via `mpirun`)
    /// exits.
    #[test]
    fn test_parallel_run_decomposes_runs_parallel_and_reconstructs() {
        let dir = unique_dir("parallel");
        std::fs::create_dir_all(&dir).unwrap();

        let backend = StubBackend::new()
            .with_exit_code(0)
            .with_simulated_decomposition(4, "1000");
        let mut session =
            RunSession::start("Ubuntu", &dir, Box::new(backend), 4).expect("should start");

        for i in 0..4 {
            assert!(
                dir.join(format!("processor{i}")).exists(),
                "processor{i} should exist before the solver started"
            );
        }

        let decompose_dict = std::fs::read_to_string(dir.join("system/decomposeParDict")).unwrap();
        assert!(decompose_dict.contains("numberOfSubdomains 4;"));

        // Decomposing -> Solving.
        let e1 = session.poll();
        assert_eq!(e1, RunEvent::Progress);
        // Solving -> Reconstructing.
        let e2 = session.poll();
        assert_eq!(e2, RunEvent::Progress);
        // Reconstructing -> done.
        let e3 = session.poll();
        assert_eq!(e3, RunEvent::FinishedNotConverged);

        assert!(dir.join("1000").exists(), "final time dir reconstructed");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-PAzJ5Rl: a forceCoeffs output file written to the case directory is tailed into
    /// live Cl/Cd/Cm samples, and the last sample matches the file's last row once the run ends.
    #[test]
    fn test_force_coeffs_file_is_tailed_into_live_samples() {
        let dir = unique_dir("force-coeffs");
        let post = dir.join("postProcessing/forceCoeffs1/0");
        std::fs::create_dir_all(&post).unwrap();
        std::fs::write(
            post.join("forceCoeffs.dat"),
            "# Time Cm Cd Cl\n1 0.01 0.02 0.03\n",
        )
        .unwrap();

        let backend = StubBackend::new().with_delay_polls(1).with_exit_code(0);
        let mut session =
            RunSession::start("Ubuntu", &dir, Box::new(backend), 1).expect("should start");

        session.poll();
        assert_eq!(session.force_coeff_samples().len(), 1);
        assert_eq!(session.force_coeff_samples()[0].cd, 0.02);

        // A second row arrives before the run ends — the last plotted values must equal this
        // new last row.
        std::fs::write(
            post.join("forceCoeffs.dat"),
            "# Time Cm Cd Cl\n1 0.01 0.02 0.03\n2 0.012 0.019 0.031\n",
        )
        .unwrap();
        session.poll();
        let last = session
            .force_coeff_samples()
            .last()
            .expect("should have a last sample");
        assert_eq!(last.iteration, 2);
        assert_eq!(last.cd, 0.019);
        assert_eq!(last.cl, 0.031);
        assert_eq!(last.cm, 0.012);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-PAzJ5Rl: ESI OpenFOAM v2406's `coefficient.dat` layout (`Time Cd Cs Cl CmRoll
    /// CmPitch CmYaw`) is tailed just as well as OpenFOAM 11's `forceCoeffs.dat` — the session
    /// doesn't care which distribution wrote the file.
    #[test]
    fn test_force_coeffs_file_tails_the_esi_layout_too() {
        let dir = unique_dir("force-coeffs-esi");
        let post = dir.join("postProcessing/forceCoeffs1/0");
        std::fs::create_dir_all(&post).unwrap();
        std::fs::write(
            post.join("coefficient.dat"),
            "# Time Cd Cs Cl CmRoll CmPitch CmYaw\n1 0.02 0.0 0.03 0.0 0.01 0.0\n",
        )
        .unwrap();

        let backend = StubBackend::new().with_delay_polls(1_000_000);
        let mut session =
            RunSession::start("Ubuntu", &dir, Box::new(backend), 1).expect("should start");
        session.poll();

        let sample = session
            .force_coeff_samples()
            .first()
            .expect("should have a sample");
        assert_eq!(sample.cd, 0.02);
        assert_eq!(sample.cl, 0.03);
        assert_eq!(
            sample.cm, 0.01,
            "Cm must come from CmPitch in the ESI layout"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-vLvHbD1: the exact scenario the TOR names — a Cd convergence criterion of 0.1%
    /// over the last 100 iterations fires (and names "Cd") even while residuals are still above
    /// their own convergence criterion, stopping the backend.
    #[test]
    fn test_monitored_quantity_convergence_stops_run_and_names_criterion() {
        let dir = unique_dir("monitored-convergence");
        let post = dir.join("postProcessing/forceCoeffs1/0");
        std::fs::create_dir_all(&post).unwrap();

        // 99 rows with an unconverged residual-equivalent state (irrelevant here — no residual
        // lines are fed at all, so the residual-based criterion can never fire), then one more
        // row whose Cd keeps the trailing-100 spread under 0.1% of the mean.
        let mut text = String::from("# Time Cm Cd Cl\n");
        for t in 1..=100 {
            let cd = if t == 100 { 1.0005 } else { 1.0 };
            text.push_str(&format!("{t} 0.0 {cd} 0.0\n"));
        }
        std::fs::write(post.join("forceCoeffs.dat"), text).unwrap();

        let backend = StubBackend::new().with_delay_polls(1_000_000); // never exits on its own
        let mut session =
            RunSession::start("Ubuntu", &dir, Box::new(backend), 1).expect("should start");
        session.convergence_criterion = Some(ConvergenceCriterion {
            quantity: force_coeffs::MonitoredQuantity::Cd,
            tolerance_percent: 0.1,
            window: 100,
        });

        let event = session.poll();
        assert_eq!(event, RunEvent::Converged);
        assert_eq!(session.status, RunStatus::Converged);
        assert_eq!(session.converged_criterion_name.as_deref(), Some("Cd"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
