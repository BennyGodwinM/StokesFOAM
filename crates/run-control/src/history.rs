//! TOR-04-5XAwmFI: one Run History shared by interactive and headless runs. Persisted as a
//! single JSON array (not an append-only log) via `project_store::atomic_write`, since a run's
//! status is updated in place as it progresses (Running → Converged/Finished/Failed/Stopped).

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunStatusRecord {
    Running,
    Converged,
    Finished,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunSource {
    Interactive,
    /// Names the sweep script that started it (e.g. `"sweep.toml"`).
    Headless(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    /// RFC3339.
    pub started_at: String,
    pub status: RunStatusRecord,
    pub source: RunSource,
    /// Where this run's full solver log was written — `None` until the run finishes.
    pub log_path: Option<PathBuf>,
    /// TOR-08-HqCeiax: a locked run refuses Re-run and Delete. Persisted with the history;
    /// histories written before locking existed read as unlocked.
    #[serde(default)]
    pub locked: bool,
    /// TOR-04-5XAwmFI: the case directory this run solved — an interactive run's case, or a
    /// headless sweep's own case variant. Its log is opened only from inside this directory.
    /// Histories written before this field existed read as `None`.
    #[serde(default)]
    pub case_dir: Option<PathBuf>,
    /// The solver iteration the run ended at (for a converged run, the iteration convergence
    /// was reached) — S-05's "Run N · Converged at iteration N" line. Histories written
    /// before this field existed, and runs that never iterated, read as `None`.
    #[serde(default)]
    pub final_iteration: Option<u32>,
    /// REL-11: while the run is Running, the solver process it waits on (kept running when the
    /// app stops) — what the next start of the app reconnects to. Cleared once the run ends.
    /// Histories written before this field existed read as `None`.
    #[serde(default)]
    pub solver_process: Option<SolverProcessRecord>,
}

/// REL-11: a detached solver process as the Run History keeps it (see
/// `wsl2_bridge::DetachedProcess`), with the run's core count (a parallel run reconstructs
/// once the reconnected solver ends).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SolverProcessRecord {
    pub pid: u32,
    pub program: String,
    /// The solver's log file, as its path inside the WSL2 distribution.
    pub log: String,
    /// The file the solver's exit code is written to, as its path inside the distribution.
    pub exit_file: String,
    pub num_cores: u32,
}

impl SolverProcessRecord {
    pub fn new(process: &wsl2_bridge::DetachedProcess, num_cores: u32) -> Self {
        Self {
            pid: process.pid,
            program: process.program.clone(),
            log: process.files.log.clone(),
            exit_file: process.files.exit_file.clone(),
            num_cores,
        }
    }

    pub fn process(&self) -> wsl2_bridge::DetachedProcess {
        wsl2_bridge::DetachedProcess {
            pid: self.pid,
            program: self.program.clone(),
            files: wsl2_bridge::RunFiles {
                log: self.log.clone(),
                exit_file: self.exit_file.clone(),
            },
        }
    }
}

impl RunStatusRecord {
    /// The human text the Run History table shows for this status.
    pub fn label(&self) -> &'static str {
        match self {
            RunStatusRecord::Running => "Running",
            RunStatusRecord::Converged => "Converged",
            RunStatusRecord::Finished => "Finished (not converged)",
            RunStatusRecord::Failed => "Failed",
            RunStatusRecord::Stopped => "Stopped",
        }
    }
}

/// TOR-04-5XAwmFI: the one Run History file of project `name` in `project_dir` —
/// `<project_dir>/<name>.runs.json`. The GUI and a headless sweep naming the same project both
/// read and write exactly this file, so interactive and headless runs share one table.
pub fn history_file_for_project(project_dir: &Path, name: &str) -> PathBuf {
    project_dir.join(history_file_name(name))
}

/// `<name>.runs.json` — the Run History file name for project `name`.
pub fn history_file_name(name: &str) -> String {
    format!("{name}.runs.json")
}

