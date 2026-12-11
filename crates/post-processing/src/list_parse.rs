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
enum Chunk<A, E> {
    Items(A),
    /// Streaming only: the chunk holds the list's closing `)` line; `A` holds the entries before
    /// it, and nothing after it was read.
    Closed(A),
    /// The chunk holds a `//` comment: the caller must use the reference reader.
    Comment,
    Failed(E),
}

/// Whether `line` (untrimmed) is the line that closes a list: `)` alone, after its own comment
/// and surrounding space — as `list_body_raw` decides.
fn is_close_line(line: &str) -> bool {
    line.trim_start().starts_with(')') && without_comment(line).trim() == ")"
}

/// Reads the non-blank lines of `text` (trimmed) into a fresh accumulator. In whole-body mode
/// (`streaming == false`) a `//` anywhere in the chunk makes it a `Comment` chunk, as before.
/// In streaming mode the chunk stops at the list's closing line (`Closed`), and only the lines
/// before it are checked for a comment.
fn fold_chunk<A, E>(
    text: &str,
    streaming: bool,
    new: &(impl Fn(usize) -> A + Sync),
    push: &(impl Fn(&mut A, &str) -> Result<(), E> + Sync),
) -> Chunk<A, E> {
    if !streaming && text.as_bytes().windows(2).any(|w| w == b"//") {
        return Chunk::Comment;
    }
    let mut acc = new(text.len());
    for line in text.split('\n') {
        if streaming {
            if is_close_line(line) {
                return Chunk::Closed(acc);
            }
            if line.contains("//") {
                return Chunk::Comment;
            }
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Err(e) = push(&mut acc, line) {
            return Chunk::Failed(e);
        }
    }
    Chunk::Items(acc)
}

/// `fold_chunk` over line-aligned chunks of `body`, on the worker threads for a large body; the
/// chunks' results in body order.
fn fold_chunks<A: Send, E: Send>(
    body: &str,
    streaming: bool,
    new: impl Fn(usize) -> A + Sync,
    push: impl Fn(&mut A, &str) -> Result<(), E> + Sync,
) -> Vec<Chunk<A, E>> {
    if parallel::worth_parallel_over(body.len(), MIN_PARALLEL_BYTES) {
        let target =
            (body.len() / (parallel::effective_thread_count() * 4)).max(MIN_PARALLEL_BYTES / 2);
        let bounds = chunk_bounds(body, target);
        parallel::install(|| {
            bounds
                .par_iter()
                .map(|&(start, end)| fold_chunk(&body[start..end], streaming, &new, &push))
                .collect()
        })
    } else {
        vec![fold_chunk(body, streaming, &new, &push)]
    }
}

/// The whole-body chunks' accumulators in order, or the first failing line's error (by file
/// order), or `Ok(None)` when the body holds a `//` comment anywhere (see `par_map_lines`).
fn merge_chunks<A, E>(chunks: Vec<Chunk<A, E>>) -> Result<Option<Vec<A>>, E> {
    let mut parts = Vec::with_capacity(chunks.len());
    let mut comment = false;
    for chunk in chunks {
        match chunk {
            Chunk::Items(items) | Chunk::Closed(items) => parts.push(items),
            Chunk::Comment => comment = true,
            // A chunk before this one that had a comment would send us to the reference reader
            // anyway, whose own error for the same line is what the caller reports.
            Chunk::Failed(e) if !comment => return Err(e),
            Chunk::Failed(_) => {}
        }
    }
    Ok((!comment).then_some(parts))
}

/// Applies `parse` to every non-blank line of `body` (trimmed), in file order, using the worker
/// threads for a large body, and returns the results in line order. The first failing line's
/// error (by file order, never by which thread got there first) is returned. `Ok(None)` when
/// the body holds a `//` comment anywhere — nothing is returned for it, the caller falls back.
pub(crate) fn par_map_lines<T: Send, E: Send>(
    body: &str,
    parse: impl Fn(&str) -> Result<T, E> + Sync,
) -> Result<Option<Vec<T>>, E> {
    let chunks = fold_chunks(
        body,
        false,
        |bytes| Vec::with_capacity(bytes / 16),
        |items: &mut Vec<T>, line| {
            items.push(parse(line)?);
            Ok(())
        },
    );
    let Some(parts) = merge_chunks(chunks)? else {
        return Ok(None);
    };
    let mut out = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    for part in parts {
        out.extend(part);
    }
    Ok(Some(out))
}

/// A per-chunk accumulator of list entries, for lists whose entries are better stored flat than
/// one value per line (`poly_mesh::FaceRun`: no allocation per face).
pub(crate) trait LineFold: Send + Sized {
    /// An empty accumulator for a chunk of about `bytes` bytes.
    fn with_capacity(bytes: usize) -> Self;
    /// Reads one trimmed, non-blank entry line.
    fn push_line(&mut self, line: &str) -> Result<(), PostProcessingError>;
}

/// `read_list`, with each chunk's entries folded into an `F`: `(declared count, chunks in
/// order)`. The same fast path and the same fallback to the reference reader.
pub(crate) fn read_list_folded<F: LineFold>(
    text: &str,
) -> Result<(usize, Vec<F>), PostProcessingError> {
    let (count, body) = list_body_raw(text).ok_or(PostProcessingError::Incomplete)?;
    if let Some(parts) = merge_chunks(fold_chunks(body, false, F::with_capacity, F::push_line))? {
        return Ok((count, parts));
    }
    let (count, cleaned) =
        crate::poly_mesh::find_count_and_list_body(text).ok_or(PostProcessingError::Incomplete)?;
    let parts = merge_chunks(fold_chunks(&cleaned, false, F::with_capacity, F::push_line))?
        .ok_or(PostProcessingError::Incomplete)?;
    Ok((count, parts))
}

/// What one streamed window of a list body gave (`fold_window`).
pub(crate) enum Window<A> {
    /// Every line of the window was an entry; the list goes on in the next window.
    Open(Vec<A>),
    /// The window holds the list's closing line; these are the entries before it.
    Closed(Vec<A>),
    /// A comment, an unreadable entry: the caller re-reads the file the whole-file way, so the
    /// result (or the error) is exactly that reader's.
    Irregular,
}

/// Folds one window of a list body (whole lines only) on the worker threads, stopping at the
/// closing `)` line: the streamed counterpart of `read_list_folded`'s fast path.
pub(crate) fn fold_window<A: Send>(
    window: &str,
    new: impl Fn(usize) -> A + Sync,
    push: impl Fn(&mut A, &str) -> Result<(), PostProcessingError> + Sync,
) -> Window<A> {
    let mut parts = Vec::new();
    for chunk in fold_chunks(window, true, new, push) {
        match chunk {
            Chunk::Items(items) => parts.push(items),
            Chunk::Closed(items) => {
                parts.push(items);
                return Window::Closed(parts);
            }
            Chunk::Comment | Chunk::Failed(_) => return Window::Irregular,
        }
    }
    Window::Open(parts)
}

/// Where the first list of `text` opens: `(declared count, byte offset of the line after the
/// `(` line)` — the start `list_body_raw` gives, without needing the list to be closed (a
/// streamed reader has only the head of the file).
pub(crate) fn list_open(text: &str) -> Option<(usize, usize)> {
    let mut lines = text.split('\n');
    let mut pos = 0usize;
    let mut line = lines.next()?;
    loop {
        let next_pos = pos + line.len() + 1;
        let next = lines.next();
        if let Ok(count) = without_comment(line).trim().parse::<usize>() {
            if let Some(next_line) = next {
                if without_comment(next_line).trim() == "(" {
                    // The `(` line must be whole (followed by a line break) in `text`.
                    let body_start = next_pos + next_line.len() + 1;
                    return (body_start <= text.len()).then_some((count, body_start));
                }
            }
        }
        line = next?;
        pos = next_pos;
    }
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
    let target =
        (inner.len() / (parallel::effective_thread_count() * 4)).max(MIN_PARALLEL_BYTES / 2);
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
