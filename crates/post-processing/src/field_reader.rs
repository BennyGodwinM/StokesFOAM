//! Reads a time directory's result field files (`U`, `p`, `k`, `epsilon`), each in OpenFOAM's
//! ASCII `internalField` format — `uniform <value>;` or `nonuniform List<scalar|vector>\nN\n(...)\n;`.
//! TOR-05-jOrfkkV / TOR-05-NdYX1ws.

use crate::foam_files::{self, Cursor, Format};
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
    match parse_nonuniform_fast(text) {
        Some(values) => Ok(FieldData::NonUniform(values)),
        None => parse_field_file_reference(text),
    }
}

/// One value line of a `nonuniform` list: a scalar, or `(x y z)`.
fn parse_value_line(line: &str) -> Result<FieldValue, PostProcessingError> {
    let line = line.trim();
    if let Some(inner) = line.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        let mut vector = [0.0_f64; 3];
        let mut found = 0;
        for token in inner.split_whitespace() {
            if let Ok(value) = token.parse::<f64>() {
                if found < 3 {
                    vector[found] = value;
                }
                found += 1;
            }
        }
        if found != 3 {
            return Err(PostProcessingError::Incomplete);
        }
        Ok(FieldValue::Vector(vector))
    } else {
        line.parse::<f64>()
            .map(FieldValue::Scalar)
            .map_err(|_| PostProcessingError::Incomplete)
    }
}

/// The values of a `nonuniform` `internalField`, for the layout OpenFOAM writes, read straight
/// from the text (no copies) on the worker threads. `None` for anything else — a `uniform`
/// field, a comment between the keywords or inside the list, a bad line or a wrong count — so
/// the reference reader (`parse_field_file_reference`) decides, with its own errors.
fn parse_nonuniform_fast(text: &str) -> Option<Vec<FieldValue>> {
    // The first `internalField` outside a `//` comment.
    let mut offset = 0;
    let mut at = None;
    for line in text.split('\n') {
        let visible = line.find("//").map_or(line, |i| &line[..i]);
        if let Some(i) = visible.find("internalField") {
            at = Some(offset + i + "internalField".len());
            break;
        }
        offset += line.len() + 1;
    }
    let rest = text[at?..].trim_start();
    let after = rest.strip_prefix("nonuniform")?;
    let (count, body) = crate::list_parse::list_body_raw(after)?;
    let values = crate::list_parse::par_map_lines(body, parse_value_line)
        .ok()
        .flatten()?;
    (values.len() == count).then_some(values)
}

