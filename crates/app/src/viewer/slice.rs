//! Planar cuts: a slice through a polyhedral volume mesh (one convex polygon per cut cell, in
//! parallel with rayon) and the cross-section polyline of a triangle surface.

use super::scene::MeshInput;
use glam::DVec3;
use rayon::prelude::*;

/// The plane `normal . x = offset` (normal need not be unit; it is normalized).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plane {
    pub normal: [f64; 3],
    pub offset: f64,
}

impl Plane {
    pub fn new(normal: [f64; 3], point: [f64; 3]) -> Self {
        let n = DVec3::from(normal).normalize_or_zero();
        Self {
            normal: n.to_array(),
            offset: n.dot(DVec3::from(point)),
        }
    }

    pub fn axis(axis: usize, offset: f64) -> Self {
        let mut normal = [0.0; 3];
        normal[axis] = 1.0;
        Self { normal, offset }
    }

    pub fn distance(&self, p: DVec3) -> f64 {
        DVec3::from(self.normal).dot(p) - self.offset
    }

    /// Two unit vectors spanning the plane (right-handed with the normal).
    pub fn basis(&self) -> (DVec3, DVec3) {
        let n = DVec3::from(self.normal).normalize_or_zero();
        let helper = if n.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
        let u = helper.cross(n).normalize();
        let v = n.cross(u);
        (u, v)
    }
}

/// A polyhedral volume mesh in OpenFOAM's face-addressed form.
pub struct PolyMeshRef<'a> {
    pub points: &'a [[f64; 3]],
    pub faces: &'a [Vec<usize>],
    pub owner: &'a [usize],
    pub neighbour: &'a [usize],
}

/// One cut cell: its polygon (ordered, counter-clockwise seen from the plane normal) and id.
#[derive(Clone, Debug, PartialEq)]
pub struct SlicePolygon {
    pub cell: usize,
    pub vertices: Vec<[f64; 3]>,
}

/// Cuts every cell of `mesh` that the plane crosses. Cells are assumed convex (as OpenFOAM
/// meshes from blockMesh and snappyHexMesh are, up to small warps).
pub fn slice_poly_mesh(mesh: &PolyMeshRef<'_>, plane: Plane) -> Vec<SlicePolygon> {
    let n_cells = mesh
        .owner
        .iter()
        .chain(mesh.neighbour.iter())
        .max()
        .map_or(0, |m| m + 1);
    // Signed distance of every point, once.
    let dist: Vec<f64> = mesh
        .points
        .par_iter()
        .map(|p| plane.distance(DVec3::from(*p)))
        .collect();
    // Faces the plane crosses, then the cells that own them.
    let crossing: Vec<usize> = (0..mesh.faces.len())
        .into_par_iter()
        .filter(|&f| {
            let face = &mesh.faces[f];
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for &p in face {
                lo = lo.min(dist[p]);
                hi = hi.max(dist[p]);
            }
            lo <= 0.0 && hi >= 0.0 && hi > lo
        })
        .collect();
    let mut cell_faces: Vec<(usize, usize)> = Vec::with_capacity(crossing.len() * 2);
    for &f in &crossing {
        cell_faces.push((mesh.owner[f], f));
        if let Some(&n) = mesh.neighbour.get(f) {
            cell_faces.push((n, f));
        }
    }
    cell_faces.par_sort_unstable();
    let mut groups: Vec<(usize, std::ops::Range<usize>)> = Vec::new();
    let mut i = 0;
    while i < cell_faces.len() {
        let mut j = i;
        while j < cell_faces.len() && cell_faces[j].0 == cell_faces[i].0 {
            j += 1;
        }
        if cell_faces[i].0 < n_cells {
            groups.push((cell_faces[i].0, i..j));
        }
        i = j;
    }
    let normal = DVec3::from(plane.normal).normalize_or_zero();
    let (u, v) = plane.basis();
    groups
        .par_iter()
        .filter_map(|(cell, range)| {
            let mut pts: Vec<DVec3> = Vec::new();
            for &(_, f) in &cell_faces[range.clone()] {
                let face = &mesh.faces[f];
                for k in 0..face.len() {
                    let (a, b) = (face[k], face[(k + 1) % face.len()]);
                    let (da, db) = (dist[a], dist[b]);
                    let pa = DVec3::from(mesh.points[a]);
                    let pb = DVec3::from(mesh.points[b]);
                    if da == 0.0 {
                        pts.push(pa);
                    }
                    if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
                        let t = da / (da - db);
                        pts.push(pa + (pb - pa) * t);
                    }
                }
            }
            let scale = pts
                .iter()
                .fold(0.0_f64, |m, p| m.max(p.abs().max_element()))
                .max(1e-300);
            let eps = scale * 1e-9;
            let mut unique: Vec<DVec3> = Vec::with_capacity(pts.len());
            for p in pts {
                if !unique.iter().any(|q| (*q - p).length() <= eps) {
                    unique.push(p);
                }
            }
            if unique.len() < 3 {
                return None;
            }
            let c = unique.iter().copied().sum::<DVec3>() / unique.len() as f64;
            unique.sort_by(|a, b| {
                let aa = (*a - c).dot(v).atan2((*a - c).dot(u));
                let bb = (*b - c).dot(v).atan2((*b - c).dot(u));
                aa.total_cmp(&bb)
            });
            // Drop polygons with no area (the plane only touches the cell).
            let mut area = DVec3::ZERO;
            for k in 0..unique.len() {
                area += (unique[k] - c).cross(unique[(k + 1) % unique.len()] - c);
            }
            if area.dot(normal).abs() <= eps * eps {
                return None;
            }
            Some(SlicePolygon {
                cell: *cell,
                vertices: unique.into_iter().map(|p| p.to_array()).collect(),
            })
        })
        .collect()
}

