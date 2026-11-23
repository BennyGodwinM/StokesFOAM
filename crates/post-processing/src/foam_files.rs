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

use std::path::Path;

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

const NO_HEADER: &str = "the file has no FoamFile header; it is not an OpenFOAM mesh file. Check \
     that it was not truncated or overwritten, then re-mesh";

pub(crate) fn parse_header(bytes: &[u8]) -> Result<Header, String> {
    // No silent fallback: a file with no header is not an OpenFOAM mesh file this reader knows,
    // so it is named, not guessed to be ascii.
    let Some(start) = find(bytes, b"FoamFile") else {
        return Err(NO_HEADER.to_string());
    };
    let open = find(&bytes[start..], b"{")
        .map(|i| start + i)
        .ok_or_else(|| "the file's FoamFile header has no '{'".to_string())?;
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
    let close = close.ok_or_else(|| "the file's FoamFile header is not closed".to_string())?;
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
        Some(other) => return Err(format!("the file has the unknown format '{other}'")),
    };
    Ok(Header {
        format,
        class,
        end: close + 1,
    })
}

fn bits_to_bytes(bits: &str, what: &str) -> Result<usize, String> {
    match bits.trim() {
        "32" => Ok(4),
        "64" => Ok(8),
        other => Err(format!(
            "the file stores its {what} as {other} bits, which this reader does not support"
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

    fn expect(&mut self, byte: u8, what: &str) -> Result<(), String> {
        self.skip_blank();
        if self.bytes.get(self.pos) == Some(&byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("the list has no '{}' {what}", byte as char))
        }
    }

    /// One list: its ascii entry count, `(`, `count * entry_bytes` raw bytes, `)`.
    pub(crate) fn list(&mut self, entry_bytes: usize) -> Result<&[u8], String> {
        self.skip_blank();
        let digits = self.bytes[self.pos..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let count: usize = std::str::from_utf8(&self.bytes[self.pos..self.pos + digits])
            .ok()
            .and_then(|t| t.parse().ok())
            .ok_or_else(|| "the list does not start with an entry count".to_string())?;
        self.pos += digits;
        self.expect(b'(', "after its count")?;
        // The count is checked against what is left before anything is sized from it.
        let size = count
            .checked_mul(entry_bytes)
            .filter(|size| *size <= self.bytes.len() - self.pos)
            .ok_or_else(|| {
                format!(
                    "the list declares {count} entries but the file is shorter (file still \
                     being written?)"
                )
            })?;
        let data = &self.bytes[self.pos..self.pos + size];
        self.pos += size;
        self.expect(b')', "after its entries (file still being written?)")?;
        Ok(data)
    }
}

/// The message for `path` when only `path.gz` exists: StokesFOAM reads no compressed OpenFOAM
/// file, and says which one and what to do. `None` when there is no such `.gz` sibling.
pub(crate) fn compressed_sibling(path: &Path) -> Option<String> {
    let gz = path.with_file_name(format!(
        "{}.gz",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("")
    ));
    (!path.exists() && gz.is_file()).then(|| {
        format!(
            "{} is compressed (.gz), which StokesFOAM cannot read. Set writeCompression off in \n             system/controlDict and run the case again",
            path.display()
        )
    })
}

pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| {
        compressed_sibling(path)
            .unwrap_or_else(|| format!("could not read {}: {e}", path.display()))
    })
}

fn decode_label(bytes: &[u8], big_endian: bool) -> Result<usize, String> {
    let value: i64 = match (bytes.len(), big_endian) {
        (4, false) => i64::from(i32::from_le_bytes(bytes.try_into().unwrap())),
        (4, true) => i64::from(i32::from_be_bytes(bytes.try_into().unwrap())),
        (8, false) => i64::from_le_bytes(bytes.try_into().unwrap()),
        (_, _) => i64::from_be_bytes(bytes.try_into().unwrap()),
    };
    usize::try_from(value).map_err(|_| format!("the list holds the negative index {value}"))
}

pub(crate) fn decode_scalar(bytes: &[u8], big_endian: bool) -> f64 {
    match (bytes.len(), big_endian) {
        (4, false) => f64::from(f32::from_le_bytes(bytes.try_into().unwrap())),
        (4, true) => f64::from(f32::from_be_bytes(bytes.try_into().unwrap())),
        (8, false) => f64::from_le_bytes(bytes.try_into().unwrap()),
        (_, _) => f64::from_be_bytes(bytes.try_into().unwrap()),
    }
}

pub(crate) fn text_of(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|_| {
        "the file is not readable text, though its header says ascii (a damaged or compressed file)"
            .to_string()
    })
}

