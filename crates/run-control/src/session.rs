//! Drives `simpleFoam` over the `Backend` trait with no extra background thread — unlike
//! `meshing::runner::run_mesh_sequence`, `poll` never blocks internally (it is called once per
//! UI frame), because `Backend::poll_output`/`try_wait` are already non-blocking.

use crate::residual::{is_converged, ResidualAccumulator, ResidualSample};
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

pub struct RunSession {
    backend: Box<dyn Backend + Send>,
    accumulator: ResidualAccumulator,
    samples: Vec<ResidualSample>,
    log_text: String,
    pub status: RunStatus,
}

impl RunSession {
    /// TOR-04-g5MAzhl: a backend whose `start` fails (e.g. `BackendError::Unreachable`) never
    /// produces a `RunSession` — the caller surfaces the error directly, the same shape REIorbV
    /// established for an unreachable distribution at the start of a mesh stage.
    pub fn start(
        distribution: &str,
        case_dir: &std::path::Path,
        mut backend: Box<dyn Backend + Send>,
    ) -> Result<Self, BackendError> {
        let case_dir_arg = case_dir.to_string_lossy().into_owned();
        if contains_shell_metacharacters(&case_dir_arg) {
            return Err(BackendError::ProcessError(format!(
                "case path '{case_dir_arg}' contains characters that are not safe to pass to the \
                 WSL2 distribution; rename the project folder and try again."
            )));
        }
        backend.start(
            distribution,
            "simpleFoam",
            &["-case".to_string(), case_dir_arg],
        )?;
        Ok(Self {
            backend,
            accumulator: ResidualAccumulator::default(),
            samples: Vec::new(),
            log_text: String::new(),
            status: RunStatus::Running,
        })
    }

    /// TOR-04-alxx3vv: drains whatever output has arrived since the last call, finalizing a
    /// `ResidualSample` per iteration boundary; TOR-04-TOXhzlQ: on exit, marks the run Converged
    /// or Finished depending on the last sample's residuals.
    pub fn poll(&mut self) -> RunEvent {
        if self.status != RunStatus::Running {
            return RunEvent::NoChange;
        }

        let lines = self.backend.poll_output();
        let mut progressed = !lines.is_empty();
        for line in &lines {
            self.log_text.push_str(line);
            self.log_text.push('\n');
        }
        let finished = self.accumulator.feed(&lines);
        progressed |= !finished.is_empty();
        self.samples.extend(finished);

        match self.backend.try_wait() {
            Some(Ok(code)) => {
                if let Some(last) = self.accumulator.finish() {
                    self.samples.push(last);
                }
                if code == 0 && self.samples.last().is_some_and(is_converged) {
                    self.status = RunStatus::Converged;
                    RunEvent::Converged
                } else if code == 0 {
                    self.status = RunStatus::Finished;
                    RunEvent::FinishedNotConverged
                } else {
                    self.status = RunStatus::Failed;
                    RunEvent::Failed(format!("solver exited with code {code}"))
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
        let mut session = RunSession::start("Ubuntu", &dir, Box::new(backend))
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
        );
        assert!(
            result.is_err(),
            "a path with a shell metacharacter must be rejected"
        );
    }
}
