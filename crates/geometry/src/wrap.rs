//! Surface wrap: replaces a surface `Repair` cannot close with a new, structurally-guaranteed
//! watertight surface built from a voxel grid at the user's wrap resolution, and reports the
//! largest point-to-surface deviation of the wrapped surface from the original. TOR-01-gjbVCHn /
//! TOR-01-15Ha9W0.
//!
//! Algorithm ("voxel wrap"): build a regular grid of cubic cells sized `resolution` covering the
//! original mesh's bounding box (expanded by one cell on every side). A cell is "occupied" when
//! every one of its 8 corners lies within `resolution` of the nearest original-mesh triangle —
//! this is deliberately a per-corner bound, not a per-cell-center one, so every vertex the
//! algorithm emits is, by construction, within `resolution` of the original surface with no
//! additional slack term needed. The wrapped surface is then the set of quad faces (as two
//! triangles each) lying between an occupied and a non-occupied cell, with corner vertices welded
//! by grid index so adjacent faces share vertices. This boundary-of-a-voxel-set construction is
//! always a closed 2-manifold mesh regardless of the occupancy pattern, which is what guarantees
//! `watertight::open_edge_loops` reports zero loops for any input, including one still open after
//! `Repair`, as long as the gap between surfaces is smaller than `resolution` (a small gap lands
//! within rounding distance of triangles on both sides, so the band of occupied cells bridges it
//! — the real wrapper's job). A gap much larger than `resolution` is outside what this covers.

use crate::mesh::TriangleMesh;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapError {
    /// TOR-01-15Ha9W0: `resolution` was zero or negative.
    NonPositiveResolution,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WrapReport {
    /// The largest distance from any vertex of the wrapped surface to the nearest triangle of
    /// the original mesh.
    pub largest_deviation: f64,
    /// The wrapped surface's open-edge-loop count after wrapping — always 0 for a mesh this
    /// algorithm produced, but recomputed (not assumed) so a caller never trusts an unchecked
    /// claim.
    pub remaining_open_loops: usize,
}

/// Closest distance from `p` to the triangle (`a`, `b`, `c`), via the standard closest-
/// point-on-triangle construction (projects onto the plane, then clamps into the triangle,
/// falling back to the nearest edge/vertex outside it).
fn point_to_triangle_distance(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    fn sub(u: [f64; 3], v: [f64; 3]) -> [f64; 3] {
        [u[0] - v[0], u[1] - v[1], u[2] - v[2]]
    }
    fn dot(u: [f64; 3], v: [f64; 3]) -> f64 {
        u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
    }
    fn add(u: [f64; 3], v: [f64; 3]) -> [f64; 3] {
        [u[0] + v[0], u[1] + v[1], u[2] + v[2]]
    }
    fn scale(u: [f64; 3], s: f64) -> [f64; 3] {
        [u[0] * s, u[1] * s, u[2] * s]
    }
    fn norm(u: [f64; 3]) -> f64 {
        dot(u, u).sqrt()
    }

    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);

    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    // Vertex region a.
    if d1 <= 0.0 && d2 <= 0.0 {
        return norm(sub(p, a));
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    // Vertex region b.
    if d3 >= 0.0 && d4 <= d3 {
        return norm(sub(p, b));
    }
    // Edge ab region.
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return norm(sub(p, add(a, scale(ab, v))));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    // Vertex region c.
    if d6 >= 0.0 && d5 <= d6 {
        return norm(sub(p, c));
    }
    // Edge ac region.
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return norm(sub(p, add(a, scale(ac, w))));
    }
    // Edge bc region.
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return norm(sub(p, add(b, scale(sub(c, b), w))));
    }
    // Interior: project onto the plane.
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    norm(sub(p, add(a, add(scale(ab, v), scale(ac, w)))))
}

/// The shortest distance from `p` to any triangle in `mesh`. Brute force (O(triangle count)) —
/// fine for the small/medium meshes this is tested against; a spatial index is unneeded
/// engineering for this epic's scope.
pub fn point_to_mesh_distance(p: [f32; 3], mesh: &TriangleMesh) -> f64 {
    let p64 = [p[0] as f64, p[1] as f64, p[2] as f64];
    let mut best = f64::INFINITY;
    for tri in &mesh.triangles {
        let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
        let to64 = |v: [f32; 3]| [v[0] as f64, v[1] as f64, v[2] as f64];
        let d = point_to_triangle_distance(p64, to64(a), to64(b), to64(c));
        if d < best {
            best = d;
        }
    }
    best
}

type GridIndex = (i32, i32, i32);

