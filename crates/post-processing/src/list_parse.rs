//! Fast, parallel reading of OpenFOAM's ascii lists (`N`, `(`, one entry per line, `)`) — the
//! shape of `points`, `faces`, `owner`, `neighbour` and a field's `nonuniform` values, which for
//! a 10-million-cell case are tens of millions of lines.
//!
//! The reference behaviour is `poly_mesh::find_count_and_list_body` (comments stripped line by
//! line, then the first all-digit line followed by a `(` line starts the list, and the first
//! `)` line ends it). That function copies the whole text three times; this module finds the
//! same list without copying (`list_body_raw`) and hands the body to workers in line-aligned
//! chunks (`par_map_lines`). A list whose body holds a `//` comment — which OpenFOAM does not
//! write inside a list — is detected by the workers and re-read through the reference function,
//! so the result is the same either way.

use crate::PostProcessingError;
use parallel::prelude::*;

/// Lists with fewer body bytes than this are parsed on the calling thread.
const MIN_PARALLEL_BYTES: usize = 256 * 1024;

fn without_comment(line: &str) -> &str {
    line.find("//").map_or(line, |i| &line[..i])
}

/// `(count, body)` of the first list in `text`, with `body` borrowed from `text` exactly as
/// written: no comments stripped, blank lines and indentation left in (callers skip blank lines
/// and trim). `None` when no list opens, or the one that does never closes (a truncated write) —
/// as `find_count_and_list_body` returns `None`.
pub(crate) fn list_body_raw(text: &str) -> Option<(usize, &str)> {
    let mut lines = text.split('\n');
    let mut pos = 0usize; // byte offset where `line` starts
    let mut line = lines.next()?;
    // The count line, then a `(` line; the body starts on the line after the `(`.
    let (count, body_start) = loop {
        let next_pos = pos + line.len() + 1;
        let next = lines.next();
        if let Ok(count) = without_comment(line).trim().parse::<usize>() {
            if let Some(next_line) = next {
                if without_comment(next_line).trim() == "(" {
                    break (count, next_pos + next_line.len() + 1);
                }
            }
        }
        line = next?;
        pos = next_pos;
    };
    let rest = text.get(body_start..)?;
    // The first line that is `)` (after its own comment and surrounding space).
    let mut offset = 0;
    for line in rest.split('\n') {
        if line.trim_start().starts_with(')') && without_comment(line).trim() == ")" {
            return Some((count, &rest[..offset]));
        }
        offset += line.len() + 1;
    }
    None
}

/// The byte offsets splitting `body` into line-aligned chunks of about `target` bytes.
fn chunk_bounds(body: &str, target: usize) -> Vec<(usize, usize)> {
    let bytes = body.as_bytes();
    let mut bounds = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let mut end = (start + target).min(bytes.len());
        if end < bytes.len() {
            end = bytes[end..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(bytes.len(), |i| end + i + 1);
        }
        bounds.push((start, end));
        start = end;
    }
    bounds
}

/// What reading one chunk of a list body produced.
enum Chunk<T, E> {
    Items(Vec<T>),
    /// The chunk holds a `//` comment: the caller must use the reference reader.
    Comment,
    Failed(E),
}

/// Applies `parse` to every non-blank line of `body` (trimmed), in file order, using the worker
/// threads for a large body, and returns the results in line order. The first failing line's
/// error (by file order, never by which thread got there first) is returned. `Ok(None)` when
/// the body holds a `//` comment anywhere — nothing is returned for it, the caller falls back.
pub(crate) fn par_map_lines<T: Send, E: Send>(
    body: &str,
    parse: impl Fn(&str) -> Result<T, E> + Sync,
) -> Result<Option<Vec<T>>, E> {
    let run = |text: &str| -> Chunk<T, E> {
        if text.as_bytes().windows(2).any(|w| w == b"//") {
            return Chunk::Comment;
        }
        let mut items = Vec::with_capacity(text.len() / 16);
        for line in text.split('\n') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match parse(line) {
                Ok(item) => items.push(item),
                Err(e) => return Chunk::Failed(e),
            }
        }
        Chunk::Items(items)
    };
    let chunks: Vec<Chunk<T, E>> = if parallel::worth_parallel_over(body.len(), MIN_PARALLEL_BYTES)
    {
        let target = (body.len() / (parallel::thread_count() * 4)).max(MIN_PARALLEL_BYTES / 2);
        let bounds = chunk_bounds(body, target);
        parallel::install(|| {
            bounds
                .par_iter()
                .map(|&(start, end)| run(&body[start..end]))
                .collect()
        })
    } else {
        vec![run(body)]
    };
    let mut parts = Vec::with_capacity(chunks.len());
    let mut comment = false;
    for chunk in chunks {
        match chunk {
            Chunk::Items(items) => parts.push(items),
            Chunk::Comment => comment = true,
            // A chunk before this one that had a comment would send us to the reference reader
            // anyway, whose own error for the same line is what the caller reports.
            Chunk::Failed(e) if !comment => return Err(e),
            Chunk::Failed(_) => {}
        }
    }
    if comment {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    for part in parts {
        out.extend(part);
    }
    Ok(Some(out))
}

