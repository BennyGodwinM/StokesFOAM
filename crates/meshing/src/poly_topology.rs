//! The generated mesh's cell/face topology, read from `constant/polyMesh`, and the failed-cell
//! sets `checkMesh` writes under `constant/polyMesh/sets/` — what turns a Mesh Check row into
//! exactly the cells that failed it, and those cells into viewport geometry. TOR-02-Yo3vqyT.
//!
//! Every file is read by `foam_files`, which reads `format ascii;` (through
//! `post_processing::poly_mesh`'s readers and `quality_parser::parse_label_list`, which also
//! reads the one-line `N(a b c)` layout OpenFOAM writes for lists of 10 or fewer entries) and
//! `format binary;` (issue #112).

use crate::foam_files;
use crate::quality_parser::{self, QualityCheck, SetKind};
use geometry::mesh::TriangleMesh;
use post_processing::poly_mesh::FaceList;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct PolyTopology {
    pub points: Vec<[f64; 3]>,
    /// Each face's point indices, stored flat (one allocation for every face, 4-byte indices).
    pub faces: FaceList,
    pub owner: Vec<usize>,
    pub neighbour: Vec<usize>,
}

/// The viewport geometry for a set of highlighted cells: every face bounding one of `cells`,
/// fan-triangulated.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellHighlight {
    /// The highlighted cells, sorted.
    pub cells: Vec<usize>,
    /// Every face that bounds at least one highlighted cell, sorted.
    pub faces: Vec<usize>,
    pub mesh: TriangleMesh,
}

impl PolyTopology {
    /// Issue #38: the case is written in metres, but the geometry it overlays in the viewport
    /// (and the sharp feature edges Suggested Fix measures against) stays in the project's
    /// unit. This converts every point from metres into `unit`, so highlighted cells and cell
    /// centres sit on the geometry in every unit system.
    pub fn into_unit(mut self, unit: crate::case_writer::LengthUnit) -> Self {
        for p in &mut self.points {
            *p = p.map(|c| unit.from_metres(c));
        }
        self
    }

    /// Reads `case_dir/constant/polyMesh/{points,faces,owner,neighbour}` and checks every index
    /// is in range, so later lookups can't panic on a truncated or hand-edited mesh. Large files
    /// are streamed (`post_processing::foam_files`), and the faces are parsed straight into the
    /// flat `FaceList`.
    pub fn load(case_dir: &Path) -> Result<Self, String> {
        let dir = case_dir.join("constant").join("polyMesh");
        let points = foam_files::read_points(&dir.join("points")).map_err(|e| e.to_string())?;
        let faces = foam_files::read_face_list(&dir.join("faces")).map_err(|e| e.to_string())?;
        let owner = foam_files::read_labels(&dir.join("owner")).map_err(|e| e.to_string())?;
        let neighbour =
            foam_files::read_labels(&dir.join("neighbour")).map_err(|e| e.to_string())?;
        let topology = Self {
            points,
            faces,
            owner,
            neighbour,
        };
        topology.validate()?;
        Ok(topology)
    }

    fn validate(&self) -> Result<(), String> {
        if self.owner.len() != self.faces.len() {
            return Err(format!(
                "constant/polyMesh/owner has {} for {}",
                post_processing::foam_files::count_of(self.owner.len(), "entry", "entries"),
                post_processing::foam_files::count_of(self.faces.len(), "face", "faces")
            ));
        }
        if self.neighbour.len() > self.faces.len() {
            return Err("constant/polyMesh/neighbour has more entries than faces".to_string());
        }
        let point_count = self.points.len();
        let bad_point = |&p: &u32| p as usize >= point_count;
        let indices = self.faces.indices();
        let any_bad_point = if parallel::worth_parallel(indices.len()) {
            use parallel::prelude::*;
            parallel::install(|| indices.par_iter().any(bad_point))
        } else {
            indices.iter().any(bad_point)
        };
        if any_bad_point {
            return Err("constant/polyMesh/faces names a point that does not exist".to_string());
        }
        // A cell owns at least one face, so a cell index at or above the face count is corrupt;
        // rejecting it keeps `n_cells` from overflowing or sizing buffers from hostile input.
        if self
            .owner
            .iter()
            .chain(self.neighbour.iter())
            .any(|&cell| cell >= self.faces.len())
        {
            return Err(
                "constant/polyMesh/owner or neighbour names a cell index larger than the mesh"
                    .to_string(),
            );
        }
        Ok(())
    }

