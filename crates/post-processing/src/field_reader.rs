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
    /// Each field's unit label, from its own `dimensions [...]` entry (`unit_label`). A field
    /// file with no `dimensions` entry is labelled `UNITS_UNKNOWN` — named, never guessed.
    pub units: BTreeMap<String, String>,
}

/// The unit label of a field whose file carries no `dimensions` entry.
pub const UNITS_UNKNOWN: &str = "(units unknown)";

/// TOR-05-NdYX1ws: the fields every solver family this project drives (incompressible and
/// compressible RANS/LES) always writes — a time directory missing either is still being
/// written (or was never finished), so it is `Incomplete`, never shown half-read.
pub const REQUIRED_FIELDS: [&str; 2] = ["U", "p"];
/// Turbulence fields read when present (laminar cases have none).
pub const OPTIONAL_FIELDS: [&str; 2] = ["k", "epsilon"];

impl ResultFields {
    /// Every field's per-cell scalar values, `None` if the field is absent, not scalar, or has
    /// fewer than `cell_count` values.
    pub fn scalar_values(&self, name: &str, cell_count: usize) -> Option<Vec<f64>> {
        let data = self.fields.get(name)?;
        (0..cell_count)
            .map(|i| match data.value_at(i)? {
                FieldValue::Scalar(v) => Some(v),
                FieldValue::Vector(_) => None,
            })
            .collect()
    }

    /// Every field's per-cell vector values, `None` if the field is absent, not a vector, or has
    /// fewer than `cell_count` values.
    pub fn vector_values(&self, name: &str, cell_count: usize) -> Option<Vec<[f64; 3]>> {
        let data = self.fields.get(name)?;
        (0..cell_count)
            .map(|i| match data.value_at(i)? {
                FieldValue::Vector(v) => Some(v),
                FieldValue::Scalar(_) => None,
            })
            .collect()
    }

    /// The unit label `name` was read with.
    pub fn unit(&self, name: &str) -> &str {
        self.units
            .get(name)
            .map(String::as_str)
            .unwrap_or(UNITS_UNKNOWN)
    }

    /// TOR-05-NdYX1ws: a non-uniform field whose list length differs from the mesh's cell
    /// count, `U` that is not a vector field, or `p` that is not a scalar field, is
    /// `Incomplete` — never padded, truncated, or zero-filled downstream.
    pub fn validate_against_cell_count(
        &self,
        cell_count: usize,
    ) -> Result<(), PostProcessingError> {
        for data in self.fields.values() {
            if let FieldData::NonUniform(values) = data {
                if values.len() != cell_count {
                    return Err(PostProcessingError::Incomplete);
                }
            }
        }
        if self.vector_values("U", cell_count).is_none()
            || self.scalar_values("p", cell_count).is_none()
        {
            return Err(PostProcessingError::Incomplete);
        }
        Ok(())
    }
}

/// Parses a field file's `dimensions [M L T Θ N I J];` entry (5- or 7-exponent form).
pub fn parse_dimensions(text: &str) -> Option<[f64; 7]> {
    let cleaned = strip_comments(text);
    let idx = cleaned.find("dimensions")?;
    let rest = &cleaned[idx + "dimensions".len()..];
    let open = rest.find('[')?;
    let close = rest.find(']')?;
    if close < open {
        return None;
    }
    let exps: Vec<f64> = rest[open + 1..close]
        .split_whitespace()
        .map(|s| s.parse::<f64>())
        .collect::<Result<_, _>>()
        .ok()?;
    if exps.len() != 5 && exps.len() != 7 {
        return None;
    }
    let mut out = [0.0; 7];
    out[..exps.len()].copy_from_slice(&exps);
    Some(out)
}

