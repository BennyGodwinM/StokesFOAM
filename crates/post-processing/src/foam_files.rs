//! Reads the OpenFOAM mesh list files (`points`, `faces`, `owner`, `neighbour`, and the
//! `sets/*` StokesFOAM highlights failed cells from) in either `format ascii;` or
//! `format binary;`. Issue #112: the readers were ascii-only, so a case written with
//! `writeFormat binary` stopped the failed-cell highlight with "stream did not contain valid
//! UTF-8".
//!
//! An ascii file goes to the existing text parsers unchanged. A binary file is decoded as
//! OpenFOAM writes it: after the `FoamFile` header and any comments, a list is its entry count
//! in ascii, `(`, the raw entries, and `)`. The entry sizes come from the header's
//! `arch "LSB;label=32;scalar=64"` entry (OpenFOAM 11 omits it, which means 32-bit labels and
//! 64-bit scalars, little-endian). `points` is a list of three scalars per entry. `faces` is a
//! `faceCompactList`: the `N + 1` face offsets, then every face's point labels. Anything this
//! reader does not know (a compressed `.gz` file, another class) is refused with a message that
//! names the file and what to do, never guessed at.
//!
//! The `sets/*` files are the exception: real OpenFOAM v2406 and OpenFOAM 11 write them as ascii
//! lists even under `writeFormat binary`, so the meshing crate reads them as text with
//! `read_checked_text`, whatever the header says. (This module lives in the post-processing crate
//! because the meshing crate depends on it, and both read the same OpenFOAM mesh files.)
//!
//! **Errors are typed (issue #151).** Every reader returns a [`FileError`]: a [`FileErrorKind`]
//! (what is wrong, for the caller to act on), the file named *relative to the case*
//! (`constant/polyMesh/points`, `1000/p`, never an absolute path), the cause, and the next action.
//! Callers match on the kind, never on message text.

use std::path::{Component, Path};

/// What is wrong with a mesh or result file. Callers decide on this, never on message text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileErrorKind {
    /// The file could not be opened or read.
    Unreadable,
    /// The file exists only as a `.gz` copy, which StokesFOAM does not read.
    Compressed,
    /// The file has no `FoamFile` header, is not text where it should be, or holds an impossible
    /// value: damaged, or not an OpenFOAM file.
    Damaged,
    /// A list ends before its declared entries: OpenFOAM is probably still writing the file.
    Incomplete,
    /// Issue #151 review: the file reads fine but does not match the mesh (a value count that is
    /// not the cell count, a field of the wrong type). Waiting does not fix it, unlike `Incomplete`.
    Mismatched,
    /// A layout this reader does not know (a binary list type, a bit width).
    Unsupported,
}

impl FileErrorKind {
    /// The next action for this kind of problem.
    pub fn action(self) -> &'static str {
        match self {
            FileErrorKind::Unreadable => {
                "Check that the file exists and the case folder can be read, then retry"
            }
            FileErrorKind::Compressed => {
                "Set writeCompression off in system/controlDict and run the case again (or \
                 uncompress the file with gunzip), then retry"
            }
            FileErrorKind::Damaged => {
                "The file is damaged or is not an OpenFOAM file. Run the case again (or mesh it \
                 again) to write it, then retry"
            }
            FileErrorKind::Incomplete => {
                "OpenFOAM may still be writing it. Wait for the run to finish, then retry"
            }
            FileErrorKind::Mismatched => {
                "The result fields do not match the mesh. Run the case again on the current mesh, \
                 or check that constant/polyMesh is the mesh the case was run on, then retry"
            }
            FileErrorKind::Unsupported => {
                "Set writeFormat ascii in system/controlDict and run the case again, then retry"
            }
        }
    }
}

/// A problem found while reading one file, before the file is named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileProblem {
    pub kind: FileErrorKind,
    pub detail: String,
}

impl FileProblem {
    pub(crate) fn new(kind: FileErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }

    /// A layout StokesFOAM does not read.
    pub fn unsupported(detail: impl Into<String>) -> Self {
        Self::new(FileErrorKind::Unsupported, detail)
    }

    /// The same problem, naming the case-relative file `path` is.
    pub fn for_file(self, path: &Path) -> FileError {
        FileError {
            kind: self.kind,
            file: case_relative(path),
            detail: self.detail,
        }
    }
}

impl std::fmt::Display for FileProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

/// A file StokesFOAM could not read: what is wrong, which file (relative to the case), why, and
/// what to do. Never carries an absolute path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileError {
    pub kind: FileErrorKind,
    /// The file relative to the case: `constant/polyMesh/points`, `1000/p`, `system/controlDict`.
    pub file: String,
    /// The cause, without the file name or the next action.
    pub detail: String,
}

impl FileError {
    /// The file and the cause: `constant/polyMesh/owner: the list declares 5 entries …`.
    pub fn problem(&self) -> String {
        format!("{}: {}", self.file, self.detail)
    }
}

impl std::fmt::Display for FileError {
    /// The problem and the next action, as the screens show it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}. {}.", self.problem(), self.kind.action())
    }
}

/// A count with its noun in the right number: "1 entry", "2 entries" (#176). Message text
/// built from a count goes through this so a single item never reads "1 entries".
pub fn count_of(n: usize, singular: &str, plural: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural })
}

