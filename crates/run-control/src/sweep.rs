//! Headless sweep execution for `run-script --headless`. TOR-04-QSCqMYm / TOR-04-UKZ58Gn /
//! TOR-04-S1KOUGW.

use crate::session::{RunSession, RunStatus};
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use wsl2_bridge::Backend;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SweepError(pub String);

impl std::fmt::Display for SweepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// TOR-04-QSCqMYm: the sweep script lists its combinations explicitly — one TOML
/// `[[combinations]]` row per case, not a cartesian-product grid.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepFile {
    pub base_case: PathBuf,
    pub concurrency: usize,
    pub combinations: Vec<toml::Table>,
}

#[derive(serde::Deserialize)]
struct RawSweepFile {
    base_case: PathBuf,
    concurrency: usize,
    combinations: Vec<toml::Table>,
}

pub fn parse_sweep_file(path: &Path) -> Result<SweepFile, SweepError> {
    let text = std::fs::read_to_string(path).map_err(|_| {
        SweepError("sweep file not found. Check the path and try again.".to_string())
    })?;
    let raw: RawSweepFile =
        toml::from_str(&text).map_err(|e| SweepError(format!("sweep file is invalid: {e}")))?;
    if raw.concurrency == 0 {
        return Err(SweepError("concurrency must be at least 1".to_string()));
    }
    Ok(SweepFile {
        base_case: raw.base_case,
        concurrency: raw.concurrency,
        combinations: raw.combinations,
    })
}