/// The reference reader for `parse_field_file`: the whole text is comment-stripped first.
fn parse_field_file_reference(text: &str) -> Result<FieldData, PostProcessingError> {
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
        let scalar = |v: &FieldValue| match v {
            FieldValue::Scalar(v) => Some(*v),
            FieldValue::Vector(_) => None,
        };
        self.per_cell(name, cell_count, scalar)
    }

    /// Every field's per-cell vector values, `None` if the field is absent, not a vector, or has
    /// fewer than `cell_count` values.
    pub fn vector_values(&self, name: &str, cell_count: usize) -> Option<Vec<[f64; 3]>> {
        let vector = |v: &FieldValue| match v {
            FieldValue::Vector(v) => Some(*v),
            FieldValue::Scalar(_) => None,
        };
        self.per_cell(name, cell_count, vector)
    }

    /// The first `cell_count` values of field `name`, each read by `pick` (`None` when the field
    /// is absent, has fewer values, or a value is not of the wanted type) — on the worker
    /// threads for a large field, since this copies tens of millions of values for a big case.
    fn per_cell<T: Copy + Send + Sync>(
        &self,
        name: &str,
        cell_count: usize,
        pick: impl Fn(&FieldValue) -> Option<T> + Sync,
    ) -> Option<Vec<T>> {
        use parallel::prelude::*;
        match self.fields.get(name)? {
            FieldData::Uniform(value) => {
                if cell_count == 0 {
                    return Some(Vec::new());
                }
                Some(vec![pick(value)?; cell_count])
            }
            FieldData::NonUniform(values) => {
                let values = values.get(..cell_count)?;
                if parallel::worth_parallel(values.len()) {
                    parallel::install(|| values.par_iter().map(&pick).collect())
                } else {
                    values.iter().map(&pick).collect()
                }
            }
        }
    }

    /// The unit label `name` was read with.
    pub fn unit(&self, name: &str) -> &str {
        self.units
            .get(name)
            .map(String::as_str)
            .unwrap_or(UNITS_UNKNOWN)
    }

    /// TOR-05-NdYX1ws: a non-uniform field whose list length differs from the mesh's cell
    /// count, `U` that is not a vector field, or `p` that is not a scalar field, is `Incomplete`
    /// — never padded, truncated, or zero-filled downstream. Issue #151: the error names the
    /// field file in `time_dir` (`1000/p`) and says how many entries it holds.
    pub fn validate_against_cell_count(
        &self,
        cell_count: usize,
        time_dir: &Path,
    ) -> Result<(), PostProcessingError> {
        let mismatch = |name: &str, detail: String| {
            PostProcessingError::from(
                foam_files::FileProblem::new(foam_files::FileErrorKind::Mismatched, detail)
                    .for_file(&time_dir.join(name)),
            )
        };
        for (name, data) in &self.fields {
            if let FieldData::NonUniform(values) = data {
                if values.len() != cell_count {
                    return Err(mismatch(
                        name,
                        format!(
                            "it holds {} but the mesh has {}",
                            foam_files::count_of(values.len(), "value", "values"),
                            foam_files::count_of(cell_count, "cell", "cells")
                        ),
                    ));
                }
            }
        }
        if self.vector_values("U", cell_count).is_none() {
            return Err(mismatch(
                "U",
                "it is not a vector field of the mesh's cells".into(),
            ));
        }
        if self.scalar_values("p", cell_count).is_none() {
            return Err(mismatch(
                "p",
                "it is not a scalar field of the mesh's cells".into(),
            ));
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

/// Issue #153: one result field file, in `format ascii;` or `format binary;`: its `internalField`
/// and its `dimensions` (when it has them). A binary file is decoded as OpenFOAM writes it
/// (`foam_files`): `uniform` values are still text, and a `nonuniform List<scalar|vector>` is its
/// count, `(`, raw scalars in the header's `arch` size, `)`. Whatever follows `internalField` (the
/// `boundaryField`) is not read.
pub fn read_field_file(path: &Path) -> Result<(FieldData, Option<[f64; 7]>), PostProcessingError> {
    read_field_file_inner(path).map_err(|e| {
        foam_files::name_incomplete(
            e,
            path,
            "its internalField ends early or holds a value that cannot be read",
        )
    })
}

/// A field file's `internalField` and its `dimensions` (when it has them).
type FieldRead = (FieldData, Option<[f64; 7]>);

fn read_field_file_inner(
    path: &Path,
) -> Result<(FieldData, Option<[f64; 7]>), PostProcessingError> {
    let source = crate::foam_stream::FoamSource::open(path)?;
    if source.is_large() {
        if let Some(read) = stream_field(&source).map_err(|p| p.for_file(path))? {
            return Ok(read);
        }
    }
    let bytes = source.read_all().map_err(|p| p.for_file(path))?;
    let header = foam_files::parse_header(&bytes).map_err(|p| p.for_file(path))?;
    match header.format {
        Format::Ascii => {
            let text = foam_files::text_of(&bytes).map_err(|p| p.for_file(path))?;
            Ok((parse_field_file(text)?, parse_dimensions(text)))
        }
        Format::Binary {
            scalar_bytes,
            big_endian,
            ..
        } => parse_binary_field(path, &bytes, header.end, scalar_bytes, big_endian),
    }
}

fn parse_binary_field(
    path: &Path,
    bytes: &[u8],
    start: usize,
    scalar_bytes: usize,
    big_endian: bool,
) -> Result<(FieldData, Option<[f64; 7]>), PostProcessingError> {
    const KEY: &[u8] = b"internalField";
    let idx = foam_files::find(&bytes[start..], KEY)
        .map(|i| start + i)
        .ok_or(PostProcessingError::Incomplete)?;
    let dimensions = parse_dimensions(&String::from_utf8_lossy(&bytes[start..idx]));
    let mut cursor = Cursor {
        bytes,
        pos: idx + KEY.len(),
    };
    cursor.skip_blank();
    let rest = &bytes[cursor.pos..];
    if let Some(after) = rest.strip_prefix(b"uniform") {
        let end = foam_files::find(after, b";").ok_or(PostProcessingError::Incomplete)?;
        let value = parse_value(&String::from_utf8_lossy(&after[..end]))?;
        return Ok((FieldData::Uniform(value), dimensions));
    }
    if !rest.starts_with(b"nonuniform") {
        return Err(PostProcessingError::Incomplete);
    }
    cursor.pos += b"nonuniform".len();
    cursor.skip_blank();
    let word_end = bytes[cursor.pos..]
        .iter()
        .position(|b| b.is_ascii_whitespace())
        .ok_or(PostProcessingError::Incomplete)?;
    let word = String::from_utf8_lossy(&bytes[cursor.pos..cursor.pos + word_end]).into_owned();
    cursor.pos += word_end;
    let components = match word.as_str() {
        "List<scalar>" => 1,
        "List<vector>" => 3,
        other => {
            return Err(foam_files::FileProblem::unsupported(format!(
                "it holds a binary '{other}' list, which StokesFOAM does not read (only scalar \
                 and vector fields)"
            ))
            .for_file(path)
            .into());
        }
    };
    let data = cursor
        .list(components * scalar_bytes)
        .map_err(|p| p.for_file(path))?;
    let mut values = Vec::new();
    decode_field_values_into(data, components, scalar_bytes, big_endian, &mut values);
    Ok((FieldData::NonUniform(values), dimensions))
}

/// A block of binary field values (`components` scalars each) appended to `out`, on the worker
/// threads for a large block.
fn decode_field_values_into(
    data: &[u8],
    components: usize,
    scalar_bytes: usize,
    big_endian: bool,
    out: &mut Vec<FieldValue>,
) {
    let value = |chunk: &[u8]| foam_files::decode_scalar(chunk, big_endian);
    let _ = foam_files::decode_into(
        data,
        components * scalar_bytes,
        FieldValue::Scalar(0.0),
        out,
        |entry| {
            Ok(if components == 1 {
                FieldValue::Scalar(value(entry))
            } else {
                FieldValue::Vector([
                    value(&entry[..scalar_bytes]),
                    value(&entry[scalar_bytes..2 * scalar_bytes]),
                    value(&entry[2 * scalar_bytes..]),
                ])
            })
        },
    );
}

/// PST-16: a large field file read in windows (`foam_stream`), never whole: the `nonuniform`
/// layout OpenFOAM writes, ascii or binary. `None` for anything else — a `uniform` field, a
/// comment where the fast reader would not look, `dimensions` that are not in the head of the
/// file — which is then read whole, so the result or error is the whole-file reader's.
fn stream_field(
    src: &crate::foam_stream::FoamSource,
) -> Result<Option<FieldRead>, foam_files::FileProblem> {
    use crate::foam_stream::{binary_entries, binary_list_at, head_text};
    let Some((head, header)) = src.head()? else {
        return Ok(None);
    };
    match header.format {
        Format::Ascii => {
            let Some(text) = head_text(src, &head) else {
                return Ok(None);
            };
            // The first `internalField` outside a `//` comment, as `parse_nonuniform_fast`
            // finds it.
            let mut offset = 0;
            let mut found = None;
            for line in text.split('\n') {
                let visible = line.find("//").map_or(line, |i| &line[..i]);
                if let Some(i) = visible.find("internalField") {
                    found = Some((offset, offset + i + "internalField".len()));
                    break;
                }
                offset += line.len() + 1;
            }
            let Some((line_start, at)) = found else {
                return Ok(None);
            };
            // Read from the whole lines before `internalField`, `dimensions` is what the whole
            // file gives whenever it is found there at all.
            let dimensions = parse_dimensions(&text[..line_start]);
            if dimensions.is_none() {
                return Ok(None);
            }
            let Some(after) = text[at..].trim_start().strip_prefix("nonuniform") else {
                return Ok(None);
            };
            let list_offset = text.len() - after.len();
            let values =
                crate::foam_stream::ascii_line_list(src, &text, list_offset, 8, parse_value_line)?;
            Ok(values.map(|values| (FieldData::NonUniform(values), dimensions)))
        }
        Format::Binary {
            scalar_bytes,
            big_endian,
            ..
        } => {
            const KEY: &[u8] = b"internalField";
            let Some(idx) = foam_files::find(&head[header.end..], KEY).map(|i| header.end + i)
            else {
                return Ok(None);
            };
            let dimensions = parse_dimensions(&String::from_utf8_lossy(&head[header.end..idx]));
            let mut cursor = Cursor {
                bytes: &head,
                pos: idx + KEY.len(),
            };
            cursor.skip_blank();
            if !head[cursor.pos..].starts_with(b"nonuniform") {
                return Ok(None);
            }
            cursor.pos += b"nonuniform".len();
            cursor.skip_blank();
            let Some(word_end) = head[cursor.pos..]
                .iter()
                .position(|b| b.is_ascii_whitespace())
            else {
                return Ok(None);
            };
            let components = match &head[cursor.pos..cursor.pos + word_end] {
                b"List<scalar>" => 1,
                b"List<vector>" => 3,
                _ => return Ok(None),
            };
            let entry = components * scalar_bytes;
            let Some((count, data)) = binary_list_at(src, cursor.pos + word_end, entry)? else {
                return Ok(None);
            };
            let mut values = Vec::with_capacity(count);
            let end = binary_entries(src, count, data, entry, |block| {
                decode_field_values_into(block, components, scalar_bytes, big_endian, &mut values);
                Ok::<(), ()>(())
            })?;
            if end.is_none() {
                return Ok(None);
            }
            src.check_unchanged()?;
            Ok(Some((FieldData::NonUniform(values), dimensions)))
        }
    }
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
            if let Some(error) = foam_files::compressed_sibling(&path) {
                return Err(error.into());
            }
            if REQUIRED_FIELDS.contains(name) {
                return Err(foam_files::FileProblem::new(
                    foam_files::FileErrorKind::Incomplete,
                    "the file is not in the time directory (OpenFOAM may not have written it yet)",
                )
                .for_file(&path)
                .into());
            }
            continue;
        }
        let (data, dimensions) = read_field_file(&path)?;
        result.fields.insert(name.to_string(), data);
        let unit = dimensions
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

    fn assert_missing_field(result: Result<ResultFields, PostProcessingError>, file: &str) {
        match result {
            Err(PostProcessingError::File(e)) => {
                assert_eq!(e.kind, foam_files::FileErrorKind::Incomplete);
                assert_eq!(e.file, file);
            }
            other => panic!("a named incomplete error, got {other:?}"),
        }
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
        assert_missing_field(result, "500/U");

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

        assert_missing_field(read_result_fields(&time_dir), "1000/U");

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
        let time = Path::new(r"C:\Users\someone\case\1000");
        assert_eq!(fields.validate_against_cell_count(3, time), Ok(()));
        let named = |result: Result<(), PostProcessingError>| match result {
            Err(PostProcessingError::File(e)) => {
                assert_eq!(e.kind, foam_files::FileErrorKind::Mismatched);
                e
            }
            other => panic!("a named file error, got {other:?}"),
        };
        let error = named(fields.validate_against_cell_count(4, time));
        assert_eq!(error.file, "1000/p");
        assert!(
            error.detail.contains("3 values but the mesh has 4 cells"),
            "{error}"
        );
        fields
            .fields
            .insert("U".to_string(), FieldData::Uniform(FieldValue::Scalar(1.0)));
        let error = named(fields.validate_against_cell_count(3, time));
        assert_eq!(error.file, "1000/U");
        assert!(!error.to_string().contains("someone"), "{error}");
    }

    /// #176: the mismatch message says "1 value" / "1 cell", not "1 values" / "1 cells".
    #[test]
    fn test_issue_176_mismatch_message_uses_singular_for_one() {
        let mut fields = ResultFields::default();
        fields.fields.insert(
            "p".to_string(),
            FieldData::NonUniform(vec![FieldValue::Scalar(1.0)]),
        );
        let error = fields
            .validate_against_cell_count(1_000, Path::new("case/1"))
            .unwrap_err();
        let error = match error {
            PostProcessingError::File(e) => e.to_string(),
            other => panic!("a named file error, got {other:?}"),
        };
        assert!(
            error.contains("it holds 1 value but the mesh has 1000 cells"),
            "{error}"
        );
        let mut fields = ResultFields::default();
        fields.fields.insert(
            "p".to_string(),
            FieldData::NonUniform(vec![FieldValue::Scalar(1.0), FieldValue::Scalar(2.0)]),
        );
        let error = fields
            .validate_against_cell_count(1, Path::new("case/1"))
            .unwrap_err();
        let error = match error {
            PostProcessingError::File(e) => e.to_string(),
            other => panic!("a named file error, got {other:?}"),
        };
        assert!(
            error.contains("it holds 2 values but the mesh has 1 cell."),
            "{error}"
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

    /// A binary field file as OpenFOAM writes it: the header, the ascii `dimensions` and
    /// `internalField` words, then the raw list; the `boundaryField` after it is not read.
    fn binary_field(class: &str, arch: Option<&str>, internal: &[u8], dims: &str) -> Vec<u8> {
        let arch = arch.map_or(String::new(), |a| format!("    arch        \"{a}\";\n"));
        let mut out = format!(
            "FoamFile\n{{\n    version     2.0;\n    format      binary;\n{arch}    class       \
             {class};\n    object      x;\n}}\n\ndimensions      {dims};\n\ninternalField   "
        )
        .into_bytes();
        out.extend(internal);
        out.extend(b"\n\nboundaryField\n{\n    walls\n    {\n        type fixedValue;\n    }\n}\n");
        out
    }

    /// Issue #153: binary `nonuniform` scalar and vector lists (OpenFOAM 11's header has no
    /// `arch`), 32-bit scalars, big-endian, and a `uniform` value under a binary header read back
    /// with their dimensions.
    #[test]
    fn test_issue_153_binary_field_files_read_in_every_layout() {
        let dir = unique_dir("binary-fields");
        std::fs::create_dir_all(&dir).unwrap();
        let read = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            read_field_file(&path)
        };
        let mut scalars = b"nonuniform List<scalar> \n3\n(".to_vec();
        for v in [-142.3f64, 10.0, 5.5] {
            scalars.extend(v.to_le_bytes());
        }
        scalars.extend(b")\n;");
        let (data, dims) = read(
            "p-of11",
            &binary_field("volScalarField", None, &scalars, "[0 2 -2 0 0 0 0]"),
        )
        .unwrap();
        assert_eq!(
            data,
            FieldData::NonUniform(vec![
                FieldValue::Scalar(-142.3),
                FieldValue::Scalar(10.0),
                FieldValue::Scalar(5.5)
            ])
        );
        assert_eq!(dims, Some([0.0, 2.0, -2.0, 0.0, 0.0, 0.0, 0.0]));

        let mut vectors = b"nonuniform List<vector> \n2\n(".to_vec();
        for v in [1.0f64, 2.0, 3.0, -4.0, 0.5, 6.0] {
            vectors.extend(v.to_le_bytes());
        }
        vectors.extend(b")\n;");
        let (data, _) = read(
            "U-v2406",
            &binary_field(
                "volVectorField",
                Some("LSB;label=32;scalar=64"),
                &vectors,
                "[0 1 -1 0 0 0 0]",
            ),
        )
        .unwrap();
        assert_eq!(
            data,
            FieldData::NonUniform(vec![
                FieldValue::Vector([1.0, 2.0, 3.0]),
                FieldValue::Vector([-4.0, 0.5, 6.0])
            ])
        );

        let mut single = b"nonuniform List<scalar> \n2\n(".to_vec();
        for v in [0.25f32, -8.0] {
            single.extend(v.to_be_bytes());
        }
        single.extend(b")\n;");
        let (data, _) = read(
            "p-msb-32",
            &binary_field(
                "volScalarField",
                Some("MSB;label=32;scalar=32"),
                &single,
                "[0 2 -2 0 0 0 0]",
            ),
        )
        .unwrap();
        assert_eq!(
            data,
            FieldData::NonUniform(vec![FieldValue::Scalar(0.25), FieldValue::Scalar(-8.0)])
        );

        let (data, _) = read(
            "U-uniform",
            &binary_field(
                "volVectorField",
                None,
                b"uniform (1 0 0);",
                "[0 1 -1 0 0 0 0]",
            ),
        )
        .unwrap();
        assert_eq!(
            data,
            FieldData::Uniform(FieldValue::Vector([1.0, 0.0, 0.0]))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #153: what cannot be read is named, never guessed: a binary list of a type this
    /// reader does not know, and a truncated binary list (a file still being written).
    #[test]
    fn test_issue_153_unreadable_binary_fields_are_named_or_incomplete() {
        let dir = unique_dir("binary-fields-bad");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("T");
        let mut tensors = b"nonuniform List<symmTensor> \n1\n(".to_vec();
        tensors.extend([0u8; 48]);
        tensors.extend(b")\n;");
        std::fs::write(
            &path,
            binary_field("volSymmTensorField", None, &tensors, "[0 0 0 0 0 0 0]"),
        )
        .unwrap();
        match read_field_file(&path) {
            Err(PostProcessingError::File(error)) => {
                let message = error.to_string();
                assert!(message.contains("List<symmTensor>"), "{message}");
                assert!(message.contains("writeFormat ascii"), "{message}");
            }
            other => panic!("expected a named refusal, got {other:?}"),
        }

        let mut cut = b"nonuniform List<scalar> \n5\n(".to_vec();
        cut.extend(1.0f64.to_le_bytes());
        // Five values declared, one present, and the file ends there (still being written).
        let full = binary_field("volScalarField", None, &cut, "[0 0 0 0 0 0 0]");
        let cut_end = full.windows(cut.len()).position(|w| w == cut).unwrap() + cut.len();
        std::fs::write(&path, &full[..cut_end]).unwrap();
        match read_field_file(&path) {
            Err(PostProcessingError::File(error)) => {
                assert_eq!(error.kind, foam_files::FileErrorKind::Incomplete);
            }
            other => panic!("expected an incomplete file, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #153: a result field that exists only as `p.gz` is refused with the named
    /// compressed error, even for an optional field, never skipped as absent.
    #[test]
    fn test_issue_153_compressed_result_field_is_refused() {
        let case_dir = unique_dir("gz-field");
        let time_dir = case_dir.join("100");
        std::fs::create_dir_all(&time_dir).unwrap();
        std::fs::write(time_dir.join("p"), P_UNIFORM).unwrap();
        std::fs::write(time_dir.join("U"), U_NONUNIFORM).unwrap();
        std::fs::write(time_dir.join("k.gz"), [0x1f, 0x8b]).unwrap();
        match read_result_fields(&time_dir) {
            Err(PostProcessingError::File(error)) => {
                let message = error.to_string();
                assert!(message.starts_with("100/k: "), "{message}");
                assert!(message.contains("compressed .gz file"), "{message}");
                assert!(message.contains("writeCompression off"), "{message}");
            }
            other => panic!("expected the compressed refusal, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// The fast reader and the reference reader agree on well-formed, commented, short-count,
    /// bad-line and uniform fields, for lists large enough to be read in parallel.
    #[test]
    fn test_fast_field_reader_agrees_with_the_reference_reader() {
        let header = "FoamFile\n{\n    version 2.0;\n    format ascii;\n    class volScalarField;\n    object p;\n}\n// c\ndimensions [0 2 -2 0 0 0 0];\n";
        let scalars: String = (0..50_000).map(|i| format!("{}.{}\n", i, i % 7)).collect();
        let vectors: String = (0..50_000)
            .map(|i| format!("({}.5 -{} 1e-3)\n", i, i % 9))
            .collect();
        let cases = [
            format!("{header}internalField   nonuniform List<scalar>\n50000\n(\n{scalars})\n;\n"),
            format!("{header}internalField   nonuniform List<vector>\n50000\n(\n{vectors})\n;\n"),
            // A comment inside the list sends it to the reference reader.
            format!(
                "{header}internalField nonuniform List<scalar>\n3\n(\n1.0 // one\n2.0\n3.0\n)\n;\n"
            ),
            // Wrong count, bad line, uniform, missing keyword.
            format!("{header}internalField nonuniform List<scalar>\n4\n(\n1\n2\n3\n)\n;\n"),
            format!("{header}internalField nonuniform List<scalar>\n3\n(\n1\nx\n3\n)\n;\n"),
            format!("{header}internalField uniform (1 2 3);\n"),
            format!("{header}boundaryField {{}}\n"),
        ];
        for text in &cases {
            assert_eq!(
                parse_field_file(text),
                parse_field_file_reference(text),
                "first 120 chars: {:?}",
                &text[..120.min(text.len())]
            );
        }
    }
}