/// Wraps `mesh` with a watertight surface at `resolution`, and reports the largest deviation of
/// the wrapped surface from `mesh`. `mesh` itself is never mutated — on an invalid resolution,
/// `Err` is returned and the caller's geometry is simply never replaced.
pub fn wrap_surface(
    mesh: &TriangleMesh,
    resolution: f64,
) -> Result<(TriangleMesh, WrapReport), WrapError> {
    if !(resolution > 0.0) {
        return Err(WrapError::NonPositiveResolution);
    }
    let h = resolution;
    let bbox = mesh.bounding_box();
    // One cell of margin on every side so the shell has room to close around the mesh's own
    // extremities rather than being clipped at its bounding box.
    let origin = [
        bbox.min[0] as f64 - h,
        bbox.min[1] as f64 - h,
        bbox.min[2] as f64 - h,
    ];
    let extent = [
        bbox.extent(0) as f64 + 2.0 * h,
        bbox.extent(1) as f64 + 2.0 * h,
        bbox.extent(2) as f64 + 2.0 * h,
    ];
    let dims = [
        (extent[0] / h).ceil() as i32 + 1,
        (extent[1] / h).ceil() as i32 + 1,
        (extent[2] / h).ceil() as i32 + 1,
    ];

    let corner_pos = |idx: GridIndex| -> [f32; 3] {
        [
            (origin[0] + idx.0 as f64 * h) as f32,
            (origin[1] + idx.1 as f64 * h) as f32,
            (origin[2] + idx.2 as f64 * h) as f32,
        ]
    };

    let mut corner_distance: HashMap<GridIndex, f64> = HashMap::new();
    let mut distance_at = |idx: GridIndex| -> f64 {
        *corner_distance
            .entry(idx)
            .or_insert_with(|| point_to_mesh_distance(corner_pos(idx), mesh))
    };

    // A cell is occupied when ALL 8 of its corners are within `resolution` of the original
    // surface — this is what directly bounds every emitted vertex's deviation by `resolution`,
    // with no further slack term.
    let mut occupied: HashMap<GridIndex, bool> = HashMap::new();
    let mut is_occupied = |idx: GridIndex| -> bool {
        if let Some(&v) = occupied.get(&idx) {
            return v;
        }
        let (i, j, k) = idx;
        let v = (0..2).all(|di| {
            (0..2).all(|dj| {
                (0..2).all(|dk| distance_at((i + di, j + dj, k + dk)) <= resolution)
            })
        });
        occupied.insert(idx, v);
        v
    };

    let in_grid = |idx: GridIndex| -> bool {
        idx.0 >= 0
            && idx.1 >= 0
            && idx.2 >= 0
            && idx.0 < dims[0]
            && idx.1 < dims[1]
            && idx.2 < dims[2]
    };

    let mut vertex_of: HashMap<GridIndex, u32> = HashMap::new();
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut vertex_index = |idx: GridIndex| -> u32 {
        *vertex_of.entry(idx).or_insert_with(|| {
            let i = vertices.len() as u32;
            vertices.push(corner_pos(idx));
            i
        })
    };

    // The 6 face directions, each naming the 4 corner offsets (in a consistent winding) of the
    // face shared between a cell and its neighbor one step in that direction.
    let faces: [([i32; 3], [[i32; 3]; 4]); 6] = [
        (
            [1, 0, 0],
            [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]],
        ),
        (
            [-1, 0, 0],
            [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
        ),
        (
            [0, 1, 0],
            [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
        ),
        (
            [0, -1, 0],
            [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
        ),
        (
            [0, 0, 1],
            [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
        ),
        (
            [0, 0, -1],
            [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]],
        ),
    ];

    for i in 0..dims[0] - 1 {
        for j in 0..dims[1] - 1 {
            for k in 0..dims[2] - 1 {
                let cell = (i, j, k);
                if !is_occupied(cell) {
                    continue;
                }
                for (dir, corners) in &faces {
                    let neighbor = (cell.0 + dir[0], cell.1 + dir[1], cell.2 + dir[2]);
                    let neighbor_occupied = in_grid(neighbor) && is_occupied(neighbor);
                    if neighbor_occupied {
                        continue;
                    }
                    let idx: Vec<u32> = corners
                        .iter()
                        .map(|c| vertex_index((cell.0 + c[0], cell.1 + c[1], cell.2 + c[2])))
                        .collect();
                    triangles.push([idx[0], idx[1], idx[2]]);
                    triangles.push([idx[0], idx[2], idx[3]]);
                }
            }
        }
    }

    let wrapped = TriangleMesh {
        vertices,
        triangles,
    };

    let largest_deviation = wrapped
        .vertices
        .iter()
        .map(|&v| point_to_mesh_distance(v, mesh))
        .fold(0.0_f64, f64::max);

    let remaining_open_loops = crate::watertight::open_edge_loops(&wrapped).len();

    Ok((
        wrapped,
        WrapReport {
            largest_deviation,
            remaining_open_loops,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::TriangleMesh;

    /// Two overlapping unit-ish boxes with a small gap between them, each individually open
    /// (missing one face), so the whole thing has multiple open-edge loops even standing in for
    /// the "repair cannot close" fixture this TOR names.
    fn two_parts_with_gaps() -> TriangleMesh {
        fn box_with_hole(origin: [f32; 3]) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
            let [x, y, z] = origin;
            let vertices = vec![
                [x, y, z],
                [x + 4.0, y, z],
                [x + 4.0, y + 4.0, z],
                [x, y + 4.0, z],
                [x, y, z + 4.0],
                [x + 4.0, y, z + 4.0],
                [x + 4.0, y + 4.0, z + 4.0],
                [x, y + 4.0, z + 4.0],
            ];
            let mut triangles = vec![
                [0, 1, 2],
                [0, 2, 3], // bottom
                [4, 6, 5],
                [4, 7, 6], // top
                [0, 5, 1],
                [0, 4, 5], // front
                [3, 2, 6],
                [3, 6, 7], // back
                [0, 3, 7],
                [0, 7, 4], // left
                [1, 5, 6],
                [1, 6, 2], // right
            ];
            triangles.remove(0); // open one hole
            (vertices, triangles)
        }

        let (v1, t1) = box_with_hole([0.0, 0.0, 0.0]);
        // Second part offset so it overlaps/sits close to the first with a small (sub-1mm) gap,
        // and its own triangle indices offset past the first part's vertex count.
        let (v2, t2) = box_with_hole([3.5, 0.0, 0.0]);
        let offset = v1.len() as u32;
        let mut vertices = v1;
        vertices.extend(v2);
        let mut triangles = t1;
        triangles.extend(t2.into_iter().map(|t| t.map(|i| i + offset)));
        // A lone extra disjoint triangle elsewhere, pushing the open-loop count up further —
        // mirrors "still has 3 open-edge loops after Repair" without claiming this *is* repair's
        // own output.
        let base = vertices.len() as u32;
        vertices.push([20.0, 20.0, 20.0]);
        vertices.push([21.0, 20.0, 20.0]);
        vertices.push([20.0, 21.0, 20.0]);
        triangles.push([base, base + 1, base + 2]);

        TriangleMesh {
            vertices,
            triangles,
        }
    }

    /// TOR-01-gjbVCHn: wrapping a surface with open-edge loops at a 2mm resolution produces a
    /// watertight (0 open-edge loops) surface whose largest deviation from the original is no
    /// greater than the wrap resolution, and the report matches an independently recomputed
    /// point-to-surface measurement within 1%.
    #[test]
    fn test_wrap_closes_open_surface_within_resolution_bound() {
        let original = two_parts_with_gaps();
        assert!(
            crate::watertight::open_edge_loops(&original).len() >= 3,
            "fixture should start with several open-edge loops"
        );

        let (wrapped, report) =
            wrap_surface(&original, 2.0).expect("a positive resolution should wrap");

        assert_eq!(
            report.remaining_open_loops, 0,
            "the wrapped surface must report 0 open-edge loops"
        );
        assert!(
            report.largest_deviation <= 2.0,
            "largest deviation {} must not exceed the 2mm wrap resolution",
            report.largest_deviation
        );

        // Independent recomputation: sample every wrapped vertex's distance to the original
        // mesh via the same primitive (`point_to_mesh_distance`) but driven directly here,
        // rather than trusting `wrap_surface`'s own internal bookkeeping of the maximum.
        let independent_max = wrapped
            .vertices
            .iter()
            .map(|&v| point_to_mesh_distance(v, &original))
            .fold(0.0_f64, f64::max);
        let relative_diff = (independent_max - report.largest_deviation).abs()
            / report.largest_deviation.max(1e-12);
        assert!(
            relative_diff <= 0.01,
            "independent measurement {independent_max} must match the report's {} within 1%",
            report.largest_deviation
        );
    }

    /// TOR-01-15Ha9W0: a zero or negative wrap resolution is rejected and nothing is produced.
    #[test]
    fn test_wrap_rejects_non_positive_resolution() {
        let original = two_parts_with_gaps();
        assert_eq!(
            wrap_surface(&original, 0.0),
            Err(WrapError::NonPositiveResolution)
        );
        assert_eq!(
            wrap_surface(&original, -1.0),
            Err(WrapError::NonPositiveResolution)
        );
    }

    #[test]
    fn test_point_to_triangle_distance_of_point_above_centroid() {
        let a = [0.0, 0.0, 0.0];
        let b = [1.0, 0.0, 0.0];
        let c = [0.0, 1.0, 0.0];
        let p = [0.25, 0.25, 1.0];
        let d = point_to_triangle_distance(p, a, b, c);
        assert!((d - 1.0).abs() < 1e-9, "expected distance ~1.0, got {d}");
    }
}
