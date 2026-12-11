//! Reading large OpenFOAM files without holding them whole (PST-16: a 50 GB case opens in under
//! 30 s and under 4 GB).
//!
//! **Key decision: streamed reads, not a memory map.** A map of a file that OpenFOAM truncates
//! while it is being read faults the process (SIGBUS on Linux) instead of returning an error, and
//! on Windows an open mapping stops the solver from truncating its own output file. So a large
//! file is read in windows of a few megabytes through an ordinary handle (`FoamSource`): at most
//! one window of the file is in memory at a time, next to the values decoded from it.
//!
//! **Reads stay safe while OpenFOAM writes.** `FoamSource` notes the file's length and
//! modification time when it opens the file. A read that comes up short, or a file whose length
//! or modification time has moved by the end of the read, is `Incomplete` ("it changed while it
//! was being read"): never a mix of old and new data, never a crash.
//!
//! **Same result as the whole-file readers, by construction.** A streamed reader handles only the
//! layout OpenFOAM writes (header, banner, count, `(`, one entry per line or raw binary entries,
//! `)`). Anything else — a comment inside a list, an unreadable entry, a count that does not
//! match, a list that does not close, text that is not UTF-8 — makes it give up (`Ok(None)`), and
//! the caller re-reads the file the whole-file way, whose result or error is what it always was.
//! Files below `stream_min_bytes()` are always read whole.

use crate::foam_files::{
    self, compressed_sibling, parse_header, Cursor, FileError, FileErrorKind, FileProblem, Format,
};
use crate::list_parse::{self, LineFold, Window};
use crate::PostProcessingError;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::SystemTime;

/// How much of a file's start a streamed reader looks at for the header, banner and list opening.
const HEAD_BYTES: usize = 1 << 20;
/// How much a binary list's count and `(`, or its closing `)`, may be preceded by blanks and
/// comments.
const MARK_BYTES: usize = 64 * 1024;

#[cfg(not(test))]
fn stream_min_bytes() -> usize {
    64 << 20
}

#[cfg(not(test))]
fn window_bytes() -> usize {
    16 << 20
}

#[cfg(test)]
thread_local! {
    /// Tests lower these on their own thread to stream small files in many windows.
    pub(crate) static TEST_SIZES: std::cell::Cell<(usize, usize)> =
        const { std::cell::Cell::new((64 << 20, 16 << 20)) };
}

#[cfg(test)]
fn stream_min_bytes() -> usize {
    TEST_SIZES.with(|s| s.get().0)
}

#[cfg(test)]
fn window_bytes() -> usize {
    TEST_SIZES.with(|s| s.get().1)
}

/// The problem for a file that moved under the reader.
fn changed() -> FileProblem {
    FileProblem::new(
        FileErrorKind::Incomplete,
        "it changed while it was being read (OpenFOAM is probably still writing it)",
    )
}

fn unreadable(e: &std::io::Error) -> FileProblem {
    FileProblem::new(
        FileErrorKind::Unreadable,
        format!("it could not be read ({e})"),
    )
}

/// An open OpenFOAM file, with the length and modification time it had when it was opened.
pub(crate) struct FoamSource {
    file: File,
    len: usize,
    modified: Option<SystemTime>,
}

impl FoamSource {
    /// Opens `path`. A failure names the cause (the OS error text, which carries no path), or
    /// that only a `.gz` copy exists.
    pub(crate) fn open(path: &Path) -> Result<Self, FileError> {
        let named = |e: std::io::Error| {
            compressed_sibling(path).unwrap_or_else(|| unreadable(&e).for_file(path))
        };
        let file = File::open(path).map_err(named)?;
        let meta = file.metadata().map_err(named)?;
        if meta.is_dir() {
            // A folder opens on some systems; reading it gives the OS's own error.
            let error = (&file)
                .read(&mut [0u8; 1])
                .err()
                .unwrap_or_else(|| std::io::Error::other("it is a folder"));
            return Err(named(error));
        }
        let len = usize::try_from(meta.len()).map_err(|_| {
            FileProblem::new(FileErrorKind::Unsupported, "it is too large to read here")
                .for_file(path)
        })?;
        Ok(Self {
            file,
            len,
            modified: meta.modified().ok(),
        })
    }

    /// The length the file had when it was opened.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Whether the file is large enough to be read in windows.
    pub(crate) fn is_large(&self) -> bool {
        self.len >= stream_min_bytes()
    }

