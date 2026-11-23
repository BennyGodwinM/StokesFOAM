//! The simulation credibility record (NUM-15): mesh convergence, iterative convergence,
//! code-verification basis, and validation basis — every item always listed, a missing one
//! marked "Not Done" rather than left out. TOR-07-96GojK7 / TOR-07-vX3k9qZ / TOR-07-6iiNBJ9.

use crate::reference_library::{self, ReferenceCase};
use crate::study::ConvergenceStudy;
use run_control::history::{RunRecord, RunStatusRecord};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// The exact text a missing item shows (TOR-07-96GojK7).
pub const NOT_DONE: &str = "Not Done";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    MeshConvergence,
    IterativeConvergence,
    CodeVerificationBasis,
    ValidationBasis,
}

impl ItemKind {
    pub const ALL: [ItemKind; 4] = [
        ItemKind::MeshConvergence,
        ItemKind::IterativeConvergence,
        ItemKind::CodeVerificationBasis,
        ItemKind::ValidationBasis,
    ];

    /// The S-06 wireframe's row labels.
    pub fn label(self) -> &'static str {
        match self {
            ItemKind::MeshConvergence => "Mesh convergence (GCI)",
            ItemKind::IterativeConvergence => "Iterative convergence",
            ItemKind::CodeVerificationBasis => "Code verification basis",
            ItemKind::ValidationBasis => "Validation basis",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemStatus {
    Done(String),
    NotDone,
}

impl ItemStatus {
    pub fn text(&self) -> &str {
        match self {
            ItemStatus::Done(detail) => detail,
            ItemStatus::NotDone => NOT_DONE,
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self, ItemStatus::Done(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CredibilityItem {
    pub kind: ItemKind,
    pub status: ItemStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CredibilityRecord {
    pub run_id: String,
    /// Always all four items, in `ItemKind::ALL` order.
    pub items: Vec<CredibilityItem>,
}

impl CredibilityRecord {
    pub fn item(&self, kind: ItemKind) -> &CredibilityItem {
        self.items
            .iter()
            .find(|i| i.kind == kind)
            .expect("a credibility record always lists all four items")
    }

    /// TOR-07-6iiNBJ9: the record as plain-text report lines (heading, then one line per item).
    pub fn report_lines(&self) -> Vec<String> {
        let mut lines = vec![format!("Credibility record — run {}", self.run_id)];
        for item in &self.items {
            lines.push(format!("{}: {}", item.kind.label(), item.status.text()));
        }
        lines
    }
}

/// The library references the user has recorded for one run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunBases {
    pub code_verification: Option<String>,
    pub validation: Option<String>,
}

/// Every run's recorded bases, in `<project>.credibility.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CredibilityStore {
    pub runs: BTreeMap<String, RunBases>,
}

impl CredibilityStore {
    pub fn path(project_dir: &Path, project_name: &str) -> PathBuf {
        project_dir.join(format!("{project_name}.credibility.json"))
    }

    /// A missing file means no basis has been recorded yet; an unreadable one is an error.
    pub fn load(project_dir: &Path, project_name: &str) -> io::Result<Self> {
        let path = Self::path(project_dir, project_name);
        if !path.exists() {
            return Ok(Self::default());
        }
        project_store::atomic_write::load_json(&path)
    }

    pub fn save(&self, project_dir: &Path, project_name: &str) -> io::Result<()> {
        project_store::atomic_write::save_json(&Self::path(project_dir, project_name), self)
    }

    pub fn bases_for(&self, run_id: &str) -> RunBases {
        self.runs.get(run_id).cloned().unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownReference(pub String);

impl std::fmt::Display for UnknownReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the credibility record cites reference case '{}', which is not in the validation \
             library",
            self.0
        )
    }
}

/// TOR-07-vX3k9qZ: a cited reference shows its name, its data source, and its stated tolerance.
pub fn reference_text(r: &ReferenceCase) -> String {
    format!(
        "Library: {} — data source: {}; tolerance: {}",
        r.name, r.data_source, r.tolerance
    )
}

fn basis_status(id: &Option<String>) -> Result<ItemStatus, UnknownReference> {
    match id {
        None => Ok(ItemStatus::NotDone),
        Some(id) => reference_library::find(id)
            .map(|r| ItemStatus::Done(reference_text(r)))
            .ok_or_else(|| UnknownReference(id.clone())),
    }
}

/// TOR-07-96GojK7: builds the four-item record for `run`. Mesh convergence comes from `study`
/// — the latest completed convergence study that covers this run (`StudyStore::
/// latest_completed_for_run`), and is Not Done for a study covering any other run or none
/// (issue #40); iterative convergence from
/// the run's own status (only a run that met its convergence criteria counts); the two bases
/// from the references recorded for the run.
pub fn build_record(
    run: &RunRecord,
    study: Option<&ConvergenceStudy>,
    bases: &RunBases,
) -> Result<CredibilityRecord, UnknownReference> {
    // Issue #40: only a study that covers this very run counts — a study of the same case made
    // for another run (another mesh, or a run solved since) does not.
    let covers_run = |s: &&ConvergenceStudy| s.run_id.as_deref() == Some(run.id.as_str());
    let mesh = match study.filter(|s| s.is_complete()).filter(covers_run) {
        Some(s) => {
            let first = &s.results[0];
            ItemStatus::Done(format!(
                "Done — {:.1}% ({}), verdict {} (tolerance {}%)",
                first.gci.gci_fine21 * 100.0,
                first.quantity.label(),
                if first.verdict.pass { "Pass" } else { "Fail" },
                s.tolerance_percent
            ))
        }
        None => ItemStatus::NotDone,
    };
    let iterative = if run.status == RunStatusRecord::Converged {
        ItemStatus::Done("Done".to_string())
    } else {
        ItemStatus::NotDone
    };
    let statuses = [
        mesh,
        iterative,
        basis_status(&bases.code_verification)?,
        basis_status(&bases.validation)?,
    ];
    Ok(CredibilityRecord {
        run_id: run.id.clone(),
        items: ItemKind::ALL
            .into_iter()
            .zip(statuses)
            .map(|(kind, status)| CredibilityItem { kind, status })
            .collect(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::gci::{compute_gci, GciInput, SAFETY_FACTOR_THREE_GRID};
    use crate::study::{OutputQuantity, QuantityResult, RefinementRatio};
    use crate::verdict::{asymptotic_range_check, verdict};
    use run_control::history::RunSource;

    pub fn converged_run(id: &str) -> RunRecord {
        RunRecord {
            id: id.to_string(),
            started_at: "2026-11-18T10:00:00Z".to_string(),
            status: RunStatusRecord::Converged,
            source: RunSource::Interactive,
            log_path: None,
            locked: false,
            case_dir: None,
            final_iteration: None,
        }
    }

    /// A completed study on the Celik 2008 published data (GCI 2.18 %, tolerance 3 %).
    pub fn completed_study(base: &Path) -> ConvergenceStudy {
        let mut s = ConvergenceStudy::new(
            1,
            base,
            [base.join("0"), base.join("1"), base.join("2")],
            RefinementRatio::Sqrt2,
            vec![OutputQuantity::Cd],
            3.0,
        );
        let gci = compute_gci(
            &GciInput {
                cell_counts: [18_000, 8_000, 4_500],
                values: [6.063, 5.972, 5.863],
                dimension: 2,
            },
            SAFETY_FACTOR_THREE_GRID,
        )
        .unwrap();
        s.results = vec![QuantityResult {
            quantity: OutputQuantity::Cd,
            gci,
            verdict: verdict(gci.gci_fine21, 3.0).unwrap(),
            asymptotic: asymptotic_range_check(gci.asymptotic_ratio),
        }];
        // Issue #40: the study covers run-7, the run the record tests open.
        s.covering(Some("run-7".to_string()))
    }

    /// Issue #40: a completed study counts as mesh convergence only for the run it covers; the
    /// record of any other run — and of every run, for a study that covers none — shows
    /// Mesh convergence as Not Done.
    #[test]
    fn test_issue_40_mesh_convergence_done_only_for_the_covered_run() {
        let study = completed_study(Path::new("case"));
        let bases = RunBases::default();
        let covered = build_record(&converged_run("run-7"), Some(&study), &bases).unwrap();
        assert!(covered.item(ItemKind::MeshConvergence).status.is_done());
        let other = build_record(&converged_run("run-3"), Some(&study), &bases).unwrap();
        assert_eq!(
            other.item(ItemKind::MeshConvergence).status,
            ItemStatus::NotDone
        );
        let uncovered = study.clone().covering(None);
        let record = build_record(&converged_run("run-7"), Some(&uncovered), &bases).unwrap();
        assert_eq!(
            record.item(ItemKind::MeshConvergence).status,
            ItemStatus::NotDone
        );
    }

    /// TOR-07-96GojK7: Given a run with mesh convergence and iterative convergence complete,
    /// but no validation basis recorded, When the record is opened, Then it lists mesh
    /// convergence, iterative convergence, code verification basis, and validation basis, And
    /// validation basis is "Not Done".
    #[test]
    fn test_tor_07_96gojk7_missing_validation_basis_marked_not_done() {
        let study = completed_study(Path::new("case"));
        let bases = RunBases {
            code_verification: Some("roache-gci".to_string()),
            validation: None,
        };
        let record = build_record(&converged_run("run-7"), Some(&study), &bases).unwrap();
        let labels: Vec<_> = record.items.iter().map(|i| i.kind.label()).collect();
        assert_eq!(
            labels,
            [
                "Mesh convergence (GCI)",
                "Iterative convergence",
                "Code verification basis",
                "Validation basis"
            ]
        );
        assert!(record.item(ItemKind::MeshConvergence).status.is_done());
        assert!(record
            .item(ItemKind::MeshConvergence)
            .status
            .text()
            .starts_with("Done — 2.2% (Cd)"));
        assert_eq!(
            record.item(ItemKind::IterativeConvergence).status,
            ItemStatus::Done("Done".to_string())
        );
        assert_eq!(
            record.item(ItemKind::ValidationBasis).status.text(),
            "Not Done"
        );
    }

    #[test]
    fn test_record_with_nothing_done_still_lists_all_four_items() {
        let mut run = converged_run("run-1");
        run.status = RunStatusRecord::Finished;
        let record = build_record(&run, None, &RunBases::default()).unwrap();
        assert_eq!(record.items.len(), 4);
        assert!(record.items.iter().all(|i| i.status.text() == NOT_DONE));
    }

    /// TOR-07-vX3k9qZ: Given a record whose code-verification basis cites a library reference
    /// case, When it is displayed, Then the cited case shows its data source and its stated
    /// tolerance.
    #[test]
    fn test_tor_07_vx3k9qz_cited_reference_shows_data_source_and_tolerance() {
        let bases = RunBases {
            code_verification: Some("roache-gci".to_string()),
            validation: Some("flat-plate-forces".to_string()),
        };
        let record = build_record(&converged_run("run-7"), None, &bases).unwrap();
        let code = record
            .item(ItemKind::CodeVerificationBasis)
            .status
            .text()
            .to_string();
        assert!(code.contains("data source: Celik et al. 2008"), "{code}");
        assert!(code.contains("tolerance: 1% on the GCI"), "{code}");
        let validation = record
            .item(ItemKind::ValidationBasis)
            .status
            .text()
            .to_string();
        assert!(validation.contains("data source: Analytic flat-plate force coefficients"));
        assert!(validation.contains("tolerance: 1% on the force coefficients"));
    }

    #[test]
    fn test_unknown_reference_is_a_named_error() {
        let bases = RunBases {
            code_verification: Some("made-up".to_string()),
            validation: None,
        };
        assert_eq!(
            build_record(&converged_run("r"), None, &bases),
            Err(UnknownReference("made-up".to_string()))
        );
    }

    /// TOR-07-6iiNBJ9: the report lines carry every item.
    #[test]
    fn test_tor_07_6iinbj9_report_lines_carry_every_item() {
        let record = build_record(&converged_run("run-7"), None, &RunBases::default()).unwrap();
        let lines = record.report_lines();
        assert_eq!(lines[0], "Credibility record — run run-7");
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[4], "Validation basis: Not Done");
    }

    #[test]
    fn test_credibility_store_round_trip() {
        let dir = crate::study::tests::unique_dir("cred-store");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            CredibilityStore::load(&dir, "p").unwrap(),
            CredibilityStore::default()
        );
        let mut store = CredibilityStore::default();
        store.runs.insert(
            "run-1".to_string(),
            RunBases {
                code_verification: Some("roache-gci".to_string()),
                validation: None,
            },
        );
        store.save(&dir, "p").unwrap();
        assert_eq!(CredibilityStore::load(&dir, "p").unwrap(), store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
