//! Drives `simpleFoam` over the `Backend` trait with no extra background thread — unlike
//! `meshing::runner::run_mesh_sequence`, `poll` never blocks internally (it is called once per
//! UI frame), because `Backend::poll_output`/`try_wait` are already non-blocking.
//!
//! TOR-04-RGQuJRC: when `num_cores > 1`, the run instead goes through `decomposePar` →
//! `simpleFoam -parallel` (via `mpirun`) → `reconstructPar`, each its own polled stage — so a
//! `num_cores` of 1 is the exact single-process path this module always had, with no new stage
//! machinery in its way.
//!
//! The case folder reaches every program as its WSL2 path (`/mnt/<drive>/...`, via
//! `wsl2_bridge::windows_to_wsl_path`), always as its own argument — never a raw Windows path,
//! and never inside a shell string.

use crate::convergence::{self, ConvergenceCriterion};
use crate::force_coeffs::{ForceCoeffSample, ForceCoeffsTail, TailUpdate};
use crate::residual::{is_converged, ResidualAccumulator, ResidualSample};
use std::path::{Path, PathBuf};
use wsl2_bridge::{Backend, BackendError};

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

/// TOR-04-g5MAzhl: why a run stopped unexpectedly — each cause is shown under its own name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunFailure {
    /// The WSL2 distribution hosting the run could no longer be reached (`wsl.exe` itself
    /// failed, or waiting on it failed) — not the solver's own doing.
    Unreachable { distribution: String },
    /// An OpenFOAM program ran and exited with a non-zero code (a solver crash, a divergence,
    /// a bad dictionary) — its log says why.
    ProgramExited { program: String, code: i32 },
    /// A later stage could not even be started (problem text from the backend).
    StartFailed(String),
}

impl std::fmt::Display for RunFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunFailure::Unreachable { distribution } => {
                write!(f, "WSL2 distribution '{distribution}' became unreachable")
            }
            RunFailure::ProgramExited { program, code } => {
                write!(f, "{program} exited with code {code}")
            }
            RunFailure::StartFailed(message) => write!(f, "{message}"),
        }
    }
}