/// Reads an OpenFOAM ascii label list (a `cellSet`/`faceSet`, `owner`, or `neighbour` file):
/// the FoamFile header and `//`/`/* */` comments are skipped, then either the multi-line
/// `N\n(\n a\n b\n)` layout or the one-line `N(a b)` layout OpenFOAM uses for short lists is
/// read. Errors (rather than guessing) when the count does not match the entries.
pub fn parse_label_list(text: &str) -> Result<Vec<usize>, String> {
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
                .ok_or_else(|| "the FoamFile header is not closed".to_string())?;
            &after[close + 1..]
        }
        None => cleaned.as_str(),
    };
    let body = body.trim_start();
    let count_end = body
        .find(|c: char| !c.is_ascii_digit())
        .ok_or_else(|| "the list has no '(' after its count".to_string())?;
    let count: usize = body[..count_end]
        .parse()
        .map_err(|_| "the list does not start with an entry count".to_string())?;
    let after_count = body[count_end..].trim_start();
    let inner = after_count
        .strip_prefix('(')
        .ok_or_else(|| "the list has no '(' after its count".to_string())?;
    let close = inner
        .find(')')
        .ok_or_else(|| "the list is not closed with ')' (file still being written?)".to_string())?;
    let values: Vec<usize> = inner[..close]
        .split_whitespace()
        .map(|t| {
            t.parse::<usize>()
                .map_err(|_| format!("'{t}' is not a cell/face index"))
        })
        .collect::<Result<_, _>>()?;
    if values.len() != count {
        return Err(format!(
            "the list declares {count} entries but holds {}",
            values.len()
        ));
    }
    Ok(values)
}

/// Prefixes a reader's error with the file it is about (`file: the file has no FoamFile header…`).
/// A message that already names its file (it could not be read, or it is compressed) is passed
/// through.
pub fn named(file: &str, error: String) -> String {
    if error.starts_with("could not read") || error.contains(" is compressed (.gz)") {
        error
    } else {
        format!("{file}: {error}")
    }
}

/// An integer list (`owner`, `neighbour`, a `cellSet`/`faceSet`) in either format.
pub fn read_labels(path: &Path) -> Result<Vec<usize>, String> {
    let bytes = read_bytes(path)?;
    let header = parse_header(&bytes)?;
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
            cursor
                .list(label_bytes)?
                .chunks_exact(label_bytes)
                .map(|c| decode_label(c, big_endian))
                .collect()
        }
    }
}

/// A text file whose `FoamFile` header is present, as text, whatever format the header names. The
/// meshing crate reads the `sets/*` files this way: real OpenFOAM v2406 and OpenFOAM 11 write them
/// as ascii lists even under `writeFormat binary`. A file with no header, or that is not text, is
/// named, never guessed at.
pub fn read_checked_text(path: &Path) -> Result<String, String> {
    let bytes = read_bytes(path)?;
    parse_header(&bytes)?;
    Ok(text_of(&bytes)?.to_string())
}

/// `points`: one `[x, y, z]` per point, in metres.
pub fn read_points(path: &Path) -> Result<Vec<[f64; 3]>, String> {
    let bytes = read_bytes(path)?;
    let header = parse_header(&bytes)?;
    match header.format {
        Format::Ascii => crate::poly_mesh::parse_points(text_of(&bytes)?)
            .map_err(|_| "the file is incomplete or unreadable".to_string()),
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
            Ok(data
                .chunks_exact(3 * scalar_bytes)
                .map(|p| {
                    let c = |i: usize| {
                        decode_scalar(&p[i * scalar_bytes..(i + 1) * scalar_bytes], big_endian)
                    };
                    [c(0), c(1), c(2)]
                })
                .collect())
        }
    }
}

