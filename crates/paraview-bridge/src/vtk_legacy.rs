//! A native legacy-VTK writer for the app's own cell selections (S-02's failed cells): the
//! faces bounding the selected cells as a `POLYDATA` surface, with each face's cell id as cell
//! data. Every ParaView (and VTK reader) opens it; making it needs neither OpenFOAM nor
//! ParaView's Python.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// One face to write: its vertex indices (into the mesh's points) and the selected cell it
/// bounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedFace {
    pub vertices: Vec<usize>,
    pub cell: usize,
}

/// The faces of `cells` in an OpenFOAM mesh (`owner`/`neighbour` per face): each face bounding
/// a selected cell once per selected cell it bounds. `faces` is any list of point-index rows: a
/// nested `Vec<Vec<usize>>`, or the rows of a flat face list (`&[u32]` each), which are only
/// copied for the faces selected.
pub fn faces_of_cells<F, R, I>(
    faces: F,
    owner: &[usize],
    neighbour: &[usize],
    cells: &[usize],
) -> Vec<SelectedFace>
where
    F: IntoIterator<Item = R>,
    R: AsRef<[I]>,
    I: Copy,
    usize: TryFrom<I>,
{
    let wanted: std::collections::BTreeSet<usize> = cells.iter().copied().collect();
    let mut out = Vec::new();
    for (f, row) in faces.into_iter().enumerate() {
        let mut vertices: Option<Vec<usize>> = None;
        for cell in [owner.get(f).copied(), neighbour.get(f).copied()]
            .into_iter()
            .flatten()
        {
            if wanted.contains(&cell) {
                // An index that does not fit is out of range, which `write_faces` refuses.
                let vertices = vertices.get_or_insert_with(|| {
                    row.as_ref()
                        .iter()
                        .map(|&v| usize::try_from(v).unwrap_or(usize::MAX))
                        .collect()
                });
                out.push(SelectedFace {
                    vertices: vertices.clone(),
                    cell,
                });
            }
        }
    }
    out
}

/// The legacy-VTK text (`# vtk DataFile Version 3.0`, ASCII `POLYDATA`) of `faces`, using only
/// the points they reference. `title` is reduced to printable ASCII on one line (the format's
/// header is one line of at most 256 characters).
pub fn write_faces(
    title: &str,
    points: &[[f64; 3]],
    faces: &[SelectedFace],
) -> Result<String, String> {
    let mut used: BTreeMap<usize, usize> = BTreeMap::new();
    for face in faces {
        for &v in &face.vertices {
            if v >= points.len() {
                return Err(format!(
                    "the mesh is inconsistent: a face uses point {v}, but the mesh has {} points. \
                     Re-mesh the case, then try again.",
                    points.len()
                ));
            }
            let next = used.len();
            used.entry(v).or_insert(next);
        }
    }
    // Points in first-use order.
    let mut ordered: Vec<(usize, usize)> = used.iter().map(|(&p, &i)| (i, p)).collect();
    ordered.sort_unstable();
    let title: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .take(200)
        .collect();
    let mut out = String::new();
    out.push_str("# vtk DataFile Version 3.0\n");
    out.push_str(&title);
    out.push_str("\nASCII\nDATASET POLYDATA\n");
    let _ = writeln!(out, "POINTS {} double", ordered.len());
    for (_, p) in &ordered {
        let [x, y, z] = points[*p];
        let _ = writeln!(out, "{x:e} {y:e} {z:e}");
    }
    let size: usize = faces.iter().map(|f| f.vertices.len() + 1).sum();
    let _ = writeln!(out, "POLYGONS {} {size}", faces.len());
    for face in faces {
        let _ = write!(out, "{}", face.vertices.len());
        for v in &face.vertices {
            let _ = write!(out, " {}", used[v]);
        }
        out.push('\n');
    }
    let _ = writeln!(out, "CELL_DATA {}", faces.len());
    out.push_str("SCALARS cellID int 1\nLOOKUP_TABLE default\n");
    for face in faces {
        let _ = writeln!(out, "{}", face.cell);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// points, faces, owner, neighbour
    type Topology = (Vec<[f64; 3]>, Vec<Vec<usize>>, Vec<usize>, Vec<usize>);

    /// Two unit hex cells side by side along x (12 points, 11 faces: 1 internal + 10 boundary).
    fn two_cells() -> Topology {
        let mut points = Vec::new();
        for z in 0..2 {
            for y in 0..2 {
                for x in 0..3 {
                    points.push([x as f64, y as f64, z as f64]);
                }
            }
        }
        let p = |x: usize, y: usize, z: usize| z * 6 + y * 3 + x;
        let faces = vec![
            vec![p(1, 0, 0), p(1, 1, 0), p(1, 1, 1), p(1, 0, 1)], // internal
            vec![p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)],
            vec![p(2, 0, 0), p(2, 1, 0), p(2, 1, 1), p(2, 0, 1)],
            vec![p(0, 0, 0), p(1, 0, 0), p(1, 0, 1), p(0, 0, 1)],
            vec![p(1, 0, 0), p(2, 0, 0), p(2, 0, 1), p(1, 0, 1)],
        ];
        (points, faces, vec![0, 0, 1, 0, 1], vec![1])
    }

    #[test]
    fn test_selected_cell_faces_and_file() {
        let (points, faces, owner, neighbour) = two_cells();
        let selected = faces_of_cells(&faces, &owner, &neighbour, &[1]);
        assert_eq!(
            selected.len(),
            3,
            "internal face + 2 boundary faces of cell 1"
        );
        assert!(selected.iter().all(|f| f.cell == 1));
        let text = write_faces("Failed cells: max skewness\n", &points, &selected).unwrap();
        assert!(text.starts_with(
            "# vtk DataFile Version 3.0\nFailed cells: max skewness_\nASCII\nDATASET POLYDATA\n"
        ));
        assert!(text.contains("POINTS 8 double"));
        assert!(text.contains("POLYGONS 3 15"));
        assert!(text.contains("CELL_DATA 3\nSCALARS cellID int 1\nLOOKUP_TABLE default\n1\n1\n1\n"));
        // Both cells: the internal face appears once per cell.
        assert_eq!(faces_of_cells(&faces, &owner, &neighbour, &[0, 1]).len(), 6);
    }

    #[test]
    fn test_bad_point_index_is_refused() {
        let face = SelectedFace {
            vertices: vec![0, 9],
            cell: 0,
        };
        let e = write_faces("x", &[[0.0; 3]], &[face]).unwrap_err();
        assert!(e.contains("Re-mesh"));
    }
}
