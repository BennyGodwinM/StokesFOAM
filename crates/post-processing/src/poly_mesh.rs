//! Reads `constant/polyMesh/{points,faces,owner,neighbour}` — OpenFOAM's own on-disk mesh
//! format, written in the project's `format ascii;` convention. Documented as a fixed,
//! recognized shape (FoamFile header, then a count, then a parenthesized list), not validated
//! against a real mesh this session — the same disclaimer `meshing::quality_parser` carries for
//! `checkMesh` output; real-mesh confirmation is the nightly/weekly validation gate's job.

use crate::PostProcessingError;
use std::path::Path;

/// Strips `//` line comments (OpenFOAM's only comment form in these files).
pub(crate) fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|l| l.find("//").map(|i| &l[..i]).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Finds the first `<count>\n(\n...\n)` block — the FoamFile header's dictionary uses `{`/`}`,
/// never a bare `(` line, so the first digit-only line immediately followed by a bare `(` line
/// is always the list's own count, skipping the header.
pub(crate) fn find_count_and_list_body(text: &str) -> Option<(usize, String)> {
    let cleaned = strip_comments(text);
    let lines: Vec<&str> = cleaned.lines().map(|l| l.trim()).collect();
    for i in 0..lines.len() {
        let Ok(count) = lines[i].parse::<usize>() else {
            continue;
        };
        if i + 1 >= lines.len() || lines[i + 1] != "(" {
            continue;
        }
        let mut body = Vec::new();
        let mut j = i + 2;
        while j < lines.len() && lines[j] != ")" {
            if !lines[j].is_empty() {
                body.push(lines[j]);
            }
            j += 1;
        }
        if j >= lines.len() {
            return None; // no closing ")" — an incomplete/truncated write.
        }
        return Some((count, body.join("\n")));
    }
    None
}

