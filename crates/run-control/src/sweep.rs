//! Headless sweep execution for `run-script --headless`. TOR-04-QSCqMYm / TOR-04-UKZ58Gn /
//! TOR-04-S1KOUGW.
//!
//! A sweep file is TOML:
//!
//! ```toml
//! project = "Wing Study.stokesfoam.json"   # the project whose Run History records the runs
//! base_case = "wing-case"                  # copied once per combination
//! concurrency = 2                          # at most this many cases run at once
//!
//! [[combinations]]
//! end_time = 500
//! kinematic_viscosity = 1.5e-5
//! ```
//!
//! Relative paths are resolved against the sweep file's own folder. Every parameter a
//! combination sets must be one of `SWEEP_PARAMETERS`, each of which names exactly which
//! dictionary and keyword it rewrites in the case variant.

use crate::session::{RunSession, RunStatus};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use wsl2_bridge::{Backend, BackendError, OpenFoamInstallation};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SweepError(pub String);

impl std::fmt::Display for SweepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// TOR-04-QSCqMYm: one sweepable parameter — its name in a `[[combinations]]` row, and every
/// `(dictionary, top-level keyword)` it sets in a case variant. A parameter with several targets
/// (viscosity: ESI's `transportProperties` and OpenFOAM 11's `physicalProperties`) sets each one
/// the base case has; at least one must exist.
#[derive(Clone, Copy, Debug)]
pub struct SweepParameter {
    pub name: &'static str,
    pub targets: &'static [(&'static str, &'static str)],
}

/// Every parameter a sweep may vary. Values must be positive numbers.
pub const SWEEP_PARAMETERS: &[SweepParameter] = &[
    SweepParameter {
        name: "end_time",
        targets: &[("system/controlDict", "endTime")],
    },
    SweepParameter {
        name: "delta_t",
        targets: &[("system/controlDict", "deltaT")],
    },
    SweepParameter {
        name: "write_interval",
        targets: &[("system/controlDict", "writeInterval")],
    },
    SweepParameter {
        name: "kinematic_viscosity",
        targets: &[
            ("constant/transportProperties", "nu"),
            ("constant/physicalProperties", "nu"),
        ],
    },
];