/// `path` relative to the case: `constant/polyMesh/sets/skewFaces`, `system/controlDict`,
/// `<time>/<field>` for a result field, or just the file name. Never an absolute path, and never
/// a folder above the case: a case that sits under a folder called `system` or `constant`
/// (`C:\system\wing\log.txt`) is not read as `system/wing/log.txt` — a `constant` or `system`
/// folder is the case's own only when what follows it is a known OpenFOAM layout.
pub fn case_relative(path: &Path) -> String {
    let parts_of = |p: &Path| -> Vec<String> {
        p.components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect()
    };
    // The case is the nearest folder above the file that holds `system/controlDict`: everything
    // below it is the case-relative path (`processor0/constant/polyMesh/points`,
    // `constant/<region>/polyMesh/owner`, `0.orig/p`), whatever the folders are called.
    for ancestor in path.ancestors().skip(1) {
        if ancestor.join("system").join("controlDict").is_file() {
            if let Ok(relative) = path.strip_prefix(ancestor) {
                let parts = parts_of(relative);
                if !parts.is_empty() {
                    return parts.join("/");
                }
            }
        }
    }
    // The case is not on disk (or the file is outside it): read the layout from the names.
    let parts = parts_of(path);
    // A time folder is a plain number (`0`, `0.5`, `1e-05`) or `0.orig`. `inf`, `NaN` and
    // `+5` parse as numbers but are not time names.
    let is_time_name = |s: &str| {
        s == "0.orig"
            || (s
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_digit() || b == b'.')
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'-' | b'+'))
                && s.parse::<f64>().is_ok())
    };
    // Outside a case on disk nothing else says a numeric folder is a time directory, so also
    // require the file to look like an OpenFOAM field: no extension (`p`, `U`, `phi`), or the
    // `.orig` / `.gz` suffixes OpenFOAM itself uses. `C:\2024\notes.txt` is not `2024/notes.txt`
    // (#176).
    let is_field_file = |name: &str| match name.rsplit_once('.') {
        None => true,
        Some((stem, ext)) => !stem.is_empty() && matches!(ext, "orig" | "gz"),
    };
    let is_processor = |s: &str| {
        s.strip_prefix("processor")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    // `processorN/` in front of a case folder belongs to the case.
    let with_processor = |i: usize| -> usize {
        if i > 0 && is_processor(&parts[i - 1]) {
            i - 1
        } else {
            i
        }
    };
    if parts.len() >= 2
        && is_time_name(&parts[parts.len() - 2])
        && is_field_file(&parts[parts.len() - 1])
    {
        let i = with_processor(parts.len() - 2);
        return parts[i..].join("/");
    }
    if let Some(i) = parts.iter().rposition(|p| p == "constant" || p == "system") {
        let after = &parts[i + 1..];
        // A `constant` folder holds the mesh (`polyMesh`, or `<region>/polyMesh`), the
        // surfaces and the feature edges StokesFOAM names files in.
        let in_constant = |d: &str| {
            [
                "polyMesh",
                "triSurface",
                "extendedFeatureEdgeMesh",
                "geometry",
            ]
            .contains(&d)
        };
        let own = if parts[i] == "system" {
            after.len() == 1
        } else {
            after.len() == 1
                || after.first().is_some_and(|d| in_constant(d))
                || after.get(1).is_some_and(|d| in_constant(d))
        };
        if own {
            return parts[with_processor(i)..].join("/");
        }
    }
    parts.last().cloned().unwrap_or_default()
}

/// A parser's untyped `Incomplete` named for `path` (relative to the case) with `detail`; any
/// other error passes through.
pub(crate) fn name_incomplete(
    error: crate::PostProcessingError,
    path: &Path,
    detail: &str,
) -> crate::PostProcessingError {
    match error {
        crate::PostProcessingError::Incomplete => {
            FileProblem::new(FileErrorKind::Incomplete, detail)
                .for_file(path)
                .into()
        }
        other => other,
    }
}

/// How a file's numbers are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Ascii,
    Binary {
        label_bytes: usize,
        scalar_bytes: usize,
        big_endian: bool,
    },
}

/// The `FoamFile` header: how the data after it is stored, its class, and where it ends.
pub(crate) struct Header {
    pub(crate) format: Format,
    pub(crate) class: String,
    /// The offset just past the header's closing `}`.
    pub(crate) end: usize,
}

/// The header's entries (`key   value;`), split at `;` or a line end outside quotes, so several
/// entries may share a line and a quoted value (`arch "LSB;label=32;scalar=64";`) stays whole.
fn header_entries(header: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in header.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.push(c);
            }
            ';' | '\n' if !quoted => {
                entries.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
    }
    entries.push(current);
    entries
}

/// The value of header entry `key` (`key   value;`), without quotes.
fn header_value(header: &str, key: &str) -> Option<String> {
    header_entries(header).into_iter().find_map(|entry| {
        let rest = entry.trim().strip_prefix(key)?;
        // The key must be a whole word.
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        Some(rest.trim().trim_matches('"').to_string())
    })
}

pub(crate) fn parse_header(bytes: &[u8]) -> Result<Header, FileProblem> {
    // No silent fallback: a file with no header is not an OpenFOAM file this reader knows, so it
    // is named, not guessed to be ascii.
    let Some(start) = find(bytes, b"FoamFile") else {
        return Err(FileProblem::new(
            FileErrorKind::Damaged,
            "it has no FoamFile header, so it is not an OpenFOAM file (or it was truncated or \
             overwritten)",
        ));
    };
    let damaged = |detail: &str| FileProblem::new(FileErrorKind::Damaged, detail);
    let open = find(&bytes[start..], b"{")
        .map(|i| start + i)
        .ok_or_else(|| damaged("its FoamFile header has no '{'"))?;
    // The header's own closing brace is the first `}` that is not inside a quoted entry.
    let mut close = None;
    let mut quoted = false;
    for (i, &b) in bytes[open + 1..].iter().enumerate() {
        match b {
            b'"' => quoted = !quoted,
            b'}' if !quoted => {
                close = Some(open + 1 + i);
                break;
            }
            _ => {}
        }
    }
    let close = close.ok_or_else(|| damaged("its FoamFile header is not closed"))?;
    let text = String::from_utf8_lossy(&bytes[open + 1..close]).into_owned();
    let class = header_value(&text, "class").unwrap_or_default();
    let format = match header_value(&text, "format").as_deref() {
        Some("binary") => {
            let (mut label_bytes, mut scalar_bytes, mut big_endian) = (4, 8, false);
            if let Some(arch) = header_value(&text, "arch") {
                for part in arch.split(';') {
                    match part.trim() {
                        "LSB" => big_endian = false,
                        "MSB" => big_endian = true,
                        p => {
                            if let Some(n) = p.strip_prefix("label=") {
                                label_bytes = bits_to_bytes(n, "label")?;
                            } else if let Some(n) = p.strip_prefix("scalar=") {
                                scalar_bytes = bits_to_bytes(n, "scalar")?;
                            }
                        }
                    }
                }
            }
            Format::Binary {
                label_bytes,
                scalar_bytes,
                big_endian,
            }
        }
        Some("ascii") | None => Format::Ascii,
        Some(other) => {
            return Err(FileProblem::new(
                FileErrorKind::Unsupported,
                format!("it has the unknown format '{other}'"),
            ))
        }
    };
    Ok(Header {
        format,
        class,
        end: close + 1,
    })
}

fn bits_to_bytes(bits: &str, what: &str) -> Result<usize, FileProblem> {
    match bits.trim() {
        "32" => Ok(4),
        "64" => Ok(8),
        other => Err(FileProblem::new(
            FileErrorKind::Unsupported,
            format!("it stores its {what} as {other} bits, which StokesFOAM does not read"),
        )),
    }
}