    pub fn n_cells(&self) -> usize {
        self.owner
            .iter()
            .chain(self.neighbour.iter())
            .max()
            .map_or(0, |m| m + 1)
    }

    /// The cells on either side of each face in `faces` (owner, and neighbour for an internal
    /// face) — how a `checkMesh` face set becomes the cells that failed the check.
    pub fn cells_of_faces(&self, faces: &[usize]) -> Result<Vec<usize>, String> {
        let mut cells = BTreeSet::new();
        for &f in faces {
            let owner = *self
                .owner
                .get(f)
                .ok_or_else(|| format!("face {f} does not exist in this mesh"))?;
            cells.insert(owner);
            if let Some(&n) = self.neighbour.get(f) {
                cells.insert(n);
            }
        }
        Ok(cells.into_iter().collect())
    }

    /// Every face bounding at least one of `cells`, sorted.
    pub fn faces_of_cells(&self, cells: &[usize]) -> Vec<usize> {
        use parallel::prelude::*;
        // `load` guarantees every owner/neighbour is below the face count, so a cell at or
        // above it bounds no face and a bitmap of that size covers every lookup.
        let mut wanted = vec![false; self.faces.len()];
        for &c in cells {
            if let Some(slot) = wanted.get_mut(c) {
                *slot = true;
            }
        }
        let bounds = |f: usize| {
            wanted.get(self.owner[f]).copied().unwrap_or(false)
                || self
                    .neighbour
                    .get(f)
                    .is_some_and(|n| wanted.get(*n).copied().unwrap_or(false))
        };
        if parallel::worth_parallel(self.faces.len()) {
            parallel::install(|| {
                (0..self.faces.len())
                    .into_par_iter()
                    .filter(|&f| bounds(f))
                    .collect()
            })
        } else {
            (0..self.faces.len()).filter(|&f| bounds(f)).collect()
        }
    }

    /// The faces of exactly `cells`, fan-triangulated into a `TriangleMesh` the viewport draws
    /// highlighted.
    pub fn highlight_cells(&self, cells: &[usize]) -> CellHighlight {
        let mut sorted: Vec<usize> = cells.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let faces = self.faces_of_cells(&sorted);
        let mut mesh = TriangleMesh {
            vertices: Vec::new(),
            triangles: Vec::new(),
        };
        for &f in &faces {
            let base = mesh.vertices.len() as u32;
            let face = self.faces.row(f);
            for &p in face {
                let [x, y, z] = self.points[p as usize];
                mesh.vertices.push([x as f32, y as f32, z as f32]);
            }
            for k in 1..face.len().saturating_sub(1) as u32 {
                mesh.triangles.push([base, base + k, base + k + 1]);
            }
        }
        CellHighlight {
            cells: sorted,
            faces,
            mesh,
        }
    }

    /// The center (mean of its distinct points) and size (bounding-box diagonal) of `cell`.
    pub fn cell_center_and_size(&self, cell: usize) -> ([f64; 3], f64) {
        let mut pts = BTreeSet::new();
        for f in self.faces_of_cells(&[cell]) {
            pts.extend(self.faces.row(f).iter().map(|&p| p as usize));
        }
        let mut center = [0.0; 3];
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for &p in &pts {
            for a in 0..3 {
                center[a] += self.points[p][a];
                min[a] = min[a].min(self.points[p][a]);
                max[a] = max[a].max(self.points[p][a]);
            }
        }
        let n = pts.len().max(1) as f64;
        let size = (0..3)
            .map(|a| (max[a] - min[a]).powi(2))
            .sum::<f64>()
            .sqrt();
        (center.map(|c| c / n), size)
    }
}

