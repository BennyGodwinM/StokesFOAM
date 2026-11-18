//! Reads a time directory's result field files (`U`, `p`, `k`, `epsilon`), each in OpenFOAM's
//! ASCII `internalField` format — `uniform <value>;` or `nonuniform List<scalar|vector>\nN\n(...)\n;`.
//! TOR-05-jOrfkkV / TOR-05-NdYX1ws.

use crate::poly_mesh::{find_count_and_list_body, strip_comments};
use crate::PostProcessingError;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldValue {
    Scalar(f64),
    Vector([f64; 3]),
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldData {
    Uniform(FieldValue),
    NonUniform(Vec<FieldValue>),
}

impl FieldData {
    pub fn value_at(&self, cell_index: usize) -> Option<FieldValue> {
        match self {
            FieldData::Uniform(v) => Some(*v),
            FieldData::NonUniform(values) => values.get(cell_index).copied(),
        }
    }
}

fn parse_value(text: &str) -> Result<FieldValue, PostProcessingError> {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        let coords: Vec<f64> = inner
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if coords.len() != 3 {
            return Err(PostProcessingError::Incomplete);
        }
        Ok(FieldValue::Vector([coords[0], coords[1], coords[2]]))
    } else {
        text.parse::<f64>()
            .map(FieldValue::Scalar)
            .map_err(|_| PostProcessingError::Incomplete)
    }
}

pub fn parse_field_file(text: &str) -> Result<FieldData, PostProcessingError> {
    let cleaned = strip_comments(text);
    let idx = cleaned
        .find("internalField")
        .ok_or(PostProcessingError::Incomplete)?;
    let rest = cleaned[idx + "internalField".len()..].trim_start();

    if let Some(after) = rest.strip_prefix("uniform") {
        let value_text = after
            .trim_start()
            .split(';')
            .next()
            .ok_or(PostProcessingError::Incomplete)?;
        return Ok(FieldData::Uniform(parse_value(value_text)?));
    }
    if let Some(after) = rest.strip_prefix("nonuniform") {
        let (count, body) =
            find_count_and_list_body(after).ok_or(PostProcessingError::Incomplete)?;
        let mut values = Vec::new();
        for line in body.lines() {
            values.push(parse_value(line)?);
        }
        if values.len() != count {
            return Err(PostProcessingError::Incomplete);
        }
        return Ok(FieldData::NonUniform(values));
    }
    Err(PostProcessingError::Incomplete)
}

/// TOR-05-jOrfkkV: "the final time directory" is whichever numerically-named subdirectory
/// sorts highest — parsed as `f64` so both integer (`"1000"`) and decimal (`"0.015"`) time
/// names sort correctly; `constant`/`system`/non-numeric directories are skipped.
pub fn find_latest_time_dir(case_dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(f64, PathBuf)> = None;
    for entry in std::fs::read_dir(case_dir).ok()?.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name();
        let Ok(time) = name.to_string_lossy().parse::<f64>() else {
            continue;
        };
        if best.as_ref().is_none_or(|(best_time, _)| time > *best_time) {
            best = Some((time, entry.path()));
        }
    }
    best.map(|(_, path)| path)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultFields {
    pub fields: BTreeMap<String, FieldData>,
}

const FIELD_NAMES: [&str; 4] = ["U", "p", "k", "epsilon"];

/// TOR-05-NdYX1ws: no field files at all, or one that fails to parse (a truncated mid-write
/// file), is `PostProcessingError::Incomplete` — never a panic, per the risk register's
/// warning about reading solver output while it's still being written.
pub fn read_result_fields(time_dir: &Path) -> Result<ResultFields, PostProcessingError> {
    let mut fields = BTreeMap::new();
    for name in FIELD_NAMES {
        let path = time_dir.join(name);
        if !path.exists() {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|_| PostProcessingError::Incomplete)?;
        fields.insert(name.to_string(), parse_field_file(&text)?);
    }
    if fields.is_empty() {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(ResultFields { fields })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-post-processing-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    const P_UNIFORM: &str = "\
FoamFile
{
    class volScalarField;
    object p;
}
internalField   uniform 0;
";

    const P_NONUNIFORM: &str = "\
FoamFile
{
    class volScalarField;
    object p;
}
internalField   nonuniform List<scalar>
3
(
-142.3
10.0
5.5
)
;
";

    const U_NONUNIFORM: &str = "\
FoamFile
{
    class volVectorField;
    object U;
}
internalField   nonuniform List<vector>
2
(
(18.1 0.2 -0.4)
(0 0 0)
)
;
";

    #[test]
    fn test_parse_field_file_uniform_scalar() {
        let data = parse_field_file(P_UNIFORM).unwrap();
        assert_eq!(data.value_at(0), Some(FieldValue::Scalar(0.0)));
        assert_eq!(data.value_at(50), Some(FieldValue::Scalar(0.0)));
    }

    #[test]
    fn test_parse_field_file_nonuniform_scalar() {
        let data = parse_field_file(P_NONUNIFORM).unwrap();
        assert_eq!(data.value_at(0), Some(FieldValue::Scalar(-142.3)));
        assert_eq!(data.value_at(2), Some(FieldValue::Scalar(5.5)));
        assert_eq!(data.value_at(3), None);
    }

    #[test]
    fn test_parse_field_file_nonuniform_vector() {
        let data = parse_field_file(U_NONUNIFORM).unwrap();
        assert_eq!(
            data.value_at(0),
            Some(FieldValue::Vector([18.1, 0.2, -0.4]))
        );
    }

    /// TOR-05-jOrfkkV: a hand-written fixture case (standing in for "run from a plain WSL
    /// terminal, not through the application") is readable with no app-specific metadata.
    #[test]
    fn test_read_result_fields_from_a_hand_written_fixture_case() {
        let case_dir = unique_dir("external-case");
        let time_dir = case_dir.join("1000");
        std::fs::create_dir_all(&time_dir).unwrap();
        std::fs::write(time_dir.join("p"), P_NONUNIFORM).unwrap();
        std::fs::write(time_dir.join("U"), U_NONUNIFORM).unwrap();
        std::fs::create_dir_all(case_dir.join("0")).unwrap();

        let latest = find_latest_time_dir(&case_dir).unwrap();
        assert_eq!(latest, time_dir);

        let fields = read_result_fields(&latest).unwrap();
        assert_eq!(
            fields.fields.get("p").unwrap().value_at(0),
            Some(FieldValue::Scalar(-142.3))
        );
        assert_eq!(
            fields.fields.get("U").unwrap().value_at(0),
            Some(FieldValue::Vector([18.1, 0.2, -0.4]))
        );

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-NdYX1ws: a time directory with a truncated field file is Incomplete, not a crash.
    #[test]
    fn test_incomplete_time_directory_is_reported_not_crashed() {
        let case_dir = unique_dir("incomplete-case");
        let time_dir = case_dir.join("500");
        std::fs::create_dir_all(&time_dir).unwrap();
        // Truncated mid-write: opens the nonuniform list but never closes it.
        std::fs::write(
            time_dir.join("p"),
            "internalField nonuniform List<scalar>\n3\n(\n-142.3\n",
        )
        .unwrap();

        let result = read_result_fields(&time_dir);
        assert_eq!(result, Err(PostProcessingError::Incomplete));

        let _ = std::fs::remove_dir_all(&case_dir);
    }
}
