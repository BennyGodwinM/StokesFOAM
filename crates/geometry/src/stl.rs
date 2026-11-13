//! STL import — ASCII and binary. TOR-01-YJ2wc3w / TOR-01-C1IHBpC.

use crate::mesh::TriangleMesh;
use byteorder::{LittleEndian, ReadBytesExt};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StlError {
    Io(String),
    Malformed(String),
}

impl std::fmt::Display for StlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StlError::Io(e) => write!(f, "I/O error: {e}"),
            StlError::Malformed(e) => write!(f, "malformed STL: {e}"),
        }
    }
}

/// Parses a binary or ASCII STL file into a `TriangleMesh`, welding duplicate vertex positions
/// so shared edges are detectable by the watertight check.
pub fn parse(path: &Path) -> Result<TriangleMesh, StlError> {
    let bytes = std::fs::read(path).map_err(|e| StlError::Io(e.to_string()))?;
    parse_bytes(&bytes)
}

pub fn parse_bytes(bytes: &[u8]) -> Result<TriangleMesh, StlError> {
    if is_binary_stl(bytes) {
        parse_binary(bytes)
    } else {
        parse_ascii(bytes)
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
    let starts_with_solid = bytes[..5.min(bytes.len())].eq_ignore_ascii_case(b"solid");
    let triangle_count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    let expected_len = 84 + triangle_count * 50;
    if expected_len == bytes.len() {
        return true;
    }
    !starts_with_solid
}

fn parse_binary(bytes: &[u8]) -> Result<TriangleMesh, StlError> {
    let mut cursor = std::io::Cursor::new(&bytes[80..]);
    let triangle_count = cursor
        .read_u32::<LittleEndian>()
        .map_err(|e| StlError::Malformed(e.to_string()))?;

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

    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(triangle_count as usize);
    let mut index_of: HashMap<[u32; 3], u32> = HashMap::new();

    for _ in 0..triangle_count {
        // Skip the facet normal (3 f32).
        for _ in 0..3 {
            cursor
                .read_f32::<LittleEndian>()
                .map_err(|e| StlError::Malformed(e.to_string()))?;
        }
        let mut tri_indices = [0u32; 3];
        for slot in &mut tri_indices {
            let mut v = [0.0f32; 3];
            for c in &mut v {
                *c = cursor
                    .read_f32::<LittleEndian>()
                    .map_err(|e| StlError::Malformed(e.to_string()))?;
            }
            *slot = weld_vertex(&mut vertices, &mut index_of, v);
        }
        // Attribute byte count (2 bytes), unused.
        cursor
            .read_u16::<LittleEndian>()
            .map_err(|e| StlError::Malformed(e.to_string()))?;
        triangles.push(tri_indices);
    }

    Ok(TriangleMesh {
        vertices,
        triangles,
    })
}

fn parse_ascii(bytes: &[u8]) -> Result<TriangleMesh, StlError> {
    let reader = BufReader::new(bytes);
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut index_of: HashMap<[u32; 3], u32> = HashMap::new();
    let mut current: Vec<u32> = Vec::new();

    for line in reader.lines() {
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
            let idx = weld_vertex(
                &mut vertices,
                &mut index_of,
                [coords[0], coords[1], coords[2]],
            );
            current.push(idx);
        } else if trimmed.starts_with("endfacet") {
            if current.len() == 3 {
                triangles.push([current[0], current[1], current[2]]);
            }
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

/// Welds a vertex position to an existing index if an (bit-identical) vertex already exists,
/// so triangles sharing an edge in the source file actually share indices — required for the
/// watertight check's edge-adjacency counting to work at all.
fn weld_vertex(
    vertices: &mut Vec<[f32; 3]>,
    index_of: &mut HashMap<[u32; 3], u32>,
    v: [f32; 3],
) -> u32 {
    let key = [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()];
    if let Some(&idx) = index_of.get(&key) {
        return idx;
    }
    let idx = vertices.len() as u32;
    vertices.push(v);
    index_of.insert(key, idx);
    idx
}

/// TOR-01-C1IHBpC: a file extension this importer supports. Only `.stl` for now — STEP has no
/// parser yet (see this epic's Context in the implementation plan).
pub fn is_supported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("stl"))
        .unwrap_or(false)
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

    /// TOR-01-C1IHBpC: the importer's supported-extension check rejects anything but `.stl`.
    #[test]
    fn test_unsupported_extension_rejected() {
        assert!(is_supported_extension(Path::new("plane.stl")));
        assert!(!is_supported_extension(Path::new("plane.step")));
        assert!(!is_supported_extension(Path::new("plane.obj")));
        assert!(!is_supported_extension(Path::new("plane")));
    }
}
