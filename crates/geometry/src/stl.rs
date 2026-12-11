//! STL import — ASCII and binary. TOR-01-YJ2wc3w / TOR-01-fYqRRO5.

use crate::mesh::TriangleMesh;
use crate::weld::WeldTable;
use parallel::prelude::*;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StlError {
    Io(String),
    Malformed(String),
    /// The caller's cancellation flag was set while this parse was still running (TOR-01-1Dpr8YH
    /// — a cancelled import must actually stop doing work, not just have the UI stop watching).
    Cancelled,
}

impl std::fmt::Display for StlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StlError::Io(e) => write!(f, "I/O error: {e}"),
            StlError::Malformed(e) => write!(f, "malformed STL: {e}"),
            StlError::Cancelled => write!(f, "import was cancelled"),
        }
    }
}

/// Parses a binary or ASCII STL file into a `TriangleMesh`, welding duplicate vertex positions
/// so shared edges are detectable by the watertight check.
pub fn parse(path: &Path) -> Result<TriangleMesh, StlError> {
    parse_cancelable(path, &AtomicBool::new(false))
}

/// Same as `parse`, but checks `cancelled` periodically while walking the file's triangles and
/// bails out with `StlError::Cancelled` as soon as it's set — so a caller running this on a
/// background thread can make a "Cancel" button actually stop the work, not just stop watching
/// for its result.
pub fn parse_cancelable(path: &Path, cancelled: &AtomicBool) -> Result<TriangleMesh, StlError> {
    let bytes = std::fs::read(path).map_err(|e| StlError::Io(e.to_string()))?;
    parse_bytes_cancelable(&bytes, cancelled)
}

pub fn parse_bytes(bytes: &[u8]) -> Result<TriangleMesh, StlError> {
    parse_bytes_cancelable(bytes, &AtomicBool::new(false))
}

pub fn parse_bytes_cancelable(
    bytes: &[u8],
    cancelled: &AtomicBool,
) -> Result<TriangleMesh, StlError> {
    if is_binary_stl(bytes) {
        parse_binary(bytes, cancelled)
    } else {
        parse_ascii(bytes, cancelled)
    }
}

/// Binary STL: an 80-byte header, then a little-endian u32 triangle count, then 50 bytes per
/// triangle (12 bytes normal + 3x12 bytes vertices + 2 bytes attribute). An ASCII STL starts
/// with the literal text "solid"; a binary one may coincidentally start with those bytes too, so
/// the length check (header + count field + count * 50 == file length) is the deciding signal.
fn is_binary_stl(bytes: &[u8]) -> bool {
    if bytes.len() < 84 {
        return false;
    }
    let triangle_count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    let expected_len = triangle_count
        .checked_mul(50)
        .and_then(|n| n.checked_add(84));
    if expected_len == Some(bytes.len()) {
        return true;
    }
    // The declared triangle count doesn't exactly account for the file's length (e.g. the file
    // was truncated or padded). A binary STL's 80-byte header is free-form text and can
    // coincidentally start with "solid" too, so that alone isn't enough to route it to the
    // ASCII parser — doing so would feed binary bytes to a UTF-8 line reader and surface a
    // confusing "invalid UTF-8" error instead of a binary-specific one. Only treat it as ASCII
    // when the whole file is both introduced by "solid" and valid UTF-8 text.
    let starts_with_solid = bytes[..5.min(bytes.len())].eq_ignore_ascii_case(b"solid");
    !(starts_with_solid && std::str::from_utf8(bytes).is_ok())
}

/// Triangles per worker chunk when a binary file is decoded in parallel (never fewer: a chunk
/// must outweigh the cost of handing it to a worker).
const MIN_CHUNK_TRIANGLES: usize = 16 * 1024;
/// Below this many triangles the file is decoded on the calling thread.
const MIN_PARALLEL_TRIANGLES: usize = 2 * MIN_CHUNK_TRIANGLES;