/// A human unit label for an OpenFOAM dimension set: the common ones by name (`Pa`, `m/s`,
/// kinematic `m²/s²`, …), anything else spelled out in SI base units. Dimensionless is `""`.
pub fn unit_label(dims: [f64; 7]) -> String {
    const NAMED: [([f64; 3], &str); 8] = [
        ([0.0, 0.0, 0.0], ""),
        ([0.0, 1.0, -1.0], "m/s"),
        ([1.0, -1.0, -2.0], "Pa"),
        ([0.0, 2.0, -2.0], "m²/s²"),
        ([0.0, 2.0, -1.0], "m²/s"),
        ([0.0, 2.0, -3.0], "m²/s³"),
        ([0.0, 0.0, -1.0], "1/s"),
        ([1.0, -3.0, 0.0], "kg/m³"),
    ];
    if dims[3..].iter().all(|e| *e == 0.0) {
        if let Some((_, label)) = NAMED.iter().find(|(mlt, _)| mlt[..] == dims[..3]) {
            return label.to_string();
        }
    }
    let names = ["kg", "m", "s", "K", "mol", "A", "cd"];
    dims.iter()
        .zip(names)
        .filter(|(e, _)| **e != 0.0)
        .map(|(e, name)| {
            if *e == 1.0 {
                name.to_string()
            } else {
                format!("{name}^{e}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// TOR-05-NdYX1ws: a missing `U` or `p` (`REQUIRED_FIELDS`), or any present field file that
/// fails to parse (a truncated mid-write file), is `PostProcessingError::Incomplete` — never a
/// panic, per the risk register's warning about reading solver output while it's still being
/// written. `k`/`epsilon` are read when present.
pub fn read_result_fields(time_dir: &Path) -> Result<ResultFields, PostProcessingError> {
    let mut result = ResultFields::default();
    for name in REQUIRED_FIELDS.iter().chain(OPTIONAL_FIELDS.iter()) {
        let path = time_dir.join(name);
        if !path.exists() {
            if REQUIRED_FIELDS.contains(name) {
                return Err(PostProcessingError::Incomplete);
            }
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|_| PostProcessingError::Incomplete)?;
        result
            .fields
            .insert(name.to_string(), parse_field_file(&text)?);
        let unit = parse_dimensions(&text)
            .map(unit_label)
            .unwrap_or_else(|| UNITS_UNKNOWN.to_string());
        result.units.insert(name.to_string(), unit);
    }
    Ok(result)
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

    /// TOR-05-NdYX1ws: a time directory holding `p` but not yet `U` is still being written —
    /// `Incomplete`, not a half-populated result.
    #[test]
    fn test_time_directory_missing_u_is_incomplete() {
        let case_dir = unique_dir("p-only");
        let time_dir = case_dir.join("1000");
        std::fs::create_dir_all(&time_dir).unwrap();
        std::fs::write(time_dir.join("p"), P_NONUNIFORM).unwrap();

        assert_eq!(
            read_result_fields(&time_dir),
            Err(PostProcessingError::Incomplete)
        );

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// A field list shorter than the mesh's cell count, or a `U` written as scalars, is
    /// `Incomplete` — never zero-filled downstream.
    #[test]
    fn test_validate_against_cell_count_rejects_short_lists_and_mistyped_fields() {
        let mut fields = ResultFields::default();
        fields.fields.insert(
            "p".to_string(),
            parse_field_file(P_NONUNIFORM).unwrap(), // 3 values
        );
        fields.fields.insert(
            "U".to_string(),
            FieldData::Uniform(FieldValue::Vector([1.0, 0.0, 0.0])),
        );
        assert_eq!(fields.validate_against_cell_count(3), Ok(()));
        assert_eq!(
            fields.validate_against_cell_count(4),
            Err(PostProcessingError::Incomplete)
        );
        fields
            .fields
            .insert("U".to_string(), FieldData::Uniform(FieldValue::Scalar(1.0)));
        assert_eq!(
            fields.validate_against_cell_count(3),
            Err(PostProcessingError::Incomplete)
        );
    }

    #[test]
    fn test_units_come_from_each_fields_dimensions_entry() {
        assert_eq!(
            parse_dimensions("dimensions      [1 -1 -2 0 0 0 0];"),
            Some([1.0, -1.0, -2.0, 0.0, 0.0, 0.0, 0.0])
        );
        assert_eq!(unit_label([1.0, -1.0, -2.0, 0.0, 0.0, 0.0, 0.0]), "Pa");
        assert_eq!(unit_label([0.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0]), "m/s");
        assert_eq!(unit_label([0.0, 2.0, -2.0, 0.0, 0.0, 0.0, 0.0]), "m²/s²");
        assert_eq!(unit_label([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]), "K");
        assert_eq!(parse_dimensions(P_UNIFORM), None);

        let case_dir = unique_dir("units");
        let time_dir = case_dir.join("1");
        std::fs::create_dir_all(&time_dir).unwrap();
        std::fs::write(
            time_dir.join("p"),
            P_UNIFORM.replace(
                "internalField",
                "dimensions [1 -1 -2 0 0 0 0];\ninternalField",
            ),
        )
        .unwrap();
        std::fs::write(time_dir.join("U"), U_NONUNIFORM).unwrap();
        let fields = read_result_fields(&time_dir).unwrap();
        assert_eq!(fields.unit("p"), "Pa");
        assert_eq!(fields.unit("U"), UNITS_UNKNOWN);
        let _ = std::fs::remove_dir_all(&case_dir);
    }
}
