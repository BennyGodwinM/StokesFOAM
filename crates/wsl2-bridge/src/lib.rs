//! A shared `Backend` interface for driving OpenFOAM, implemented for real by spawning
//! `wsl.exe` (this crate) and, for fast tests, by `stub-backend` with the same trait.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    /// The configured WSL2 distribution could not be reached.
    Unreachable { distribution: String },
    /// The underlying process could not be started or failed.
    ProcessError(String),
}

/// TOR-02-yyvFKQN / TOR-02-eWkXWt8: a backend that only started a process gave Mesh Generation
/// no way to show progress, detect completion, or cancel. `poll_output`/`try_wait`/`cancel` are
/// this epic's addition — `docs/architecture.md`'s own Backend-trait section names Mesh
/// Generation as the epic that adds them.
pub trait Backend {
    /// Starts a command inside the backend's environment and returns immediately; callers
    /// stream output via `poll_output`. Never builds a shell string — every argument is a
    /// separate `.arg()`, so this can't be driven by shell metacharacters in a path.
    fn start(
        &mut self,
        distribution: &str,
        program: &str,
        args: &[String],
    ) -> Result<(), BackendError>;

    /// Returns every output line received since the last call (stdout and stderr interleaved
    /// in arrival order). Empty when nothing new has arrived.
    fn poll_output(&mut self) -> Vec<String>;

    /// `None` while the process is still running. `Some(Ok(code))` once it exits, with its exit
    /// code. `Some(Err(_))` if waiting on the process itself failed.
    fn try_wait(&mut self) -> Option<Result<i32, BackendError>>;

    /// Kills the running process. A later `try_wait` reports it as exited (not necessarily with
    /// a meaningful code) once the OS has reaped it.
    fn cancel(&mut self) -> Result<(), BackendError>;
}

/// TOR-02-beIdTso / TOR-04-RGQuJRC: the default parallel core count for both parallel meshing
/// and a parallel solve — physical cores minus one, clamped to at least 1. Pure/parameterized so
/// a test can check the exact TOR example ("8 physical cores" -> 7) without depending on the
/// test machine's own core count.
pub fn default_core_count_from(available_cores: u32) -> u32 {
    available_cores.saturating_sub(1).max(1)
}

/// The real default core count for this machine. `std::thread::available_parallelism()` reports
/// the number of *logical* cores the OS schedules onto, not physical ones — on a machine without
/// SMT/hyperthreading these are the same; where they differ, this is an accepted, documented
/// approximation (there is no portable physical-core query in `std`).
pub fn detected_default_core_count() -> u32 {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(2);
    default_core_count_from(logical)
}

/// Drives OpenFOAM through a real WSL2 distribution via `wsl.exe`.
pub struct Wsl2Bridge {
    child: Option<Child>,
    output: Arc<Mutex<VecDeque<String>>>,
}

impl Wsl2Bridge {
    pub fn new() -> Self {
        Self {
            child: None,
            output: Arc::new(Mutex::new(VecDeque::new())),
        }
    }
}

impl Default for Wsl2Bridge {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for Wsl2Bridge {
    fn start(
        &mut self,
        distribution: &str,
        program: &str,
        args: &[String],
    ) -> Result<(), BackendError> {
        let mut cmd = Command::new("wsl.exe");
        cmd.arg("-d").arg(distribution).arg(program);
        for a in args {
            cmd.arg(a);
        }
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| BackendError::ProcessError(e.to_string()))?;

        // Reading stdout/stderr on their own threads into a shared buffer is what lets
        // `poll_output` be non-blocking — without it, the UI thread would stall waiting on the
        // child's output pipe every frame.
        for pipe_reader in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let output = Arc::clone(&self.output);
            std::thread::spawn(move || {
                let reader = BufReader::new(pipe_reader);
                for line in reader.lines().map_while(Result::ok) {
                    output.lock().unwrap().push_back(line);
                }
            });
        }

        self.child = Some(child);
        Ok(())
    }

    fn poll_output(&mut self) -> Vec<String> {
        let mut guard = self.output.lock().unwrap();
        guard.drain(..).collect()
    }

    fn try_wait(&mut self) -> Option<Result<i32, BackendError>> {
        let child = self.child.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => Some(Ok(status.code().unwrap_or(-1))),
            Ok(None) => None,
            Err(e) => Some(Err(BackendError::ProcessError(e.to_string()))),
        }
    }

    fn cancel(&mut self) -> Result<(), BackendError> {
        let Some(child) = self.child.as_mut() else {
            return Ok(());
        };
        child
            .kill()
            .map_err(|e| BackendError::ProcessError(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unreachable_error_carries_distribution_name() {
        let err = BackendError::Unreachable {
            distribution: "Ubuntu".to_string(),
        };
        match err {
            BackendError::Unreachable { distribution } => assert_eq!(distribution, "Ubuntu"),
            _ => panic!("expected Unreachable"),
        }
    }

    /// TOR-02-yyvFKQN / TOR-02-eWkXWt8: a fresh bridge has nothing running — `try_wait` reports
    /// no process rather than panicking, and `poll_output`/`cancel` are no-ops. Exercising the
    /// trait shape itself (a real `wsl.exe` run is a nightly/weekly validation concern, not a
    /// fast unit test).
    #[test]
    fn test_fresh_bridge_has_no_running_process() {
        let mut bridge = Wsl2Bridge::new();
        assert_eq!(bridge.try_wait(), None);
        assert_eq!(bridge.poll_output(), Vec::<String>::new());
        assert_eq!(bridge.cancel(), Ok(()));
    }

    /// TOR-04-RGQuJRC: the literal example the TOR names — 8 physical cores defaults to 7.
    #[test]
    fn test_default_core_count_is_physical_cores_minus_one() {
        assert_eq!(default_core_count_from(8), 7);
        assert_eq!(default_core_count_from(1), 1, "never goes below 1");
        assert_eq!(default_core_count_from(0), 1, "never goes below 1");
    }
}