/// One worker's share of a binary file: the distinct vertices of its triangles in first-seen
/// order, and its triangles indexed into them.
struct ChunkWeld {
    vertices: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Decodes and welds one run of 50-byte binary triangle records.
fn weld_chunk(records: &[u8], cancelled: &AtomicBool) -> Result<ChunkWeld, StlError> {
    let count = records.len() / 50;
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(count);
    let mut table = WeldTable::with_capacity(count / 2 + 8);
    for (i, record) in records.chunks_exact(50).enumerate() {
        // Checked every few thousand triangles (not per byte) so a cancel lands promptly on a
        // multi-million-triangle file without adding measurable overhead to the parse.
        if i % 4096 == 0 && cancelled.load(Ordering::Relaxed) {
            return Err(StlError::Cancelled);
        }
        // Skip the 12-byte facet normal; then three vertices of three f32; the 2-byte attribute
        // byte count after them is unused.
        let mut indices = [0u32; 3];
        for (k, slot) in indices.iter_mut().enumerate() {
            let base = 12 + 12 * k;
            let v = [
                read_f32(record, base),
                read_f32(record, base + 4),
                read_f32(record, base + 8),
            ];
            *slot = table.index_of(&mut vertices, v);
        }
        triangles.push(indices);
    }
    Ok(ChunkWeld {
        vertices,
        triangles,
    })
}

fn parse_binary(bytes: &[u8], cancelled: &AtomicBool) -> Result<TriangleMesh, StlError> {
    let triangle_count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);

    // The header's triangle count is attacker-controlled and read before any of the triangle
    // data it claims to describe — trusting it for `Vec::with_capacity` lets a tiny file request
    // an arbitrarily large allocation. Each triangle is exactly 50 bytes, so the remaining bytes
    // place a hard ceiling on how many triangles can possibly follow.
    let expected_data_len = (triangle_count as usize).checked_mul(50).ok_or_else(|| {
        StlError::Malformed("triangle count too large for this file's size".to_string())
    })?;
    if expected_data_len > bytes.len().saturating_sub(84) {
        return Err(StlError::Malformed(
            "triangle count does not fit in the file's remaining bytes".to_string(),
        ));
    }
    if triangle_count == 0 {
        return Err(StlError::Malformed(
            "no triangles found in binary STL".to_string(),
        ));
    }
    let records = &bytes[84..84 + expected_data_len];
    let triangle_count = triangle_count as usize;

    // Small file: one chunk, which already is the whole mesh.
    if !parallel::worth_parallel_over(triangle_count, MIN_PARALLEL_TRIANGLES) {
        let whole = weld_chunk(records, cancelled)?;
        return Ok(TriangleMesh {
            vertices: whole.vertices,
            triangles: whole.triangles,
        });
    }

    // Large file: every worker decodes and welds its own run of triangles against a small,
    // cache-friendly table; the runs are then merged in file order, so the vertex numbering is
    // exactly the first-appearance numbering a single pass would give (a vertex first seen in
    // chunk k is numbered after every vertex first seen in an earlier chunk, in its own chunk's
    // first-seen order). Only the vertices (about a sixth of the lookups) go through the merge.
    let chunk_triangles = parallel::balanced_chunk_len(triangle_count, MIN_CHUNK_TRIANGLES);
    let chunks: Vec<ChunkWeld> = parallel::install(|| {
        records
            .par_chunks(chunk_triangles * 50)
            .map(|run| weld_chunk(run, cancelled))
            .collect::<Result<Vec<_>, _>>()
    })?;

    merge_chunks(chunks, cancelled)
}

/// Joins welded runs in file order. A vertex first seen in run k is numbered after every vertex
/// first seen in an earlier run, in its own run's first-seen order: exactly the first-appearance
/// numbering one pass over the whole file gives. Only the runs' distinct vertices go through the
/// merge table; the triangles are renumbered on the worker threads.
fn merge_chunks(chunks: Vec<ChunkWeld>, cancelled: &AtomicBool) -> Result<TriangleMesh, StlError> {
    let total_local: usize = chunks.iter().map(|c| c.vertices.len()).sum();
    let mut table = WeldTable::with_capacity(total_local);
    let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(total_local);
    let mut remaps: Vec<Vec<u32>> = Vec::with_capacity(chunks.len());
    for chunk in &chunks {
        if cancelled.load(Ordering::Relaxed) {
            return Err(StlError::Cancelled);
        }
        remaps.push(
            chunk
                .vertices
                .iter()
                .map(|v| table.index_of(&mut vertices, *v))
                .collect(),
        );
    }
    vertices.shrink_to_fit();

    let triangle_count = chunks.iter().map(|c| c.triangles.len()).sum();
    let mut triangles: Vec<[u32; 3]> = vec![[0; 3]; triangle_count];
    // Each run's own slice of the output (runs may differ in length).
    let mut outputs: Vec<&mut [[u32; 3]]> = Vec::with_capacity(chunks.len());
    let mut rest = triangles.as_mut_slice();
    for chunk in &chunks {
        let (out, tail) = rest.split_at_mut(chunk.triangles.len());
        outputs.push(out);
        rest = tail;
    }
    parallel::install(|| {
        outputs
            .into_par_iter()
            .zip(chunks.par_iter().zip(remaps.par_iter()))
            .for_each(|(out, (chunk, remap))| {
                for (slot, local) in out.iter_mut().zip(&chunk.triangles) {
                    *slot = local.map(|i| remap[i as usize]);
                }
            });
    });
    Ok(TriangleMesh {
        vertices,
        triangles,
    })
}

