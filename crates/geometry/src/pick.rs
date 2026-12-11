//! Ray picking over a triangle mesh: a bounding-volume hierarchy (BVH) built once per mesh
//! revision, then each pick (a hover or a click in the 3D view, UIX-36) walks only the boxes the
//! ray passes through — microseconds on a million triangles instead of a scan of all of them.
//!
//! The tree is a median split on the longest axis of the triangles' centroid bounds, with leaves
//! of at most `LEAF_SIZE` triangles, stored depth-first in one `Vec` (the left child of node `i`
//! is `i + 1`). Large subtrees are built on the worker pool. Hit tests use the same
//! Möller–Trumbore routine as `domain::point_in_mesh`, so a pick and the material-point check
//! agree on what a ray hits.

use crate::mesh::TriangleMesh;
use parallel::prelude::*;

/// Most triangles in one leaf.
const LEAF_SIZE: usize = 4;
/// Subtrees over this many triangles are built as parallel tasks.
const PARALLEL_BUILD_MIN: usize = 32 * 1024;

/// The nearest triangle a ray hits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Index into `TriangleMesh::triangles`.
    pub face: u32,
    /// Ray parameter: the hit point is `origin + t * direction`.
    pub t: f64,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    min: [f32; 3],
    max: [f32; 3],
    /// Inner node: index of the right child. Leaf: position of its first triangle in `order`.
    a: u32,
    /// Inner node: 0. Leaf: its triangle count (at least 1).
    count: u32,
}

/// A BVH over a snapshot of a mesh's triangles. Holds its own copy of the corner positions (in
/// leaf order, for cache-friendly leaf tests), so it stays valid however the mesh changes after.
pub struct TriangleBvh {
    nodes: Vec<Node>,
    /// Triangle index (into the mesh) of each leaf slot.
    order: Vec<u32>,
    /// Corner positions of each leaf slot's triangle.
    corners: Vec<[[f32; 3]; 3]>,
}

fn centroid(t: &[[f32; 3]; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0)
}

/// One triangle as the builder sees it: its box, its centroid and its index. Reordered in
/// place as the tree splits, so every pass over a subtree reads contiguous memory.
#[derive(Clone, Copy)]
struct Item {
    min: [f32; 3],
    max: [f32; 3],
    centroid: [f32; 3],
    id: u32,
}

fn item_of(id: u32, t: &[[f32; 3]; 3]) -> Item {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for corner in t {
        for axis in 0..3 {
            min[axis] = min[axis].min(corner[axis]);
            max[axis] = max[axis].max(corner[axis]);
        }
    }
    Item {
        min,
        max,
        centroid: centroid(t),
        id,
    }
}

/// Builds the subtree over `items` (reordered in place) whose first slot is `first_slot` in the
/// final order. Returns its nodes depth-first with child links relative to the returned vector.
fn build_subtree(items: &mut [Item], first_slot: usize) -> Vec<Node> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut cmin = [f32::INFINITY; 3];
    let mut cmax = [f32::NEG_INFINITY; 3];
    for item in items.iter() {
        for axis in 0..3 {
            min[axis] = min[axis].min(item.min[axis]);
            max[axis] = max[axis].max(item.max[axis]);
            cmin[axis] = cmin[axis].min(item.centroid[axis]);
            cmax[axis] = cmax[axis].max(item.centroid[axis]);
        }
    }
    if items.len() <= LEAF_SIZE {
        return vec![Node {
            min,
            max,
            a: first_slot as u32,
            count: items.len() as u32,
        }];
    }
    // Split on the longest axis of the centroid bounds, at the median.
    let axis = (0..3)
        .max_by(|&a, &b| (cmax[a] - cmin[a]).total_cmp(&(cmax[b] - cmin[b])))
        .unwrap_or(0);
    let mid = items.len() / 2;
    items.select_nth_unstable_by(mid, |p, q| {
        p.centroid[axis]
            .total_cmp(&q.centroid[axis])
            .then(p.id.cmp(&q.id))
    });
    let (left_items, right_items) = items.split_at_mut(mid);
    let (left, right) = if left_items.len() + right_items.len() >= PARALLEL_BUILD_MIN {
        parallel::rayon::join(
            || build_subtree(left_items, first_slot),
            || build_subtree(right_items, first_slot + mid),
        )
    } else {
        (
            build_subtree(left_items, first_slot),
            build_subtree(right_items, first_slot + mid),
        )
    };
    let mut nodes = Vec::with_capacity(1 + left.len() + right.len());
    nodes.push(Node {
        min,
        max,
        a: (1 + left.len()) as u32,
        count: 0,
    });
    // Re-base the children's right-child links onto their new positions.
    nodes.extend(left.into_iter().map(|mut n| {
        if n.count == 0 {
            n.a += 1;
        }
        n
    }));
    let right_base = nodes.len() as u32;
    nodes.extend(right.into_iter().map(|mut n| {
        if n.count == 0 {
            n.a += right_base;
        }
        n
    }));
    nodes
}