/// The whitespace-separated tokens of `inner`, each read by `parse` (`None` fails the whole
/// read), on the worker threads for a large `inner`; the results are in token order. `None`
/// also when `inner` holds a comment marker (`//` or `/*`), which is not a list entry.
pub(crate) fn par_map_tokens<T: Send>(
    inner: &str,
    parse: impl Fn(&str) -> Option<T> + Sync,
) -> Option<Vec<T>> {
    let run = |text: &str| -> Option<Vec<T>> {
        if text.as_bytes().windows(2).any(|w| w == b"//" || w == b"/*") {
            return None;
        }
        text.split_whitespace().map(&parse).collect()
    };
    if !parallel::worth_parallel_over(inner.len(), MIN_PARALLEL_BYTES) {
        return run(inner);
    }
    let target = (inner.len() / (parallel::thread_count() * 4)).max(MIN_PARALLEL_BYTES / 2);
    let bytes = inner.as_bytes();
    // Chunk boundaries fall on whitespace so no token is split.
    let mut bounds = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let mut end = (start + target).min(bytes.len());
        while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
            end += 1;
        }
        bounds.push((start, end));
        start = end;
    }
    let parts: Vec<Option<Vec<T>>> = parallel::install(|| {
        bounds
            .par_iter()
            .map(|&(start, end)| run(&inner[start..end]))
            .collect()
    });
    let mut out = Vec::with_capacity(parts.iter().flatten().map(Vec::len).sum());
    for part in parts {
        out.extend(part?);
    }
    Some(out)
}

/// Reads the first list of `text` with `parse_line` applied to each of its entries, returning
/// `(declared count, entries)`. Fast path on the raw text; if the list body holds a comment,
/// the reference reader's cleaned body is parsed instead. `Incomplete` when there is no
/// complete list.
pub(crate) fn read_list<T: Send>(
    text: &str,
    parse_line: impl Fn(&str) -> Result<T, PostProcessingError> + Sync,
) -> Result<(usize, Vec<T>), PostProcessingError> {
    let (count, body) = list_body_raw(text).ok_or(PostProcessingError::Incomplete)?;
    if let Some(items) = par_map_lines(body, &parse_line)? {
        return Ok((count, items));
    }
    let (count, cleaned) =
        crate::poly_mesh::find_count_and_list_body(text).ok_or(PostProcessingError::Incomplete)?;
    let items = par_map_lines(&cleaned, &parse_line)?.ok_or(PostProcessingError::Incomplete)?;
    Ok((count, items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poly_mesh::find_count_and_list_body;

    /// The raw list finder returns the same count and the same non-blank body lines as the
    /// reference reader, on every layout the reference reader accepts or rejects.
    #[test]
    fn test_list_body_raw_agrees_with_the_reference_reader() {
        let cases = [
            "FoamFile\n{\n    version 2.0;\n}\n\n3\n(\n1\n2\n3\n)\n",
            "// banner\n/* x */\n\n4\n(\n  (0 0 0)  \n\n(1 0 0)\n(1 1 0)\n(0 1 0)\n)\n;\n",
            "FoamFile { }\n2\n(\r\n10\r\n20\r\n)\r\n",
            "5\n(\n1\n2\n",                 // never closed
            "no list here\n",               // no count
            "7\nnot a paren\n8\n(\n9\n)\n", // first digit line is not followed by `(`
            "2\n(\n1 // note\n2\n)  // end\n",
            "1\n(\n// whole line\n5\n)\n",
            "0\n(\n)\n",
        ];
        for text in cases {
            let reference = find_count_and_list_body(text);
            let raw = list_body_raw(text);
            match (reference, raw) {
                (None, None) => {}
                (Some((count, body)), Some((raw_count, raw_body))) => {
                    assert_eq!(count, raw_count, "{text:?}");
                    if !raw_body.contains("//") {
                        let kept: Vec<&str> = raw_body
                            .split('\n')
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .collect();
                        let reference_lines: Vec<&str> = body.lines().collect();
                        assert_eq!(kept, reference_lines, "{text:?}");
                    }
                }
                (a, b) => panic!("reference {a:?} vs raw {b:?} for {text:?}"),
            }
        }
    }

    #[test]
    fn test_par_map_lines_is_in_order_and_matches_serial_for_a_large_body() {
        let body: String = (0..200_000).map(|i| format!("  {i}\n\n")).collect();
        assert!(body.len() > MIN_PARALLEL_BYTES);
        let parsed = par_map_lines(&body, |l| l.parse::<usize>().map_err(|_| l.to_string()))
            .unwrap()
            .unwrap();
        assert_eq!(parsed, (0..200_000).collect::<Vec<_>>());
    }

    #[test]
    fn test_par_map_lines_reports_the_first_bad_line_in_file_order() {
        let mut body: String = (0..200_000).map(|i| format!("{i}\n")).collect();
        body.push_str("bad-late\n");
        body.insert_str(0, "bad-first\n");
        let err = par_map_lines(&body, |l| l.parse::<usize>().map_err(|_| l.to_string()));
        assert_eq!(err.unwrap_err(), "bad-first");
    }

    #[test]
    fn test_par_map_lines_defers_to_the_reference_when_a_comment_is_present() {
        let mut body: String = (0..100_000).map(|i| format!("{i}\n")).collect();
        body.push_str("7 // trailing\n");
        let out = par_map_lines(&body, |l| Ok::<_, ()>(l.to_string())).unwrap();
        assert!(out.is_none());
    }
}