/// Bytes per worker run when an ASCII file is parsed in parallel (never fewer).
const MIN_ASCII_CHUNK_BYTES: usize = 1 << 20;

/// Whether a line (without its `\n`) closes a facet, as the line reader sees it.
fn is_endfacet_line(line: &[u8]) -> bool {
    std::str::from_utf8(line).is_ok_and(|l| l.trim().starts_with("endfacet"))
}

/// The end of the first `endfacet` line that starts at or after `from` (just past its `\n`), or
/// the end of the file. A run that starts there starts between facets, with no vertex pending —
/// what the line-by-line parser has at that point too.
fn facet_boundary_after(bytes: &[u8], from: usize) -> usize {
    // Move to the start of a line first.
    let mut start = if from == 0 || bytes[from - 1] == b'\n' {
        from
    } else {
        match bytes[from..].iter().position(|&b| b == b'\n') {
            Some(nl) => from + nl + 1,
            None => return bytes.len(),
        }
    };
    while start < bytes.len() {
        let end = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |nl| start + nl);
        if is_endfacet_line(&bytes[start..end]) {
            return (end + 1).min(bytes.len());
        }
        start = end + 1;
    }
    bytes.len()
}

/// Why a run could not be parsed. Anything but `Cancelled` sends the whole file back through
/// the line-by-line parser, which names the first problem in the file exactly as it always has.
enum RunError {
    Cancelled,
    Invalid,
}

/// Parses and welds one run of ASCII lines that starts between facets (see `parse_ascii_lines`
/// for the rules each line follows).
fn weld_ascii_run(run: &[u8], cancelled: &AtomicBool) -> Result<ChunkWeld, RunError> {
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(run.len() / 256 + 1);
    let mut table = WeldTable::with_capacity(run.len() / 512 + 8);
    let mut current = [0u32; 3];
    let mut pending = 0usize;
    for (line_no, line) in run.split(|&b| b == b'\n').enumerate() {
        if line_no.is_multiple_of(4096) && cancelled.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        let line = std::str::from_utf8(line).map_err(|_| RunError::Invalid)?;
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("vertex") {
            let mut coords = [0f32; 3];
            let mut n = 0;
            for s in rest.split_whitespace() {
                let value = s.parse::<f32>().map_err(|_| RunError::Invalid)?;
                if n == 3 {
                    return Err(RunError::Invalid);
                }
                coords[n] = value;
                n += 1;
            }
            if n != 3 || pending == 3 {
                // A fourth vertex in one facet is an error at its `endfacet`.
                return Err(RunError::Invalid);
            }
            current[pending] = table.index_of(&mut vertices, coords);
            pending += 1;
        } else if trimmed.starts_with("endfacet") {
            if pending != 3 {
                return Err(RunError::Invalid);
            }
            triangles.push(current);
            pending = 0;
        }
    }
    Ok(ChunkWeld {
        vertices,
        triangles,
    })
}