impl RunFailure {
    fn from_start_error(error: BackendError) -> Self {
        match error {
            BackendError::Unreachable { distribution } => RunFailure::Unreachable { distribution },
            BackendError::ProcessError(message) => RunFailure::StartFailed(message),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RunEvent {
    /// New residual samples arrived; nothing else changed.
    Progress,
    Converged,
    FinishedNotConverged,
    Failed(RunFailure),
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
    /// `case_dir` as the WSL2 path passed to every program's `-case` argument.
    case_dir_arg: String,
    num_cores: u32,
    stage: Stage,
    accumulator: ResidualAccumulator,
    samples: Vec<ResidualSample>,
    force_coeff_samples: Vec<ForceCoeffSample>,
    force_coeffs_tail: ForceCoeffsTail,
    log_text: String,
    pub status: RunStatus,
    /// TOR-04-g5MAzhl: why the run failed, once it has.
    pub failure: Option<RunFailure>,
    /// TOR-04-vLvHbD1: the monitored-quantity convergence criterion, if the user set one. Set
    /// directly after `start()` returns, before the first `poll()`.
    pub convergence_criterion: Option<ConvergenceCriterion>,
    /// The name of the criterion that triggered a monitored-quantity convergence, once one has.
    pub converged_criterion_name: Option<String>,
}

/// TOR-04-J9U9MFT: makes `case_dir/system/controlDict` restart from the last written time
/// directory — its top-level `startFrom` entry becomes `latestTime` (added if missing). Nothing
/// else in the file changes. A case with no `controlDict` cannot be resumed and says so.
pub fn ensure_resumable(case_dir: &Path) -> Result<(), String> {
    let path = case_dir.join("system/controlDict");
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "the case's system/controlDict could not be read ({e}), so the run cannot be \
             resumed. Write the case again from Case Setup, then click Run."
        )
    })?;
    let mut found = false;
    let mut out = String::with_capacity(text.len() + 32);
    for line in text.split_inclusive('\n') {
        let is_start_from = line
            .strip_prefix("startFrom")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_whitespace()));
        if is_start_from {
            found = true;
            out.push_str("startFrom       latestTime;\n");
        } else {
            out.push_str(line);
        }
    }
    if !found {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("startFrom       latestTime;\n");
    }
    if out != text {
        std::fs::write(&path, out).map_err(|e| {
            format!(
                "the case's system/controlDict could not be updated to resume ({e}). Check \
                 the project folder is writable, then click Resume."
            )
        })?;
    }
    Ok(())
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
        // Defense in depth (shared with `meshing::runner` via `wsl2_bridge`): a case path
        // carrying shell metacharacters is refused before anything starts.
        let raw = case_dir.to_string_lossy();
        if wsl2_bridge::contains_shell_metacharacters(&raw) {
            return Err(BackendError::ProcessError(format!(
                "case path '{raw}' contains characters that are not safe to pass to the WSL2 \
                 distribution; rename the project folder and try again."
            )));
        }
        // The solver runs inside WSL2, which sees the case at its `/mnt/<drive>/...` path.
        let case_dir_arg = wsl2_bridge::windows_to_wsl_path(case_dir)
            .map_err(|e| BackendError::ProcessError(e.to_string()))?;

        let stage = if num_cores > 1 {
            case_writer::dict_writer::write_decompose_par_dict(case_dir, num_cores).map_err(
                |e| {
                    BackendError::ProcessError(format!(
                        "could not write system/decomposeParDict ({e}). Check the project \
                         folder is writable, then try again."
                    ))
                },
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
            case_dir_arg,
            num_cores,
            stage,
            accumulator: ResidualAccumulator::default(),
            samples: Vec::new(),
            force_coeff_samples: Vec::new(),
            force_coeffs_tail: ForceCoeffsTail::default(),
            log_text: String::new(),
            status: RunStatus::Running,
            failure: None,
            convergence_criterion: None,
            converged_criterion_name: None,
        })
    }

    /// Reads whatever the forceCoeffs output file gained since the last poll (an incremental
    /// tail from a saved byte offset — see `ForceCoeffsTail`) and returns `true` if a new
    /// sample arrived. TOR-04-PAzJ5Rl.
    fn poll_force_coeffs(&mut self) -> bool {
        match self.force_coeffs_tail.poll(&self.case_dir) {
            TailUpdate::Appended(samples) => {
                let arrived = !samples.is_empty();
                self.force_coeff_samples.extend(samples);
                arrived
            }
            TailUpdate::Reset(samples) => {
                self.force_coeff_samples = samples;
                true
            }
        }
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
            // TOR-04-vLvHbD1: "stop it with a final write" — `cancel` stops the process, and the
            // case's `controlDict` (`writeControl timeStep; writeInterval 1;`, written by
            // `meshing::case_writer`) already checkpoints every iteration to disk, so the run
            // stays resumable from its last written time directory.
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

    /// Marks the run Failed with `failure` and returns the matching event.
    fn fail(&mut self, failure: RunFailure) -> RunEvent {
        self.status = RunStatus::Failed;
        self.failure = Some(failure.clone());
        RunEvent::Failed(failure)
    }

    /// TOR-04-g5MAzhl: waiting on the process failing (or `wsl.exe` itself failing, which the
    /// bridge reports as `Unreachable`) means the distribution was lost — never the solver's
    /// own exit.
    fn unreachable(&mut self) -> RunEvent {
        let distribution = self.distribution.clone();
        self.fail(RunFailure::Unreachable { distribution })
    }

    fn drain_output_into_log(&mut self) {
        for line in self.backend.poll_output() {
            self.log_text.push_str(&line);
            self.log_text.push('\n');
        }
    }

    fn poll_decomposing(&mut self) -> RunEvent {
        self.drain_output_into_log();
        match self.backend.try_wait() {
            Some(Ok(0)) => {
                let case_dir_arg = self.case_dir_arg.clone();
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
                    Err(e) => self.fail(RunFailure::from_start_error(e)),
                }
            }
            Some(Ok(code)) => self.fail(RunFailure::ProgramExited {
                program: "decomposePar".to_string(),
                code,
            }),
            Some(Err(_)) => self.unreachable(),
            None => RunEvent::NoChange,
        }
    }

    fn poll_reconstructing(&mut self) -> RunEvent {
        self.drain_output_into_log();
        match self.backend.try_wait() {
            Some(Ok(0)) => {
                self.finish_after_solve();
                match self.status {
                    RunStatus::Converged => RunEvent::Converged,
                    _ => RunEvent::FinishedNotConverged,
                }
            }
            Some(Ok(code)) => self.fail(RunFailure::ProgramExited {
                program: "reconstructPar".to_string(),
                code,
            }),
            Some(Err(_)) => self.unreachable(),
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
                    return self.fail(RunFailure::ProgramExited {
                        program: "simpleFoam".to_string(),
                        code,
                    });
                }
                if self.num_cores > 1 {
                    let case_dir_arg = self.case_dir_arg.clone();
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
                        Err(e) => self.fail(RunFailure::from_start_error(e)),
                    }
                } else {
                    self.finish_after_solve();
                    match self.status {
                        RunStatus::Converged => RunEvent::Converged,
                        _ => RunEvent::FinishedNotConverged,
                    }
                }
            }
            Some(Err(_)) => self.unreachable(),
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

    /// TOR-04-J9U9MFT: stops the solver process (on the real backend, the Linux process inside
    /// the distribution — see `Wsl2Bridge::cancel`) and leaves the case resumable: the time
    /// directories already written stay on disk, and `system/controlDict` is made to start
    /// from `latestTime` (`ensure_resumable`). The run is Stopped either way; an `Err` names
    /// what could not be done and the next action.
    pub fn cancel(&mut self) -> Result<(), String> {
        let cancel_result = self.backend.cancel();
        self.status = RunStatus::Stopped;
        cancel_result.map_err(|e| {
            let detail = match e {
                BackendError::Unreachable { distribution } => {
                    format!("WSL2 distribution '{distribution}' could not be reached")
                }
                BackendError::ProcessError(message) => message,
            };
            format!(
                "the solver could not be stopped cleanly ({detail}). Run 'wsl --shutdown' in \
                 a terminal to end it, then click Resume."
            )
        })?;
        ensure_resumable(&self.case_dir)
    }

    /// The case directory this run solves.
    pub fn case_dir(&self) -> &Path {
        &self.case_dir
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
        let mut session = RunSession::start("Ubuntu", &unique_dir("case"), Box::new(backend), 1)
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

    /// TOR-04-J9U9MFT: cancelling stops the backend process and marks the run Stopped, keeps
    /// the written time directories, and makes `controlDict` restart from `latestTime` (only its
    /// `startFrom` line changes).
    #[test]
    fn test_cancel_stops_process_keeps_time_dirs_and_makes_case_resumable() {
        let dir = unique_dir("cancel");
        std::fs::create_dir_all(dir.join("100")).unwrap();
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("100/U"), b"fake time directory").unwrap();
        std::fs::write(
            dir.join("system/controlDict"),
            "application     simpleFoam;\nstartFrom       startTime;\nendTime         1000;\n",
        )
        .unwrap();

        let backend = StubBackend::new().with_keeps_running();
        let running = backend.running_flag();
        let mut session = RunSession::start("Ubuntu", &dir, Box::new(backend), 1)
            .expect("stub backend should start");
        assert!(running.load(std::sync::atomic::Ordering::SeqCst));

        assert_eq!(session.cancel(), Ok(()));
        assert_eq!(session.status, RunStatus::Stopped);
        assert!(!running.load(std::sync::atomic::Ordering::SeqCst));
        assert!(
            dir.join("100/U").exists(),
            "cancel must not touch the case directory's time directories"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("system/controlDict")).unwrap(),
            "application     simpleFoam;\nstartFrom       latestTime;\nendTime         1000;\n"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-J9U9MFT: a case with no `controlDict` cannot be made resumable, and says so with
    /// the next action rather than silently claiming success.
    #[test]
    fn test_ensure_resumable_names_a_missing_control_dict() {
        let dir = unique_dir("no-control-dict");
        std::fs::create_dir_all(&dir).unwrap();
        let err = ensure_resumable(&dir).unwrap_err();
        assert!(
            err.contains("system/controlDict could not be read"),
            "{err}"
        );
        assert!(
            err.contains("Write the case again from Case Setup"),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 10 (security baseline / WSL2 paths): the solver gets the case's `/mnt/<drive>/...`
    /// WSL2 path as its own `-case` argument — never the raw Windows path.
    #[test]
    fn test_start_passes_the_wsl_path_of_the_case() {
        let dir = unique_dir("wsl-path");
        std::fs::create_dir_all(&dir).unwrap();
        let expected = wsl2_bridge::windows_to_wsl_path(&dir).unwrap();
        let backend = StubBackend::new().with_keeps_running();
        let session = RunSession::start("Ubuntu", &dir, Box::new(backend), 1).unwrap();
        assert_eq!(session.case_dir_arg, expected);
        assert!(expected.starts_with("/mnt/"));
        assert!(!expected.contains('\\'));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-g5MAzhl: losing the distribution mid-run is reported as `Unreachable`, while a
    /// solver that ran and exited non-zero is reported as its own named crash.
    #[test]
    fn test_mid_run_unreachable_and_solver_crash_are_distinct_failures() {
        let backend = StubBackend::new()
            .with_output_per_poll(vec![lines("Time = 1")])
            .with_unreachable_after_output();
        let mut session =
            RunSession::start("Ubuntu", &unique_dir("case"), Box::new(backend), 1).unwrap();
        assert_eq!(
            session.poll(),
            RunEvent::Failed(RunFailure::Unreachable {
                distribution: "Ubuntu".to_string()
            })
        );

        let backend = StubBackend::new()
            .with_output_per_poll(vec![lines("Time = 1")])
            .with_exit_code(139);
        let mut session =
            RunSession::start("Ubuntu", &unique_dir("case"), Box::new(backend), 1).unwrap();
        assert_eq!(
            session.poll(),
            RunEvent::Failed(RunFailure::ProgramExited {
                program: "simpleFoam".to_string(),
                code: 139
            })
        );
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
        let mut session = RunSession::start("Ubuntu", &unique_dir("case"), Box::new(backend), 1)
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
        let result = RunSession::start("Ubuntu", &unique_dir("case"), Box::new(backend), 1);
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
            quantity: crate::force_coeffs::MonitoredQuantity::Cd,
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