    /// Fills `buf` from byte `start`. The file ending sooner than it did when opened is
    /// `changed()`.
    fn read_exact_at(&self, start: usize, buf: &mut [u8]) -> Result<(), FileProblem> {
        let mut file = &self.file;
        file.seek(SeekFrom::Start(start as u64))
            .map_err(|e| unreadable(&e))?;
        let mut filled = 0;
        while filled < buf.len() {
            match file.read(&mut buf[filled..]) {
                Ok(0) => return Err(changed()),
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(unreadable(&e)),
            }
        }
        Ok(())
    }

    /// Bytes `start..end` (clamped to the opened length).
    pub(crate) fn read_range(&self, start: usize, end: usize) -> Result<Vec<u8>, FileProblem> {
        let end = end.min(self.len);
        let mut buf = vec![0u8; end.saturating_sub(start)];
        self.read_exact_at(start, &mut buf)?;
        Ok(buf)
    }

    /// `changed()` when the file's length or modification time is not what it was when opened.
    pub(crate) fn check_unchanged(&self) -> Result<(), FileProblem> {
        let meta = self.file.metadata().map_err(|e| unreadable(&e))?;
        if meta.len() != self.len as u64 || meta.modified().ok() != self.modified {
            return Err(changed());
        }
        Ok(())
    }

    /// The whole file, checked unchanged after the read.
    pub(crate) fn read_all(&self) -> Result<Vec<u8>, FileProblem> {
        let bytes = self.read_range(0, self.len)?;
        self.check_unchanged()?;
        Ok(bytes)
    }

    /// The window of whole lines starting at `start`: up to `window_bytes()`, cut after its last
    /// line break unless it reaches the end of the file. `None` at the end of the file, and
    /// `Some(empty)` when a single line is longer than a window.
    fn lines_at(&self, start: usize) -> Result<Option<Vec<u8>>, FileProblem> {
        if start >= self.len {
            return Ok(None);
        }
        let mut window = self.read_range(start, start.saturating_add(window_bytes()))?;
        if start + window.len() < self.len {
            let keep = window
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |i| i + 1);
            window.truncate(keep);
        }
        Ok(Some(window))
    }

    /// Whether everything from `start` to the end of the file is UTF-8 text (the whole-file
    /// readers refuse a file that is not).
    fn rest_is_text(&self, start: usize) -> Result<bool, FileProblem> {
        let mut carry: Vec<u8> = Vec::new();
        let mut pos = start;
        while pos < self.len {
            let mut window = std::mem::take(&mut carry);
            window.extend(self.read_range(pos, pos.saturating_add(window_bytes()))?);
            pos = (pos + window_bytes()).min(self.len);
            if let Err(e) = std::str::from_utf8(&window) {
                // A character cut by the window's end goes on into the next window.
                if e.error_len().is_some() || pos >= self.len {
                    return Ok(false);
                }
                carry = window[e.valid_up_to()..].to_vec();
            }
        }
        Ok(carry.is_empty())
    }

    /// The file's first `HEAD_BYTES` and its header, when the header is in them.
    pub(crate) fn head(&self) -> Result<Option<(Vec<u8>, foam_files::Header)>, FileProblem> {
        let head = self.read_range(0, HEAD_BYTES)?;
        Ok(parse_header(&head).ok().map(|header| (head, header)))
    }
}

/// `head` cut after its last line break (unless it is the whole file), as text.
pub(crate) fn head_text(src: &FoamSource, head: &[u8]) -> Option<String> {
    let keep = if head.len() < src.len() {
        head.iter().rposition(|&b| b == b'\n')? + 1
    } else {
        head.len()
    };
    String::from_utf8(head[..keep].to_vec()).ok()
}

/// Streams the ascii list whose body starts at byte `body_start`, window by window: each window
/// is folded on the worker threads (`list_parse::fold_window`) and its entries handed to `sink`
/// in order. `Some(end)` once the closing `)` line is read, `end` being where the unread rest of
/// the file starts; `None` when the list is irregular or never closes.
fn stream_lines<A: Send>(
    src: &FoamSource,
    body_start: usize,
    new: impl Fn(usize) -> A + Sync,
    push: impl Fn(&mut A, &str) -> Result<(), PostProcessingError> + Sync,
    mut sink: impl FnMut(Vec<A>),
) -> Result<Option<usize>, FileProblem> {
    let mut pos = body_start;
    while let Some(window) = src.lines_at(pos)? {
        if window.is_empty() {
            return Ok(None);
        }
        let Ok(text) = std::str::from_utf8(&window) else {
            return Ok(None);
        };
        match list_parse::fold_window(text, &new, &push) {
            Window::Open(parts) => sink(parts),
            Window::Closed(parts) => {
                sink(parts);
                return Ok(Some(pos + window.len()));
            }
            Window::Irregular => return Ok(None),
        }
        pos += window.len();
    }
    Ok(None)
}

