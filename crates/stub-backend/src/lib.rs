//! A fake OpenFOAM backend implementing `wsl2_bridge::Backend`, for fast tests that don't
//! need a real WSL2 distribution installed, plus a forced-failure mode for error-path TORs.

pub mod fixtures;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use wsl2_bridge::{Backend, BackendError};

/// TOR-02-yyvFKQN / TOR-02-eWkXWt8: configurable canned behavior so a fast test can prove the
/// progress-indicator and cancel-before-done paths deterministically, without a real process.
pub struct StubBackend {
    pub force_unreachable: Option<String>,
    /// Generic output: handed (once) to the first run that has no program-specific output.
    output: Vec<String>,
    /// TOR-04-alxx3vv: when set, each `poll_output` call pops the next batch instead of
    /// returning `output` all at once — simulates residual lines streaming in over several
    /// frames. `try_wait` reports "still running" until every batch has been popped.
    output_per_poll: Option<VecDeque<Vec<String>>>,
    exit_code: i32,
    /// TOR-02-8ZWRzWX: per-program exit codes, keyed by the OpenFOAM program actually run (for
    /// an `mpirun -np N <program> ...` start, `<program>`), overriding `exit_code` — lets a test
    /// make exactly `snappyHexMesh` fail while `blockMesh` before it succeeds.
    program_exit_codes: HashMap<String, i32>,
    /// Per-program output, overriding the generic `output` for that program's run.
    program_outputs: HashMap<String, Vec<String>>,
    /// Files (case-relative path, contents) a program "writes" into the `-case` directory when
    /// it starts — e.g. `checkMesh` writing `constant/polyMesh/sets/skewFaces`.
    program_files: HashMap<String, Vec<(String, String)>>,
    /// The output and exit code of the run currently in flight (set by `start`).
    current_output: Vec<String>,
    current_exit_code: i32,
    /// How many `try_wait` calls return "still running" before the configured exit happens.
    delay_polls: usize,
    polls_so_far: usize,
    cancelled: bool,
    /// TOR-02-beIdTso / TOR-04-RGQuJRC: every `(program, args)` this backend has been started
    /// with, in call order — lets a fast test assert the exact parallel-run sequence (e.g.
    /// "snappyHexMesh ran with 4 processes") without a real OpenFOAM/mpirun installation.
    pub programs_started: Vec<(String, Vec<String>)>,
    /// When set, `start` fabricates the on-disk side effect a real `decomposePar` /
    /// `reconstructParMesh` / `reconstructPar` would have on the case directory named in the
    /// `-case <dir>` argument: `decomposePar` creates `processor0..processor(n-1)`;
    /// `reconstructParMesh`/`reconstructPar` creates the given marker path (a mesh test passes
    /// `constant/polyMesh`, a solve test passes the final time directory's name) under the case
    /// root. This is what lets a fast test assert on-disk decomposition/reconstruction state
    /// without installing OpenFOAM.
    simulate_decomposition: Option<(u32, String)>,
    /// What happens once the configured output/delay is used up: exit with the configured
    /// code (the default), keep running until cancelled, or lose the distribution.
    after_output: AfterOutput,
    /// The distribution the current run was started in.
    distribution: String,
    /// TOR-04-J9U9MFT: `true` from a successful `start` until the run is observed to have
    /// exited (`try_wait` returns `Some`) or is cancelled — the stand-in for "the solver process
    /// is alive", shared so a test can watch it after the backend is boxed into a session.
    running: Arc<AtomicBool>,
}

/// What a stub run does once its configured output (or delay) is used up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterOutput {
    Exit,
    KeepRunning,
    BecomeUnreachable,
}