/// ASCII STL: split into runs at facet ends, each parsed and welded on a worker thread, then
/// merged in file order — the same mesh, vertex numbering included, as one pass over the lines.
/// A small file is one run. On any problem the line-by-line parser re-reads the file, so the
/// error is the one it always reported.
fn parse_ascii(bytes: &[u8], cancelled: &AtomicBool) -> Result<TriangleMesh, StlError> {
    let mut bounds = vec![0usize];
    if parallel::worth_parallel_over(bytes.len(), 2 * MIN_ASCII_CHUNK_BYTES) {
        let target = parallel::balanced_chunk_len(bytes.len(), MIN_ASCII_CHUNK_BYTES);
        let mut next = target;
        while next < bytes.len() {
            let at = facet_boundary_after(bytes, next.max(*bounds.last().unwrap()));
            if at >= bytes.len() {
                break;
            }
            bounds.push(at);
            next = at + target;
        }
    }
    bounds.push(bytes.len());
    let runs: Vec<&[u8]> = bounds.windows(2).map(|w| &bytes[w[0]..w[1]]).collect();
    let welded: Result<Vec<ChunkWeld>, RunError> = if runs.len() > 1 {
        parallel::install(|| {
            runs.par_iter()
                .map(|run| weld_ascii_run(run, cancelled))
                .collect()
        })
    } else {
        runs.iter()
            .map(|run| weld_ascii_run(run, cancelled))
            .collect()
    };
    let chunks = match welded {
        Ok(chunks) => chunks,
        Err(RunError::Cancelled) => return Err(StlError::Cancelled),
        Err(RunError::Invalid) => return parse_ascii_lines(bytes, cancelled),
    };
    if chunks.iter().all(|c| c.triangles.is_empty()) {
        return Err(StlError::Malformed(
            "no triangles found in ASCII STL".to_string(),
        ));
    }
    if chunks.len() == 1 {
        let whole = chunks.into_iter().next().unwrap();
        return Ok(TriangleMesh {
            vertices: whole.vertices,
            triangles: whole.triangles,
        });
    }
    merge_chunks(chunks, cancelled)
}

/// The line-by-line ASCII parser: the reference `parse_ascii` matches, and the one that reports
/// a malformed file's first problem.
fn parse_ascii_lines(bytes: &[u8], cancelled: &AtomicBool) -> Result<TriangleMesh, StlError> {
    let reader = BufReader::new(bytes);
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut table = WeldTable::with_capacity(1024);
    let mut current: Vec<u32> = Vec::new();

    for (line_no, line) in reader.lines().enumerate() {
        if line_no.is_multiple_of(4096) && cancelled.load(Ordering::Relaxed) {
            return Err(StlError::Cancelled);
        }
        let line = line.map_err(|e| StlError::Io(e.to_string()))?;
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("vertex") {
            let coords: Vec<f32> = rest
                .split_whitespace()
                .map(|s| {
                    s.parse::<f32>()
                        .map_err(|_| StlError::Malformed(format!("bad vertex coordinate: {s}")))
                })
                .collect::<Result<_, _>>()?;
            if coords.len() != 3 {
                return Err(StlError::Malformed(format!(
                    "vertex line did not have 3 coordinates: {trimmed}"
                )));
            }
            let idx = table.index_of(&mut vertices, [coords[0], coords[1], coords[2]]);
            current.push(idx);
        } else if trimmed.starts_with("endfacet") {
            if current.len() != 3 {
                return Err(StlError::Malformed(format!(
                    "facet had {} vertices, expected 3",
                    current.len()
                )));
            }
            triangles.push([current[0], current[1], current[2]]);
            current.clear();
        }
    }

    if triangles.is_empty() {
        return Err(StlError::Malformed(
            "no triangles found in ASCII STL".to_string(),
        ));
    }

    Ok(TriangleMesh {
        vertices,
        triangles,
    })
}

/// TOR-01-fYqRRO5: a file extension this importer supports. Only `.stl` for now — STEP has no
/// parser yet (see this epic's Context in the implementation plan).
pub fn is_supported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("stl"))
        .unwrap_or(false)
}

/// Triangles formatted per worker task when writing.
const WRITE_CHUNK_TRIANGLES: usize = 4096;

/// The ASCII text of `triangles` (appended to `out`), one `facet` block each, exactly as `write`
/// puts them in the file.
fn format_facets(mesh: &TriangleMesh, triangles: &[[u32; 3]], out: &mut Vec<u8>) {
    use std::io::Write;
    out.reserve(triangles.len() * 230);
    for tri in triangles {
        let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
        // Writing into a `Vec` cannot fail.
        let _ = write!(
            out,
            "facet normal 0 0 0\n  outer loop\n    vertex {} {} {}\n    vertex {} {} {}\n    vertex {} {} {}\n  endloop\nendfacet\n",
            a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]
        );
    }
}