/// The tail checks every streamed ascii read ends with: the rest of the file is text, and the
/// file did not change while it was read.
fn finish_text(src: &FoamSource, end: usize) -> Result<bool, FileProblem> {
    if !src.rest_is_text(end)? {
        return Ok(false);
    }
    src.check_unchanged()?;
    Ok(true)
}

/// Streams an ascii list of one entry per line (`points`, a field's values), as
/// `list_parse::read_list` reads it: `(declared count, entries)`.
pub(crate) fn ascii_line_list<T: Send>(
    src: &FoamSource,
    text_head: &str,
    list_offset: usize,
    min_entry_bytes: usize,
    parse: impl Fn(&str) -> Result<T, PostProcessingError> + Sync,
) -> Result<Option<Vec<T>>, FileProblem> {
    let Some((count, body)) = list_parse::list_open(&text_head[list_offset..]) else {
        return Ok(None);
    };
    let mut out: Vec<T> = Vec::with_capacity(count.min(src.len() / min_entry_bytes.max(1)));
    let end = stream_lines(
        src,
        list_offset + body,
        |bytes| Vec::with_capacity(bytes / min_entry_bytes.max(1)),
        |acc: &mut Vec<T>, line| {
            acc.push(parse(line)?);
            Ok(())
        },
        |parts| {
            for part in parts {
                out.extend(part);
            }
        },
    )?;
    let Some(end) = end else {
        return Ok(None);
    };
    if out.len() != count || !finish_text(src, end)? {
        return Ok(None);
    }
    Ok(Some(out))
}

