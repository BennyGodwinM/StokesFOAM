//! A bounding-volume hierarchy over triangles, built in parallel with rayon (median split on
//! the longest centroid axis). Leaves cover contiguous ranges of the reordered triangle list,
//! so the same order also gives spatially coherent GPU chunks for frustum culling.

use glam::Vec3;
use rayon::prelude::*;

/// Triangles per leaf.
const LEAF_SIZE: usize = 8;
/// Below this many triangles a subtree is built on the current thread.
const PARALLEL_CUTOFF: usize = 16_384;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for Aabb {
    fn default() -> Self {
        Aabb::EMPTY
    }
}

impl Aabb {
    pub const EMPTY: Aabb = Aabb {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };

    pub fn grow(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    pub fn union(a: Aabb, b: Aabb) -> Aabb {
        Aabb {
            min: a.min.min(b.min),
            max: a.max.max(b.max),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn extent(&self) -> Vec3 {
        (self.max - self.min).max(Vec3::ZERO)
    }

    /// Radius of the enclosing sphere about `center`.
    pub fn radius(&self) -> f32 {
        if self.is_empty() {
            0.0
        } else {
            self.extent().length() * 0.5
        }
    }

    /// Slab test: the entry distance along the ray, if it hits within `[0, t_max]`.
    fn hit(&self, origin: Vec3, inv_dir: Vec3, t_max: f32) -> Option<f32> {
        let t1 = (self.min - origin) * inv_dir;
        let t2 = (self.max - origin) * inv_dir;
        let tmin = t1.min(t2).max_element().max(0.0);
        let tmax = t1.max(t2).min_element().min(t_max);
        (tmin <= tmax).then_some(tmin)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub bounds: Aabb,
    /// Leaf: first triangle. Inner: index of the right child (the left child is next).
    pub start_or_right: u32,
    /// Leaf: triangle count. Inner: 0.
    pub count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Bvh {
    pub nodes: Vec<Node>,
}

enum Build {
    Leaf {
        bounds: Aabb,
        start: u32,
        count: u32,
    },
    Inner {
        bounds: Aabb,
        left: Box<Build>,
        right: Box<Build>,
    },
}

/// A ray hit on a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// Index into the BVH's triangle order.
    pub triangle: u32,
    pub t: f32,
    /// Barycentric weights of corners 1 and 2.
    pub u: f32,
    pub v: f32,
}

impl Bvh {
    /// Builds over `triangles` (indices into `positions`); returns the BVH and the triangle
    /// order (`order[i]` = input index of the i-th triangle in BVH order).
    pub fn build(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> (Bvh, Vec<u32>) {
        let mut items: Vec<(u32, [f32; 3])> = triangles
            .par_iter()
            .enumerate()
            .map(|(i, t)| {
                let c = (Vec3::from(positions[t[0] as usize])
                    + Vec3::from(positions[t[1] as usize])
                    + Vec3::from(positions[t[2] as usize]))
                    / 3.0;
                (i as u32, c.to_array())
            })
            .collect();
        if items.is_empty() {
            return (Bvh::default(), Vec::new());
        }
        let root = build_rec(&mut items, 0, positions, triangles);
        let mut nodes = Vec::with_capacity(2 * triangles.len() / LEAF_SIZE + 1);
        flatten(&root, &mut nodes);
        let order = items.into_iter().map(|(i, _)| i).collect();
        (Bvh { nodes }, order)
    }

    pub fn bounds(&self) -> Aabb {
        self.nodes.first().map_or(Aabb::EMPTY, |n| n.bounds)
    }

    /// Nearest hit of the ray on `triangles` (already in BVH order) accepted by `accept`.
    pub fn raycast(
        &self,
        positions: &[[f32; 3]],
        triangles: &[[u32; 3]],
        origin: Vec3,
        dir: Vec3,
        mut accept: impl FnMut(u32, f32) -> bool,
    ) -> Option<RayHit> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = Vec3::new(1.0 / dir.x, 1.0 / dir.y, 1.0 / dir.z);
        let mut best: Option<RayHit> = None;
        let mut t_max = f32::INFINITY;
        let mut stack: Vec<u32> = Vec::with_capacity(64);
        stack.push(0);
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i as usize];
            if node.bounds.hit(origin, inv, t_max).is_none() {
                continue;
            }
            if node.count > 0 {
                for tri in node.start_or_right..node.start_or_right + node.count {
                    let t = triangles[tri as usize];
                    let [a, b, c] = t.map(|k| Vec3::from(positions[k as usize]));
                    if let Some((d, u, v)) = ray_triangle(origin, dir, a, b, c) {
                        if d < t_max && accept(tri, d) {
                            t_max = d;
                            best = Some(RayHit {
                                triangle: tri,
                                t: d,
                                u,
                                v,
                            });
                        }
                    }
                }
            } else {
                // Visit the nearer child first.
                let l = i + 1;
                let r = node.start_or_right;
                let dl = self.nodes[l as usize].bounds.hit(origin, inv, t_max);
                let dr = self.nodes[r as usize].bounds.hit(origin, inv, t_max);
                match (dl, dr) {
                    (Some(a), Some(b)) => {
                        if a <= b {
                            stack.push(r);
                            stack.push(l);
                        } else {
                            stack.push(l);
                            stack.push(r);
                        }
                    }
                    (Some(_), None) => stack.push(l),
                    (None, Some(_)) => stack.push(r),
                    (None, None) => {}
                }
            }
        }
        best
    }

    /// Contiguous triangle ranges of at most `max` triangles, with their bounds: the GPU's
    /// frustum-culling chunks.
    pub fn chunks(&self, max: u32) -> Vec<(std::ops::Range<u32>, Aabb)> {
        let mut out = Vec::new();
        if self.nodes.is_empty() {
            return out;
        }
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let (range, bounds) = self.subtree_range(i);
            if range.end - range.start <= max || self.nodes[i as usize].count > 0 {
                out.push((range, bounds));
            } else {
                stack.push(self.nodes[i as usize].start_or_right);
                stack.push(i + 1);
            }
        }
        out.sort_by_key(|(r, _)| r.start);
        out
    }

    fn subtree_range(&self, i: u32) -> (std::ops::Range<u32>, Aabb) {
        let bounds = self.nodes[i as usize].bounds;
        // Leftmost and rightmost leaves give the range.
        let mut l = i;
        while self.nodes[l as usize].count == 0 {
            l += 1;
        }
        let mut r = i;
        while self.nodes[r as usize].count == 0 {
            r = self.nodes[r as usize].start_or_right;
        }
        let rn = &self.nodes[r as usize];
        (
            self.nodes[l as usize].start_or_right..rn.start_or_right + rn.count,
            bounds,
        )
    }
}

fn tri_bounds(positions: &[[f32; 3]], triangles: &[[u32; 3]], items: &[(u32, [f32; 3])]) -> Aabb {
    let mut b = Aabb::EMPTY;
    for (i, _) in items {
        for k in triangles[*i as usize] {
            b.grow(Vec3::from(positions[k as usize]));
        }
    }
    b
}

fn build_rec(
    items: &mut [(u32, [f32; 3])],
    offset: u32,
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
) -> Build {
    let n = items.len();
    if n <= LEAF_SIZE {
        return Build::Leaf {
            bounds: tri_bounds(positions, triangles, items),
            start: offset,
            count: n as u32,
        };
    }
    let mut cb = Aabb::EMPTY;
    for (_, c) in items.iter() {
        cb.grow(Vec3::from(*c));
    }
    let e = cb.extent();
    let axis = if e.x >= e.y && e.x >= e.z {
        0
    } else if e.y >= e.z {
        1
    } else {
        2
    };
    let mid = n / 2;
    items.select_nth_unstable_by(mid, |a, b| a.1[axis].total_cmp(&b.1[axis]));
    let (lo, hi) = items.split_at_mut(mid);
    let (left, right) = if n > PARALLEL_CUTOFF {
        rayon::join(
            || build_rec(lo, offset, positions, triangles),
            || build_rec(hi, offset + mid as u32, positions, triangles),
        )
    } else {
        (
            build_rec(lo, offset, positions, triangles),
            build_rec(hi, offset + mid as u32, positions, triangles),
        )
    };
    let bounds = Aabb::union(node_bounds(&left), node_bounds(&right));
    Build::Inner {
        bounds,
        left: Box::new(left),
        right: Box::new(right),
    }
}

fn node_bounds(b: &Build) -> Aabb {
    match b {
        Build::Leaf { bounds, .. } | Build::Inner { bounds, .. } => *bounds,
    }
}

fn flatten(b: &Build, nodes: &mut Vec<Node>) -> u32 {
    let index = nodes.len() as u32;
    match b {
        Build::Leaf {
            bounds,
            start,
            count,
        } => nodes.push(Node {
            bounds: *bounds,
            start_or_right: *start,
            count: *count,
        }),
        Build::Inner {
            bounds,
            left,
            right,
        } => {
            nodes.push(Node {
                bounds: *bounds,
                start_or_right: 0,
                count: 0,
            });
            flatten(left, nodes);
            let r = flatten(right, nodes);
            nodes[index as usize].start_or_right = r;
        }
    }
    index
}

/// Möller–Trumbore, two-sided. Returns `(t, u, v)`.
pub fn ray_triangle(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, f32, f32)> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    let scale = e1.length_squared().max(e2.length_squared());
    if det.abs() <= 1e-12 * scale {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(-1e-6..=1.0 + 1e-6).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -1e-6 || u + v > 1.0 + 1e-6 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some((t, u, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(n: u32) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
        let mut p = Vec::new();
        for j in 0..=n {
            for i in 0..=n {
                p.push([i as f32, j as f32, ((i * 7 + j * 3) % 5) as f32 * 0.1]);
            }
        }
        let mut t = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let a = j * (n + 1) + i;
                t.push([a, a + 1, a + n + 2]);
                t.push([a, a + n + 2, a + n + 1]);
            }
        }
        (p, t)
    }