/// `faces`: each face's point indices. Binary files hold a `faceCompactList`.
pub fn read_faces(path: &Path) -> Result<Vec<Vec<usize>>, String> {
    let bytes = read_bytes(path)?;
    let header = parse_header(&bytes)?;
    match header.format {
        Format::Ascii => crate::poly_mesh::parse_faces(text_of(&bytes)?)
            .map_err(|_| "the file is incomplete or unreadable".to_string()),
        Format::Binary {
            label_bytes,
            big_endian,
            ..
        } => {
            if header.class != "faceCompactList" {
                return Err(format!(
                    "the file is a binary '{}' file; StokesFOAM reads binary faces only as a \
                     faceCompactList. Set writeFormat ascii in system/controlDict and re-mesh",
                    header.class
                ));
            }
            let mut cursor = Cursor {
                bytes: &bytes,
                pos: header.end,
            };
            let to_labels = |data: &[u8]| -> Result<Vec<usize>, String> {
                data.chunks_exact(label_bytes)
                    .map(|c| decode_label(c, big_endian))
                    .collect()
            };
            let offsets = to_labels(cursor.list(label_bytes)?)?;
            let labels = to_labels(cursor.list(label_bytes)?)?;
            if offsets.first() != Some(&0) || offsets.last() != Some(&labels.len()) {
                return Err(
                    "the file has face offsets that do not match its point list".to_string()
                );
            }
            offsets
                .windows(2)
                .map(|w| {
                    labels
                        .get(w[0]..w[1])
                        .map(<[usize]>::to_vec)
                        .ok_or_else(|| {
                            "the file has face offsets that are out of order".to_string()
                        })
                })
                .collect()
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
        assert!(err.contains("not readable text"), "{err}");
    }

    /// Issue #112 review (no silent fallback): a file with no FoamFile header is a named
    /// problem for every reader, never read as ascii on a guess.
    #[test]
    fn test_issue_112_a_file_with_no_header_is_a_named_error() {
        let expected = "the file has no FoamFile header; it is not an OpenFOAM mesh file. Check \
                        that it was not truncated or overwritten, then re-mesh";
        let path = file("headerless", b"3\n(\n4\n5\n6\n)\n");
        for result in [
            read_labels(&path).map(drop),
            read_checked_text(&path).map(drop),
            read_points(&path).map(drop),
            read_faces(&path).map(drop),
        ] {
            assert_eq!(result.unwrap_err(), expected);
        }
        assert_eq!(
            named("constant/polyMesh/owner", expected.to_string()),
            format!("constant/polyMesh/owner: {expected}")
        );
    }

    /// Issue #112 review: a truncated binary file, and a count larger than the file, each give
    /// the same named error in every reader (the count is checked before anything is sized
    /// from it), and a list cut just before its closing `)` is named too.
    #[test]
    fn test_issue_112_truncated_and_oversized_binary_lists_are_named_errors() {
        let shorter = |count: usize| {
            format!(
                "the list declares {count} entries but the file is shorter (file still being \
                 written?)"
            )
        };
        // Truncated: 3 labels declared, only 1 label's bytes present.
        let mut bytes = header("labelList", None);
        bytes.extend(b"3\n(");
        bytes.extend(1i32.to_le_bytes());
        assert_eq!(
            read_labels(&file("trunc-labels", &bytes)).unwrap_err(),
            shorter(3)
        );
        // Truncated points: 2 declared, 1 point (3 doubles) present.
        let mut bytes = header("vectorField", Some("LSB;label=32;scalar=64"));
        bytes.extend(b"2\n(");
        for v in [1.0f64, 2.0, 3.0] {
            bytes.extend(v.to_le_bytes());
        }
        assert_eq!(
            read_points(&file("trunc-points", &bytes)).unwrap_err(),
            shorter(2)
        );
        // Truncated faces: the offsets list is whole, the labels list is cut.
        let mut bytes = header("faceCompactList", None);
        bytes.extend(labels32(&[0, 3]));
        bytes.extend(b"3\n(");
        bytes.extend(0i32.to_le_bytes());
        assert_eq!(
            read_faces(&file("trunc-faces", &bytes)).unwrap_err(),
            shorter(3)
        );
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
            assert_eq!(err, shorter(4_000_000_000), "{name}");
        }
        // All entries present but the closing ')' missing: the file was cut at its end.
        let mut bytes = header("labelList", None);
        bytes.extend(b"1\n(");
        bytes.extend(5i32.to_le_bytes());
        assert_eq!(
            read_labels(&file("no-close", &bytes)).unwrap_err(),
            "the list has no ')' after its entries (file still being written?)"
        );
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
        assert!(
            err.contains("shorter") || err.contains("still being written"),
            "{err}"
        );

        let mut bytes = header("labelList", None);
        bytes.extend(b"999999999999\n(");
        assert!(read_labels(&file("huge-count", &bytes))
            .unwrap_err()
            .contains("shorter"));

        let mut bytes = header("labelList", None);
        bytes.extend(labels32(&[-1]));
        assert!(read_labels(&file("negative", &bytes))
            .unwrap_err()
            .contains("negative"));

        let path = file("owner.gz", b"not read");
        let missing = path.with_file_name("owner");
        let err = read_labels(&missing).unwrap_err();
        assert!(
            err.contains("compressed (.gz)") && err.contains("writeCompression off"),
            "{err}"
        );

        let mut bytes = header("faceList", None);
        bytes.extend(labels32(&[0]));
        let err = read_faces(&file("faces-plain", &bytes)).unwrap_err();
        assert!(
            err.contains("faceCompactList") && err.contains("writeFormat ascii"),
            "{err}"
        );
    }
}