/// Where a binary list that starts (after blanks and comments) at byte `pos` holds its entries:
/// `(count, first entry byte)`, as `Cursor::list` reads it. `None` when its opening is not in
/// the next `MARK_BYTES`, or the file is too short for the entries (the whole-file reader names
/// those).
pub(crate) fn binary_list_at(
    src: &FoamSource,
    pos: usize,
    entry_bytes: usize,
) -> Result<Option<(usize, usize)>, FileProblem> {
    let window = src.read_range(pos, pos.saturating_add(MARK_BYTES))?;
    let mut cursor = Cursor {
        bytes: &window,
        pos: 0,
    };
    cursor.skip_blank();
    let digits = window[cursor.pos..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let Some(count) = std::str::from_utf8(&window[cursor.pos..cursor.pos + digits])
        .ok()
        .and_then(|t| t.parse::<usize>().ok())
    else {
        return Ok(None);
    };
    cursor.pos += digits;
    cursor.skip_blank();
    if cursor.pos >= window.len() || window[cursor.pos] != b'(' {
        return Ok(None);
    }
    let data = pos + cursor.pos + 1;
    let fits = count
        .checked_mul(entry_bytes)
        .is_some_and(|size| size <= src.len() - data);
    Ok(fits.then_some((count, data)))
}

/// Where the rest of the file starts after a binary list's entries end at `data_end`: after
/// its `)`. `None` when the `)` is not there.
fn binary_list_close(src: &FoamSource, data_end: usize) -> Result<Option<usize>, FileProblem> {
    let window = src.read_range(data_end, data_end.saturating_add(MARK_BYTES))?;
    let mut cursor = Cursor {
        bytes: &window,
        pos: 0,
    };
    cursor.skip_blank();
    Ok((window.get(cursor.pos) == Some(&b')')).then_some(data_end + cursor.pos + 1))
}

/// Decodes `count` binary entries of `entry_bytes` from byte `data` in blocks of about a window,
/// each handed to `decode` in file order, then checks the list's `)` and that the file did not
/// change. `None` when anything is off (the whole-file reader then decides).
pub(crate) fn binary_entries<E>(
    src: &FoamSource,
    count: usize,
    data: usize,
    entry_bytes: usize,
    mut decode: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<Option<usize>, FileProblem> {
    let size = count * entry_bytes;
    let Some(end) = binary_list_close(src, data + size)? else {
        return Ok(None);
    };
    let block = (window_bytes() / entry_bytes).max(1) * entry_bytes;
    let mut buf = vec![0u8; block.min(size)];
    let mut done = 0;
    while done < size {
        let n = block.min(size - done);
        src.read_exact_at(data + done, &mut buf[..n])?;
        if decode(&buf[..n]).is_err() {
            return Ok(None);
        }
        done += n;
    }
    Ok(Some(end))
}

/// `points`, streamed: `None` when the file is not one this reader handles.
pub(crate) fn points(src: &FoamSource) -> Result<Option<Vec<[f64; 3]>>, FileProblem> {
    let Some((head, header)) = src.head()? else {
        return Ok(None);
    };
    match header.format {
        Format::Ascii => {
            let Some(text) = head_text(src, &head) else {
                return Ok(None);
            };
            ascii_line_list(src, &text, 0, 8, |line| {
                crate::poly_mesh::parse_point_line(line).ok_or(PostProcessingError::Incomplete)
            })
        }
        Format::Binary {
            scalar_bytes,
            big_endian,
            ..
        } => {
            let entry = 3 * scalar_bytes;
            let Some((count, data)) = binary_list_at(src, header.end, entry)? else {
                return Ok(None);
            };
            let mut out: Vec<[f64; 3]> = Vec::with_capacity(count);
            let end = binary_entries(src, count, data, entry, |block| {
                foam_files::decode_points_into(block, scalar_bytes, big_endian, &mut out);
                Ok::<(), ()>(())
            })?;
            Ok(match end {
                Some(_) => {
                    src.check_unchanged()?;
                    Some(out)
                }
                None => None,
            })
        }
    }
}

/// `faces`, streamed: `None` when the file is not one this reader handles.
pub(crate) fn faces(src: &FoamSource) -> Result<Option<crate::poly_mesh::FaceList>, FileProblem> {
    use crate::poly_mesh::{FaceList, FaceRun};
    let Some((head, header)) = src.head()? else {
        return Ok(None);
    };
    match header.format {
        Format::Ascii => {
            let Some(text) = head_text(src, &head) else {
                return Ok(None);
            };
            let Some((count, body)) = list_parse::list_open(&text) else {
                return Ok(None);
            };
            let mut faces = FaceList::new();
            let end = stream_lines(
                src,
                body,
                FaceRun::with_capacity,
                FaceRun::push_line,
                |runs| {
                    for run in runs {
                        run.append_to(&mut faces);
                    }
                },
            )?;
            let Some(end) = end else {
                return Ok(None);
            };
            if faces.len() != count || !finish_text(src, end)? {
                return Ok(None);
            }
            Ok(Some(faces))
        }
        Format::Binary {
            label_bytes,
            big_endian,
            ..
        } => {
            if header.class != "faceCompactList" {
                return Ok(None);
            }
            let Some((count, data)) = binary_list_at(src, header.end, label_bytes)? else {
                return Ok(None);
            };
            let mut offsets = Vec::with_capacity(count);
            let Some(next) = binary_entries(src, count, data, label_bytes, |block| {
                foam_files::decode_labels_into(block, label_bytes, big_endian, &mut offsets)
            })?
            else {
                return Ok(None);
            };
            let Some((count, data)) = binary_list_at(src, next, label_bytes)? else {
                return Ok(None);
            };
            let mut labels = Vec::with_capacity(count);
            let end = binary_entries(src, count, data, label_bytes, |block| {
                foam_files::decode_point_labels_into(block, label_bytes, big_endian, &mut labels)
            })?;
            if end.is_none() {
                return Ok(None);
            }
            src.check_unchanged()?;
            Ok(foam_files::compact_faces(offsets, labels).ok())
        }
    }
}

/// `owner` / `neighbour`, streamed: `None` when the file is not one this reader handles.
pub(crate) fn labels(src: &FoamSource) -> Result<Option<Vec<usize>>, FileProblem> {
    let Some((head, header)) = src.head()? else {
        return Ok(None);
    };
    match header.format {
        Format::Ascii => {
            let Some(text) = head_text(src, &head) else {
                return Ok(None);
            };
            let Some((count, open)) = foam_files::label_list_open(&text) else {
                return Ok(None);
            };
            ascii_label_tokens(src, open + 1, count)
        }
        Format::Binary {
            label_bytes,
            big_endian,
            ..
        } => {
            let Some((count, data)) = binary_list_at(src, header.end, label_bytes)? else {
                return Ok(None);
            };
            let mut out = Vec::with_capacity(count);
            let end = binary_entries(src, count, data, label_bytes, |block| {
                foam_files::decode_labels_into(block, label_bytes, big_endian, &mut out)
            })?;
            if end.is_none() {
                return Ok(None);
            }
            src.check_unchanged()?;
            Ok(Some(out))
        }
    }
}

/// The ascii label tokens from byte `start` up to the first `)`, as `parse_label_list`'s fast
/// path reads them, in windows cut at whitespace so no token is split.
fn ascii_label_tokens(
    src: &FoamSource,
    start: usize,
    count: usize,
) -> Result<Option<Vec<usize>>, FileProblem> {
    let mut out = Vec::with_capacity(count.min(src.len() / 2));
    let mut pos = start;
    while pos < src.len() {
        let mut window = src.read_range(pos, pos.saturating_add(window_bytes()))?;
        let close = window.iter().position(|&b| b == b')');
        let piece_len = match close {
            Some(i) => i,
            None if pos + window.len() >= src.len() => return Ok(None),
            None => match window.iter().rposition(u8::is_ascii_whitespace) {
                Some(i) => i + 1,
                None => return Ok(None),
            },
        };
        window.truncate(piece_len);
        let Ok(piece) = std::str::from_utf8(&window) else {
            return Ok(None);
        };
        let Some(values) = list_parse::par_map_tokens(piece, |t| t.parse::<usize>().ok()) else {
            return Ok(None);
        };
        out.extend(values);
        pos += piece_len;
        if close.is_some() {
            if out.len() != count || !finish_text(src, pos)? {
                return Ok(None);
            }
            return Ok(Some(out));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_reader::read_field_file;
    use crate::foam_files::{read_face_list, read_labels, read_points};

    const BANNER: &str =
        "/*--------------------------------*- C++ -*----------------------------------*\\\n\
| =========                 |                                                 |\n\
\\*---------------------------------------------------------------------------*/\n";

    fn header(format: &str, class: &str, object: &str) -> String {
        format!(
            "{BANNER}FoamFile\n{{\n    version     2.0;\n    format      {format};\n    \
             arch        \"LSB;label=32;scalar=64\";\n    class       {class};\n    \
             object      {object};\n}}\n// * * * * * * * * * * * * * * * * * * * //\n\n"
        )
    }

    fn dir(label: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-stream-test-{label}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Reads with every file streamed in `window`-byte windows, then with every file read whole.
    fn streamed_and_whole<T>(window: usize, read: impl Fn() -> T) -> (T, T) {
        TEST_SIZES.with(|s| s.set((0, window)));
        let streamed = read();
        TEST_SIZES.with(|s| s.set((usize::MAX, 16 << 20)));
        let whole = read();
        TEST_SIZES.with(|s| s.set((64 << 20, 16 << 20)));
        (streamed, whole)
    }

    const N: usize = 3000;

    fn ascii_points() -> String {
        let mut t = header("ascii", "vectorField", "points") + &format!("{N}\n(\n");
        for i in 0..N {
            t += &format!("({} {}.5 -{}e-3)\n", i, i % 7, i * 3);
        }
        t + ")\n\n\n// ************************************************************************* //\n"
    }

    fn ascii_faces() -> String {
        let mut t = header("ascii", "faceList", "faces") + &format!("{N}\n(\n");
        for i in 0..N {
            if i % 5 == 0 {
                t += &format!("3({} {} {})\n", i, i + 1, i + 2);
            } else {
                t += &format!("4({} {} {} {})\n", i, i + 1, i + 2, i + 3);
            }
        }
        t + ")\n\n// ****** //\n"
    }

    fn ascii_labels() -> String {
        let mut t = header("ascii", "labelList", "owner") + &format!("{N}\n(\n");
        for i in 0..N {
            t += &format!("{}\n", i / 3);
        }
        t + ")\n\n// ****** //\n"
    }

    fn ascii_field(vector: bool) -> String {
        let (class, kind) = if vector {
            ("volVectorField", "vector")
        } else {
            ("volScalarField", "scalar")
        };
        let mut t = header("ascii", class, "U")
            + "dimensions      [0 1 -1 0 0 0 0];\n\n"
            + &format!("internalField   nonuniform List<{kind}> \n{N}\n(\n");
        for i in 0..N {
            if vector {
                t += &format!("({} -{} {}e-7)\n", i as f64 * 0.25, i, i);
            } else {
                t += &format!("{}\n", i as f64 * 0.125);
            }
        }
        t + ")\n;\n\nboundaryField\n{\n    inlet { type fixedValue; value uniform (1 0 0); }\n}\n"
    }

    fn binary_list(out: &mut Vec<u8>, count: usize, entry: impl Fn(usize, &mut Vec<u8>)) {
        out.extend(format!("{count}\n(").bytes());
        for i in 0..count {
            entry(i, out);
        }
        out.extend(b")\n");
    }

    fn binary_points() -> Vec<u8> {
        let mut b = header("binary", "vectorField", "points").into_bytes();
        binary_list(&mut b, N, |i, b| {
            for v in [i as f64, -(i as f64) * 0.5, 1e-3 * i as f64] {
                b.extend(v.to_le_bytes());
            }
        });
        b.extend(b"\n\n// ****** //\n");
        b
    }

    fn binary_faces() -> Vec<u8> {
        let mut b = header("binary", "faceCompactList", "faces").into_bytes();
        let size = |i: usize| if i.is_multiple_of(5) { 3 } else { 4 };
        let mut offsets = vec![0i32];
        for i in 0..N {
            offsets.push(offsets[i] + size(i));
        }
        binary_list(&mut b, N + 1, |i, b| b.extend(offsets[i].to_le_bytes()));
        b.extend(b"\n\n");
        let mut labels = Vec::new();
        for i in 0..N {
            for k in 0..size(i) {
                labels.push((i + k as usize) as i32);
            }
        }
        binary_list(&mut b, labels.len(), |i, b| {
            b.extend(labels[i].to_le_bytes())
        });
        b.extend(b"\n\n// ****** //\n");
        b
    }

    fn binary_labels() -> Vec<u8> {
        let mut b = header("binary", "labelList", "owner").into_bytes();
        binary_list(&mut b, N, |i, b| b.extend(((i / 3) as i32).to_le_bytes()));
        b.extend(b"\n\n// ****** //\n");
        b
    }

    fn binary_field(vector: bool) -> Vec<u8> {
        let (class, kind, n) = if vector {
            ("volVectorField", "vector", 3)
        } else {
            ("volScalarField", "scalar", 1)
        };
        let mut b = (header("binary", class, "p")
            + "dimensions      [0 2 -2 0 0 0 0];\n\n"
            + &format!("internalField   nonuniform List<{kind}> "))
            .into_bytes();
        binary_list(&mut b, N, |i, b| {
            for k in 0..n {
                b.extend((i as f64 * 0.5 + k as f64).to_le_bytes());
            }
        });
        b.extend(b";\n\nboundaryField\n{\n}\n");
        b
    }

    /// Every reader, on a well-formed file and on broken copies of it, gives the same result or
    /// the same error streamed (small windows, so a list spans many) as read whole.
    #[test]
    fn test_streamed_reads_match_whole_file_reads_for_ascii_and_binary() {
        let base = dir("match");
        type Read = Box<dyn Fn(&Path) -> String>;
        let readers: Vec<(&str, Vec<u8>, Read)> = vec![
            (
                "points",
                ascii_points().into_bytes(),
                Box::new(|p| format!("{:?}", read_points(p))),
            ),
            (
                "faces",
                ascii_faces().into_bytes(),
                Box::new(|p| format!("{:?}", read_face_list(p))),
            ),
            (
                "owner",
                ascii_labels().into_bytes(),
                Box::new(|p| format!("{:?}", read_labels(p))),
            ),
            (
                "U",
                ascii_field(true).into_bytes(),
                Box::new(|p| format!("{:?}", read_field_file(p))),
            ),
            (
                "p",
                ascii_field(false).into_bytes(),
                Box::new(|p| format!("{:?}", read_field_file(p))),
            ),
            (
                "bpoints",
                binary_points(),
                Box::new(|p| format!("{:?}", read_points(p))),
            ),
            (
                "bfaces",
                binary_faces(),
                Box::new(|p| format!("{:?}", read_face_list(p))),
            ),
            (
                "bowner",
                binary_labels(),
                Box::new(|p| format!("{:?}", read_labels(p))),
            ),
            (
                "bU",
                binary_field(true),
                Box::new(|p| format!("{:?}", read_field_file(p))),
            ),
            (
                "bp",
                binary_field(false),
                Box::new(|p| format!("{:?}", read_field_file(p))),
            ),
        ];
        for (name, good, read) in &readers {
            let middle = good.len() / 2;
            let mut variants: Vec<(&str, Vec<u8>)> = vec![("good", good.clone())];
            variants.push(("truncated", good[..middle].to_vec()));
            variants.push(("truncated at the end", good[..good.len() - 30].to_vec()));
            let mut comment = good.clone();
            comment.splice(middle..middle, b"\n// a comment\n".iter().copied());
            variants.push(("comment", comment));
            let mut not_text = good.clone();
            let at = good.len() - 3;
            not_text[at] = 0xFF;
            variants.push(("not text at the end", not_text));
            let mut extra = good.clone();
            let at = middle + good[middle..].iter().position(|&b| b == b'\n').unwrap() + 1;
            extra.splice(at..at, b"7\n".iter().copied());
            variants.push(("an extra line", extra));
            for (variant, bytes) in variants {
                let path = base.join(name);
                std::fs::write(&path, &bytes).unwrap();
                for window in [97, 1000, 1 << 20] {
                    let (streamed, whole) = streamed_and_whole(window, || read(&path));
                    assert_eq!(streamed, whole, "{name}, {variant}, {window}-byte windows");
                }
                if variant == "good" {
                    assert!(!read(&path).contains("Err"), "{name}: {}", read(&path));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A file truncated, grown, or rewritten after it was opened is `Incomplete` ("it changed
    /// while it was being read"), streamed or whole — never old and new data mixed.
    #[test]
    fn test_a_file_that_changes_while_it_is_read_is_incomplete() {
        let base = dir("changes");
        let path = base.join("points");
        let good = ascii_points().into_bytes();
        type Change<'a> = (&'a str, Box<dyn Fn() + 'a>);
        let changes: Vec<Change> = vec![
            (
                "truncated",
                Box::new(|| {
                    std::fs::OpenOptions::new()
                        .write(true)
                        .open(&path)
                        .unwrap()
                        .set_len(good.len() as u64 / 2)
                        .unwrap()
                }),
            ),
            (
                "grown",
                Box::new(|| {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new()
                        .append(true)
                        .open(&path)
                        .unwrap();
                    f.write_all(b"more\n").unwrap();
                }),
            ),
            (
                "rewritten",
                Box::new(|| {
                    let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
                    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
                    f.set_modified(later).unwrap();
                }),
            ),
        ];
        for (change, apply) in &changes {
            for streamed in [true, false] {
                std::fs::write(&path, &good).unwrap();
                let src = FoamSource::open(&path).unwrap();
                apply();
                TEST_SIZES.with(|s| s.set((0, 500)));
                let result = if streamed {
                    points(&src).map(|_| ())
                } else {
                    src.read_all().map(|_| ())
                };
                TEST_SIZES.with(|s| s.set((64 << 20, 16 << 20)));
                let problem = result.expect_err(change);
                assert_eq!(problem.kind, FileErrorKind::Incomplete, "{change}");
                assert!(
                    problem.detail.contains("changed while it was being read"),
                    "{change}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The streamed readers keep at most a window of the file in memory: a list is never read
    /// whole into one buffer (checked through the window size alone, not a memory probe).
    #[test]
    fn test_lines_at_cuts_windows_at_line_breaks_and_flags_an_over_long_line() {
        let base = dir("windows");
        let path = base.join("f");
        std::fs::write(&path, b"ab\ncdef\ngh").unwrap();
        let src = FoamSource::open(&path).unwrap();
        TEST_SIZES.with(|s| s.set((0, 6)));
        assert_eq!(src.lines_at(0).unwrap(), Some(b"ab\n".to_vec()));
        assert_eq!(src.lines_at(3).unwrap(), Some(b"cdef\n".to_vec()));
        assert_eq!(src.lines_at(8).unwrap(), Some(b"gh".to_vec()));
        assert_eq!(src.lines_at(10).unwrap(), None);
        TEST_SIZES.with(|s| s.set((0, 3)));
        assert_eq!(src.lines_at(3).unwrap(), Some(Vec::new()));
        TEST_SIZES.with(|s| s.set((64 << 20, 16 << 20)));
        let _ = std::fs::remove_dir_all(&base);
    }
}
