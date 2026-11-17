//! A minimal JSON-lines change-history log — TOR-02-U0wFzhR requires a mesh-quality override to
//! be "record[ed] in the change history," but `crates/change-history` (the rich, UI-backed
//! rollback store) is explicitly scoped to Epic notBBDU, which depends on OD4mavv, which depends
//! on this epic — building the rich store here would preempt that epic's scope and create a
//! backwards dependency. This appends one JSON line per entry to
//! `<project_dir>/<project_name>.history.jsonl`, matching `CLAUDE.md`'s stated Storage
//! convention ("a JSON/TOML change-history log", PHY-35/PRJ-01). Epic notBBDU reads and extends
//! this same file rather than replacing it.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChangeLogEntry {
    pub timestamp: String,
    pub kind: String,
    pub description: String,
    pub justification: Option<String>,
}

/// An RFC 3339 (UTC) timestamp for `ChangeLogEntry::timestamp`. Hand-rolled (no new dependency
/// for one timestamp): converts seconds since the Unix epoch to a proleptic-Gregorian
/// year/month/day via the standard civil-from-days algorithm (Howard Hinnant's `chrono`-style
/// `civil_from_days`), which is correct for any date this application will ever log.
pub fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = (secs / 86_400) as i64;
    let time_of_day = secs % 86_400;
    let (hour, minute, second) = (
        time_of_day / 3600,
        (time_of_day / 60) % 60,
        time_of_day % 60,
    );
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Days since the Unix epoch (1970-01-01) to a (year, month, day) triple, proleptic Gregorian.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day)
}

pub fn append_entry(
    project_dir: &Path,
    project_name: &str,
    entry: &ChangeLogEntry,
) -> std::io::Result<()> {
    let path = project_dir.join(format!("{project_name}.history.jsonl"));
    let json = serde_json::to_string(entry)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)?;
    writeln!(file, "{json}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The epoch and one other well-known day count both convert to the right calendar date.
    #[test]
    fn test_civil_from_days_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }

    #[test]
    fn test_now_rfc3339_has_expected_shape() {
        let ts = now_rfc3339();
        assert_eq!(ts.len(), "2024-01-01T00:00:00Z".len());
        assert!(ts.ends_with('Z'));
    }

    /// TOR-02-U0wFzhR: appending twice produces exactly two lines, each a round-trippable entry
    /// — proves this is a true append, never an overwrite.
    #[test]
    fn test_append_entry_is_additive() {
        let dir =
            std::env::temp_dir().join(format!("stokesfoam-changelog-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let entry = ChangeLogEntry {
            timestamp: now_rfc3339(),
            kind: "mesh_quality_override".to_string(),
            description: "test".to_string(),
            justification: Some("first".to_string()),
        };
        append_entry(&dir, "demo", &entry).unwrap();
        let mut second = entry.clone();
        second.justification = Some("second".to_string());
        append_entry(&dir, "demo", &second).unwrap();

        let contents = std::fs::read_to_string(dir.join("demo.history.jsonl")).unwrap();
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines.len(), 2);
        let first: ChangeLogEntry = serde_json::from_str(lines[0]).unwrap();
        let second_read: ChangeLogEntry = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(first.justification, Some("first".to_string()));
        assert_eq!(second_read.justification, Some("second".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