/// Reads the set `checkMesh` wrote for `check` and maps it to cell indices (face sets via
/// `cells_of_faces`). `Ok(empty)` for a check with no set file; an error names the missing or
/// unreadable file.
pub fn failed_cells_for_check(
    case_dir: &Path,
    topology: &PolyTopology,
    check: &QualityCheck,
) -> Result<Vec<usize>, String> {
    let Some((set_name, kind)) = quality_parser::set_for_check(&check.name) else {
        return Ok(Vec::new());
    };
    let path = case_dir
        .join("constant")
        .join("polyMesh")
        .join("sets")
        .join(set_name);
    let ids = foam_files::read_set(&path).map_err(|e| e.to_string())?;
    match kind {
        SetKind::Face => topology.cells_of_faces(&ids),
        SetKind::Cell => {
            let n_cells = topology.n_cells();
            if let Some(bad) = ids.iter().find(|&&c| c >= n_cells) {
                return Err(format!(
                    "constant/polyMesh/sets/{set_name} names cell {bad}, but the mesh has {}",
                    post_processing::foam_files::count_of(n_cells, "cell", "cells")
                ));
            }
            let mut cells: Vec<usize> = ids;
            cells.sort_unstable();
            cells.dedup();
            Ok(cells)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stub_backend::fixtures;

    fn write_case(label: &str, files: &[(String, String)]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-poly-topology-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        for (rel, contents) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        dir
    }

    /// TOR-02-Yo3vqyT: a face set maps to exactly the cells on either side of its faces, and
    /// highlighting those cells yields exactly their faces.
    #[test]
    fn test_face_set_maps_to_adjacent_cells_and_their_faces() {
        let mut files = fixtures::block_row_polymesh_files(6);
        files.push(fixtures::set_file("faceSet", "skewFaces", &[3]));
        let dir = write_case("faceset", &files);
        let topology = PolyTopology::load(&dir).unwrap();
        assert_eq!(topology.n_cells(), 6);

        let check = QualityCheck {
            name: quality_parser::SKEWNESS.to_string(),
            passed: false,
            ..QualityCheck::default()
        };
        let cells = failed_cells_for_check(&dir, &topology, &check).unwrap();
        assert_eq!(cells, vec![3, 4]);

        let highlight = topology.highlight_cells(&cells);
        // Cells 3 and 4 share internal face 3; each has 4 side faces; plus internal faces 2
        // (cell 3's left) and 4 (cell 4's right): 11 distinct faces, 2 triangles each.
        assert_eq!(highlight.faces.len(), 11);
        assert_eq!(highlight.mesh.triangles.len(), 22);
        for f in &highlight.faces {
            let owner = topology.owner[*f];
            let neighbour = topology.neighbour.get(*f).copied();
            assert!(
                cells.contains(&owner) || neighbour.is_some_and(|n| cells.contains(&n)),
                "face {f} does not bound a highlighted cell"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_missing_set_file_is_a_named_error() {
        let dir = write_case("missing-set", &fixtures::block_row_polymesh_files(2));
        let topology = PolyTopology::load(&dir).unwrap();
        let check = QualityCheck {
            name: quality_parser::ASPECT_RATIO.to_string(),
            ..QualityCheck::default()
        };
        let err = failed_cells_for_check(&dir, &topology, &check).unwrap_err();
        assert!(err.contains("highAspectRatioCells"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cell_index_beyond_the_face_count_is_rejected() {
        let topology = PolyTopology {
            points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            faces: FaceList::from_rows([[0u32, 1, 1, 0]]),
            owner: vec![usize::MAX],
            neighbour: vec![],
        };
        let err = topology.validate().unwrap_err();
        assert!(err.contains("cell index"), "{err}");
    }

    /// #176: the owner/face count message uses singular forms for exactly one.
    #[test]
    fn test_issue_176_owner_count_message_uses_singular_for_one() {
        let topology = |faces: usize, owner: usize| PolyTopology {
            points: vec![],
            faces: FaceList::from_rows(vec![Vec::<u32>::new(); faces]),
            owner: vec![0; owner],
            neighbour: vec![],
        };
        let err = topology(2, 1).validate().unwrap_err();
        assert!(err.contains("has 1 entry for 2 faces"), "{err}");
        let err = topology(1, 2).validate().unwrap_err();
        assert!(err.contains("has 2 entries for 1 face"), "{err}");
    }

    /// The nested-list topology this module used before its faces were stored flat: the faces
    /// as `foam_files::read_faces` gives them, and the highlight and cell-centre code as it was.
    struct NestedTopology {
        points: Vec<[f64; 3]>,
        faces: Vec<Vec<usize>>,
        owner: Vec<usize>,
        neighbour: Vec<usize>,
    }

    impl NestedTopology {
        fn load(case_dir: &Path) -> Self {
            let dir = case_dir.join("constant").join("polyMesh");
            Self {
                points: foam_files::read_points(&dir.join("points")).unwrap(),
                faces: foam_files::read_faces(&dir.join("faces")).unwrap(),
                owner: foam_files::read_labels(&dir.join("owner")).unwrap(),
                neighbour: foam_files::read_labels(&dir.join("neighbour")).unwrap(),
            }
        }

        fn faces_of_cells(&self, cells: &[usize]) -> Vec<usize> {
            let wanted: BTreeSet<usize> = cells.iter().copied().collect();
            (0..self.faces.len())
                .filter(|&f| {
                    wanted.contains(&self.owner[f])
                        || self.neighbour.get(f).is_some_and(|n| wanted.contains(n))
                })
                .collect()
        }

        fn highlight_cells(&self, cells: &[usize]) -> CellHighlight {
            let mut sorted: Vec<usize> = cells.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            let faces = self.faces_of_cells(&sorted);
            let mut mesh = TriangleMesh {
                vertices: Vec::new(),
                triangles: Vec::new(),
            };
            for &f in &faces {
                let base = mesh.vertices.len() as u32;
                for &p in &self.faces[f] {
                    let [x, y, z] = self.points[p];
                    mesh.vertices.push([x as f32, y as f32, z as f32]);
                }
                for k in 1..self.faces[f].len().saturating_sub(1) as u32 {
                    mesh.triangles.push([base, base + k, base + k + 1]);
                }
            }
            CellHighlight {
                cells: sorted,
                faces,
                mesh,
            }
        }

        fn cell_center_and_size(&self, cell: usize) -> ([f64; 3], f64) {
            let mut pts = BTreeSet::new();
            for f in self.faces_of_cells(&[cell]) {
                pts.extend(self.faces[f].iter().copied());
            }
            let mut center = [0.0; 3];
            let mut min = [f64::INFINITY; 3];
            let mut max = [f64::NEG_INFINITY; 3];
            for &p in &pts {
                for a in 0..3 {
                    center[a] += self.points[p][a];
                    min[a] = min[a].min(self.points[p][a]);
                    max[a] = max[a].max(self.points[p][a]);
                }
            }
            let n = pts.len().max(1) as f64;
            let size = (0..3)
                .map(|a| (max[a] - min[a]).powi(2))
                .sum::<f64>()
                .sqrt();
            (center.map(|c| c / n), size)
        }
    }

    /// The flat face list gives bit-identical results to the nested one it replaced — faces,
    /// highlighted cells and faces and their triangles, cell centres and sizes, and the cells of
    /// a face set — with 1 and with 4 worker threads, on a mesh large enough for the parallel
    /// paths (150 001 faces).
    #[test]
    fn test_flat_faces_match_the_nested_implementation_for_any_thread_count() {
        let n = 30_000;
        let dir = write_case("flat-vs-nested", &fixtures::block_row_polymesh_files(n));
        let nested = NestedTopology::load(&dir);
        let cell_sets: [Vec<usize>; 3] = [
            vec![0],
            (0..n).step_by(7).collect(),
            vec![n - 1, 5, 5, 17, 29_000],
        ];
        let face_set: Vec<usize> = (0..nested.faces.len()).step_by(11).collect();
        for threads in [1, 4] {
            parallel::install_with_threads(threads, || {
                let flat = PolyTopology::load(&dir).unwrap();
                assert_eq!(flat.points, nested.points);
                assert_eq!(flat.owner, nested.owner);
                assert_eq!(flat.neighbour, nested.neighbour);
                assert_eq!(flat.faces.to_nested(), nested.faces, "{threads} thread(s)");
                assert_eq!(flat.n_cells(), n);
                for cells in &cell_sets {
                    assert_eq!(
                        flat.highlight_cells(cells),
                        nested.highlight_cells(cells),
                        "{threads} thread(s)"
                    );
                }
                for cell in [0, 1, n / 2, n - 1] {
                    let (fc, fs) = flat.cell_center_and_size(cell);
                    let (nc, ns) = nested.cell_center_and_size(cell);
                    assert_eq!(fc.map(f64::to_bits), nc.map(f64::to_bits));
                    assert_eq!(fs.to_bits(), ns.to_bits());
                }
                let cells: BTreeSet<usize> = face_set
                    .iter()
                    .flat_map(|&f| [Some(nested.owner[f]), nested.neighbour.get(f).copied()])
                    .flatten()
                    .collect();
                assert_eq!(
                    flat.cells_of_faces(&face_set).unwrap(),
                    cells.into_iter().collect::<Vec<_>>()
                );
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A face naming a point that does not exist is refused with the same message as before.
    #[test]
    fn test_flat_faces_still_refuse_a_missing_point() {
        let mut files = fixtures::block_row_polymesh_files(3);
        let points = files
            .iter_mut()
            .find(|(path, _)| path.ends_with("points"))
            .unwrap();
        // Drop the last point (16 → 15): the last faces now name a point past the end.
        let text = points.1.replace("\n16\n(\n", "\n15\n(\n");
        let body_end = text.len() - ")\n".len();
        let last_line = text[..body_end - 1].rfind('\n').unwrap() + 1;
        points.1 = format!("{})\n", &text[..last_line]);
        let dir = write_case("missing-point", &files);
        let err = PolyTopology::load(&dir).unwrap_err();
        assert_eq!(
            err,
            "constant/polyMesh/faces names a point that does not exist"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Wall clock: reading a 400 000-cell mesh back (`PolyTopology::load`, what the run's
    /// thread does before a highlight) and highlighting every seventh cell. Release build:
    /// `cargo test --release -p meshing --lib bench_ -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_load_and_highlight_a_large_mesh() {
        let n = 400_000;
        let dir = write_case("bench", &fixtures::block_row_polymesh_files(n));
        let median = |mut v: Vec<f64>| {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v[v.len() / 2]
        };
        let mut load = Vec::new();
        let mut topology = None;
        for _ in 0..5 {
            let t = std::time::Instant::now();
            topology = Some(PolyTopology::load(&dir).unwrap());
            load.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let topology = topology.unwrap();
        let cells: Vec<usize> = (0..n).step_by(7).collect();
        let mut highlight = Vec::new();
        let mut faces = 0;
        for _ in 0..5 {
            let t = std::time::Instant::now();
            faces = topology.highlight_cells(&cells).faces.len();
            highlight.push(t.elapsed().as_secs_f64() * 1e3);
        }
        println!(
            "{n} cells, {} faces: load {:.1} ms, highlight {} cells ({faces} faces) {:.1} ms \
             (medians of 5)",
            topology.owner.len(),
            median(load),
            cells.len(),
            median(highlight)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