pub fn parse_points(text: &str) -> Result<Vec<[f64; 3]>, PostProcessingError> {
    let (count, body) = find_count_and_list_body(text).ok_or(PostProcessingError::Incomplete)?;
    let mut points = Vec::new();
    for line in body.lines() {
        let inner = line.trim().trim_start_matches('(').trim_end_matches(')');
        let coords: Vec<f64> = inner
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if coords.len() != 3 {
            return Err(PostProcessingError::Incomplete);
        }
        points.push([coords[0], coords[1], coords[2]]);
    }
    if points.len() != count {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(points)
}

/// Each face entry is `N(i0 i1 ... iN-1)` — the point-index list for that face.
pub fn parse_faces(text: &str) -> Result<Vec<Vec<usize>>, PostProcessingError> {
    let (count, body) = find_count_and_list_body(text).ok_or(PostProcessingError::Incomplete)?;
    let mut faces = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        let Some(paren_idx) = line.find('(') else {
            return Err(PostProcessingError::Incomplete);
        };
        let Some(inner) = line.get(paren_idx + 1..line.len().saturating_sub(1)) else {
            return Err(PostProcessingError::Incomplete);
        };
        let indices: Vec<usize> = inner
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if indices.is_empty() {
            return Err(PostProcessingError::Incomplete);
        }
        faces.push(indices);
    }
    if faces.len() != count {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(faces)
}

/// `owner` and `neighbour` share the same shape: one cell index per line.
pub fn parse_owner_or_neighbour(text: &str) -> Result<Vec<usize>, PostProcessingError> {
    let (count, body) = find_count_and_list_body(text).ok_or(PostProcessingError::Incomplete)?;
    let mut values = Vec::new();
    for line in body.lines() {
        let v: usize = line
            .trim()
            .parse()
            .map_err(|_| PostProcessingError::Incomplete)?;
        values.push(v);
    }
    if values.len() != count {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(values)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolyMesh {
    pub cell_centers: Vec<[f64; 3]>,
}

/// A cell's center is approximated as the average of the centers of every face that touches it
/// — `owner` names every face's owning cell; `neighbour` (shorter — only internal faces have
/// one) names the second cell an internal face also touches. A documented simplification of the
/// true volume-weighted centroid.
pub fn compute_cell_centers(
    points: &[[f64; 3]],
    faces: &[Vec<usize>],
    owner: &[usize],
    neighbour: &[usize],
) -> Vec<[f64; 3]> {
    let cell_count = owner
        .iter()
        .chain(neighbour.iter())
        .max()
        .map(|m| m + 1)
        .unwrap_or(0);
    let mut sums = vec![[0.0_f64; 3]; cell_count];
    let mut counts = vec![0usize; cell_count];

    let face_center = |face: &[usize]| -> [f64; 3] {
        let mut sum = [0.0_f64; 3];
        for &idx in face {
            let p = points[idx];
            sum[0] += p[0];
            sum[1] += p[1];
            sum[2] += p[2];
        }
        let n = face.len() as f64;
        [sum[0] / n, sum[1] / n, sum[2] / n]
    };

    let mut add = |cell: usize, center: [f64; 3]| {
        sums[cell][0] += center[0];
        sums[cell][1] += center[1];
        sums[cell][2] += center[2];
        counts[cell] += 1;
    };

    for (face_idx, face) in faces.iter().enumerate() {
        let center = face_center(face);
        add(owner[face_idx], center);
        if face_idx < neighbour.len() {
            add(neighbour[face_idx], center);
        }
    }

    (0..cell_count)
        .map(|i| {
            let n = counts[i].max(1) as f64;
            [sums[i][0] / n, sums[i][1] / n, sums[i][2] / n]
        })
        .collect()
}

pub fn load_poly_mesh(case_dir: &Path) -> Result<PolyMesh, PostProcessingError> {
    let dir = case_dir.join("constant").join("polyMesh");
    let points = parse_points(&read(&dir.join("points"))?)?;
    let faces = parse_faces(&read(&dir.join("faces"))?)?;
    let owner = parse_owner_or_neighbour(&read(&dir.join("owner"))?)?;
    let neighbour = parse_owner_or_neighbour(&read(&dir.join("neighbour"))?)?;
    Ok(PolyMesh {
        cell_centers: compute_cell_centers(&points, &faces, &owner, &neighbour),
    })
}

fn read(path: &Path) -> Result<String, PostProcessingError> {
    std::fs::read_to_string(path).map_err(|e| PostProcessingError::Io(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS_FIXTURE: &str = "\
FoamFile
{
    version     2.0;
    format      ascii;
    class       vectorField;
    object      points;
}

4
(
(0 0 0)
(1 0 0)
(1 1 0)
(0 1 0)
)
";

    #[test]
    fn test_parse_points_reads_a_small_fixture() {
        let points = parse_points(POINTS_FIXTURE).unwrap();
        assert_eq!(points.len(), 4);
        assert_eq!(points[0], [0.0, 0.0, 0.0]);
        assert_eq!(points[2], [1.0, 1.0, 0.0]);
    }

    const FACES_FIXTURE: &str = "\
FoamFile
{
    format ascii;
    class faceList;
    object faces;
}

2
(
4(0 1 2 3)
3(0 1 2)
)
";

    #[test]
    fn test_parse_faces_reads_mixed_face_sizes() {
        let faces = parse_faces(FACES_FIXTURE).unwrap();
        assert_eq!(faces.len(), 2);
        assert_eq!(faces[0], vec![0, 1, 2, 3]);
        assert_eq!(faces[1], vec![0, 1, 2]);
    }

    /// A toy 2-cell fixture: cell 0 touches faces at z=1 (shared, internal) and z=0; cell 1
    /// touches the shared face and z=2. Each face is a unit square, so its center is easy to
    /// verify by hand, and so is the resulting per-cell average.
    #[test]
    fn test_cell_centers_average_every_touching_face_for_a_two_cell_fixture() {
        let points = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 2.0],
            [1.0, 0.0, 2.0],
            [1.0, 1.0, 2.0],
            [0.0, 1.0, 2.0],
        ];
        // Face 0 (internal, z=1), face 1 (boundary, z=0), face 2 (boundary, z=2).
        let faces = vec![vec![4, 5, 6, 7], vec![0, 1, 2, 3], vec![8, 9, 10, 11]];
        let owner = vec![0, 0, 1];
        let neighbour = vec![1]; // only face 0 is internal.

        let centers = compute_cell_centers(&points, &faces, &owner, &neighbour);
        assert_eq!(centers.len(), 2);
        assert_eq!(centers[0], [0.5, 0.5, 0.5]);
        assert_eq!(centers[1], [0.5, 0.5, 1.5]);
    }

    #[test]
    fn test_find_count_and_list_body_returns_none_on_truncated_file() {
        let truncated = "4\n(\n(0 0 0)\n(1 0 0)\n"; // never closes with ")"
        assert!(find_count_and_list_body(truncated).is_none());
    }
}