    #[test]
    fn bvh_raycast_matches_brute_force() {
        let (p, t) = grid(60);
        let (bvh, order) = Bvh::build(&p, &t);
        let sorted: Vec<[u32; 3]> = order.iter().map(|&i| t[i as usize]).collect();
        // Every triangle appears exactly once.
        let mut seen = order.clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..t.len() as u32).collect::<Vec<_>>());
        for k in 0..200 {
            let x = (k as f32 * 0.37) % 60.0;
            let y = (k as f32 * 0.73) % 60.0;
            let o = Vec3::new(x, y, 5.0);
            let d = Vec3::new(0.01, -0.02, -1.0).normalize();
            let hit = bvh.raycast(&p, &sorted, o, d, |_, _| true);
            let brute = t
                .iter()
                .enumerate()
                .filter_map(|(i, tri)| {
                    let [a, b, c] = tri.map(|v| Vec3::from(p[v as usize]));
                    ray_triangle(o, d, a, b, c).map(|(dist, _, _)| (i, dist))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match (hit, brute) {
                (Some(h), Some((_, bd))) => assert!((h.t - bd).abs() < 1e-4),
                (None, None) => {}
                other => panic!("mismatch {other:?}"),
            }
        }
    }

    #[test]
    fn chunks_cover_every_triangle_once() {
        let (p, t) = grid(80);
        let (bvh, _) = Bvh::build(&p, &t);
        let chunks = bvh.chunks(1000);
        let mut next = 0;
        for (r, b) in &chunks {
            assert_eq!(r.start, next);
            assert!(r.end - r.start <= 1000);
            assert!(!b.is_empty());
            next = r.end;
        }
        assert_eq!(next as usize, t.len());
    }
}