fn parameter_names() -> String {
    SWEEP_PARAMETERS
        .iter()
        .map(|p| p.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// TOR-04-QSCqMYm: the sweep script lists its combinations explicitly — one TOML
/// `[[combinations]]` row per case, not a cartesian-product grid.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepFile {
    /// The project whose Run History (`<project_dir>/<project_name>.runs.json`, the file the
    /// GUI's Run & Monitoring screen reads) records every case of the sweep.
    pub project_dir: PathBuf,
    pub project_name: String,
    /// Resolved against the sweep file's folder when written as a relative path.
    pub base_case: PathBuf,
    pub concurrency: usize,
    pub combinations: Vec<toml::Table>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSweepFile {
    project: PathBuf,
    base_case: PathBuf,
    concurrency: usize,
    combinations: Vec<toml::Table>,
}

/// The project file suffix, shared with the GUI's project files.
pub const PROJECT_FILE_SUFFIX: &str = ".stokesfoam.json";

/// Parses and validates a sweep file. Every error here is an invocation error (the CLI exits 2)
/// and names the problem and the next action.
pub fn parse_sweep_file(path: &Path) -> Result<SweepFile, SweepError> {
    let text = std::fs::read_to_string(path).map_err(|_| {
        SweepError("sweep file not found. Check the path and try again.".to_string())
    })?;
    let raw: RawSweepFile = toml::from_str(&text).map_err(|e| {
        SweepError(format!(
            "sweep file is invalid: {}. Fix the sweep file and try again.",
            e.message().trim_end_matches('.')
        ))
    })?;
    if raw.concurrency == 0 {
        return Err(SweepError(
            "sweep file is invalid: concurrency must be at least 1. Set concurrency to 1 or \
             more and try again."
                .to_string(),
        ));
    }
    if raw.combinations.is_empty() {
        return Err(SweepError(
            "sweep file is invalid: it lists no [[combinations]]. Add at least one combination \
             and try again."
                .to_string(),
        ));
    }
    for (i, combination) in raw.combinations.iter().enumerate() {
        for (name, value) in combination {
            if !SWEEP_PARAMETERS.iter().any(|p| p.name == name) {
                return Err(SweepError(format!(
                    "sweep file is invalid: combination {} sets unknown parameter '{name}'. Use \
                     only {}, then try again.",
                    i + 1,
                    parameter_names()
                )));
            }
            if parameter_value(value).is_none() {
                return Err(SweepError(format!(
                    "sweep file is invalid: combination {} sets '{name}' to {value}, which is \
                     not a positive number. Give it a number greater than 0, then try again.",
                    i + 1
                )));
            }
        }
    }

    let sweep_dir = path.parent().unwrap_or_else(|| Path::new(""));
    let resolve = |p: PathBuf| {
        if p.is_absolute() {
            p
        } else {
            sweep_dir.join(p)
        }
    };
    let project = resolve(raw.project);
    let project_name = project
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(PROJECT_FILE_SUFFIX))
        .filter(|n| !n.is_empty())
        .ok_or_else(|| {
            SweepError(format!(
                "sweep file is invalid: project '{}' is not a StokesFOAM project file. Set \
                 project to the project's {PROJECT_FILE_SUFFIX} file, then try again.",
                project.display()
            ))
        })?
        .to_string();
    let project_dir = project.parent().map(Path::to_path_buf).unwrap_or_default();
    if !project_dir.is_dir() {
        return Err(SweepError(format!(
            "sweep file is invalid: the project folder '{}' does not exist. Set project to an \
             existing project's {PROJECT_FILE_SUFFIX} file, then try again.",
            project_dir.display()
        )));
    }
    Ok(SweepFile {
        project_dir,
        project_name,
        base_case: resolve(raw.base_case),
        concurrency: raw.concurrency,
        combinations: raw.combinations,
    })
}

/// A combination value as the text written into a dictionary — only positive, finite numbers.
fn parameter_value(value: &toml::Value) -> Option<String> {
    let number = match value {
        toml::Value::Integer(i) => *i as f64,
        toml::Value::Float(f) => *f,
        _ => return None,
    };
    (number.is_finite() && number > 0.0).then(|| match value {
        toml::Value::Integer(i) => i.to_string(),
        _ => format!("{number:?}"),
    })
}

/// Sets the top-level `keyword` entry of an OpenFOAM dictionary's text to `value`, keeping the
/// keyword's own spacing and any dimension set (`nu [0 2 -1 0 0 0 0] 1e-05;`). `None` when the
/// dictionary has no such top-level entry — never silently appended.
pub fn set_top_level_entry(text: &str, keyword: &str, value: &str) -> Option<String> {
    let mut found = false;
    let mut out = String::with_capacity(text.len() + 16);
    for line in text.split_inclusive('\n') {
        let Some(rest) = line.strip_prefix(keyword) else {
            out.push_str(line);
            continue;
        };
        if !rest.starts_with([' ', '\t']) {
            out.push_str(line);
            continue;
        }
        found = true;
        let padding_len = rest.len() - rest.trim_start().len();
        let body = rest.trim_start();
        let dimensions = if body.starts_with('[') {
            body.find(']').map(|end| format!("{} ", &body[..=end]))
        } else {
            None
        };
        let newline = if line.ends_with("\r\n") {
            "\r\n"
        } else if line.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        out.push_str(keyword);
        out.push_str(&rest[..padding_len]);
        out.push_str(dimensions.as_deref().unwrap_or(""));
        out.push_str(value);
        out.push(';');
        out.push_str(newline);
    }
    found.then_some(out)
}

/// Applies one combination's parameters to the case variant at `variant_dir`.
fn apply_combination(variant_dir: &Path, combination: &toml::Table) -> Result<(), SweepError> {
    for (name, value) in combination {
        let parameter = SWEEP_PARAMETERS
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| {
                SweepError(format!(
                    "unknown sweep parameter '{name}'. Use only {}, then try again.",
                    parameter_names()
                ))
            })?;
        let value = parameter_value(value).ok_or_else(|| {
            SweepError(format!(
                "sweep parameter '{name}' is not a positive number. Fix the sweep file and try \
                 again."
            ))
        })?;
        let mut applied = false;
        for (dictionary, keyword) in parameter.targets {
            let path = variant_dir.join(dictionary);
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let updated = set_top_level_entry(&text, keyword, &value).ok_or_else(|| {
                SweepError(format!(
                    "the base case's {dictionary} has no '{keyword}' entry for sweep parameter \
                     '{name}'. Add '{keyword}' to the base case's {dictionary}, then try again."
                ))
            })?;
            std::fs::write(&path, updated).map_err(|e| {
                SweepError(format!(
                    "could not write {dictionary} in '{}' ({e}). Check the folder is writable \
                     and try again.",
                    variant_dir.display()
                ))
            })?;
            applied = true;
        }
        if !applied {
            let files: Vec<&str> = parameter.targets.iter().map(|(d, _)| *d).collect();
            return Err(SweepError(format!(
                "the base case has no {} for sweep parameter '{name}'. Write the base case from \
                 Case Setup first, then try again.",
                files.join(" or ")
            )));
        }
    }
    Ok(())
}