/// Copies `base_case` into `output_dir/case-NNNN/` once per combination, plus that row's values
/// as `sweep_params.json` — no OpenFOAM dict is rewritten per combination (no anchor TOR needs
/// per-parameter dict injection).
pub fn generate_case_variants(sweep: &SweepFile, output_dir: &Path) -> io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(output_dir)?;
    let mut variants = Vec::new();
    for (i, combination) in sweep.combinations.iter().enumerate() {
        let variant_dir = output_dir.join(format!("case-{:04}", i + 1));
        copy_dir_recursive(&sweep.base_case, &variant_dir)?;
        let params_json = serde_json::to_vec_pretty(combination)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        std::fs::write(variant_dir.join("sweep_params.json"), params_json)?;
        variants.push(variant_dir);
    }
    Ok(variants)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let dst_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else {
            std::fs::copy(entry.path(), dst_path)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseOutcome {
    pub index: usize,
    pub dir: PathBuf,
    pub failed: bool,
    pub converged: bool,
    /// Where this case's solver log was written (`<dir>/run.log`) — `None` only if the backend
    /// never started (e.g. an unreachable distribution).
    pub log_path: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub converged: usize,
    /// One entry per case, in no particular order — TOR-01-wCJb3Tc's one-stdout-line-per-case
    /// needs each case's own pass/fail, not just the aggregate counts above.
    pub cases: Vec<CaseOutcome>,
}

/// TOR-04-UKZ58Gn: at most `concurrency` cases run at once, and one case failing never stops
/// the rest. Each of `concurrency` worker threads runs one case to completion (via
/// `RunSession`) before pulling the next from the shared queue.
pub fn run_sweep(
    variant_dirs: &[PathBuf],
    concurrency: usize,
    distribution: &str,
    make_backend: impl Fn(usize) -> Box<dyn Backend + Send> + Send + Sync + 'static,
) -> SweepReport {
    let queue: VecDeque<(usize, PathBuf)> = variant_dirs.iter().cloned().enumerate().collect();
    let queue = Arc::new(Mutex::new(queue));
    let make_backend = Arc::new(make_backend);
    let distribution = distribution.to_string();

    let completed = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));
    let converged = Arc::new(AtomicUsize::new(0));
    let cases = Arc::new(Mutex::new(Vec::new()));
    let total = variant_dirs.len();

    let workers = concurrency.min(total.max(1));
    let mut handles = Vec::new();
    for _ in 0..workers {
        let queue = Arc::clone(&queue);
        let make_backend = Arc::clone(&make_backend);
        let distribution = distribution.clone();
        let completed = Arc::clone(&completed);
        let failed = Arc::clone(&failed);
        let converged = Arc::clone(&converged);
        let cases = Arc::clone(&cases);
        handles.push(std::thread::spawn(move || loop {
            let next = queue.lock().unwrap().pop_front();
            let Some((index, dir)) = next else { break };
            let backend = make_backend(index);
            let mut log_path = None;
            let mut case_converged = false;
            // Headless sweep cases each run single-process; concurrency comes from running
            // several cases at once (the sweep's own concurrency limit), not from decomposing
            // any one of them.
            let case_failed = match RunSession::start(&distribution, &dir, backend, 1) {
                Ok(mut session) => {
                    while session.status == RunStatus::Running {
                        session.poll();
                    }
                    let path = dir.join("run.log");
                    if std::fs::write(&path, session.log_text()).is_ok() {
                        log_path = Some(path);
                    }
                    match session.status {
                        RunStatus::Converged => {
                            converged.fetch_add(1, Ordering::Relaxed);
                            completed.fetch_add(1, Ordering::Relaxed);
                            case_converged = true;
                            false
                        }
                        RunStatus::Finished => {
                            completed.fetch_add(1, Ordering::Relaxed);
                            false
                        }
                        _ => {
                            failed.fetch_add(1, Ordering::Relaxed);
                            true
                        }
                    }
                }
                Err(_) => {
                    failed.fetch_add(1, Ordering::Relaxed);
                    true
                }
            };
            cases.lock().unwrap().push(CaseOutcome {
                index,
                dir,
                failed: case_failed,
                converged: case_converged,
                log_path,
            });
        }));
    }
    for handle in handles {
        let _ = handle.join();
    }

    SweepReport {
        total,
        completed: completed.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
        converged: converged.load(Ordering::Relaxed),
        cases: Arc::try_unwrap(cases).unwrap().into_inner().unwrap(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use stub_backend::StubBackend;

    fn unique_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-sweep-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    fn write_sweep_file(path: &Path, base_case: &Path, concurrency: usize, rows: usize) {
        let mut text = format!(
            "base_case = {:?}\nconcurrency = {concurrency}\n",
            base_case.to_string_lossy()
        );
        for i in 0..rows {
            text.push_str(&format!(
                "\n[[combinations]]\ninlet_velocity = {}.0\n",
                i + 1
            ));
        }
        std::fs::write(path, text).unwrap();
    }

    /// TOR-04-QSCqMYm: a sweep script naming 20 combinations produces 20 case-variant
    /// directories, each a copy of the base case plus its own `sweep_params.json`.
    #[test]
    fn test_generate_case_variants_creates_one_directory_per_combination() {
        let base_case = unique_dir("base");
        std::fs::create_dir_all(&base_case).unwrap();
        std::fs::write(base_case.join("system_controlDict_stub"), b"x").unwrap();

        let sweep_toml = unique_dir("sweep").with_extension("toml");
        write_sweep_file(&sweep_toml, &base_case, 2, 20);
        let sweep = parse_sweep_file(&sweep_toml).unwrap();

        let output_dir = unique_dir("variants");
        let variants = generate_case_variants(&sweep, &output_dir).unwrap();

        assert_eq!(variants.len(), 20);
        for variant in &variants {
            assert!(variant.join("system_controlDict_stub").exists());
            assert!(variant.join("sweep_params.json").exists());
        }

        let _ = std::fs::remove_dir_all(&base_case);
        let _ = std::fs::remove_dir_all(&output_dir);
        let _ = std::fs::remove_file(&sweep_toml);
    }

    /// TOR-04-UKZ58Gn: a concurrency limit of 2 over 20 cases (one of which fails) never runs
    /// more than 2 at once, and the other 19 still complete.
    #[test]
    fn test_concurrency_limit_is_respected_and_one_failure_does_not_stop_the_rest() {
        let variants: Vec<PathBuf> = (0..20)
            .map(|i| PathBuf::from(format!("/fake/case-{i:04}")))
            .collect();

        let concurrent_now = Arc::new(AtomicUsize::new(0));
        let max_concurrent = Arc::new(AtomicUsize::new(0));
        let concurrent_now_clone = Arc::clone(&concurrent_now);
        let max_concurrent_clone = Arc::clone(&max_concurrent);

        let report = run_sweep(&variants, 2, "Ubuntu", move |index| {
            let now = concurrent_now_clone.fetch_add(1, Ordering::SeqCst) + 1;
            max_concurrent_clone.fetch_max(now, Ordering::SeqCst);
            let decrementer = Arc::clone(&concurrent_now_clone);
            let backend: Box<dyn Backend + Send> = if index == 0 {
                Box::new(TrackedBackend::new(
                    StubBackend::forced_unreachable("Ubuntu"),
                    decrementer,
                ))
            } else {
                Box::new(TrackedBackend::new(
                    StubBackend::new().with_delay_polls(3).with_exit_code(0),
                    decrementer,
                ))
            };
            backend
        });

        assert!(
            max_concurrent.load(Ordering::SeqCst) <= 2,
            "never more than 2 cases should run at once"
        );
        assert_eq!(report.total, 20);
        assert_eq!(
            report.completed, 19,
            "the 19 non-failing cases should still complete"
        );
        assert_eq!(report.failed, 1);
    }

    /// Wraps a `Backend`, decrementing the shared concurrency counter as soon as this case's
    /// backend reports it is done (so the counter reflects cases actually in flight).
    struct TrackedBackend<B: Backend> {
        inner: B,
        concurrent_now: Arc<AtomicUsize>,
        decremented: bool,
    }

    impl<B: Backend> TrackedBackend<B> {
        fn new(inner: B, concurrent_now: Arc<AtomicUsize>) -> Self {
            Self {
                inner,
                concurrent_now,
                decremented: false,
            }
        }

        fn maybe_decrement(&mut self) {
            if !self.decremented {
                self.concurrent_now.fetch_sub(1, Ordering::SeqCst);
                self.decremented = true;
            }
        }
    }

    impl<B: Backend> Backend for TrackedBackend<B> {
        fn start(
            &mut self,
            distribution: &str,
            program: &str,
            args: &[String],
        ) -> Result<(), wsl2_bridge::BackendError> {
            let result = self.inner.start(distribution, program, args);
            if result.is_err() {
                self.maybe_decrement();
            }
            result
        }

        fn poll_output(&mut self) -> Vec<String> {
            self.inner.poll_output()
        }

        fn try_wait(&mut self) -> Option<Result<i32, wsl2_bridge::BackendError>> {
            let result = self.inner.try_wait();
            if result.is_some() {
                self.maybe_decrement();
            }
            result
        }

        fn cancel(&mut self) -> Result<(), wsl2_bridge::BackendError> {
            self.inner.cancel()
        }
    }
}