/// The slice as a triangle surface for the viewer: each polygon fanned into triangles, with
/// the cell id as both its cell and its patch (so cell outlines draw as feature edges) and as
/// its face (so fan diagonals do not).
pub fn polygons_to_mesh(polygons: &[SlicePolygon]) -> MeshInput {
    let mut out = MeshInput::default();
    for poly in polygons {
        let base = out.positions.len() as u32;
        out.positions.extend(
            poly.vertices
                .iter()
                .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]),
        );
        for k in 1..poly.vertices.len() as u32 - 1 {
            out.triangles.push([base, base + k, base + k + 1]);
            out.triangle_cell.push(poly.cell as u32);
            out.triangle_patch.push(poly.cell as u32);
            out.triangle_face.push(poly.cell as u32);
        }
    }
    out
}

/// The cross-section of a triangle surface: one segment per triangle the plane crosses.
pub fn slice_triangles(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    plane: Plane,
) -> Vec<[[f32; 3]; 2]> {
    triangles
        .par_iter()
        .filter_map(|t| {
            let p = t.map(|k| {
                let q = positions[k as usize];
                DVec3::new(q[0] as f64, q[1] as f64, q[2] as f64)
            });
            let d = p.map(|q| plane.distance(q));
            let mut hits: Vec<DVec3> = Vec::with_capacity(2);
            for k in 0..3 {
                let (a, b) = (k, (k + 1) % 3);
                if (d[a] < 0.0) != (d[b] < 0.0) {
                    let s = d[a] / (d[a] - d[b]);
                    hits.push(p[a] + (p[b] - p[a]) * s);
                }
            }
            (hits.len() == 2).then(|| {
                let f = |q: DVec3| [q.x as f32, q.y as f32, q.z as f32];
                [f(hits[0]), f(hits[1])]
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit hex cell in OpenFOAM form (6 boundary faces, all owned by cell 0).
    fn unit_cube() -> (Vec<[f64; 3]>, Vec<Vec<usize>>, Vec<usize>) {
        let points = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let faces = vec![
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![2, 3, 7, 6],
            vec![0, 4, 7, 3],
            vec![1, 2, 6, 5],
        ];
        (points, faces, vec![0; 6])
    }

    fn area(poly: &SlicePolygon, normal: DVec3) -> f64 {
        let v: Vec<DVec3> = poly.vertices.iter().map(|p| DVec3::from(*p)).collect();
        let mut a = DVec3::ZERO;
        for k in 0..v.len() {
            a += v[k].cross(v[(k + 1) % v.len()]);
        }
        0.5 * a.dot(normal)
    }

    #[test]
    fn axis_cut_of_a_unit_cube_is_the_unit_square() {
        let (points, faces, owner) = unit_cube();
        let mesh = PolyMeshRef {
            points: &points,
            faces: &faces,
            owner: &owner,
            neighbour: &[],
        };
        let polys = slice_poly_mesh(&mesh, Plane::axis(2, 0.25));
        assert_eq!(polys.len(), 1);
        let p = &polys[0];
        assert_eq!(p.cell, 0);
        assert_eq!(p.vertices.len(), 4);
        assert!(p.vertices.iter().all(|v| (v[2] - 0.25).abs() < 1e-12));
        assert!(
            (area(p, DVec3::Z) - 1.0).abs() < 1e-12,
            "counter-clockwise unit area"
        );
    }

    #[test]
    fn diagonal_cut_of_a_unit_cube_is_a_regular_hexagon() {
        let (points, faces, owner) = unit_cube();
        let mesh = PolyMeshRef {
            points: &points,
            faces: &faces,
            owner: &owner,
            neighbour: &[],
        };
        let plane = Plane::new([1.0, 1.0, 1.0], [0.5, 0.5, 0.5]);
        let polys = slice_poly_mesh(&mesh, plane);
        assert_eq!(polys.len(), 1);
        let p = &polys[0];
        assert_eq!(p.vertices.len(), 6);
        // Regular hexagon with side sqrt(2)/2: area = 3*sqrt(3)/2 * s^2 = 3*sqrt(3)/4.
        let n = DVec3::from(plane.normal);
        assert!((area(p, n) - 3.0 * 3f64.sqrt() / 4.0).abs() < 1e-9);
        // Every vertex sits at the midpoint of a cube edge.
        for v in &p.vertices {
            let halves = v.iter().filter(|c| (**c - 0.5).abs() < 1e-12).count();
            assert_eq!(halves, 1, "{v:?}");
        }
    }

    #[test]
    fn plane_missing_the_mesh_gives_nothing() {
        let (points, faces, owner) = unit_cube();
        let mesh = PolyMeshRef {
            points: &points,
            faces: &faces,
            owner: &owner,
            neighbour: &[],
        };
        assert!(slice_poly_mesh(&mesh, Plane::axis(0, 2.0)).is_empty());
        // A plane through an edge only touches the cell: no polygon of zero area.
        let edge = Plane::new([1.0, 1.0, 0.0], [1.0, 1.0, 0.0]);
        assert!(slice_poly_mesh(&mesh, edge).is_empty());
    }

    #[test]
    fn two_cells_cut_into_two_polygons_with_their_ids() {
        // Two unit cubes side by side along x sharing the face x = 1.
        let mut points = unit_cube().0;
        points.extend([
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [2.0, 0.0, 1.0],
            [2.0, 1.0, 1.0],
        ]);
        let faces = vec![
            vec![1, 2, 6, 5], // internal x = 1, owner 0, neighbour 1
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![2, 3, 7, 6],
            vec![0, 4, 7, 3],
            vec![1, 8, 9, 2],
            vec![5, 6, 11, 10],
            vec![1, 5, 10, 8],
            vec![2, 9, 11, 6],
            vec![8, 10, 11, 9],
        ];
        let owner = vec![0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1];
        let neighbour = vec![1];
        let mesh = PolyMeshRef {
            points: &points,
            faces: &faces,
            owner: &owner,
            neighbour: &neighbour,
        };
        let mut polys = slice_poly_mesh(&mesh, Plane::axis(1, 0.5));
        polys.sort_by_key(|p| p.cell);
        assert_eq!(polys.iter().map(|p| p.cell).collect::<Vec<_>>(), vec![0, 1]);
        for p in &polys {
            assert!((area(p, DVec3::Y).abs() - 1.0).abs() < 1e-12);
        }
        let surface = polygons_to_mesh(&polys);
        assert_eq!(surface.triangles.len(), 4);
        assert_eq!(surface.triangle_cell, vec![0, 0, 1, 1]);
    }

    #[test]
    fn surface_cross_section_of_a_cube_is_a_closed_square() {
        let cube = super::super::scene::tests::cube();
        let segs = slice_triangles(&cube.positions, &cube.triangles, Plane::axis(2, 0.5));
        // 4 side faces x 2 triangles each are crossed.
        assert_eq!(segs.len(), 8);
        let total: f32 = segs
            .iter()
            .map(|s| (glam::Vec3::from(s[0]) - glam::Vec3::from(s[1])).length())
            .sum();
        assert!((total - 4.0).abs() < 1e-5);
    }
}