/// TOR-04-QSCqMYm: copies `base_case` into `output_dir/case-NNNN/` once per combination, sets
/// that combination's parameters in the variant's own dictionaries (see `SWEEP_PARAMETERS`),
/// and records the row as `sweep_params.json` beside them. `output_dir` must not exist yet — a
/// leftover variant from an earlier sweep would otherwise resume from that sweep's results.
pub fn generate_case_variants(
    sweep: &SweepFile,
    output_dir: &Path,
) -> Result<Vec<PathBuf>, SweepError> {
    if !sweep.base_case.is_dir() {
        return Err(SweepError(format!(
            "the base case folder '{}' does not exist. Check the base case path and try again.",
            sweep.base_case.display()
        )));
    }
    if output_dir.exists() {
        return Err(SweepError(format!(
            "the case variants folder '{}' already exists from an earlier sweep. Move or delete \
             it, then run the sweep again.",
            output_dir.display()
        )));
    }
    let io_error = |e: std::io::Error| {
        SweepError(format!(
            "could not create the case variants in '{}' ({e}). Check the folder is writable \
             and try again.",
            output_dir.display()
        ))
    };
    std::fs::create_dir_all(output_dir).map_err(io_error)?;
    let mut variants = Vec::new();
    for (i, combination) in sweep.combinations.iter().enumerate() {
        let variant_dir = output_dir.join(format!("case-{:04}", i + 1));
        copy_dir_recursive(&sweep.base_case, &variant_dir).map_err(io_error)?;
        apply_combination(&variant_dir, combination)?;
        let params_json = serde_json::to_vec_pretty(combination)
            .map_err(|e| io_error(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
        std::fs::write(variant_dir.join("sweep_params.json"), params_json).map_err(io_error)?;
        variants.push(variant_dir);
    }
    Ok(variants)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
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
    /// When this case's solver was started (TOR-04-5XAwmFI: each case's own start time, not
    /// the sweep's end).
    pub started_at: SystemTime,
    /// Why the case failed (problem text), when it did.
    pub failure: Option<String>,
    /// Where this case's solver log was written (`<dir>/run.log`) — `None` only if the backend
    /// never started (e.g. an unreachable distribution) or the log could not be written.
    pub log_path: Option<PathBuf>,
    /// TOR-04-MVwrYN1: where this case's meshing log was written (`<dir>/mesh.log`), when the
    /// case was meshed before its solve.
    pub mesh_log_path: Option<PathBuf>,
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

/// TOR-01-wCJb3Tc: what a sweep reports as it goes (the CLI writes these to stderr).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SweepProgress {
    Started { index: usize, dir: PathBuf },
    Finished(CaseOutcome),
}

/// How long a headless worker waits between polls when nothing new arrived — the solver
/// writes an iteration at most every few milliseconds, so this costs no responsiveness and
/// keeps an idle worker off the CPU.
pub const SWEEP_POLL_INTERVAL: Duration = Duration::from_millis(20);

fn start_error_text(error: &BackendError) -> String {
    match error {
        BackendError::Unreachable { distribution } => {
            format!("WSL2 distribution '{distribution}' could not be reached")
        }
        BackendError::ProcessError(message) => message.clone(),
    }
}

/// TOR-04-MVwrYN1 / TOR-04-b7idm8a / TOR-04-bUeOlDv: a headless case that has meshing
/// dictionaries but no mesh yet is meshed first, with the same installation its solver then
/// runs on — `blockMesh`, then `snappyHexMesh -overwrite` when the case has a
/// `snappyHexMeshDict` — and every stage's output goes to `<case>/mesh.log`. `Ok(None)`: the
/// case already has a mesh (or nothing to mesh it from), so nothing ran. `Err` names the stage
/// that failed and why; the case is then failed without starting its solver.
pub fn mesh_if_unmeshed(
    case_dir: &Path,
    installation: &OpenFoamInstallation,
    backend: &mut dyn Backend,
) -> Result<Option<PathBuf>, String> {
    let has_mesh = case_dir.join("constant/polyMesh/faces").is_file()
        || case_dir.join("constant/polyMesh/faces.gz").is_file();
    if has_mesh || !case_dir.join("system/blockMeshDict").is_file() {
        return Ok(None);
    }
    let case_arg = wsl2_bridge::windows_to_wsl_path(case_dir).map_err(|e| e.to_string())?;
    let mut stages: Vec<(&str, Vec<String>)> =
        vec![("blockMesh", vec!["-case".to_string(), case_arg.clone()])];
    if case_dir.join("system/snappyHexMeshDict").is_file() {
        stages.push((
            "snappyHexMesh",
            vec!["-overwrite".to_string(), "-case".to_string(), case_arg],
        ));
    }
    let log_path = case_dir.join("mesh.log");
    let mut log = String::new();
    let write_log = |log: &str| {
        std::fs::write(&log_path, log).map_err(|e| {
            format!(
                "could not write {} ({e}); check the case folder is writable",
                log_path.display()
            )
        })
    };
    for (program, args) in stages {
        log.push_str(&format!("=== {program} ===\n"));
        if let Err(e) = backend.start(&installation.distribution, program, &args) {
            write_log(&log)?;
            return Err(format!(
                "meshing failed: {program} could not start ({})",
                start_error_text(&e)
            ));
        }
        let code = loop {
            for line in backend.poll_output() {
                log.push_str(&line);
                log.push('\n');
            }
            match backend.try_wait() {
                Some(Ok(code)) => break Ok(code),
                Some(Err(e)) => break Err(e),
                None => std::thread::sleep(SWEEP_POLL_INTERVAL),
            }
        };
        for line in backend.poll_output() {
            log.push_str(&line);
            log.push('\n');
        }
        write_log(&log)?;
        let code = code.map_err(|e| {
            format!(
                "meshing failed: {program} stopped ({})",
                start_error_text(&e)
            )
        })?;
        if code != 0 {
            let failure = crate::session::classify_exit(
                crate::session::RunFailure::ProgramExited {
                    program: program.to_string(),
                    code,
                },
                installation,
            );
            return Err(format!("meshing failed: {failure} (see mesh.log)"));
        }
    }
    Ok(Some(log_path))
}
/// Runs one case to completion on the calling worker thread.
fn run_one_case(
    index: usize,
    dir: PathBuf,
    installation: &OpenFoamInstallation,
    mut backend: Box<dyn Backend + Send>,
) -> CaseOutcome {
    let started_at = SystemTime::now();
    let mut outcome = CaseOutcome {
        index,
        dir,
        failed: true,
        converged: false,
        started_at,
        failure: None,
        log_path: None,
        mesh_log_path: None,
    };
    match mesh_if_unmeshed(&outcome.dir, installation, &mut *backend) {
        Ok(mesh_log) => outcome.mesh_log_path = mesh_log,
        Err(why) => {
            outcome.mesh_log_path = Some(outcome.dir.join("mesh.log")).filter(|p| p.is_file());
            outcome.failure = Some(why);
            return outcome;
        }
    }
    // Headless sweep cases each run single-process; concurrency comes from running several
    // cases at once (the sweep's own concurrency limit), not from decomposing any one of them.
    let mut session = match RunSession::start(installation, &outcome.dir, backend, 1) {
        Ok(session) => session,
        Err(e) => {
            outcome.failure = Some(start_error_text(&e));
            return outcome;
        }
    };
    while session.status == RunStatus::Running {
        // Item 9: block between polls instead of spinning a core at 100%.
        if session.poll() == crate::session::RunEvent::NoChange {
            std::thread::sleep(SWEEP_POLL_INTERVAL);
        }
    }
    let path = outcome.dir.join("run.log");
    if std::fs::write(&path, session.log_text()).is_ok() {
        outcome.log_path = Some(path);
    }
    match session.status {
        RunStatus::Converged => {
            outcome.failed = false;
            outcome.converged = true;
        }
        RunStatus::Finished => outcome.failed = false,
        _ => {
            outcome.failure = Some(
                session
                    .failure
                    .as_ref()
                    .map(|f| f.to_string())
                    .unwrap_or_else(|| "the run stopped".to_string()),
            );
        }
    }
    outcome
}

/// TOR-04-UKZ58Gn: at most `concurrency` cases run at once, and one case failing never stops
/// the rest. Each of `concurrency` worker threads runs one case to completion (via
/// `RunSession`) before pulling the next from the shared queue. `on_progress` is called (from
/// the worker threads) as each case starts and finishes.
pub fn run_sweep(
    variant_dirs: &[PathBuf],
    concurrency: usize,
    installation: &OpenFoamInstallation,
    make_backend: impl Fn(usize) -> Box<dyn Backend + Send> + Send + Sync + 'static,
    on_progress: impl Fn(SweepProgress) + Send + Sync + 'static,
) -> SweepReport {
    let queue: VecDeque<(usize, PathBuf)> = variant_dirs.iter().cloned().enumerate().collect();
    let queue = Arc::new(Mutex::new(queue));
    let make_backend = Arc::new(make_backend);
    let on_progress = Arc::new(on_progress);
    let installation = installation.clone();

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
        let on_progress = Arc::clone(&on_progress);
        let installation = installation.clone();
        let completed = Arc::clone(&completed);
        let failed = Arc::clone(&failed);
        let converged = Arc::clone(&converged);
        let cases = Arc::clone(&cases);
        handles.push(std::thread::spawn(move || loop {
            let next = queue.lock().unwrap().pop_front();
            let Some((index, dir)) = next else { break };
            on_progress(SweepProgress::Started {
                index,
                dir: dir.clone(),
            });
            let backend = make_backend(index);
            let outcome = run_one_case(index, dir, &installation, backend);
            if outcome.failed {
                failed.fetch_add(1, Ordering::Relaxed);
            } else {
                completed.fetch_add(1, Ordering::Relaxed);
                if outcome.converged {
                    converged.fetch_add(1, Ordering::Relaxed);
                }
            }
            on_progress(SweepProgress::Finished(outcome.clone()));
            cases.lock().unwrap().push(outcome);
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

    /// A base case with the dictionaries the sweep parameters target.
    fn base_case(label: &str) -> PathBuf {
        let dir = unique_dir(label);
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::create_dir_all(dir.join("constant")).unwrap();
        std::fs::write(
            dir.join("system/controlDict"),
            "startFrom       latestTime;\nendTime         1000;\ndeltaT          1;\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("constant/transportProperties"),
            "transportModel Newtonian;\n\nnu [0 2 -1 0 0 0 0] 1.5e-05;\n",
        )
        .unwrap();
        dir
    }

    /// Writes a sweep file in its own folder (with a project folder beside it) and returns its
    /// path. `rows` are the `[[combinations]]` bodies.
    fn write_sweep_file(base_case: &Path, concurrency: usize, rows: &[String]) -> PathBuf {
        let folder = unique_dir("sweep-folder");
        std::fs::create_dir_all(&folder).unwrap();
        let mut text = format!(
            "project = \"Study.stokesfoam.json\"\nbase_case = {:?}\nconcurrency = {concurrency}\n",
            base_case.to_string_lossy()
        );
        for row in rows {
            text.push_str(&format!("\n[[combinations]]\n{row}\n"));
        }
        let path = folder.join("sweep.toml");
        std::fs::write(&path, text).unwrap();
        path
    }

    /// TOR-04-QSCqMYm: a sweep script naming 20 combinations produces 20 case-variant
    /// directories, each a copy of the base case whose dictionaries carry that combination's
    /// own parameter values, plus its `sweep_params.json`.
    #[test]
    fn test_generate_case_variants_creates_one_directory_per_combination() {
        let base = base_case("base");
        let rows: Vec<String> = (1..=20).map(|i| format!("end_time = {}", i * 10)).collect();
        let sweep_toml = write_sweep_file(&base, 2, &rows);
        let sweep = parse_sweep_file(&sweep_toml).unwrap();
        assert_eq!(sweep.project_name, "Study");
        assert_eq!(sweep.project_dir, sweep_toml.parent().unwrap());

        let output_dir = unique_dir("variants");
        let variants = generate_case_variants(&sweep, &output_dir).unwrap();

        assert_eq!(variants.len(), 20);
        for (i, variant) in variants.iter().enumerate() {
            assert_eq!(variant, &output_dir.join(format!("case-{:04}", i + 1)));
            assert!(variant.is_dir());
            assert!(variant.join("sweep_params.json").exists());
            let control = std::fs::read_to_string(variant.join("system/controlDict")).unwrap();
            assert!(
                control.contains(&format!("endTime         {};\n", (i + 1) * 10)),
                "{control}"
            );
        }

        // A second sweep into the same folder is refused rather than resuming stale results.
        let err = generate_case_variants(&sweep, &output_dir).unwrap_err();
        assert!(err.0.contains("already exists"), "{err}");
        assert!(err.0.contains("Move or delete it"), "{err}");

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&output_dir);
        let _ = std::fs::remove_dir_all(sweep_toml.parent().unwrap());
    }

    /// TOR-04-QSCqMYm: two variants' dictionaries differ exactly as their parameters say —
    /// controlDict's `endTime`/`deltaT` and the dimensioned `nu` in transportProperties.
    #[test]
    fn test_each_variant_carries_its_own_parameter_values() {
        let base = base_case("base-params");
        let rows = vec![
            "end_time = 200\ndelta_t = 0.5\nkinematic_viscosity = 1e-5".to_string(),
            "end_time = 400\ndelta_t = 0.25\nkinematic_viscosity = 2e-5".to_string(),
        ];
        let sweep = parse_sweep_file(&write_sweep_file(&base, 1, &rows)).unwrap();
        let output_dir = unique_dir("variants-params");
        let variants = generate_case_variants(&sweep, &output_dir).unwrap();
        let read = |v: &Path, f: &str| std::fs::read_to_string(v.join(f)).unwrap();

        assert_eq!(
            read(&variants[0], "system/controlDict"),
            "startFrom       latestTime;\nendTime         200;\ndeltaT          0.5;\n"
        );
        assert_eq!(
            read(&variants[1], "system/controlDict"),
            "startFrom       latestTime;\nendTime         400;\ndeltaT          0.25;\n"
        );
        assert_eq!(
            read(&variants[0], "constant/transportProperties"),
            "transportModel Newtonian;\n\nnu [0 2 -1 0 0 0 0] 1e-5;\n"
        );
        assert_eq!(
            read(&variants[1], "constant/transportProperties"),
            "transportModel Newtonian;\n\nnu [0 2 -1 0 0 0 0] 2e-5;\n"
        );
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&output_dir);
    }

    /// TOR-04-QSCqMYm (validation): an unknown parameter, a non-numeric value, and a missing
    /// project are each refused with a named problem and the next action.
    #[test]
    fn test_parse_refuses_unknown_parameters_and_bad_values_with_next_action() {
        let base = base_case("base-invalid");
        let err = parse_sweep_file(&write_sweep_file(
            &base,
            1,
            &["inlet_velocity = 3.0".to_string()],
        ))
        .unwrap_err();
        assert_eq!(
            err.0,
            "sweep file is invalid: combination 1 sets unknown parameter 'inlet_velocity'. Use \
             only end_time, delta_t, write_interval, kinematic_viscosity, then try again."
        );

        let err = parse_sweep_file(&write_sweep_file(
            &base,
            1,
            &["end_time = \"long\"".to_string()],
        ))
        .unwrap_err();
        assert!(err.0.contains("not a positive number"), "{err}");
        assert!(err.0.ends_with("then try again."), "{err}");

        let folder = unique_dir("no-project");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("sweep.toml"),
            "base_case = \"b\"\nconcurrency = 1\n[[combinations]]\nend_time = 1\n",
        )
        .unwrap();
        let err = parse_sweep_file(&folder.join("sweep.toml")).unwrap_err();
        assert!(err.0.contains("missing field `project`"), "{err}");
        assert!(
            err.0.ends_with("Fix the sweep file and try again."),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Item 12: a relative `base_case` resolves against the sweep file's own folder, not the
    /// current directory.
    #[test]
    fn test_relative_base_case_resolves_against_the_sweep_folder() {
        let folder = unique_dir("relative");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("sweep.toml"),
            "project = \"P.stokesfoam.json\"\nbase_case = \"cases/wing\"\nconcurrency = 1\n\
             [[combinations]]\nend_time = 1\n",
        )
        .unwrap();
        let sweep = parse_sweep_file(&folder.join("sweep.toml")).unwrap();
        assert_eq!(sweep.base_case, folder.join("cases/wing"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn test_set_top_level_entry_keeps_spacing_and_dimensions_and_refuses_missing_keys() {
        assert_eq!(
            set_top_level_entry(
                "endTime         1000;\nfunctions\n{\n    endTime 3;\n}\n",
                "endTime",
                "5"
            )
            .unwrap(),
            "endTime         5;\nfunctions\n{\n    endTime 3;\n}\n",
            "only the top-level entry changes"
        );
        assert_eq!(
            set_top_level_entry("nu [0 2 -1 0 0 0 0] 1e-05;\r\n", "nu", "2e-5").unwrap(),
            "nu [0 2 -1 0 0 0 0] 2e-5;\r\n"
        );
        assert_eq!(set_top_level_entry("endTimeX 1;\n", "endTime", "5"), None);
    }

    /// TOR-04-UKZ58Gn: a concurrency limit of 2 over 20 cases (one of which fails) never runs
    /// more than 2 at once, and the other 19 still complete.
    #[test]
    fn test_concurrency_limit_is_respected_and_one_failure_does_not_stop_the_rest() {
        let variants: Vec<PathBuf> = (0..20)
            .map(|i| unique_dir(&format!("case-{i:04}")))
            .collect();

        let concurrent_now = Arc::new(AtomicUsize::new(0));
        let max_concurrent = Arc::new(AtomicUsize::new(0));
        let concurrent_now_clone = Arc::clone(&concurrent_now);
        let max_concurrent_clone = Arc::clone(&max_concurrent);
        let progress = Arc::new(Mutex::new(Vec::new()));
        let progress_clone = Arc::clone(&progress);

        let report = run_sweep(
            &variants,
            2,
            &wsl2_bridge::OpenFoamInstallation::new(
                "Ubuntu",
                "/usr/lib/openfoam/openfoam2406",
                wsl2_bridge::OpenFoamVersion::V2406,
            ),
            move |index| {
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
            },
            move |event| progress_clone.lock().unwrap().push(event),
        );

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

        // Every case reported its start and its finish; the failure names its cause, and each
        // case carries its own start time.
        let progress = progress.lock().unwrap();
        assert_eq!(
            progress
                .iter()
                .filter(|e| matches!(e, SweepProgress::Started { .. }))
                .count(),
            20
        );
        let failed: Vec<&CaseOutcome> = progress
            .iter()
            .filter_map(|e| match e {
                SweepProgress::Finished(o) if o.failed => Some(o),
                _ => None,
            })
            .collect();
        assert_eq!(failed.len(), 1);
        assert_eq!(
            failed[0].failure.as_deref(),
            Some("WSL2 distribution 'Ubuntu' could not be reached")
        );
        let earliest = report.cases.iter().map(|c| c.started_at).min().unwrap();
        let latest = report.cases.iter().map(|c| c.started_at).max().unwrap();
        assert!(
            latest > earliest,
            "later cases start later than earlier ones"
        );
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

#[cfg(test)]
mod headless_meshing_tests {
    use super::*;
    use stub_backend::StubBackend;
    use wsl2_bridge::OpenFoamVersion;

    fn case_dir(label: &str, block_mesh: bool, meshed: bool) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-headless-mesh-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/controlDict"), "endTime 10;\n").unwrap();
        if block_mesh {
            std::fs::write(dir.join("system/blockMeshDict"), "// blocks\n").unwrap();
        }
        if meshed {
            std::fs::create_dir_all(dir.join("constant/polyMesh")).unwrap();
            std::fs::write(dir.join("constant/polyMesh/faces"), "()\n").unwrap();
        }
        dir
    }

    fn v11() -> OpenFoamInstallation {
        OpenFoamInstallation::new("Ubuntu", "/opt/openfoam11", OpenFoamVersion::V11)
    }

    /// TOR-04-MVwrYN1 / TOR-04-b7idm8a: an unmeshed headless case is meshed first with the
    /// resolved installation — blockMesh, then that version's solver — and its meshing log is
    /// written to `<case>/mesh.log` beside the solver's `run.log`.
    #[test]
    fn test_tor_04_mvwryn1_unmeshed_case_is_meshed_then_solved_with_the_installation() {
        let dir = case_dir("unmeshed", true, false);
        let backend = StubBackend::new()
            .with_program_output("blockMesh", vec!["Creating block mesh".to_string()])
            .with_exit_code(0);
        let observations = backend.observations();
        let report = run_sweep(
            std::slice::from_ref(&dir),
            1,
            &v11(),
            move |_| {
                // One backend per case; the closure is called once.
                Box::new(StubBackend::new().with_exit_code(0)) as Box<dyn Backend + Send>
            },
            |_| {},
        );
        // The sweep above used its own backend; drive this one directly for the order.
        let mut backend = backend;
        let mesh_log = mesh_if_unmeshed(&dir, &v11(), &mut backend).unwrap();
        let started: Vec<String> = observations
            .lock()
            .unwrap()
            .iter()
            .map(|o| o.launched.clone())
            .collect();
        assert_eq!(started, ["blockMesh"]);
        assert_eq!(mesh_log, Some(dir.join("mesh.log")));
        let log = std::fs::read_to_string(dir.join("mesh.log")).unwrap();
        assert!(log.starts_with("=== blockMesh ===\n"), "{log}");
        assert!(log.contains("Creating block mesh"), "{log}");

        let case = &report.cases[0];
        assert!(!case.failed, "{:?}", case.failure);
        assert_eq!(case.mesh_log_path, Some(dir.join("mesh.log")));
        assert_eq!(case.log_path, Some(dir.join("run.log")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The order inside one sweep case: blockMesh (and snappyHexMesh when the case has its
    /// dictionary) before the solver, all on the case's one backend, all in the installation's
    /// distribution.
    #[test]
    fn test_tor_04_mvwryn1_sweep_case_meshes_before_its_solver() {
        let dir = case_dir("order", true, false);
        std::fs::write(dir.join("system/snappyHexMeshDict"), "// snappy\n").unwrap();
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let record = std::sync::Arc::clone(&seen);
        run_sweep(
            std::slice::from_ref(&dir),
            1,
            &v11(),
            move |_| {
                let backend = StubBackend::new().with_exit_code(0);
                *record.lock().unwrap() = vec![backend.observations()];
                Box::new(backend) as Box<dyn Backend + Send>
            },
            |_| {},
        );
        let observations = seen.lock().unwrap()[0].clone();
        let started: Vec<(String, Vec<String>)> = observations
            .lock()
            .unwrap()
            .iter()
            .map(|o| (o.launched.clone(), o.args.clone()))
            .collect();
        let programs: Vec<&str> = started.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(programs, ["blockMesh", "snappyHexMesh", "foamRun"]);
        assert_eq!(started[1].1[0], "-overwrite");
        assert_eq!(started[2].1[..2], ["-solver", "incompressibleFluid"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A case that already has a mesh, or has no blockMeshDict, is not meshed.
    #[test]
    fn test_meshed_or_dictionaryless_case_is_not_meshed() {
        for (label, block, meshed) in [("meshed", true, true), ("nodict", false, false)] {
            let dir = case_dir(label, block, meshed);
            let mut backend = StubBackend::new().with_exit_code(0);
            assert_eq!(mesh_if_unmeshed(&dir, &v11(), &mut backend), Ok(None));
            assert!(backend.programs_started.is_empty(), "{label}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// A failed meshing stage fails the case, names the cause, and starts no solver.
    #[test]
    fn test_failed_meshing_fails_the_case_without_a_solver() {
        let dir = case_dir("fails", true, false);
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let record = std::sync::Arc::clone(&seen);
        let report = run_sweep(
            std::slice::from_ref(&dir),
            1,
            &v11(),
            move |_| {
                let backend = StubBackend::new().with_program_exit_code(
                    "blockMesh",
                    wsl2_bridge::OPENFOAM_ENV_MISSING_EXIT_CODE,
                );
                *record.lock().unwrap() = vec![backend.observations()];
                Box::new(backend) as Box<dyn Backend + Send>
            },
            |_| {},
        );
        let case = &report.cases[0];
        assert!(case.failed);
        let why = case.failure.clone().unwrap();
        assert!(why.starts_with("meshing failed:"), "{why}");
        assert!(why.contains("/opt/openfoam11/etc/bashrc"), "{why}");
        let observations = seen.lock().unwrap()[0].clone();
        assert_eq!(observations.lock().unwrap().len(), 1, "no solver started");
        assert!(dir.join("mesh.log").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