impl StubBackend {
    pub fn new() -> Self {
        Self {
            force_unreachable: None,
            output: Vec::new(),
            output_per_poll: None,
            exit_code: 0,
            program_exit_codes: HashMap::new(),
            program_outputs: HashMap::new(),
            program_files: HashMap::new(),
            current_output: Vec::new(),
            current_exit_code: 0,
            delay_polls: 0,
            polls_so_far: 0,
            cancelled: false,
            programs_started: Vec::new(),
            simulate_decomposition: None,
            after_output: AfterOutput::Exit,
            distribution: String::new(),
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    /// TOR-04-J9U9MFT: once the configured output is used up the run keeps going ("still
    /// iterating") until it is cancelled, instead of exiting.
    pub fn with_keeps_running(mut self) -> Self {
        self.after_output = AfterOutput::KeepRunning;
        self
    }

    /// TOR-04-g5MAzhl: once the configured output is used up, the distribution hosting the run
    /// becomes unreachable — `try_wait` reports `BackendError::Unreachable`, exactly what
    /// `Wsl2Bridge::try_wait` reports when `wsl.exe` itself fails mid-run.
    pub fn with_unreachable_after_output(mut self) -> Self {
        self.after_output = AfterOutput::BecomeUnreachable;
        self
    }

    /// TOR-04-J9U9MFT: whether the current run's (simulated) solver process is alive.
    pub fn running_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.running)
    }

    pub fn forced_unreachable(distribution: impl Into<String>) -> Self {
        Self {
            force_unreachable: Some(distribution.into()),
            ..Self::new()
        }
    }

    /// The output lines `poll_output` returns (all at once) once the first run without
    /// program-specific output finishes. A `checkMesh` run with no output of its own configured
    /// prints the passing golden fixture (`fixtures::CHECKMESH_PASS`), as a real run on a clean
    /// mesh would.
    pub fn with_output(mut self, lines: Vec<String>) -> Self {
        self.output = lines;
        self
    }

    /// The exit code `try_wait` reports once the run finishes, for every program without its
    /// own code (see `with_program_exit_code`).
    pub fn with_exit_code(mut self, code: i32) -> Self {
        self.exit_code = code;
        self
    }

    /// TOR-02-8ZWRzWX: `program` (e.g. `"snappyHexMesh"`, even when started via `mpirun`) exits
    /// with `code`; every other program keeps `with_exit_code`'s code.
    pub fn with_program_exit_code(mut self, program: &str, code: i32) -> Self {
        self.program_exit_codes.insert(program.to_string(), code);
        self
    }

    /// The output `program`'s run prints, instead of the generic output.
    pub fn with_program_output(mut self, program: &str, lines: Vec<String>) -> Self {
        self.program_outputs.insert(program.to_string(), lines);
        self
    }

    /// Files `program` writes into its `-case` directory when it starts (case-relative path,
    /// contents) — e.g. the `constant/polyMesh` a mesher produces, or the cell/face sets
    /// `checkMesh` writes for each failed check.
    pub fn with_program_files(mut self, program: &str, files: Vec<(String, String)>) -> Self {
        self.program_files
            .entry(program.to_string())
            .or_default()
            .extend(files);
        self
    }

    /// `try_wait` returns `None` ("still running") for this many calls before reporting the
    /// configured exit code — lets a test simulate a long-running mesh step without a real
    /// sleep, e.g. to exercise a progress indicator or a cancel-while-running path.
    pub fn with_delay_polls(mut self, n: usize) -> Self {
        self.delay_polls = n;
        self
    }

    /// Each `poll_output` call pops and returns the next batch (an empty `Vec` is a valid
    /// batch — "no new output that poll"); `try_wait` returns "still running" until every batch
    /// has been popped, then reports the configured exit code.
    pub fn with_output_per_poll(mut self, batches: Vec<Vec<String>>) -> Self {
        self.output_per_poll = Some(batches.into());
        self
    }