pub(crate) fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// A read position in the binary body.
pub(crate) struct Cursor<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) pos: usize,
}

impl Cursor<'_> {
    /// Skips whitespace and `//` / `/* */` comments (the banner and rule lines between the
    /// header and the data).
    pub(crate) fn skip_blank(&mut self) {
        loop {
            while self
                .bytes
                .get(self.pos)
                .is_some_and(u8::is_ascii_whitespace)
            {
                self.pos += 1;
            }
            let rest = &self.bytes[self.pos..];
            if rest.starts_with(b"//") {
                self.pos += find(rest, b"\n").map_or(rest.len(), |i| i + 1);
            } else if rest.starts_with(b"/*") {
                self.pos += find(rest, b"*/").map_or(rest.len(), |i| i + 2);
            } else {
                return;
            }
        }
    }

    fn expect(&mut self, byte: u8, what: &str) -> Result<(), FileProblem> {
        self.skip_blank();
        if self.bytes.get(self.pos) == Some(&byte) {
            self.pos += 1;
            Ok(())
        } else {
            // A list cut off before its `(` or `)` is a file still being written; a wrong
            // character where one belongs is a damaged file.
            let kind = if self.pos >= self.bytes.len() {
                FileErrorKind::Incomplete
            } else {
                FileErrorKind::Damaged
            };
            Err(FileProblem::new(
                kind,
                format!("the list has no '{}' {what}", byte as char),
            ))
        }
    }

    /// One list: its ascii entry count, `(`, `count * entry_bytes` raw bytes, `)`.
    pub(crate) fn list(&mut self, entry_bytes: usize) -> Result<&[u8], FileProblem> {
        self.skip_blank();
        let digits = self.bytes[self.pos..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let count: usize = std::str::from_utf8(&self.bytes[self.pos..self.pos + digits])
            .ok()
            .and_then(|t| t.parse().ok())
            .ok_or_else(|| {
                FileProblem::new(
                    FileErrorKind::Damaged,
                    "the list does not start with an entry count",
                )
            })?;
        self.pos += digits;
        self.expect(b'(', "after its count")?;
        // The count is checked against what is left before anything is sized from it.
        let size = count
            .checked_mul(entry_bytes)
            .filter(|size| *size <= self.bytes.len() - self.pos)
            .ok_or_else(|| {
                FileProblem::new(
                    FileErrorKind::Incomplete,
                    format!(
                        "the list declares {} but the file ends sooner",
                        count_of(count, "entry", "entries")
                    ),
                )
            })?;
        let data = &self.bytes[self.pos..self.pos + size];
        self.pos += size;
        self.expect(b')', "after its entries")?;
        Ok(data)
    }
}

/// `path.gz` exists but `path` does not: StokesFOAM reads no compressed OpenFOAM file. `None`
/// when there is no such `.gz` sibling.
pub(crate) fn compressed_sibling(path: &Path) -> Option<FileError> {
    let gz = path.with_file_name(format!(
        "{}.gz",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("")
    ));
    (!path.exists() && gz.is_file()).then(|| {
        FileProblem::new(
            FileErrorKind::Compressed,
            "it exists only as a compressed .gz file, which StokesFOAM does not read",
        )
        .for_file(path)
    })
}

/// The file's bytes. A read failure names the cause (the OS error text, which carries no path);
/// a file that changes while it is read (OpenFOAM still writing it) is `Incomplete`.
pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, FileError> {
    let source = crate::foam_stream::FoamSource::open(path)?;
    source.read_all().map_err(|p| p.for_file(path))
}

/// Decodes the binary entries of `data` (`entry` bytes each) into `out`, on the worker threads
/// for a large block. The first bad entry in file order is the one reported.
pub(crate) fn decode_into<T: Clone + Send>(
    data: &[u8],
    entry: usize,
    fill: T,
    out: &mut Vec<T>,
    one: impl Fn(&[u8]) -> Result<T, FileProblem> + Sync,
) -> Result<(), FileProblem> {
    use parallel::prelude::*;
    let n = data.len() / entry;
    let start = out.len();
    out.resize(start + n, fill);
    let dest = &mut out[start..];
    let run = |(src, dst): (&[u8], &mut [T])| -> Result<(), FileProblem> {
        for (c, d) in src.chunks_exact(entry).zip(dst) {
            *d = one(c)?;
        }
        Ok(())
    };
    if !parallel::worth_parallel(n) {
        return run((data, dest));
    }
    let per = parallel::balanced_chunk_len(n, 8192);
    let results: Vec<Result<(), FileProblem>> = parallel::install(|| {
        data.par_chunks(per * entry)
            .zip(dest.par_chunks_mut(per))
            .map(run)
            .collect()
    });
    results.into_iter().collect()
}

/// A block of binary labels appended to `out` (a streamed read).
pub(crate) fn decode_labels_into(
    data: &[u8],
    label_bytes: usize,
    big_endian: bool,
    out: &mut Vec<usize>,
) -> Result<(), FileProblem> {
    decode_into(data, label_bytes, 0, out, |c| decode_label(c, big_endian))
}

/// A block of binary point labels appended to `out` (a streamed read).
pub(crate) fn decode_point_labels_into(
    data: &[u8],
    label_bytes: usize,
    big_endian: bool,
    out: &mut Vec<u32>,
) -> Result<(), FileProblem> {
    decode_into(data, label_bytes, 0, out, |c| {
        decode_point_label(c, big_endian)
    })
}

/// One binary point (three scalars).
fn decode_point(p: &[u8], scalar_bytes: usize, big_endian: bool) -> [f64; 3] {
    let c = |i: usize| decode_scalar(&p[i * scalar_bytes..(i + 1) * scalar_bytes], big_endian);
    [c(0), c(1), c(2)]
}

/// A block of binary points appended to `out` (a streamed read).
pub(crate) fn decode_points_into(
    data: &[u8],
    scalar_bytes: usize,
    big_endian: bool,
    out: &mut Vec<[f64; 3]>,
) {
    let _ = decode_into(data, 3 * scalar_bytes, [0.0; 3], out, |p| {
        Ok(decode_point(p, scalar_bytes, big_endian))
    });
}

