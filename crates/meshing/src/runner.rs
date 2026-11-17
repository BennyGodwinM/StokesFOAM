//! Drives `blockMesh`, then `snappyHexMesh`, then `checkMesh` in sequence over the `Backend`
//! trait, reporting progress and the failing stage, and honoring cancellation.
//! TOR-02-yyvFKQN / TOR-02-eWkXWt8 / TOR-02-8ZWRzWX.

use crate::quality_parser::{self, QualityCheck};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use wsl2_bridge::Backend;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MeshStage {
    BlockMesh,
    SnappyHexMesh,
    CheckMesh,
}

impl MeshStage {
    pub fn program(&self) -> &'static str {
        match self {
            MeshStage::BlockMesh => "blockMesh",
            MeshStage::SnappyHexMesh => "snappyHexMesh",
            MeshStage::CheckMesh => "checkMesh",
        }
    }
}

/// TOR-02-8ZWRzWX: the log, sliced to start at `stage`'s own `=== <program> ===` marker — so
/// opening this (rather than the full combined log) really does open the log *at* the failing
/// stage, not just somewhere in a file that happens to mention it. Falls back to the whole text
/// if the marker isn't found (should not happen for a stage that actually ran).
pub fn log_from_stage(log_text: &str, stage: MeshStage) -> &str {
    let marker = format!("=== {} ===", stage.program());
    log_text
        .find(&marker)
        .map(|i| &log_text[i..])
        .unwrap_or(log_text)
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MeshRunOutcome {
    /// `None` on success (every stage exited 0). `Some(stage)` names the first stage that
    /// failed; later stages never run.
    pub stage_failed: Option<MeshStage>,
    /// Combined output from every stage that ran, with a marker line before each stage so a
    /// viewer can scroll to the failing one.
    pub log_text: String,
    /// Parsed from `checkMesh`'s output — empty if `checkMesh` never ran (an earlier stage
    /// failed, or the run was cancelled).
    pub checks: Vec<QualityCheck>,
    pub cancelled: bool,
}

/// Runs `blockMesh`, `snappyHexMesh`, and `checkMesh` in `case_dir`, in sequence, polling
/// `backend` until each exits before starting the next. Checks `cancelled` between polls so a
/// long-running stage can be stopped promptly (TOR-02-eWkXWt8) rather than only at stage
/// boundaries.
pub fn run_mesh_sequence(
    backend: &mut (impl Backend + ?Sized),
    distribution: &str,
    case_dir: &Path,
    cancelled: &AtomicBool,
) -> MeshRunOutcome {
    let mut log_text = String::new();
    let mut checks = Vec::new();

    for stage in [
        MeshStage::BlockMesh,
        MeshStage::SnappyHexMesh,
        MeshStage::CheckMesh,
    ] {
        log_text.push_str(&format!("=== {} ===\n", stage.program()));

        let case_dir_arg = case_dir.to_string_lossy().into_owned();
        if backend
            .start(
                distribution,
                stage.program(),
                &["-case".to_string(), case_dir_arg],
            )
            .is_err()
        {
            return MeshRunOutcome {
                stage_failed: Some(stage),
                log_text,
                checks,
                cancelled: false,
            };
        }

        let exit_code = loop {
            if cancelled.load(Ordering::Relaxed) {
                let _ = backend.cancel();
                return MeshRunOutcome {
                    stage_failed: None,
                    log_text,
                    checks,
                    cancelled: true,
                };
            }
            for line in backend.poll_output() {
                log_text.push_str(&line);
                log_text.push('\n');
            }
            match backend.try_wait() {
                Some(Ok(code)) => break code,
                Some(Err(_)) => break -1,
                None => std::thread::sleep(std::time::Duration::from_millis(20)),
            }
        };
        for line in backend.poll_output() {
            log_text.push_str(&line);
            log_text.push('\n');
        }

        if exit_code != 0 {
            return MeshRunOutcome {
                stage_failed: Some(stage),
                log_text,
                checks,
                cancelled: false,
            };
        }

        if stage == MeshStage::CheckMesh {
            checks = quality_parser::parse_checkmesh_output(&log_text);
        }
    }

    MeshRunOutcome {
        stage_failed: None,
        log_text,
        checks,
        cancelled: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stub_backend::StubBackend;

    /// TOR-02-8ZWRzWX: slicing the combined log at a stage's marker drops everything before it
    /// — a real "open at the failing stage", not just a file that happens to contain it
    /// somewhere.
    #[test]
    fn test_log_from_stage_drops_earlier_stages() {
        let log = "=== blockMesh ===\nblockMesh output\n=== snappyHexMesh ===\nerror here\n";
        let sliced = log_from_stage(log, MeshStage::SnappyHexMesh);
        assert_eq!(sliced, "=== snappyHexMesh ===\nerror here\n");
        assert!(!sliced.contains("blockMesh output"));
    }

    /// TOR-02-yyvFKQN: a successful run progresses through all three stages and ends with no
    /// failed stage.
    #[test]
    fn test_successful_run_has_no_failed_stage() {
        let mut backend = StubBackend::new().with_exit_code(0);
        let outcome = run_mesh_sequence(
            &mut backend,
            "Ubuntu",
            Path::new("/tmp/case"),
            &AtomicBool::new(false),
        );
        assert_eq!(outcome.stage_failed, None);
        assert!(!outcome.cancelled);
    }

    /// TOR-02-8ZWRzWX: the backend reports a start-time failure (distribution unreachable) and
    /// the first stage attempted is reported as the failing one.
    #[test]
    fn test_unreachable_backend_reports_blockmesh_as_failed_stage() {
        let mut backend = StubBackend::forced_unreachable("Ubuntu");
        let outcome = run_mesh_sequence(
            &mut backend,
            "Ubuntu",
            Path::new("/tmp/case"),
            &AtomicBool::new(false),
        );
        assert_eq!(outcome.stage_failed, Some(MeshStage::BlockMesh));
    }

    /// TOR-02-eWkXWt8: setting the shared flag mid-run stops the sequence and reports
    /// `cancelled`, without reaching a later stage.
    #[test]
    fn test_cancelled_flag_stops_the_run() {
        let mut backend = StubBackend::new().with_delay_polls(1_000_000);
        let cancelled = AtomicBool::new(true);
        let outcome = run_mesh_sequence(&mut backend, "Ubuntu", Path::new("/tmp/case"), &cancelled);
        assert!(outcome.cancelled);
        assert_eq!(outcome.stage_failed, None);
    }
}