    /// TOR-02-beIdTso / TOR-04-RGQuJRC: fabricates `decomposePar`'s/`reconstructParMesh`'s (or
    /// `reconstructPar`'s) on-disk side effects for every subsequent `start` call, keyed off the
    /// `-case <dir>` argument — see the struct doc for exactly what each program creates.
    pub fn with_simulated_decomposition(
        mut self,
        core_count: u32,
        reconstructed_marker: impl Into<String>,
    ) -> Self {
        self.simulate_decomposition = Some((core_count, reconstructed_marker.into()));
        self
    }
}

/// Extracts the directory following a `-case` argument, if present. A `/mnt/<drive>/...` path
/// (what the real runners pass, see `wsl2_bridge::windows_to_wsl_path`) is mapped back to the
/// Windows folder WSL2's automount exposes it as, so the stub touches the same files a real
/// distribution would.
fn case_dir_from_args(args: &[String]) -> Option<std::path::PathBuf> {
    let raw = args
        .iter()
        .position(|a| a == "-case")
        .and_then(|i| args.get(i + 1))?;
    Some(wsl2_bridge::wsl_to_windows_path(raw).unwrap_or_else(|| std::path::PathBuf::from(raw)))
}

/// The OpenFOAM program a start really runs: `program` itself, or for `mpirun -np N <program>
/// ...` the wrapped `<program>`.
pub fn effective_program(program: &str, args: &[String]) -> String {
    if program != "mpirun" {
        return program.to_string();
    }
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-np" {
            i += 2;
            continue;
        }
        if !args[i].starts_with('-') {
            return args[i].clone();
        }
        i += 1;
    }
    program.to_string()
}