/// Writes `mesh` out as an ASCII STL — the inverse of `parse`. Needed so a mesh that only ever
/// existed in memory (the imported geometry) can be handed to `snappyHexMesh` as a
/// `constant/triSurface/*.stl` file.
///
/// The file is written through a large buffer (one write per megabyte, not one per line), and
/// the triangles' text is formatted by the worker threads a wave of chunks at a time and
/// written in order, so the bytes are exactly those of a single-threaded write and memory stays
/// bounded however large the mesh.
pub fn write(mesh: &TriangleMesh, path: &Path) -> Result<(), StlError> {
    use std::io::Write;
    let io = |e: std::io::Error| StlError::Io(e.to_string());
    let file = std::fs::File::create(path).map_err(io)?;
    let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
    out.write_all(b"solid geometry\n").map_err(io)?;
    if parallel::worth_parallel_over(mesh.triangles.len(), 2 * WRITE_CHUNK_TRIANGLES) {
        let wave = WRITE_CHUNK_TRIANGLES * parallel::thread_count() * 2;
        for triangles in mesh.triangles.chunks(wave) {
            let texts: Vec<Vec<u8>> = parallel::install(|| {
                triangles
                    .par_chunks(WRITE_CHUNK_TRIANGLES)
                    .map(|chunk| {
                        let mut text = Vec::new();
                        format_facets(mesh, chunk, &mut text);
                        text
                    })
                    .collect()
            });
            for text in texts {
                out.write_all(&text).map_err(io)?;
            }
        }
    } else {
        let mut text = Vec::new();
        for chunk in mesh.triangles.chunks(WRITE_CHUNK_TRIANGLES) {
            text.clear();
            format_facets(mesh, chunk, &mut text);
            out.write_all(&text).map_err(io)?;
        }
    }
    out.write_all(b"endsolid geometry\n").map_err(io)?;
    out.flush().map_err(io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASCII_TETRAHEDRON: &str = "\
solid tetra
  facet normal 0 0 -1
    outer loop
      vertex 0 0 0
      vertex 1 0 0
      vertex 0 1 0
    endloop
  endfacet
  facet normal 0 -1 0
    outer loop
      vertex 0 0 0
      vertex 0 0 1
      vertex 1 0 0
    endloop
  endfacet
  facet normal -1 0 0
    outer loop
      vertex 0 0 0
      vertex 0 1 0
      vertex 0 0 1
    endloop
  endfacet
  facet normal 1 1 1
    outer loop
      vertex 1 0 0
      vertex 0 0 1
      vertex 0 1 0
    endloop
  endfacet
endsolid tetra
";

    /// TOR-01-YJ2wc3w: imports an ASCII STL and the resulting mesh has the exact triangle count
    /// the file declares.
    #[test]
    fn test_parse_ascii_stl_triangle_count() {
        let mesh = parse_bytes(ASCII_TETRAHEDRON.as_bytes()).expect("parse should succeed");
        assert_eq!(mesh.triangles.len(), 4);
        // 4 triangles, but only 4 distinct vertex positions (a tetrahedron) once welded.
        assert_eq!(mesh.vertices.len(), 4);
    }

    #[test]
    fn test_parse_binary_stl_triangle_count() {
        // Build a minimal binary STL for a single triangle by hand.
        let mut bytes = vec![0u8; 80]; // header
        bytes.extend_from_slice(&1u32.to_le_bytes()); // 1 triangle
                                                      // normal
        bytes.extend_from_slice(&0f32.to_le_bytes());
        bytes.extend_from_slice(&0f32.to_le_bytes());
        bytes.extend_from_slice(&(-1f32).to_le_bytes());
        // 3 vertices
        for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in v {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&0u16.to_le_bytes()); // attribute byte count

        assert!(is_binary_stl(&bytes));
        let mesh = parse_bytes(&bytes).expect("binary parse should succeed");
        assert_eq!(mesh.triangles.len(), 1);
        assert_eq!(mesh.vertices.len(), 3);
    }

    /// A binary STL whose header claims far more triangles than the file actually has must be
    /// rejected before any allocation sized from that count — not trusted into
    /// `Vec::with_capacity`, which would let a tiny file request an enormous allocation.
    #[test]
    fn test_binary_stl_with_inflated_triangle_count_is_rejected() {
        let mut bytes = vec![0u8; 80]; // header, all zero (does not start with "solid")
        bytes.extend_from_slice(&u32::MAX.to_le_bytes()); // claims ~4 billion triangles

        assert!(is_binary_stl(&bytes));
        let result = parse_bytes(&bytes);
        assert!(matches!(result, Err(StlError::Malformed(_))));
    }

    /// A binary STL declaring zero triangles must be rejected like an empty ASCII file is,
    /// rather than succeeding with an empty mesh whose bounding box is NaN/Infinity.
    #[test]
    fn test_binary_stl_with_zero_triangles_is_rejected() {
        let mut bytes = vec![0u8; 80]; // header, all zero
        bytes.extend_from_slice(&0u32.to_le_bytes()); // 0 triangles
        assert!(is_binary_stl(&bytes));
        let result = parse_bytes(&bytes);
        assert!(matches!(result, Err(StlError::Malformed(_))));
    }

    /// A facet block with the wrong number of `vertex` lines must be rejected, not silently
    /// dropped — otherwise a corrupt ASCII STL imports with a triangle count that silently
    /// doesn't match the source file, with no warning to the user.
    #[test]
    fn test_ascii_facet_with_wrong_vertex_count_is_rejected() {
        let bad = "\
solid bad
  facet normal 0 0 -1
    outer loop
      vertex 0 0 0
      vertex 1 0 0
    endloop
  endfacet
endsolid bad
";
        let result = parse_bytes(bad.as_bytes());
        assert!(matches!(result, Err(StlError::Malformed(_))));
    }

    /// A binary STL whose header happens to start with "solid" but whose declared triangle
    /// count doesn't match the file's length (e.g. truncated) must not be routed to the ASCII
    /// parser just because of that header text — it isn't valid UTF-8, so it stays binary and
    /// fails with a binary-specific error instead of a confusing "invalid UTF-8" one.
    #[test]
    fn test_truncated_binary_stl_with_solid_header_stays_binary() {
        // Header starts with "solid" (text a real exporter might write) but contains a raw
        // 0xFF byte right after, which is never valid UTF-8 on its own.
        let mut bytes = vec![0u8; 80];
        bytes[0..5].copy_from_slice(b"solid");
        bytes[5] = 0xFF;
        // Declare 10 triangles (needs 84 + 500 = 584 bytes) but only provide a handful more —
        // length mismatch forces the non-length branch of is_binary_stl to decide.
        bytes.extend_from_slice(&10u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 20]); // far short of the 500 bytes 10 triangles need

        assert!(
            is_binary_stl(&bytes),
            "a non-UTF-8 header starting with \"solid\" must still be classified as binary"
        );
        let result = parse_bytes(&bytes);
        assert!(
            matches!(result, Err(StlError::Malformed(_))),
            "expected a binary-specific malformed error, got {result:?}"
        );
    }

    /// A parse whose cancellation flag is already set must stop almost immediately with
    /// `StlError::Cancelled`, not run to completion — this is what makes the UI's Cancel
    /// button during import actually stop the background work, not just stop watching it.
    #[test]
    fn test_parse_binary_stops_when_cancelled() {
        let mut bytes = vec![0u8; 80];
        let triangle_count: u32 = 50_000;
        bytes.extend_from_slice(&triangle_count.to_le_bytes());
        bytes.resize(bytes.len() + triangle_count as usize * 50, 0u8);

        let cancelled = AtomicBool::new(true);
        let result = parse_bytes_cancelable(&bytes, &cancelled);
        assert_eq!(result, Err(StlError::Cancelled));
    }

    #[test]
    fn test_parse_ascii_stops_when_cancelled() {
        let mut big = String::from("solid big\n");
        for _ in 0..20_000 {
            big.push_str(
                "facet normal 0 0 -1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\n\
                 endloop\nendfacet\n",
            );
        }
        big.push_str("endsolid big\n");

        let cancelled = AtomicBool::new(true);
        let result = parse_bytes_cancelable(big.as_bytes(), &cancelled);
        assert_eq!(result, Err(StlError::Cancelled));
    }

    /// TOR-01-fYqRRO5: the importer's supported-extension check rejects anything but `.stl`.
    #[test]
    fn test_unsupported_extension_rejected() {
        assert!(is_supported_extension(Path::new("plane.stl")));
        assert!(!is_supported_extension(Path::new("plane.step")));
        assert!(!is_supported_extension(Path::new("plane.obj")));
        assert!(!is_supported_extension(Path::new("plane")));
    }

    /// `write` is the inverse of `parse`: writing a mesh out and reading it back gives the same
    /// triangle count and vertex positions (within welding, since `write` doesn't re-weld).
    #[test]
    fn test_write_then_parse_round_trips_triangle_count() {
        let mesh = TriangleMesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        };
        let path = std::env::temp_dir().join(format!(
            "stokesfoam-write-roundtrip-{}.stl",
            std::process::id()
        ));
        write(&mesh, &path).expect("write should succeed");
        let read_back = parse(&path).expect("parse should succeed");
        let _ = std::fs::remove_file(&path);

        assert_eq!(read_back.triangles.len(), 1);
        assert_eq!(read_back.vertices.len(), 3);
    }

    /// The single-pass first-appearance welding the parallel decoder must reproduce exactly.
    fn reference_weld(bytes: &[u8]) -> TriangleMesh {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        let mut index: std::collections::HashMap<[u32; 3], u32> = std::collections::HashMap::new();
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for record in bytes[84..84 + count * 50].chunks_exact(50) {
            let mut tri = [0u32; 3];
            for (k, slot) in tri.iter_mut().enumerate() {
                let base = 12 + 12 * k;
                let v = [
                    read_f32(record, base),
                    read_f32(record, base + 4),
                    read_f32(record, base + 8),
                ];
                let key = v.map(f32::to_bits);
                *slot = *index.entry(key).or_insert_with(|| {
                    vertices.push(v);
                    (vertices.len() - 1) as u32
                });
            }
            triangles.push(tri);
        }
        TriangleMesh {
            vertices,
            triangles,
        }
    }

    /// The parallel binary decoder (chunked weld + ordered merge) gives exactly the mesh a
    /// single pass gives, bit for bit — including vertices shared across chunk boundaries and
    /// a negative zero, which is a different vertex from a positive one.
    #[test]
    fn test_parallel_binary_parse_matches_the_single_pass_weld() {
        let mut mesh = crate::fixtures::uv_sphere(170, 340);
        assert!(mesh.triangles.len() > 2 * MIN_PARALLEL_TRIANGLES);
        let negative_zero = mesh.vertices.len() as u32;
        mesh.vertices.push([-0.0, 0.0, 0.0]);
        mesh.vertices.push([0.0, 0.0, 0.0]);
        let last = mesh.triangles.len();
        mesh.triangles.push([negative_zero, negative_zero + 1, 0]);
        mesh.triangles.push([negative_zero + 1, negative_zero, 1]);
        assert_eq!(mesh.triangles.len(), last + 2);
        let bytes = crate::fixtures::binary_stl_bytes(&mesh);
        let expected = reference_weld(&bytes);
        let parsed = parse_bytes(&bytes).unwrap();
        assert_eq!(parsed.triangles, expected.triangles);
        let bits = |m: &TriangleMesh| -> Vec<[u32; 3]> {
            m.vertices.iter().map(|v| v.map(f32::to_bits)).collect()
        };
        assert_eq!(bits(&parsed), bits(&expected));
    }

    #[test]
    fn test_parallel_binary_parse_honours_cancellation() {
        let mesh = crate::fixtures::uv_sphere(120, 200);
        let bytes = crate::fixtures::binary_stl_bytes(&mesh);
        let cancelled = AtomicBool::new(true);
        assert!(matches!(
            parse_bytes_cancelable(&bytes, &cancelled),
            Err(StlError::Cancelled)
        ));
    }

    fn ascii_text(mesh: &TriangleMesh) -> String {
        let mut text = String::from("solid big\n");
        for tri in &mesh.triangles {
            let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
            text.push_str(&format!(
                "  facet normal 0 0 1\n    outer loop\n      vertex {} {} {}\r\n      vertex {} {} {}\n      vertex {} {} {}\n    endloop\n  endfacet\n",
                a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]
            ));
        }
        text.push_str("endsolid big");
        text
    }

    /// The run-split ASCII parser gives exactly the line-by-line parser's mesh (vertex
    /// numbering included) for one worker and for several, and the same error when a facet
    /// deep inside the file is broken.
    #[test]
    fn test_parallel_ascii_parse_matches_the_line_parser_for_1_and_4_threads() {
        let text = ascii_text(&crate::fixtures::uv_sphere(80, 160));
        assert!(text.len() > 4 * MIN_ASCII_CHUNK_BYTES);
        let never = AtomicBool::new(false);
        let expected = parse_ascii_lines(text.as_bytes(), &never).unwrap();
        let bits = |m: &TriangleMesh| -> Vec<[u32; 3]> {
            m.vertices.iter().map(|v| v.map(f32::to_bits)).collect()
        };
        for threads in [1, 4] {
            let parsed =
                parallel::install_with_threads(threads, || parse_bytes(text.as_bytes())).unwrap();
            assert_eq!(parsed.triangles, expected.triangles, "{threads} threads");
            assert_eq!(bits(&parsed), bits(&expected), "{threads} threads");
        }

        let broken_at = text.len() * 3 / 4;
        let vertex = broken_at + text[broken_at..].find("vertex ").unwrap();
        for (label, broken) in [
            (
                "bad coordinate",
                format!("{}vertex 1 x 2{}", &text[..vertex], &text[vertex + 7..]),
            ),
            (
                "missing vertex",
                text.replacen("      vertex", "      junk", 1),
            ),
        ] {
            let want = parse_ascii_lines(broken.as_bytes(), &never);
            assert!(matches!(want, Err(StlError::Malformed(_))), "{label}");
            for threads in [1, 4] {
                let got =
                    parallel::install_with_threads(threads, || parse_bytes(broken.as_bytes()));
                assert_eq!(got, want, "{label}, {threads} threads");
            }
        }
        let mut invalid = text.clone().into_bytes();
        invalid[broken_at] = 0xFF;
        let ascii_invalid =
            |threads| parallel::install_with_threads(threads, || parse_ascii(&invalid, &never));
        let want = Err(StlError::Io("stream did not contain valid UTF-8".into()));
        assert_eq!(parse_ascii_lines(&invalid, &never), want);
        assert_eq!(ascii_invalid(1), want);
        assert_eq!(ascii_invalid(4), want);
    }

    /// The buffered, parallel-formatted writer produces the same text a line-per-write
    /// formatter does, in both the small (serial) and large (parallel) regimes.
    #[test]
    fn test_write_output_is_byte_identical_to_the_reference_text() {
        for (lat, lon) in [(4, 5), (60, 120)] {
            let mesh = crate::fixtures::uv_sphere(lat, lon);
            let mut expected = String::from("solid geometry\n");
            for tri in &mesh.triangles {
                let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
                expected.push_str(&format!(
                    "facet normal 0 0 0\n  outer loop\n    vertex {} {} {}\n    vertex {} {} {}\n    vertex {} {} {}\n  endloop\nendfacet\n",
                    a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]
                ));
            }
            expected.push_str("endsolid geometry\n");
            let path = std::env::temp_dir().join(format!(
                "stokesfoam-write-identical-{}-{lat}.stl",
                std::process::id()
            ));
            write(&mesh, &path).unwrap();
            let written = std::fs::read_to_string(&path).unwrap();
            let _ = std::fs::remove_file(&path);
            assert!(written == expected, "{lat}x{lon}: text differs");
        }
    }

    /// GEO-01 budget: a 1M-triangle binary STL loads in under 3 s (the release build does it
    /// in a small fraction of that). Run with `cargo test --release -p geometry -- --ignored`.
    #[test]
    #[ignore = "timing test for release builds: 1M-triangle STL"]
    fn test_geo_01_one_million_triangle_binary_stl_loads_under_three_seconds() {
        let bytes = crate::fixtures::binary_stl_bytes(&crate::fixtures::uv_sphere(708, 708));
        let start = std::time::Instant::now();
        let mesh = parse_bytes(&bytes).unwrap();
        let elapsed = start.elapsed();
        assert!(mesh.triangles.len() >= 990_000);
        assert!(elapsed.as_secs_f64() < 3.0, "load took {elapsed:?}");
    }
}
