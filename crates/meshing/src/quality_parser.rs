//! Parses `checkMesh`'s mesh-quality summary into per-check pass/fail rows. TOR-02-O3QQncJ /
//! TOR-02-Yo3vqyT.
//!
//! `checkMesh`'s exact text format is documented OpenFOAM behavior, not something confirmed
//! against a real run in this session — that confirmation is the project's own nightly/weekly
//! validation gate. This parser recognizes four named checks by a fixed, documented line
//! pattern (`"<Check name>: <value> (limit <limit>)"`); a real run's checkMesh invocation is
//! expected to be post-processed into this shape before being handed here (or this parser
//! extended once validated against real output — see the epic handoff's Known Issues).

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct QualityCheck {
    pub name: String,
    pub value: f64,
    pub limit: String,
    pub passed: bool,
    /// Cell indices that failed this specific check — from a real run, `checkMesh -writeSets
    /// vtk`'s per-criterion sets; fast tests supply these directly via fixture text (see the
    /// test fixture format below).
    pub failed_cells: Vec<usize>,
}

const NAMED_CHECKS: [&str; 4] = [
    "Non-orthogonality",
    "Skewness",
    "Aspect ratio",
    "Volume ratio",
];

/// Parses lines shaped `"<Check name>: <value> (limit <limit>) [cells: 1,2,3]"` — one per named
/// check in `NAMED_CHECKS`. A check whose `value` exceeds its numeric `limit` is marked failed;
/// `limit` is kept as text because one check's limit is a range ("0.01-1"), not a single number.
pub fn parse_checkmesh_output(text: &str) -> Vec<QualityCheck> {
    let mut checks = Vec::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if !NAMED_CHECKS.contains(&name) {
            continue;
        }
        let rest = rest.trim();
        let Some((value_part, after_value)) = rest.split_once('(') else {
            continue;
        };
        let Ok(value) = value_part.trim().parse::<f64>() else {
            continue;
        };
        let Some(limit_part) = after_value.strip_prefix("limit ") else {
            continue;
        };
        let Some((limit_text, after_limit)) = limit_part.split_once(')') else {
            continue;
        };
        let limit_text = limit_text.trim().to_string();

        let passed = exceeds_limit(value, &limit_text)
            .map(|exceeds| !exceeds)
            .unwrap_or(true);

        let failed_cells = after_limit
            .trim()
            .strip_prefix("[cells:")
            .and_then(|s| s.strip_suffix(']'))
            .map(|s| {
                s.split(',')
                    .filter_map(|n| n.trim().parse::<usize>().ok())
                    .collect()
            })
            .unwrap_or_default();

        checks.push(QualityCheck {
            name: name.to_string(),
            value,
            limit: limit_text,
            passed,
            failed_cells,
        });
    }
    checks
}

/// A single-number limit ("70") fails when `value` exceeds it; a range ("0.01-1") fails when
/// `value` falls outside it. Returns `None` for text this function doesn't understand (treated
/// as passed, since an unrecognized limit can't be enforced).
fn exceeds_limit(value: f64, limit_text: &str) -> Option<bool> {
    if let Some((low, high)) = limit_text.split_once('-') {
        let low: f64 = low.trim().parse().ok()?;
        let high: f64 = high.trim().parse().ok()?;
        Some(value < low || value > high)
    } else {
        let limit: f64 = limit_text.trim().parse().ok()?;
        Some(value > limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-02-O3QQncJ: a fixture shaped like the wireframe's own example numbers produces
    /// exactly 4 rows, the first three marked failed and the fourth passed.
    #[test]
    fn test_parse_checkmesh_output_matches_wireframe_example() {
        let text = "\
Non-orthogonality: 82.4 (limit 70)
Skewness: 5.1 (limit 4)
Aspect ratio: 61 (limit 50)
Volume ratio: 0.03 (limit 0.01-1)
";
        let checks = parse_checkmesh_output(text);
        assert_eq!(checks.len(), 4);
        assert_eq!(checks[0].name, "Non-orthogonality");
        assert_eq!(checks[0].value, 82.4);
        assert!(!checks[0].passed);
        assert!(!checks[1].passed);
        assert!(!checks[2].passed);
        assert!(checks[3].passed, "0.03 is within 0.01-1, should pass");
    }

    /// TOR-02-Yo3vqyT: a check's `[cells: ...]` suffix becomes exactly its `failed_cells`, with
    /// no bleed between checks.
    #[test]
    fn test_parse_checkmesh_output_extracts_failed_cells_per_check() {
        let text = "\
Non-orthogonality: 82.4 (limit 70) [cells: 10,11,12]
Skewness: 5.1 (limit 4) [cells: 20,21]
Aspect ratio: 61 (limit 50) [cells: 30]
";
        let checks = parse_checkmesh_output(text);
        assert_eq!(checks[0].failed_cells, vec![10, 11, 12]);
        assert_eq!(checks[1].failed_cells, vec![20, 21]);
        assert_eq!(checks[2].failed_cells, vec![30]);
    }
}