impl Default for StubBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for StubBackend {
    fn start(
        &mut self,
        distribution: &str,
        program: &str,
        args: &[String],
    ) -> Result<(), BackendError> {
        self.programs_started
            .push((program.to_string(), args.to_vec()));
        if let Some(forced) = &self.force_unreachable {
            return Err(BackendError::Unreachable {
                distribution: forced.clone(),
            });
        }
        self.distribution = distribution.to_string();
        let effective = effective_program(program, args);
        let case_dir = case_dir_from_args(args);
        if let Some((core_count, marker)) = &self.simulate_decomposition {
            if let Some(case_dir) = &case_dir {
                match program {
                    "decomposePar" => {
                        for i in 0..*core_count {
                            let _ = std::fs::create_dir_all(case_dir.join(format!("processor{i}")));
                        }
                    }
                    "reconstructParMesh" | "reconstructPar" => {
                        let _ = std::fs::create_dir_all(case_dir.join(marker));
                    }
                    _ => {}
                }
            }
        }
        if let (Some(files), Some(case_dir)) = (self.program_files.get(&effective), &case_dir) {
            for (relative, contents) in files {
                let path = case_dir.join(relative);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| BackendError::ProcessError(e.to_string()))?;
                }
                std::fs::write(&path, contents)
                    .map_err(|e| BackendError::ProcessError(e.to_string()))?;
            }
        }
        self.current_exit_code = self
            .program_exit_codes
            .get(&effective)
            .copied()
            .unwrap_or(self.exit_code);
        self.current_output = if let Some(lines) = self.program_outputs.get(&effective) {
            lines.clone()
        } else if !self.output.is_empty() {
            std::mem::take(&mut self.output)
        } else if effective == "checkMesh" {
            fixtures::lines(fixtures::CHECKMESH_PASS)
        } else {
            Vec::new()
        };
        self.polls_so_far = 0;
        self.cancelled = false;
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn poll_output(&mut self) -> Vec<String> {
        if let Some(batches) = &mut self.output_per_poll {
            return batches.pop_front().unwrap_or_default();
        }
        if self.cancelled {
            return Vec::new();
        }
        if self.polls_so_far >= self.delay_polls {
            std::mem::take(&mut self.current_output)
        } else {
            Vec::new()
        }
    }

    fn try_wait(&mut self) -> Option<Result<i32, BackendError>> {
        if self.cancelled {
            return Some(Ok(-1));
        }
        let still_producing = match &self.output_per_poll {
            Some(batches) => !batches.is_empty(),
            None if self.polls_so_far < self.delay_polls => {
                self.polls_so_far += 1;
                true
            }
            None => false,
        };
        if still_producing {
            return None;
        }
        let result = match self.after_output {
            AfterOutput::KeepRunning => return None,
            AfterOutput::Exit => Ok(self.current_exit_code),
            AfterOutput::BecomeUnreachable => Err(BackendError::Unreachable {
                distribution: self.distribution.clone(),
            }),
        };
        self.running.store(false, Ordering::SeqCst);
        Some(result)
    }

    fn cancel(&mut self) -> Result<(), BackendError> {
        self.cancelled = true;
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_forced_unreachable_returns_named_error() {
        let mut backend = StubBackend::forced_unreachable("Ubuntu");
        let result = backend.start("Ubuntu", "simpleFoam", &[]);
        assert_eq!(
            result,
            Err(BackendError::Unreachable {
                distribution: "Ubuntu".to_string()
            })
        );
    }

    #[test]
    fn test_default_succeeds() {
        let mut backend = StubBackend::new();
        assert!(backend.start("Ubuntu", "simpleFoam", &[]).is_ok());
    }

    /// TOR-02-yyvFKQN: `try_wait` reports "still running" for exactly `delay_polls` calls, then
    /// the configured exit code and output — the shape a caller polls every frame to drive a
    /// progress indicator.
    #[test]
    fn test_delayed_output_then_exit_code() {
        let mut backend = StubBackend::new()
            .with_delay_polls(2)
            .with_output(vec!["done".to_string()])
            .with_exit_code(0);
        backend.start("Ubuntu", "blockMesh", &[]).unwrap();

        assert_eq!(backend.try_wait(), None);
        assert_eq!(backend.poll_output(), Vec::<String>::new());
        assert_eq!(backend.try_wait(), None);
        assert_eq!(backend.try_wait(), Some(Ok(0)));
        assert_eq!(backend.poll_output(), vec!["done".to_string()]);
    }

    /// TOR-02-eWkXWt8: once cancelled, `try_wait` reports the process as gone instead of ever
    /// reaching the configured exit code — the shape `cancel_mesh` relies on to stop a run.
    #[test]
    fn test_cancel_stops_further_output() {
        let mut backend = StubBackend::new()
            .with_delay_polls(100)
            .with_output(vec!["should never arrive".to_string()]);
        backend.start("Ubuntu", "snappyHexMesh", &[]).unwrap();

        assert_eq!(backend.try_wait(), None);
        backend.cancel().unwrap();
        assert_eq!(backend.try_wait(), Some(Ok(-1)));
        assert_eq!(backend.poll_output(), Vec::<String>::new());
    }

    /// TOR-04-J9U9MFT / TOR-04-g5MAzhl: a run can keep going after its output until cancelled
    /// (its running flag drops on cancel), or lose its distribution once its output is used up.
    #[test]
    fn test_keeps_running_until_cancelled_and_unreachable_after_output() {
        let mut backend = StubBackend::new()
            .with_output_per_poll(vec![vec!["Time = 1".to_string()]])
            .with_keeps_running();
        let running = backend.running_flag();
        backend.start("Ubuntu", "simpleFoam", &[]).unwrap();
        assert!(running.load(Ordering::SeqCst));
        assert_eq!(backend.poll_output(), vec!["Time = 1".to_string()]);
        assert_eq!(backend.try_wait(), None, "still iterating after its output");
        backend.cancel().unwrap();
        assert!(!running.load(Ordering::SeqCst));
        assert_eq!(backend.try_wait(), Some(Ok(-1)));

        let mut backend = StubBackend::new()
            .with_output_per_poll(vec![vec!["Time = 1".to_string()]])
            .with_unreachable_after_output();
        backend.start("Ubuntu", "simpleFoam", &[]).unwrap();
        assert_eq!(backend.try_wait(), None);
        backend.poll_output();
        assert_eq!(
            backend.try_wait(),
            Some(Err(BackendError::Unreachable {
                distribution: "Ubuntu".to_string()
            }))
        );
    }

    /// TOR-02-8ZWRzWX: a per-program exit code applies to exactly that program — including when
    /// it is started through `mpirun` — while every other program keeps the default code.
    #[test]
    fn test_per_program_exit_code_applies_only_to_that_program() {
        let mut backend = StubBackend::new()
            .with_exit_code(0)
            .with_program_exit_code("snappyHexMesh", 1);
        backend.start("Ubuntu", "blockMesh", &[]).unwrap();
        assert_eq!(backend.try_wait(), Some(Ok(0)));
        let mpirun_args: Vec<String> = ["-np", "4", "snappyHexMesh", "-parallel"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        backend.start("Ubuntu", "mpirun", &mpirun_args).unwrap();
        assert_eq!(backend.try_wait(), Some(Ok(1)));
        backend.start("Ubuntu", "checkMesh", &[]).unwrap();
        assert_eq!(backend.try_wait(), Some(Ok(0)));
    }

    /// TOR-02-O3QQncJ: a `checkMesh` run with no output of its own prints the real-format
    /// passing golden fixture, ending in OpenFOAM's own "Mesh OK." summary line.
    #[test]
    fn test_checkmesh_defaults_to_golden_passing_output() {
        let mut backend = StubBackend::new();
        backend.start("Ubuntu", "checkMesh", &[]).unwrap();
        assert_eq!(backend.try_wait(), Some(Ok(0)));
        let output = backend.poll_output();
        assert!(output
            .iter()
            .any(|l| l.trim() == "Max skewness = 1.2e-16 OK."));
        assert!(output.iter().any(|l| l.trim() == "Mesh OK."));
    }

    /// TOR-02-Yo3vqyT: files configured for a program are written under the directory its
    /// `-case /mnt/<drive>/...` argument names, mapped back to the Windows folder.
    #[test]
    fn test_program_files_are_written_under_the_wsl_case_dir() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-stub-backend-files-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wsl_dir = wsl2_bridge::windows_to_wsl_path(&dir).unwrap();

        let mut backend = StubBackend::new().with_program_files(
            "checkMesh",
            vec![(
                "constant/polyMesh/sets/skewFaces".to_string(),
                "x".to_string(),
            )],
        );
        backend
            .start("Ubuntu", "checkMesh", &["-case".to_string(), wsl_dir])
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("constant/polyMesh/sets/skewFaces")).unwrap(),
            "x"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-02-beIdTso / TOR-04-RGQuJRC: `decomposePar` fabricates the exact processor directory
    /// count, and `reconstructParMesh`/`reconstructPar` fabricates the named marker path, both
    /// under the case directory named in the `-case` argument.
    #[test]
    fn test_simulated_decomposition_creates_processor_dirs_and_reconstructed_marker() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-stub-backend-decomp-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut backend =
            StubBackend::new().with_simulated_decomposition(4, "constant/polyMesh".to_string());
        backend
            .start(
                "Ubuntu",
                "decomposePar",
                &["-case".to_string(), dir.to_string_lossy().into_owned()],
            )
            .unwrap();
        for i in 0..4 {
            assert!(dir.join(format!("processor{i}")).exists());
        }
        assert!(!dir.join("processor4").exists());

        backend
            .start(
                "Ubuntu",
                "reconstructParMesh",
                &["-case".to_string(), dir.to_string_lossy().into_owned()],
            )
            .unwrap();
        assert!(dir.join("constant/polyMesh").exists());

        assert_eq!(backend.programs_started.len(), 2);
        assert_eq!(backend.programs_started[0].0, "decomposePar");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