fn decode_label(bytes: &[u8], big_endian: bool) -> Result<usize, FileProblem> {
    let value: i64 = match (bytes.len(), big_endian) {
        (4, false) => i64::from(i32::from_le_bytes(bytes.try_into().unwrap())),
        (4, true) => i64::from(i32::from_be_bytes(bytes.try_into().unwrap())),
        (8, false) => i64::from_le_bytes(bytes.try_into().unwrap()),
        (_, _) => i64::from_be_bytes(bytes.try_into().unwrap()),
    };
    usize::try_from(value).map_err(|_| {
        FileProblem::new(
            FileErrorKind::Damaged,
            format!("the list holds the negative index {value}"),
        )
    })
}

pub(crate) fn decode_scalar(bytes: &[u8], big_endian: bool) -> f64 {
    match (bytes.len(), big_endian) {
        (4, false) => f64::from(f32::from_le_bytes(bytes.try_into().unwrap())),
        (4, true) => f64::from(f32::from_be_bytes(bytes.try_into().unwrap())),
        (8, false) => f64::from_le_bytes(bytes.try_into().unwrap()),
        (_, _) => f64::from_be_bytes(bytes.try_into().unwrap()),
    }
}

pub(crate) fn text_of(bytes: &[u8]) -> Result<&str, FileProblem> {
    std::str::from_utf8(bytes).map_err(|_| {
        FileProblem::new(
            FileErrorKind::Damaged,
            "it is not readable text, though its header says ascii",
        )
    })
}

/// Reads an OpenFOAM ascii label list (a `cellSet`/`faceSet`, `owner`, or `neighbour` file):
/// the FoamFile header and `//`/`/* */` comments are skipped, then either the multi-line
/// `N\n(\n a\n b\n)` layout or the one-line `N(a b)` layout OpenFOAM uses for short lists is
/// read. Errors (rather than guessing) when the count does not match the entries; a list cut off
/// before its `)` is `Incomplete` (still being written), anything else `Damaged`.
pub fn parse_label_list(text: &str) -> Result<Vec<usize>, FileProblem> {
    match parse_label_list_fast(text) {
        Some(values) => Ok(values),
        None => parse_label_list_reference(text),
    }
}

/// `parse_label_list` for the layout OpenFOAM writes (header, banner comments, `N`, `(`, entries,
/// `)`), without copying the text and with the entries parsed on the worker threads. Only the
/// part before the `(` — header and banner, where the comments are — is comment-stripped. `None`
/// whenever anything is unusual (no header, a comment or bad token inside the list, a count that
/// does not match, an unclosed list), so every error message comes from the reference reader.
fn parse_label_list_fast(text: &str) -> Option<Vec<usize>> {
    let (count, open) = label_list_open(text)?;
    let rest = &text[open + 1..];
    let inner = &rest[..rest.find(')')?];
    let values = crate::list_parse::par_map_tokens(inner, |token| token.parse::<usize>().ok())?;
    (values.len() == count).then_some(values)
}

