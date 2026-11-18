//! Drives `blockMesh`, then `decomposePar` → `snappyHexMesh -parallel` → `reconstructParMesh`,
//! then `checkMesh` in sequence over the `Backend` trait, reporting progress and the failing
//! stage, and honoring cancellation. TOR-02-yyvFKQN / TOR-02-eWkXWt8 / TOR-02-8ZWRzWX /
//! TOR-02-beIdTso / TOR-02-5cX7LFj.

use crate::layer_coverage::{self, LayerCoverage};
use crate::quality_parser::{self, QualityCheck};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use wsl2_bridge::Backend;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MeshStage {
    BlockMesh,
    /// TOR-02-beIdTso: splits the case into `processor0..processor(n-1)` ahead of the parallel
    /// `snappyHexMesh` run.
    DecomposePar,
    SnappyHexMesh,
    /// TOR-02-beIdTso: merges the parallel run's per-processor mesh back into one mesh at the
    /// case root, before `checkMesh` runs against it.
    ReconstructParMesh,
    CheckMesh,
}

impl MeshStage {
    pub fn program(&self) -> &'static str {
        match self {
            MeshStage::BlockMesh => "blockMesh",
            MeshStage::DecomposePar => "decomposePar",
            MeshStage::SnappyHexMesh => "snappyHexMesh",
            MeshStage::ReconstructParMesh => "reconstructParMesh",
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
    /// TOR-02-5cX7LFj: parsed from the layer-addition log — empty if layer addition never ran or
    /// produced no named rows.
    pub layer_coverage: Vec<LayerCoverage>,
    pub cancelled: bool,
}

/// Runs `blockMesh`, then (TOR-02-beIdTso) `decomposePar` → `snappyHexMesh -parallel` on
/// `num_cores` processes → `reconstructParMesh`, then `checkMesh`, in `case_dir`, in sequence,
/// polling `backend` until each exits before starting the next. Checks `cancelled` between polls
/// so a long-running stage can be stopped promptly (TOR-02-eWkXWt8) rather than only at stage
/// boundaries. `num_cores` of 1 still goes through decompose/reconstruct — a degenerate but
/// correct single-processor "parallel" run — so there is exactly one code path regardless of
/// core count.
pub fn run_mesh_sequence(
    backend: &mut (impl Backend + ?Sized),
    distribution: &str,
    case_dir: &Path,
    num_cores: u32,
    cancelled: &AtomicBool,
) -> MeshRunOutcome {
    let num_cores = num_cores.max(1);
    if let Err(e) = case_writer::dict_writer::write_decompose_par_dict(case_dir, num_cores) {
        return MeshRunOutcome {
            stage_failed: Some(MeshStage::DecomposePar),
            log_text: format!("could not write decomposeParDict: {e}\n"),
            checks: Vec::new(),
            layer_coverage: Vec::new(),
            cancelled: false,
        };
    }

    let mut log_text = String::new();
    let mut checks = Vec::new();

    for stage in [
        MeshStage::BlockMesh,
        MeshStage::DecomposePar,
        MeshStage::SnappyHexMesh,
        MeshStage::ReconstructParMesh,
        MeshStage::CheckMesh,
    ] {
        log_text.push_str(&format!("=== {} ===\n", stage.program()));

        let case_dir_arg = case_dir.to_string_lossy().into_owned();
        let start_result = if stage == MeshStage::SnappyHexMesh {
            log_text.push_str(&format!(
                "Running snappyHexMesh in parallel on {num_cores} processes\n"
            ));
            backend.start(
                distribution,
                "mpirun",
                &[
                    "-np".to_string(),
                    num_cores.to_string(),
                    "snappyHexMesh".to_string(),
                    "-parallel".to_string(),
                    "-case".to_string(),
                    case_dir_arg,
                ],
            )
        } else {
            backend.start(
                distribution,
                stage.program(),
                &["-case".to_string(), case_dir_arg],
            )
        };
        if start_result.is_err() {
            let layer_coverage = layer_coverage::parse_layer_addition_log(&log_text);
            return MeshRunOutcome {
                stage_failed: Some(stage),
                log_text,
                checks,
                layer_coverage,
                cancelled: false,
            };
        }

        let exit_code = loop {
            if cancelled.load(Ordering::Relaxed) {
                let _ = backend.cancel();
                let layer_coverage = layer_coverage::parse_layer_addition_log(&log_text);
                return MeshRunOutcome {
                    stage_failed: None,
                    log_text,
                    checks,
                    layer_coverage,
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
            let layer_coverage = layer_coverage::parse_layer_addition_log(&log_text);
            return MeshRunOutcome {
                stage_failed: Some(stage),
                log_text,
                checks,
                layer_coverage,
                cancelled: false,
            };
        }

        if stage == MeshStage::CheckMesh {
            checks = quality_parser::parse_checkmesh_output(&log_text);
        }
    }

    let layer_coverage = layer_coverage::parse_layer_addition_log(&log_text);
    MeshRunOutcome {
        stage_failed: None,
        log_text,
        checks,
        layer_coverage,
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

    fn unique_case_dir(label: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering as O};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, O::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-runner-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// TOR-02-yyvFKQN: a successful run progresses through all five stages and ends with no
    /// failed stage.
    #[test]
    fn test_successful_run_has_no_failed_stage() {
        let dir = unique_case_dir("success");
        std::fs::create_dir_all(&dir).unwrap();
        let mut backend = StubBackend::new().with_exit_code(0);
        let outcome = run_mesh_sequence(&mut backend, "Ubuntu", &dir, 1, &AtomicBool::new(false));
        assert_eq!(outcome.stage_failed, None);
        assert!(!outcome.cancelled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-02-8ZWRzWX: the backend reports a start-time failure (distribution unreachable) and
    /// the first stage attempted is reported as the failing one.
    #[test]
    fn test_unreachable_backend_reports_blockmesh_as_failed_stage() {
        let dir = unique_case_dir("unreachable");
        std::fs::create_dir_all(&dir).unwrap();
        let mut backend = StubBackend::forced_unreachable("Ubuntu");
        let outcome = run_mesh_sequence(&mut backend, "Ubuntu", &dir, 1, &AtomicBool::new(false));
        assert_eq!(outcome.stage_failed, Some(MeshStage::BlockMesh));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-02-eWkXWt8: setting the shared flag mid-run stops the sequence and reports
    /// `cancelled`, without reaching a later stage.
    #[test]
    fn test_cancelled_flag_stops_the_run() {
        let dir = unique_case_dir("cancel");
        std::fs::create_dir_all(&dir).unwrap();
        let mut backend = StubBackend::new().with_delay_polls(1_000_000);
        let cancelled = AtomicBool::new(true);
        let outcome = run_mesh_sequence(&mut backend, "Ubuntu", &dir, 1, &cancelled);
        assert!(outcome.cancelled);
        assert_eq!(outcome.stage_failed, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-02-beIdTso: the case is decomposed into exactly `num_cores` processor directories
    /// before `snappyHexMesh` starts, the log names the process count, and the mesh is
    /// reconstructed at the case root before `checkMesh` (and so before the Mesh Check table is
    /// populated).
    #[test]
    fn test_parallel_mesh_decomposes_runs_parallel_and_reconstructs() {
        let dir = unique_case_dir("parallel");
        std::fs::create_dir_all(&dir).unwrap();
        let mut backend = StubBackend::new()
            .with_exit_code(0)
            .with_simulated_decomposition(4, "constant/polyMesh");

        let outcome = run_mesh_sequence(&mut backend, "Ubuntu", &dir, 4, &AtomicBool::new(false));

        assert_eq!(outcome.stage_failed, None);
        for i in 0..4 {
            assert!(
                dir.join(format!("processor{i}")).exists(),
                "processor{i} should exist before snappyHexMesh started"
            );
        }
        assert!(dir.join("constant/polyMesh").exists());
        assert!(outcome
            .log_text
            .contains("Running snappyHexMesh in parallel on 4 processes"));

        // decomposePar ran before snappyHexMesh, which ran before reconstructParMesh, which ran
        // before checkMesh.
        let programs: Vec<&str> = backend
            .programs_started
            .iter()
            .map(|(p, _)| p.as_str())
            .collect();
        assert_eq!(
            programs,
            vec![
                "blockMesh",
                "decomposePar",
                "mpirun",
                "reconstructParMesh",
                "checkMesh"
            ]
        );

        let decompose_dict =
            std::fs::read_to_string(dir.join("system/decomposeParDict")).unwrap();
        assert!(decompose_dict.contains("numberOfSubdomains 4;"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-02-5cX7LFj: a layer-addition log naming two patches produces matching Layer Coverage
    /// rows in the outcome.
    #[test]
    fn test_layer_coverage_rows_are_parsed_from_the_log() {
        let dir = unique_case_dir("layers");
        std::fs::create_dir_all(&dir).unwrap();
        let mut backend = StubBackend::new().with_exit_code(0).with_output(vec![
            "Layer addition".to_string(),
            "wing: 97.3% of faces have full layer coverage".to_string(),
            "fuselage: 88.1% of faces have full layer coverage".to_string(),
        ]);

        let outcome = run_mesh_sequence(&mut backend, "Ubuntu", &dir, 1, &AtomicBool::new(false));

        assert_eq!(outcome.stage_failed, None);
        assert_eq!(outcome.layer_coverage.len(), 2);
        assert_eq!(outcome.layer_coverage[0].patch, "wing");
        assert_eq!(outcome.layer_coverage[0].percent, 97.3);
        assert_eq!(outcome.layer_coverage[1].patch, "fuselage");
        assert_eq!(outcome.layer_coverage[1].percent, 88.1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