impl RunRecord {
    /// This record's lock semantics, as `project_store::run_lock::Run`.
    pub fn lock_state(&self) -> project_store::run_lock::Run {
        project_store::run_lock::Run {
            id: self.id.clone(),
            locked: self.locked,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunHistory {
    pub records: Vec<RunRecord>,
}

impl RunHistory {
    pub fn push(&mut self, record: RunRecord) {
        self.records.push(record);
    }

    pub fn update_status(&mut self, id: &str, status: RunStatusRecord, log_path: Option<PathBuf>) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.status = status;
            if log_path.is_some() {
                record.log_path = log_path;
            }
        }
    }

    /// REL-11: records (or, with `None`, clears) the solver process run `id` waits on.
    pub fn set_solver_process(&mut self, id: &str, process: Option<SolverProcessRecord>) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.solver_process = process;
        }
    }

    /// REL-11: the newest Running run of `case_dir` with a recorded solver process — the one a
    /// start of the app reconnects to.
    pub fn reattachable(&self, case_dir: &Path) -> Option<&RunRecord> {
        self.records.iter().rev().find(|r| {
            r.status == RunStatusRecord::Running
                && r.solver_process.is_some()
                && r.case_dir.as_deref() == Some(case_dir)
        })
    }

    /// Records the iteration run `id` ended at (see `RunRecord::final_iteration`).
    pub fn set_final_iteration(&mut self, id: &str, iteration: Option<u32>) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.final_iteration = iteration;
        }
    }

    /// TOR-08-HqCeiax: sets run `id`'s lock flag. Returns `false` if no such run exists.
    pub fn set_locked(&mut self, id: &str, locked: bool) -> bool {
        match self.records.iter_mut().find(|r| r.id == id) {
            Some(record) => {
                record.locked = locked;
                true
            }
            None => false,
        }
    }

    /// TOR-08-HqCeiax: removes run `id` from the history — refused (nothing removed) when the
    /// run is locked. Removing an id that does not exist is a no-op.
    pub fn delete(&mut self, id: &str) -> Result<(), project_store::run_lock::RunLockedError> {
        if let Some(record) = self.records.iter().find(|r| r.id == id) {
            record.lock_state().attempt_delete()?;
        }
        self.records.retain(|r| r.id != id);
        Ok(())
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        project_store::atomic_write::save_json(path, self)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        project_store::atomic_write::load_json(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_path(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-run-history-test-{label}-{}-{n}.json",
            std::process::id()
        ))
    }

    /// TOR-04-5XAwmFI: 2 headless runs and 1 interactive run all appear, each with its source.
    #[test]
    fn test_history_lists_interactive_and_headless_runs_with_source_and_log_path() {
        let mut history = RunHistory::default();
        history.push(RunRecord {
            id: "run-1".to_string(),
            started_at: "2026-11-17T09:14:00Z".to_string(),
            status: RunStatusRecord::Converged,
            source: RunSource::Interactive,
            log_path: Some(PathBuf::from("case/run-1.log")),
            locked: false,
            case_dir: None,
            final_iteration: None,
            solver_process: None,
        });
        history.push(RunRecord {
            id: "run-2".to_string(),
            started_at: "2026-11-16T23:01:00Z".to_string(),
            status: RunStatusRecord::Converged,
            source: RunSource::Headless("sweep.toml".to_string()),
            log_path: Some(PathBuf::from("case/run-2.log")),
            locked: false,
            case_dir: None,
            final_iteration: None,
            solver_process: None,
        });
        history.push(RunRecord {
            id: "run-3".to_string(),
            started_at: "2026-11-16T23:02:00Z".to_string(),
            status: RunStatusRecord::Converged,
            source: RunSource::Headless("sweep.toml".to_string()),
            log_path: Some(PathBuf::from("case/run-3.log")),
            locked: false,
            case_dir: None,
            final_iteration: None,
            solver_process: None,
        });

        assert_eq!(history.records.len(), 3);
        assert_eq!(history.records[0].source, RunSource::Interactive);
        assert_eq!(
            history.records[1].source,
            RunSource::Headless("sweep.toml".to_string())
        );
        assert!(history.records.iter().all(|r| r.log_path.is_some()));
    }

    /// Round-trips through `save`/`load` exactly, including an in-place status update.
    #[test]
    fn test_save_then_load_round_trips_records() {
        let path = unique_path("roundtrip");
        let mut history = RunHistory::default();
        history.push(RunRecord {
            id: "run-1".to_string(),
            started_at: "2026-11-17T09:14:00Z".to_string(),
            status: RunStatusRecord::Running,
            source: RunSource::Interactive,
            log_path: None,
            locked: true,
            case_dir: None,
            final_iteration: None,
            solver_process: None,
        });
        history.update_status(
            "run-1",
            RunStatusRecord::Converged,
            Some(PathBuf::from("case/run-1.log")),
        );
        history.save(&path).unwrap();

        let loaded = RunHistory::load(&path).unwrap();
        assert_eq!(loaded, history);
        assert_eq!(loaded.records[0].status, RunStatusRecord::Converged);
        assert!(loaded.records[0].locked, "the lock flag must persist");

        let _ = std::fs::remove_file(&path);
    }

    /// TOR-08-HqCeiax: a locked run is not deleted; an unlocked one is.
    #[test]
    fn test_delete_refuses_locked_run() {
        let mut history = RunHistory::default();
        history.push(RunRecord {
            id: "run-1".to_string(),
            started_at: "2026-11-17T09:14:00Z".to_string(),
            status: RunStatusRecord::Converged,
            source: RunSource::Interactive,
            log_path: None,
            locked: false,
            case_dir: None,
            final_iteration: None,
            solver_process: None,
        });
        assert!(history.set_locked("run-1", true));
        assert_eq!(
            history.delete("run-1").unwrap_err().to_string(),
            "this run is locked"
        );
        assert_eq!(history.records.len(), 1);
        history.set_locked("run-1", false);
        assert_eq!(history.delete("run-1"), Ok(()));
        assert!(history.records.is_empty());
    }

    /// A history written before the lock flag existed still loads, as unlocked.
    #[test]
    fn test_history_without_lock_field_loads_unlocked() {
        let json = r#"{"records":[{"id":"run-1","started_at":"x","status":"Converged","source":"Interactive","log_path":null}]}"#;
        let history: RunHistory = serde_json::from_str(json).unwrap();
        assert!(!history.records[0].locked);
    }
}