impl TriangleBvh {
    /// Builds the hierarchy for `mesh`'s current triangles. `None` for a mesh with no triangles.
    pub fn build(mesh: &TriangleMesh) -> Option<Self> {
        if mesh.triangles.is_empty() {
            return None;
        }
        let tris: Vec<[[f32; 3]; 3]> = if parallel::worth_parallel(mesh.triangles.len()) {
            parallel::install(|| {
                mesh.triangles
                    .par_iter()
                    .map(|t| t.map(|i| mesh.vertices[i as usize]))
                    .collect()
            })
        } else {
            mesh.triangles
                .iter()
                .map(|t| t.map(|i| mesh.vertices[i as usize]))
                .collect()
        };
        let mut items: Vec<Item> = if parallel::worth_parallel(tris.len()) {
            parallel::install(|| {
                tris.par_iter()
                    .enumerate()
                    .map(|(i, t)| item_of(i as u32, t))
                    .collect()
            })
        } else {
            tris.iter()
                .enumerate()
                .map(|(i, t)| item_of(i as u32, t))
                .collect()
        };
        let nodes = if parallel::worth_parallel_over(tris.len(), PARALLEL_BUILD_MIN) {
            parallel::install(|| build_subtree(&mut items, 0))
        } else {
            build_subtree(&mut items, 0)
        };
        let order: Vec<u32> = items.iter().map(|item| item.id).collect();
        let corners = order.iter().map(|&i| tris[i as usize]).collect();
        Some(Self {
            nodes,
            order,
            corners,
        })
    }