/// `text` without its `/* */` and `//` comments (a `/*` that never closes drops the rest).
fn clean_comments(text: &str) -> String {
    let mut without_block = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("/*") {
        without_block.push_str(&rest[..i]);
        match rest[i..].find("*/") {
            Some(j) => rest = &rest[i + j + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    without_block.push_str(rest);
    without_block
        .lines()
        .map(|l| l.find("//").map(|i| &l[..i]).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `(declared count, offset of the list's '(')` for `parse_label_list_fast`: the header, banner
/// comments, count and `(` in the layout OpenFOAM writes. Needs only the text up to the `(`, so
/// a streamed reader can call it on the head of the file.
pub(crate) fn label_list_open(text: &str) -> Option<(usize, usize)> {
    let header = text.find("FoamFile")?;
    let close = header + text[header..].find('}')?;
    let open = close + text[close..].find('(')?;
    // The reference reader strips comments from the whole text first; here only the head.
    let head = clean_comments(&text[..=open]);
    let after_header = &head[head.find("FoamFile")?..];
    let body = after_header[after_header.find('}')? + 1..].trim_start();
    let count_end = body.find(|c: char| !c.is_ascii_digit())?;
    let count: usize = body[..count_end].parse().ok()?;
    if body[count_end..].trim_start() != "(" {
        return None;
    }
    Some((count, open))
}

/// The reference reader for `parse_label_list`: the whole text is comment-stripped first.
fn parse_label_list_reference(text: &str) -> Result<Vec<usize>, FileProblem> {
    let damaged = |detail: String| FileProblem::new(FileErrorKind::Damaged, detail);
    let without_block_comments = {
        let mut out = String::new();
        let mut rest = text;
        while let Some(i) = rest.find("/*") {
            out.push_str(&rest[..i]);
            match rest[i..].find("*/") {
                Some(j) => rest = &rest[i + j + 2..],
                None => {
                    rest = "";
                    break;
                }
            }
        }
        out.push_str(rest);
        out
    };
    let cleaned: String = without_block_comments
        .lines()
        .map(|l| l.find("//").map(|i| &l[..i]).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n");
    // Skip the FoamFile { ... } header dictionary.
    let body = match cleaned.find("FoamFile") {
        Some(i) => {
            let after = &cleaned[i..];
            let close = after
                .find('}')
                .ok_or_else(|| damaged("the FoamFile header is not closed".to_string()))?;
            &after[close + 1..]
        }
        None => cleaned.as_str(),
    };
    let body = body.trim_start();
    let count_end = body
        .find(|c: char| !c.is_ascii_digit())
        .ok_or_else(|| damaged("the list has no '(' after its count".to_string()))?;
    let count: usize = body[..count_end]
        .parse()
        .map_err(|_| damaged("the list does not start with an entry count".to_string()))?;
    let after_count = body[count_end..].trim_start();
    let inner = after_count
        .strip_prefix('(')
        .ok_or_else(|| damaged("the list has no '(' after its count".to_string()))?;
    let close = inner.find(')').ok_or_else(|| {
        FileProblem::new(FileErrorKind::Incomplete, "the list is not closed with ')'")
    })?;
    let values: Vec<usize> = inner[..close]
        .split_whitespace()
        .map(|t| {
            t.parse::<usize>()
                .map_err(|_| damaged(format!("'{t}' is not a cell/face index")))
        })
        .collect::<Result<_, _>>()?;
    if values.len() != count {
        return Err(damaged(format!(
            "the list declares {} but holds {}",
            count_of(count, "entry", "entries"),
            values.len()
        )));
    }
    Ok(values)
}

/// An integer list (`owner`, `neighbour`) in either format.
pub fn read_labels(path: &Path) -> Result<Vec<usize>, FileError> {
    read_labels_inner(path).map_err(|p| p.for_file(path))
}

/// A text file whose `FoamFile` header is present, as text, whatever format the header names. The
/// meshing crate reads the `sets/*` files this way: real OpenFOAM v2406 and OpenFOAM 11 write them
/// as ascii lists even under `writeFormat binary`. A file with no header, or that is not text, is
/// named, never guessed at.
pub fn read_checked_text(path: &Path) -> Result<String, FileError> {
    let bytes = read_bytes(path)?;
    let text = parse_header(&bytes)
        .and_then(|_| text_of(&bytes).map(str::to_string))
        .map_err(|p| p.for_file(path))?;
    Ok(text)
}

/// `points`: one `[x, y, z]` per point, in metres.
pub fn read_points(path: &Path) -> Result<Vec<[f64; 3]>, FileError> {
    read_points_inner(path).map_err(|p| p.for_file(path))
}

/// `faces`: each face's point indices, one `Vec` per face. Binary files hold a
/// `faceCompactList`. Prefer `read_face_list`, which stores the faces flat.
pub fn read_faces(path: &Path) -> Result<Vec<Vec<usize>>, FileError> {
    read_face_list(path).map(|faces| faces.to_nested())
}

/// `faces`: each face's point indices, stored flat (`poly_mesh::FaceList`). Binary files hold a
/// `faceCompactList`. A point index above `u32::MAX` is refused (`Unsupported`).
pub fn read_face_list(path: &Path) -> Result<crate::poly_mesh::FaceList, FileError> {
    read_faces_inner(path).map_err(|p| p.for_file(path))
}

/// A mesh file read whole: its bytes and header.
fn open_whole(source: &crate::foam_stream::FoamSource) -> Result<(Vec<u8>, Header), FileProblem> {
    let bytes = source.read_all()?;
    let header = parse_header(&bytes)?;
    Ok((bytes, header))
}

/// Opens a mesh file, streaming it with `stream` when it is large; `Err(source)` when it is to
/// be read whole (small, or a layout the streamed reader leaves to the whole-file reader).
fn open_streamed<T>(
    path: &Path,
    stream: impl FnOnce(&crate::foam_stream::FoamSource) -> Result<Option<T>, FileProblem>,
) -> Result<Result<T, crate::foam_stream::FoamSource>, FileProblem> {
    let source = crate::foam_stream::FoamSource::open(path)
        .map_err(|e| FileProblem::new(e.kind, e.detail))?;
    if source.is_large() {
        if let Some(value) = stream(&source)? {
            return Ok(Ok(value));
        }
    }
    Ok(Err(source))
}

fn read_labels_inner(path: &Path) -> Result<Vec<usize>, FileProblem> {
    let source = match open_streamed(path, crate::foam_stream::labels)? {
        Ok(labels) => return Ok(labels),
        Err(source) => source,
    };
    let (bytes, header) = open_whole(&source)?;
    match header.format {
        Format::Ascii => parse_label_list(text_of(&bytes)?),
        Format::Binary {
            label_bytes,
            big_endian,
            ..
        } => {
            let mut cursor = Cursor {
                bytes: &bytes,
                pos: header.end,
            };
            decode_labels(cursor.list(label_bytes)?, label_bytes, big_endian)
        }
    }
}

/// A binary label list's entries, decoded on the worker threads for a large list. A bad entry
/// is reported by file order (the first one), whichever worker finds it.
fn decode_labels(
    data: &[u8],
    label_bytes: usize,
    big_endian: bool,
) -> Result<Vec<usize>, FileProblem> {
    let mut out = Vec::new();
    decode_labels_into(data, label_bytes, big_endian, &mut out)?;
    Ok(out)
}

/// A `faceCompactList`'s two lists as a face list: the offsets must start at 0, end at the
/// label count and never decrease.
pub(crate) fn compact_faces(
    offsets: Vec<usize>,
    labels: Vec<u32>,
) -> Result<crate::poly_mesh::FaceList, FileProblem> {
    if offsets.first() != Some(&0) || offsets.last() != Some(&labels.len()) {
        return Err(FileProblem::new(
            FileErrorKind::Damaged,
            "its face offsets do not match its point list",
        ));
    }
    crate::poly_mesh::FaceList::from_parts(offsets, labels).ok_or_else(|| {
        FileProblem::new(FileErrorKind::Damaged, "its face offsets are out of order")
    })
}

/// One binary point label as a `u32`: negative is `Damaged`, as in `decode_label`; above
/// `u32::MAX` (only possible with 64-bit labels) is a layout StokesFOAM does not read.
fn decode_point_label(bytes: &[u8], big_endian: bool) -> Result<u32, FileProblem> {
    let value = decode_label(bytes, big_endian)?;
    u32::try_from(value).map_err(|_| {
        FileProblem::new(
            FileErrorKind::Unsupported,
            format!(
                "it holds the point index {value}, above the 4294967295 points StokesFOAM reads"
            ),
        )
    })
}

/// A binary list of point labels, decoded on the worker threads for a large list; the first bad
/// entry in file order is the one reported.
fn decode_point_labels(
    data: &[u8],
    label_bytes: usize,
    big_endian: bool,
) -> Result<Vec<u32>, FileProblem> {
    let mut out = Vec::new();
    decode_point_labels_into(data, label_bytes, big_endian, &mut out)?;
    Ok(out)
}

fn read_points_inner(path: &Path) -> Result<Vec<[f64; 3]>, FileProblem> {
    let source = match open_streamed(path, crate::foam_stream::points)? {
        Ok(points) => return Ok(points),
        Err(source) => source,
    };
    let (bytes, header) = open_whole(&source)?;
    match header.format {
        Format::Ascii => crate::poly_mesh::parse_points(text_of(&bytes)?).map_err(|_| {
            FileProblem::new(
                FileErrorKind::Incomplete,
                "its points list is incomplete or unreadable",
            )
        }),
        Format::Binary {
            scalar_bytes,
            big_endian,
            ..
        } => {
            let mut cursor = Cursor {
                bytes: &bytes,
                pos: header.end,
            };
            let data = cursor.list(3 * scalar_bytes)?;
            let mut points = Vec::new();
            decode_points_into(data, scalar_bytes, big_endian, &mut points);
            Ok(points)
        }
    }
}

fn read_faces_inner(path: &Path) -> Result<crate::poly_mesh::FaceList, FileProblem> {
    let source = match open_streamed(path, crate::foam_stream::faces)? {
        Ok(faces) => return Ok(faces),
        Err(source) => source,
    };
    let (bytes, header) = open_whole(&source)?;
    match header.format {
        Format::Ascii => crate::poly_mesh::parse_faces(text_of(&bytes)?).map_err(|_| {
            FileProblem::new(
                FileErrorKind::Incomplete,
                "its faces list is incomplete or unreadable",
            )
        }),
        Format::Binary {
            label_bytes,
            big_endian,
            ..
        } => {
            if header.class != "faceCompactList" {
                return Err(FileProblem::new(
                    FileErrorKind::Unsupported,
                    format!(
                        "it is a binary '{}' file; StokesFOAM reads binary faces only as a \
                         faceCompactList",
                        header.class
                    ),
                ));
            }
            let mut cursor = Cursor {
                bytes: &bytes,
                pos: header.end,
            };
            let offsets = decode_labels(cursor.list(label_bytes)?, label_bytes, big_endian)?;
            let labels = decode_point_labels(cursor.list(label_bytes)?, label_bytes, big_endian)?;
            compact_faces(offsets, labels)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(class: &str, arch: Option<&str>) -> Vec<u8> {
        let arch = arch.map_or(String::new(), |a| format!("    arch        \"{a}\";\n"));
        format!(
            "/*---*\\\n| banner |\n\\*---*/\nFoamFile\n{{\n    version     2.0;\n    format      \
             binary;\n{arch}    class       {class};\n    note        \"nPoints:2 }} odd\";\n    \
             object      x;\n}}\n// * * * * * //\n\n"
        )
        .into_bytes()
    }

    fn labels32(values: &[i32]) -> Vec<u8> {
        let mut out = format!("{}\n(", values.len()).into_bytes();
        for v in values {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(b")\n");
        out
    }

    fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("stokesfoam-foam-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// Issue #112: a binary label list reads as OpenFOAM writes it, with and without an `arch`
    /// entry (OpenFOAM 11 omits it), and in 64-bit and big-endian layouts; the comment lines
    /// between the header and the data are skipped, and a `}` inside a quoted header note does
    /// not end the header.
    #[test]
    fn test_issue_112_binary_label_lists_in_every_layout() {
        let mut bytes = header("labelList", Some("LSB;label=32;scalar=64"));
        bytes.extend(labels32(&[0, 7, 300_000]));
        assert_eq!(
            read_labels(&file("labels-v2406", &bytes)).unwrap(),
            vec![0, 7, 300_000]
        );
        let mut bytes = header("labelList", None);
        bytes.extend(labels32(&[4, 5]));
        assert_eq!(
            read_labels(&file("labels-of11", &bytes)).unwrap(),
            vec![4, 5]
        );

        let mut bytes = header("labelList", Some("LSB;label=64;scalar=64"));
        bytes.extend(b"2\n(");
        for v in [3i64, 1 << 40] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(b")\n");
        assert_eq!(
            read_labels(&file("labels-64", &bytes)).unwrap(),
            vec![3, 1 << 40]
        );

        let mut bytes = header("labelList", Some("MSB;label=32;scalar=64"));
        bytes.extend(b"2\n(");
        for v in [9i32, 258] {
            bytes.extend(v.to_be_bytes());
        }
        bytes.extend(b")\n");
        assert_eq!(
            read_labels(&file("labels-be", &bytes)).unwrap(),
            vec![9, 258]
        );

        let mut bytes = header("labelList", None);
        bytes.extend(b"0()\n");
        assert_eq!(
            read_labels(&file("labels-empty", &bytes)).unwrap(),
            Vec::<usize>::new()
        );
    }

    /// Issue #112: binary points (64- and 32-bit scalars) and a faceCompactList read back.
    #[test]
    fn test_issue_112_binary_points_and_compact_faces() {
        let mut bytes = header("vectorField", Some("LSB;label=32;scalar=64"));
        bytes.extend(b"2\n(");
        for v in [0.5f64, -1.0, 2.0, 1e-3, 0.0, 7.25] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(b")\n");
        assert_eq!(
            read_points(&file("points-64", &bytes)).unwrap(),
            vec![[0.5, -1.0, 2.0], [1e-3, 0.0, 7.25]]
        );
        let mut bytes = header("vectorField", Some("LSB;label=32;scalar=32"));
        bytes.extend(b"1\n(");
        for v in [0.5f32, 1.5, -2.0] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(b")\n");
        assert_eq!(
            read_points(&file("points-32", &bytes)).unwrap(),
            vec![[0.5, 1.5, -2.0]]
        );

        // A triangle and a quad: offsets 0, 3, 7, then the 7 point labels.
        let mut bytes = header("faceCompactList", None);
        bytes.extend(labels32(&[0, 3, 7]));
        bytes.extend(labels32(&[0, 1, 2, 3, 4, 5, 6]));
        assert_eq!(
            read_faces(&file("faces", &bytes)).unwrap(),
            vec![vec![0, 1, 2], vec![3, 4, 5, 6]]
        );
        let faces = read_face_list(&file("faces", &bytes)).unwrap();
        assert_eq!(faces.offsets(), [0, 3, 7]);
        assert_eq!(faces.row(1), [3, 4, 5, 6]);
    }

    /// Issue #112: a text file under a binary case (a set, as real v2406 and OpenFOAM 11 write it)
    /// reads as text whatever its header says; one with no header, or that is not text, is named.
    #[test]
    fn test_issue_112_checked_text_reads_a_set_under_a_binary_header() {
        let mut bytes = header("faceSet", Some("LSB;label=32;scalar=64"));
        bytes.extend(
            b"3
(
4
5
6
)
",
        );
        let text = read_checked_text(&file("set", &bytes)).unwrap();
        assert!(text.ends_with(
            "3
(
4
5
6
)
"
        ));

        let mut bytes = header("faceSet", None);
        bytes.extend([0xff, 0xfe, 0x00]);
        let err = read_checked_text(&file("set-garbled", &bytes)).unwrap_err();
        assert_eq!(err.kind, FileErrorKind::Damaged);
        assert!(err.detail.contains("not readable text"), "{err}");
        assert_eq!(err.file, "set-garbled");
    }

    /// Issue #112 review (no silent fallback) and issue #151: a file with no FoamFile header is a
    /// named `Damaged` problem for every reader (never `Incomplete`, "still being written"),
    /// naming the file relative to the case and giving the next action.
    #[test]
    fn test_issue_112_a_file_with_no_header_is_a_named_error() {
        let dir = std::env::temp_dir()
            .join(format!("stokesfoam-headerless-{}", std::process::id()))
            .join("constant")
            .join("polyMesh");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("owner");
        std::fs::write(&path, b"3\n(\n4\n5\n6\n)\n").unwrap();
        for result in [
            read_labels(&path).map(drop),
            read_checked_text(&path).map(drop),
            read_points(&path).map(drop),
            read_faces(&path).map(drop),
        ] {
            let err = result.unwrap_err();
            assert_eq!(err.kind, FileErrorKind::Damaged);
            assert_eq!(err.file, "constant/polyMesh/owner");
            let shown = err.to_string();
            assert!(shown.contains("no FoamFile header"), "{shown}");
            assert!(shown.contains("Run the case again"), "{shown}");
            assert!(!shown.contains(dir.to_str().unwrap()), "{shown}");
        }
    }

    /// Issue #151: case-relative names never carry an absolute path.
    #[test]
    fn test_issue_151_case_relative_names() {
        let p = Path::new(r"C:\Users\someone\proj\case\constant\polyMesh\sets\skewFaces");
        assert_eq!(case_relative(p), "constant/polyMesh/sets/skewFaces");
        let p = Path::new(r"C:\Users\someone\proj\case\1000\p");
        assert_eq!(case_relative(p), "1000/p");
        let p = Path::new(r"C:\Users\someone\proj\case\system\controlDict");
        assert_eq!(case_relative(p), "system/controlDict");
        assert_eq!(case_relative(Path::new(r"C:\x\y\points")), "points");
        // A case under a folder called `system` or `constant` never shows that parent folder.
        assert_eq!(
            case_relative(Path::new(r"C:\system\wing\mesh.log")),
            "mesh.log"
        );
        assert_eq!(
            case_relative(Path::new(r"C:\constant\wing\log.txt")),
            "log.txt"
        );
        assert_eq!(
            case_relative(Path::new(r"C:\system\wing\constant\polyMesh\points")),
            "constant/polyMesh/points"
        );
        assert_eq!(case_relative(Path::new(r"C:\system\wing\0.5\p")), "0.5/p");
    }

    /// #176: with no case on disk, a numeric parent folder is a time directory only when the
    /// file looks like an OpenFOAM field. A year-named folder holding `notes.txt` is not.
    #[test]
    fn test_issue_176_numeric_folder_is_not_a_time_directory_for_ordinary_files() {
        assert_eq!(
            case_relative(Path::new("/nowhere/2024/notes.txt")),
            "notes.txt"
        );
        assert_eq!(case_relative(Path::new("/nowhere/2024/run.log")), "run.log");
        assert_eq!(
            case_relative(Path::new("/nowhere/2024/report.pdf")),
            "report.pdf"
        );
        // Names that parse as numbers but are not time names.
        assert_eq!(case_relative(Path::new("/nowhere/inf/p")), "p");
        assert_eq!(case_relative(Path::new("/nowhere/NaN/p")), "p");
        assert_eq!(case_relative(Path::new("/nowhere/+5/p")), "p");
        // Real time directories still work.
        assert_eq!(case_relative(Path::new("/nowhere/case/1000/p")), "1000/p");
        assert_eq!(case_relative(Path::new("/nowhere/case/0.5/U")), "0.5/U");
        assert_eq!(
            case_relative(Path::new("/nowhere/case/0.orig/p")),
            "0.orig/p"
        );
        assert_eq!(case_relative(Path::new("/nowhere/case/1e-05/p")), "1e-05/p");
        assert_eq!(
            case_relative(Path::new("/nowhere/case/processor1/100/phi.gz")),
            "processor1/100/phi.gz"
        );
    }

    /// #176: counts in messages use the singular for exactly one.
    #[test]
    fn test_issue_176_counts_use_singular_and_plural() {
        assert_eq!(count_of(0, "cell", "cells"), "0 cells");
        assert_eq!(count_of(1, "cell", "cells"), "1 cell");
        assert_eq!(count_of(2, "entry", "entries"), "2 entries");
        assert_eq!(count_of(1, "entry", "entries"), "1 entry");
    }

    /// Issue #151 review: every path inside the case keeps its case-relative path — multi-region
    /// meshes, processor folders and `0.orig` — and only a path outside any case is the bare
    /// file name.
    #[test]
    fn test_issue_151_case_relative_keeps_regions_processors_and_orig() {
        for (case, expected) in [
            (
                r"C:\x\case\constant\fluid\polyMesh\points",
                "constant/fluid/polyMesh/points",
            ),
            (
                r"C:\x\case\processor0\constant\polyMesh\points",
                "processor0/constant/polyMesh/points",
            ),
            (r"C:\x\case\processor3\1000\p", "processor3/1000/p"),
            (r"C:\x\case\0.orig\p", "0.orig/p"),
        ] {
            assert_eq!(case_relative(Path::new(case)), expected, "{case}");
        }
        // On disk: the case is the nearest folder holding system/controlDict, whatever the
        // folders above or inside it are called.
        let case = std::env::temp_dir()
            .join(format!("stokesfoam-casebase-{}", std::process::id()))
            .join("system")
            .join("wing");
        std::fs::create_dir_all(case.join("system")).unwrap();
        std::fs::write(case.join("system").join("controlDict"), "x").unwrap();
        for relative in [
            "constant/fluid/polyMesh/points",
            "processor0/constant/polyMesh/points",
            "0.orig/p",
            "postProcessing/forces/0/force.dat",
        ] {
            assert_eq!(case_relative(&case.join(relative)), relative);
        }
        assert_eq!(case_relative(&case.join("mesh-run.log")), "mesh-run.log");
        // Outside the case: the bare file name.
        assert_eq!(
            case_relative(Path::new(r"C:\elsewhere\notes.txt")),
            "notes.txt"
        );
        std::fs::remove_dir_all(case.parent().unwrap().parent().unwrap()).ok();
    }

    /// Issue #112 review: a truncated binary file, and a count larger than the file, each give
    /// the same `Incomplete` error in every reader (the count is checked before anything is sized
    /// from it), and a list cut just before its closing `)` is `Incomplete` too.
    #[test]
    fn test_issue_112_truncated_and_oversized_binary_lists_are_named_errors() {
        let incomplete = |err: FileError, count: &str| {
            assert_eq!(err.kind, FileErrorKind::Incomplete, "{err}");
            assert!(
                err.detail.contains(&format!(
                    "declares {count} entries but the file ends sooner"
                )),
                "{err}"
            );
        };
        // Truncated: 3 labels declared, only 1 label's bytes present.
        let mut bytes = header("labelList", None);
        bytes.extend(b"3\n(");
        bytes.extend(1i32.to_le_bytes());
        incomplete(read_labels(&file("trunc-labels", &bytes)).unwrap_err(), "3");
        // Truncated points: 2 declared, 1 point (3 doubles) present.
        let mut bytes = header("vectorField", Some("LSB;label=32;scalar=64"));
        bytes.extend(b"2\n(");
        for v in [1.0f64, 2.0, 3.0] {
            bytes.extend(v.to_le_bytes());
        }
        incomplete(read_points(&file("trunc-points", &bytes)).unwrap_err(), "2");
        // Truncated faces: the offsets list is whole, the labels list is cut.
        let mut bytes = header("faceCompactList", None);
        bytes.extend(labels32(&[0, 3]));
        bytes.extend(b"3\n(");
        bytes.extend(0i32.to_le_bytes());
        incomplete(read_faces(&file("trunc-faces", &bytes)).unwrap_err(), "3");
        // A count far larger than the file (and than memory) is refused, not allocated.
        for (name, class) in [
            ("big-labels", "labelList"),
            ("big-points", "vectorField"),
            ("big-faces", "faceCompactList"),
        ] {
            let mut bytes = header(class, None);
            bytes.extend(b"4000000000\n(");
            let path = file(name, &bytes);
            let err = match class {
                "labelList" => read_labels(&path).unwrap_err(),
                "vectorField" => read_points(&path).unwrap_err(),
                _ => read_faces(&path).unwrap_err(),
            };
            incomplete(err, "4000000000");
        }
        // All entries present but the closing ')' missing: the file was cut at its end.
        let mut bytes = header("labelList", None);
        bytes.extend(b"1\n(");
        bytes.extend(5i32.to_le_bytes());
        let err = read_labels(&file("no-close", &bytes)).unwrap_err();
        assert_eq!(err.kind, FileErrorKind::Incomplete);
        assert!(err.detail.contains("has no ')'"), "{err}");
    }

    /// Issue #112 review: header entries that share a line (`format binary; class labelList;`)
    /// are read, and a quoted value holding `;` (the `arch` string) stays whole.
    #[test]
    fn test_issue_112_header_entries_may_share_a_line() {
        let mut bytes =
            b"FoamFile\n{ version 2.0; format binary; arch \"MSB;label=32;scalar=64\"; \
                          class labelList; object owner; }\n// * * //\n"
                .to_vec();
        bytes.extend(b"2\n(");
        for v in [9i32, 258] {
            bytes.extend(v.to_be_bytes());
        }
        bytes.extend(b")\n");
        assert_eq!(
            read_labels(&file("one-line-header", &bytes)).unwrap(),
            vec![9, 258]
        );
        let h = parse_header(&bytes).unwrap();
        assert_eq!(h.class, "labelList");
        assert_eq!(
            h.format,
            Format::Binary {
                label_bytes: 4,
                scalar_bytes: 8,
                big_endian: true
            }
        );
    }

    /// Ascii files still read through the existing text parsers.
    #[test]
    fn test_issue_112_ascii_files_are_unchanged() {
        let text = "FoamFile\n{\n    format ascii;\n    class labelList;\n}\n3\n(\n4\n5\n6\n)\n";
        assert_eq!(
            read_labels(&file("ascii", text.as_bytes())).unwrap(),
            vec![4, 5, 6]
        );
    }

    /// Issue #112: what cannot be read is named, never guessed: a truncated list (a file
    /// still being written), a count larger than the file, a negative label, a compressed
    /// file, and binary faces that are not a faceCompactList.
    #[test]
    fn test_issue_112_unreadable_binary_files_are_named_problems() {
        let mut bytes = header("labelList", None);
        bytes.extend(labels32(&[1, 2, 3]));
        bytes.truncate(bytes.len() - 6);
        let err = read_labels(&file("truncated", &bytes)).unwrap_err();
        assert_eq!(err.kind, FileErrorKind::Incomplete, "{err}");

        let mut bytes = header("labelList", None);
        bytes.extend(b"999999999999\n(");
        let err = read_labels(&file("huge-count", &bytes)).unwrap_err();
        assert_eq!(err.kind, FileErrorKind::Incomplete, "{err}");

        let mut bytes = header("labelList", None);
        bytes.extend(labels32(&[-1]));
        let err = read_labels(&file("negative", &bytes)).unwrap_err();
        assert_eq!(err.kind, FileErrorKind::Damaged, "{err}");
        assert!(err.detail.contains("negative"), "{err}");

        let path = file("owner.gz", b"not read");
        let missing = path.with_file_name("owner");
        let err = read_labels(&missing).unwrap_err();
        assert_eq!(err.kind, FileErrorKind::Compressed, "{err}");
        assert!(
            err.to_string().contains("compressed .gz")
                && err.to_string().contains("writeCompression off"),
            "{err}"
        );

        let mut bytes = header("faceList", None);
        bytes.extend(labels32(&[0]));
        let err = read_faces(&file("faces-plain", &bytes)).unwrap_err();
        assert_eq!(err.kind, FileErrorKind::Unsupported, "{err}");
        assert!(
            err.detail.contains("faceCompactList") && err.to_string().contains("writeFormat ascii"),
            "{err}"
        );
    }

    /// The fast label-list reader and the reference reader agree, including on a list large
    /// enough to be parsed in parallel, comments, bad tokens and miscounted lists.
    #[test]
    fn test_fast_label_list_reader_agrees_with_the_reference_reader() {
        let header = "/*--- banner ---*/\nFoamFile\n{\n    version 2.0;\n    format ascii;\n    class labelList;\n    object owner;\n}\n// ***\n\n";
        let big: String = (0..100_000)
            .map(|i| format!("{}\n", i * 3 % 1000))
            .collect();
        let cases = [
            format!("{header}100000\n(\n{big})\n"),
            format!("{header}3(1 2 3)\n"),
            format!("{header}3\n(\n1\n2 // two\n3\n)\n"),
            format!("{header}3\n(\n1\n2\n)\n"),
            format!("{header}3\n(\n1\nx\n3\n)\n"),
            format!("{header}3\n(\n1\n2\n3\n"),
            format!("{header}0\n(\n)\n"),
            "3\n(\n1\n2\n3\n)\n".to_string(),
        ];
        for text in &cases {
            assert_eq!(
                parse_label_list(text),
                parse_label_list_reference(text),
                "first 60 chars: {:?}",
                &text[..60.min(text.len())]
            );
        }
    }
}