    /// Number of triangles indexed.
    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Visits every triangle slot whose leaf box the ray enters before `limit` (a ray
    /// parameter), calling `visit(slot) ` for each; `visit` returns the new `limit`.
    fn walk(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        mut limit: f64,
        mut visit: impl FnMut(usize) -> f64,
    ) {
        let inv = dir.map(|d| 1.0 / d);
        let enters = |n: &Node, limit: f64| -> bool {
            let (mut t0, mut t1) = (0.0_f64, limit);
            for axis in 0..3 {
                let a = (f64::from(n.min[axis]) - origin[axis]) * inv[axis];
                let b = (f64::from(n.max[axis]) - origin[axis]) * inv[axis];
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                // NaN (0 * inf: the ray lies in the slab's plane) compares false and is skipped.
                if lo > t0 {
                    t0 = lo;
                }
                if hi < t1 {
                    t1 = hi;
                }
            }
            // A hair of slack so a ray grazing a box face is not lost to rounding.
            t0 <= t1 * (1.0 + 1e-12) + 1e-12
        };
        let mut stack: Vec<u32> = Vec::with_capacity(64);
        stack.push(0);
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i as usize];
            if !enters(node, limit) {
                continue;
            }
            if node.count == 0 {
                stack.push(node.a);
                stack.push(i + 1);
            } else {
                for slot in node.a as usize..(node.a + node.count) as usize {
                    limit = visit(slot);
                }
            }
        }
    }

    fn intersect(&self, slot: usize, origin: [f64; 3], dir: [f64; 3]) -> Option<f64> {
        let [a, b, c] = self.corners[slot].map(|v| v.map(f64::from));
        crate::domain::ray_triangle_intersect(origin, dir, a, b, c)
    }

    /// The nearest triangle the ray `origin + t * dir` (`t > 0`) hits; ties go to the lowest
    /// face index. Same answer as testing every triangle, without testing them all.
    pub fn nearest_hit(&self, origin: [f64; 3], dir: [f64; 3]) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        self.walk(origin, dir, f64::INFINITY, |slot| {
            if let Some(t) = self.intersect(slot, origin, dir) {
                let face = self.order[slot];
                if best.is_none_or(|b| t < b.t || (t == b.t && face < b.face)) {
                    best = Some(Hit { face, t });
                }
            }
            best.map_or(f64::INFINITY, |b| b.t)
        });
        best
    }

    /// How many triangles the ray crosses (what `domain::point_in_mesh` takes the parity of).
    pub fn count_crossings(&self, origin: [f64; 3], dir: [f64; 3]) -> usize {
        let mut count = 0;
        self.walk(origin, dir, f64::INFINITY, |slot| {
            if self.intersect(slot, origin, dir).is_some() {
                count += 1;
            }
            f64::INFINITY
        });
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::uv_sphere;

    fn brute_nearest(mesh: &TriangleMesh, origin: [f64; 3], dir: [f64; 3]) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (i, tri) in mesh.triangles.iter().enumerate() {
            let [a, b, c] = tri.map(|k| mesh.vertices[k as usize].map(f64::from));
            if let Some(t) = crate::domain::ray_triangle_intersect(origin, dir, a, b, c) {
                if best.is_none_or(|b| t < b.t) {
                    best = Some(Hit { face: i as u32, t });
                }
            }
        }
        best
    }

    fn brute_crossings(mesh: &TriangleMesh, origin: [f64; 3], dir: [f64; 3]) -> usize {
        mesh.triangles
            .iter()
            .filter(|tri| {
                let [a, b, c] = tri.map(|k| mesh.vertices[k as usize].map(f64::from));
                crate::domain::ray_triangle_intersect(origin, dir, a, b, c).is_some()
            })
            .count()
    }

    /// A deterministic pseudo-random triangle soup (overlapping, unwelded, degenerate-free).
    fn soup(n: usize, seed: u64) -> TriangleMesh {
        let mut state = seed;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut mesh = TriangleMesh::default();
        for _ in 0..n {
            let base = [
                next() as f32 * 10.0,
                next() as f32 * 10.0,
                next() as f32 * 10.0,
            ];
            let start = mesh.vertices.len() as u32;
            for _ in 0..3 {
                mesh.vertices.push([
                    base[0] + next() as f32,
                    base[1] + next() as f32,
                    base[2] + next() as f32,
                ]);
            }
            mesh.triangles.push([start, start + 1, start + 2]);
        }
        mesh
    }

    fn rays(count: usize, seed: u64) -> Vec<([f64; 3], [f64; 3])> {
        let mut state = seed;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        (0..count)
            .map(|_| {
                let origin = [
                    next() * 14.0 - 2.0,
                    next() * 14.0 - 2.0,
                    next() * 14.0 - 2.0,
                ];
                let dir = [next() - 0.5, next() - 0.5, next() - 0.5];
                (origin, dir)
            })
            .collect()
    }

    #[test]
    fn test_nearest_hit_matches_a_scan_of_every_triangle() {
        for (mesh, label) in [(soup(3000, 7), "soup"), (soup(40_000, 11), "large soup")] {
            let bvh = TriangleBvh::build(&mesh).unwrap();
            assert_eq!(bvh.len(), mesh.triangles.len());
            for (origin, dir) in rays(300, 99) {
                assert_eq!(
                    bvh.nearest_hit(origin, dir),
                    brute_nearest(&mesh, origin, dir),
                    "{label}: ray {origin:?} -> {dir:?}"
                );
            }
        }
    }

    #[test]
    fn test_crossing_count_matches_a_scan_and_gives_inside_outside_parity() {
        let sphere = uv_sphere(40, 80);
        let bvh = TriangleBvh::build(&sphere).unwrap();
        let dir = [1.0, 1e-3, 1e-4];
        for (origin, inside) in [([0.1, 0.2, 0.3], true), ([2.0, 0.2, 0.3], false)] {
            let crossings = bvh.count_crossings(origin, dir);
            assert_eq!(crossings, brute_crossings(&sphere, origin, dir));
            assert_eq!(crossings % 2 == 1, inside);
            assert_eq!(
                crossings % 2 == 1,
                crate::domain::point_in_mesh(origin.map(|c| c as f32), &sphere)
            );
        }
        let soup = soup(5000, 3);
        let bvh = TriangleBvh::build(&soup).unwrap();
        for (origin, dir) in rays(100, 5) {
            assert_eq!(
                bvh.count_crossings(origin, dir),
                brute_crossings(&soup, origin, dir)
            );
        }
    }

    #[test]
    fn test_picking_a_sphere_from_outside_hits_the_near_side() {
        let sphere = uv_sphere(60, 120);
        let bvh = TriangleBvh::build(&sphere).unwrap();
        // Off the pole axis: an axis ray runs exactly through the shared pole vertex.
        let hit = bvh
            .nearest_hit([0.13, 0.07, 5.0], [0.0, 0.0, -1.0])
            .unwrap();
        assert!((hit.t - 4.0).abs() < 0.05, "t = {}", hit.t);
        assert!(bvh
            .nearest_hit([0.13, 0.07, 5.0], [0.0, 0.0, 1.0])
            .is_none());
    }

    #[test]
    fn test_empty_and_tiny_meshes() {
        assert!(TriangleBvh::build(&TriangleMesh::default()).is_none());
        let one = TriangleMesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        };
        let bvh = TriangleBvh::build(&one).unwrap();
        let hit = bvh.nearest_hit([0.2, 0.2, 1.0], [0.0, 0.0, -1.0]).unwrap();
        assert_eq!(hit.face, 0);
        assert!((hit.t - 1.0).abs() < 1e-12);
        assert!(bvh.nearest_hit([5.0, 5.0, 1.0], [0.0, 0.0, -1.0]).is_none());
    }
}
