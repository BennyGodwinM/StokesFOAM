//! CPU-side preparation of a surface for the viewer, run off the UI thread with rayon:
//! bounds, a BVH (whose triangle order the GPU buffers use too), smooth vertex normals,
//! vertex-to-triangle adjacency, feature edges (dihedral angle, open, non-manifold and patch
//! boundaries), all edges, frustum-culling chunks, and a vertex-clustered proxy for very large
//! meshes (drawn while the camera moves).

use super::bvh::{Aabb, Bvh};
use glam::Vec3;
use rayon::prelude::*;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// Triangles per frustum-culling chunk.
pub const CHUNK_TRIANGLES: u32 = 32_768;
/// Above this many triangles a decimated proxy is built and drawn while the camera moves.
pub const LOD_MIN_TRIANGLES: usize = 1_500_000;
/// Vertex-clustering grid resolution along the longest axis for the proxy.
const LOD_GRID: f32 = 384.0;
/// Default feature angle (GEO-10).
pub const DEFAULT_FEATURE_ANGLE_DEG: f32 = 30.0;

static NEXT_MESH_ID: AtomicU64 = AtomicU64::new(1);

/// What a host hands the viewer: a triangle surface plus optional per-triangle patch and cell
/// ids (both in the same order as `triangles`; empty = not known).
#[derive(Clone, Debug, Default)]
pub struct MeshInput {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub triangle_patch: Vec<u32>,
    pub triangle_cell: Vec<u32>,
    /// Polygon face id per triangle: edges between two triangles of the same polygon (the
    /// diagonals of a triangulated quad) are not drawn as mesh edges.
    pub triangle_face: Vec<u32>,
}

impl MeshInput {
    pub fn from_triangle_mesh(mesh: &geometry::mesh::TriangleMesh) -> Self {
        Self {
            positions: mesh.vertices.clone(),
            triangles: mesh.triangles.clone(),
            triangle_patch: Vec::new(),
            triangle_cell: Vec::new(),
            triangle_face: Vec::new(),
        }
    }
}

/// Wall-clock time of each preparation stage, in milliseconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct BuildTimings {
    pub bvh_ms: f64,
    pub normals_ms: f64,
    pub edges_ms: f64,
    pub lod_ms: f64,
    pub total_ms: f64,
}

/// A decimated stand-in for a very large mesh.
#[derive(Clone, Debug, Default)]
pub struct Lod {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// For each proxy triangle, the full mesh's triangle (BVH order) whose attributes it shows.
    pub source: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub start: u32,
    pub end: u32,
    pub bounds: Aabb,
}

/// A prepared surface. Every per-triangle array is in BVH order; `order`/`inverse` map to and
/// from the caller's triangle indices.
#[derive(Debug, Default)]
pub struct PreparedMesh {
    pub id: u64,
    pub positions: Vec<[f32; 3]>,
    /// Octahedral-encoded unit normals (2 x snorm16).
    pub normals: Vec<u32>,
    pub triangles: Vec<[u32; 3]>,
    pub order: Vec<u32>,
    pub inverse: Vec<u32>,
    pub patch: Vec<u32>,
    pub cell: Vec<u32>,
    /// `[a, b, triangle]`: vertex pair and one adjacent triangle (BVH order).
    pub feature_edges: Vec<[u32; 3]>,
    pub all_edges: Vec<[u32; 3]>,
    pub bvh: Bvh,
    pub chunks: Vec<Chunk>,
    pub bounds: Aabb,
    pub lod: Option<Lod>,
    pub timings: BuildTimings,
}

impl PreparedMesh {
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    pub fn source_triangle(&self, bvh_index: u32) -> u32 {
        self.order[bvh_index as usize]
    }

    pub fn bvh_triangle(&self, source: u32) -> Option<u32> {
        self.inverse.get(source as usize).copied()
    }

    pub fn centroid(&self, bvh_index: u32) -> Vec3 {
        let t = self.triangles[bvh_index as usize];
        (Vec3::from(self.positions[t[0] as usize])
            + Vec3::from(self.positions[t[1] as usize])
            + Vec3::from(self.positions[t[2] as usize]))
            / 3.0
    }

    pub fn face_normal(&self, bvh_index: u32) -> Vec3 {
        let t = self.triangles[bvh_index as usize];
        let [a, b, c] = t.map(|k| Vec3::from(self.positions[k as usize]));
        (b - a).cross(c - a).normalize_or_zero()
    }

    /// The axis along which the mesh is (nearly) flat — a 2D or axisymmetric case one cell
    /// thick — if any.
    pub fn thin_axis(&self) -> Option<usize> {
        if self.bounds.is_empty() {
            return None;
        }
        let e = self.bounds.extent();
        let max = e.max_element();
        if max <= 0.0 {
            return None;
        }
        let (axis, min) = [e.x, e.y, e.z]
            .into_iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        (min <= max * 0.02).then_some(axis)
    }

    /// Prepares `input` (in parallel on the rayon pool). `feature_angle_deg` sets which
    /// dihedral angles count as feature edges.
    pub fn build(input: MeshInput, feature_angle_deg: f32) -> PreparedMesh {
        let start = Instant::now();
        let MeshInput {
            positions,
            triangles: source_triangles,
            triangle_patch,
            triangle_cell,
            triangle_face,
        } = input;
        // Drop out-of-range indices instead of panicking on a malformed file.
        let n_vertices = positions.len() as u32;
        let source_ok = source_triangles
            .par_iter()
            .all(|t| t.iter().all(|&k| k < n_vertices));
        let source_triangles = if source_ok {
            source_triangles
        } else {
            source_triangles
                .into_iter()
                .map(|t| {
                    if t.iter().all(|&k| k < n_vertices) {
                        t
                    } else {
                        [0, 0, 0]
                    }
                })
                .collect()
        };

        let t0 = Instant::now();
        let (bvh, order) = Bvh::build(&positions, &source_triangles);
        let triangles: Vec<[u32; 3]> = order
            .par_iter()
            .map(|&i| source_triangles[i as usize])
            .collect();
        drop(source_triangles);
        let mut inverse = vec![0u32; order.len()];
        for (bvh_i, &src) in order.iter().enumerate() {
            inverse[src as usize] = bvh_i as u32;
        }
        let reorder = |v: &[u32]| -> Vec<u32> {
            if v.len() == order.len() {
                order.par_iter().map(|&i| v[i as usize]).collect()
            } else {
                Vec::new()
            }
        };
        let patch = reorder(&triangle_patch);
        let cell = reorder(&triangle_cell);
        let face = reorder(&triangle_face);
        let chunks = bvh
            .chunks(CHUNK_TRIANGLES)
            .into_iter()
            .map(|(r, b)| Chunk {
                start: r.start,
                end: r.end,
                bounds: b,
            })
            .collect();
        let bounds = if bvh.nodes.is_empty() {
            positions.iter().fold(Aabb::EMPTY, |mut b, p| {
                b.grow(Vec3::from(*p));
                b
            })
        } else {
            bvh.bounds()
        };
        let bvh_ms = ms(t0);

        let t1 = Instant::now();
        let face_normals: Vec<Vec3> = triangles
            .par_iter()
            .map(|t| {
                let [a, b, c] = t.map(|k| Vec3::from(positions[k as usize]));
                (b - a).cross(c - a)
            })
            .collect();
        let adjacency = Adjacency::build(positions.len(), &triangles);
        let normals: Vec<u32> = (0..positions.len())
            .into_par_iter()
            .map(|v| {
                let mut n = Vec3::ZERO;
                for &t in adjacency.of(v as u32) {
                    n += face_normals[t as usize];
                }
                oct_encode(n.normalize_or_zero())
            })
            .collect();
        let normals_ms = ms(t1);

        let t2 = Instant::now();
        let cos_feature = feature_angle_deg.to_radians().cos();
        let edges: Vec<([u32; 3], bool)> = triangles
            .par_iter()
            .enumerate()
            .flat_map_iter(|(t, tri)| {
                let t = t as u32;
                let mut out: [Option<([u32; 3], bool)>; 3] = [None; 3];
                for k in 0..3 {
                    let a = tri[k];
                    let b = tri[(k + 1) % 3];
                    if a == b {
                        continue;
                    }
                    let mut owner = t;
                    let mut sharing = 0u32;
                    let mut neighbour = None;
                    for &u in adjacency.of(a) {
                        if u == t {
                            continue;
                        }
                        let ut = triangles[u as usize];
                        if ut.contains(&b) {
                            sharing += 1;
                            owner = owner.min(u);
                            neighbour = Some(u);
                        }
                    }
                    if owner != t {
                        continue;
                    }
                    if let (1, Some(u)) = (sharing, neighbour) {
                        if !face.is_empty() && face[t as usize] == face[u as usize] {
                            continue;
                        }
                    }
                    let feature = match (sharing, neighbour) {
                        (1, Some(u)) => {
                            let ut = triangles[u as usize];
                            // Consistent winding: the neighbour has the edge as (b, a).
                            let consistent = (0..3).any(|j| ut[j] == b && ut[(j + 1) % 3] == a);
                            let nt = face_normals[t as usize].normalize_or_zero();
                            let mut nu = face_normals[u as usize].normalize_or_zero();
                            if !consistent {
                                nu = -nu;
                            }
                            let patch_differs =
                                !patch.is_empty() && patch[t as usize] != patch[u as usize];
                            patch_differs || nt.dot(nu) < cos_feature
                        }
                        // Open (boundary) or non-manifold edge.
                        _ => true,
                    };
                    out[k] = Some(([a.min(b), a.max(b), t], feature));
                }
                out.into_iter().flatten()
            })
            .collect();
        let feature_edges: Vec<[u32; 3]> = edges
            .par_iter()
            .filter(|(_, f)| *f)
            .map(|(e, _)| *e)
            .collect();
        let all_edges: Vec<[u32; 3]> = edges.into_par_iter().map(|(e, _)| e).collect();
        drop(adjacency);
        let edges_ms = ms(t2);

        let t3 = Instant::now();
        let lod = (triangles.len() >= LOD_MIN_TRIANGLES)
            .then(|| build_lod(&positions, &triangles, bounds, LOD_GRID));
        let lod_ms = ms(t3);

        PreparedMesh {
            id: NEXT_MESH_ID.fetch_add(1, Ordering::Relaxed),
            positions,
            normals,
            triangles,
            order,
            inverse,
            patch,
            cell,
            feature_edges,
            all_edges,
            bvh,
            chunks,
            bounds,
            lod,
            timings: BuildTimings {
                bvh_ms,
                normals_ms,
                edges_ms,
                lod_ms,
                total_ms: ms(start),
            },
        }
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// Vertex-to-triangle incidence in compressed rows.
struct Adjacency {
    offsets: Vec<u32>,
    triangles: Vec<u32>,
}

impl Adjacency {
    fn build(n_vertices: usize, triangles: &[[u32; 3]]) -> Self {
        let counts: Vec<AtomicU32> = (0..n_vertices).map(|_| AtomicU32::new(0)).collect();
        triangles.par_iter().for_each(|t| {
            for &k in t {
                counts[k as usize].fetch_add(1, Ordering::Relaxed);
            }
        });
        let mut offsets = Vec::with_capacity(n_vertices + 1);
        let mut sum = 0u32;
        offsets.push(0);
        for c in &counts {
            sum += c.load(Ordering::Relaxed);
            offsets.push(sum);
        }
        let cursor: Vec<AtomicU32> = offsets[..n_vertices]
            .iter()
            .map(|&o| AtomicU32::new(o))
            .collect();
        let slots: Vec<AtomicU32> = (0..sum).map(|_| AtomicU32::new(0)).collect();
        triangles.par_iter().enumerate().for_each(|(i, t)| {
            for &k in t {
                let at = cursor[k as usize].fetch_add(1, Ordering::Relaxed);
                slots[at as usize].store(i as u32, Ordering::Relaxed);
            }
        });
        let mut tris: Vec<u32> = slots.into_iter().map(AtomicU32::into_inner).collect();
        // Deterministic order within each row.
        let mut rows: Vec<&mut [u32]> = Vec::with_capacity(n_vertices);
        let mut rest = tris.as_mut_slice();
        for w in offsets.windows(2) {
            let (row, tail) = rest.split_at_mut((w[1] - w[0]) as usize);
            rows.push(row);
            rest = tail;
        }
        rows.par_iter_mut().for_each(|r| r.sort_unstable());
        drop(rows);
        Self {
            offsets,
            triangles: tris,
        }
    }

    fn of(&self, v: u32) -> &[u32] {
        let v = v as usize;
        &self.triangles[self.offsets[v] as usize..self.offsets[v + 1] as usize]
    }
}

/// Vertex clustering on a uniform grid: each occupied cell becomes one vertex (the mean of its
/// vertices); triangles that collapse are dropped.
fn build_lod(positions: &[[f32; 3]], triangles: &[[u32; 3]], bounds: Aabb, grid: f32) -> Lod {
    let extent = bounds.extent().max_element().max(1e-30);
    let cell = extent / grid;
    let key = |p: [f32; 3]| -> u64 {
        let q = (Vec3::from(p) - bounds.min) / cell;
        let c = |x: f32| (x.max(0.0) as u64).min((1 << 21) - 1);
        (c(q.x) << 42) | (c(q.y) << 21) | c(q.z)
    };
    let mut keyed: Vec<(u64, u32)> = positions
        .par_iter()
        .enumerate()
        .map(|(i, p)| (key(*p), i as u32))
        .collect();
    keyed.par_sort_unstable();
    let mut cluster_of = vec![0u32; positions.len()];
    let mut out_positions: Vec<[f32; 3]> = Vec::new();
    let mut i = 0;
    while i < keyed.len() {
        let mut j = i;
        let mut sum = Vec3::ZERO;
        while j < keyed.len() && keyed[j].0 == keyed[i].0 {
            sum += Vec3::from(positions[keyed[j].1 as usize]);
            cluster_of[keyed[j].1 as usize] = out_positions.len() as u32;
            j += 1;
        }
        out_positions.push((sum / (j - i) as f32).to_array());
        i = j;
    }
    let (tris, source): (Vec<[u32; 3]>, Vec<u32>) = triangles
        .par_iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let c = t.map(|k| cluster_of[k as usize]);
            (c[0] != c[1] && c[1] != c[2] && c[0] != c[2]).then_some((c, i as u32))
        })
        .unzip();
    Lod {
        positions: out_positions,
        triangles: tris,
        source,
    }
}

/// Octahedral encoding of a unit vector into two snorm16 values packed in a `u32` (x low).
pub fn oct_encode(n: Vec3) -> u32 {
    let l1 = n.x.abs() + n.y.abs() + n.z.abs();
    if l1 <= 0.0 {
        return 0;
    }
    let mut x = n.x / l1;
    let mut y = n.y / l1;
    if n.z < 0.0 {
        let (ox, oy) = (x, y);
        x = (1.0 - oy.abs()) * ox.signum();
        y = (1.0 - ox.abs()) * oy.signum();
    }
    let q = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16) as u16 as u32;
    q(x) | (q(y) << 16)
}

/// Inverse of `oct_encode` (the shader does the same).
pub fn oct_decode(packed: u32) -> Vec3 {
    let f = |v: u16| (v as i16 as f32 / 32767.0).max(-1.0);
    let x = f(packed as u16);
    let y = f((packed >> 16) as u16);
    let z = 1.0 - x.abs() - y.abs();
    let (x, y) = if z < 0.0 {
        ((1.0 - y.abs()) * x.signum(), (1.0 - x.abs()) * y.signum())
    } else {
        (x, y)
    };
    Vec3::new(x, y, z).normalize_or_zero()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A unit cube, 12 triangles wound outward.
    pub(crate) fn cube() -> MeshInput {
        let positions = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let quads = [
            [0, 3, 2, 1], // -z
            [4, 5, 6, 7], // +z
            [0, 1, 5, 4], // -y
            [2, 3, 7, 6], // +y
            [0, 4, 7, 3], // -x
            [1, 2, 6, 5], // +x
        ];
        let mut triangles = Vec::new();
        let mut patch = Vec::new();
        for (p, q) in quads.iter().enumerate() {
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
            patch.extend([p as u32, p as u32]);
        }
        MeshInput {
            positions,
            triangles,
            triangle_patch: patch,
            triangle_cell: Vec::new(),
            triangle_face: Vec::new(),
        }
    }

    /// A UV sphere wound outward.
    pub(crate) fn sphere(radius: f32, rings: u32, segments: u32) -> MeshInput {
        let mut positions = vec![[0.0, 0.0, radius]];
        for r in 1..rings {
            let phi = std::f32::consts::PI * r as f32 / rings as f32;
            for s in 0..segments {
                let th = std::f32::consts::TAU * s as f32 / segments as f32;
                positions.push([
                    radius * phi.sin() * th.cos(),
                    radius * phi.sin() * th.sin(),
                    radius * phi.cos(),
                ]);
            }
        }
        positions.push([0.0, 0.0, -radius]);
        let south = positions.len() as u32 - 1;
        let ring = |r: u32, s: u32| 1 + (r - 1) * segments + s % segments;
        let mut triangles = Vec::new();
        for s in 0..segments {
            triangles.push([0, ring(1, s), ring(1, s + 1)]);
        }
        for r in 1..rings - 1 {
            for s in 0..segments {
                let (a, b, c, d) = (
                    ring(r, s),
                    ring(r, s + 1),
                    ring(r + 1, s),
                    ring(r + 1, s + 1),
                );
                triangles.push([a, c, d]);
                triangles.push([a, d, b]);
            }
        }
        for s in 0..segments {
            triangles.push([south, ring(rings - 1, s + 1), ring(rings - 1, s)]);
        }
        MeshInput {
            positions,
            triangles,
            ..Default::default()
        }
    }

    #[test]
    fn cube_has_twelve_feature_edges_at_thirty_degrees() {
        let mut input = cube();
        input.triangle_patch.clear();
        let mesh = PreparedMesh::build(input, 30.0);
        assert_eq!(mesh.feature_edges.len(), 12);
        assert_eq!(mesh.all_edges.len(), 18);
        // Each feature edge is a real cube edge: its two vertices differ in exactly one axis.
        for e in &mesh.feature_edges {
            let a = Vec3::from(mesh.positions[e[0] as usize]);
            let b = Vec3::from(mesh.positions[e[1] as usize]);
            let d = (a - b).abs();
            assert_eq!(d.x + d.y + d.z, 1.0);
        }
    }

    #[test]
    fn smooth_sphere_has_no_feature_edges_and_outward_normals() {
        let mesh = PreparedMesh::build(sphere(2.0, 24, 48), 30.0);
        assert!(mesh.feature_edges.is_empty());
        for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
            let radial = Vec3::from(*p).normalize();
            assert!(oct_decode(*n).dot(radial) > 0.995);
        }
        assert!(mesh.thin_axis().is_none());
    }

    #[test]
    fn order_and_inverse_are_inverse_permutations() {
        let mesh = PreparedMesh::build(sphere(1.0, 12, 16), 30.0);
        for (bvh_i, &src) in mesh.order.iter().enumerate() {
            assert_eq!(mesh.inverse[src as usize], bvh_i as u32);
        }
    }

    #[test]
    fn octahedral_normals_round_trip() {
        for i in 0..500 {
            let a = i as f32 * 0.731;
            let b = i as f32 * 0.317;
            let n = Vec3::new(a.cos() * b.sin(), a.sin() * b.sin(), b.cos()).normalize();
            assert!(oct_decode(oct_encode(n)).dot(n) > 0.99999, "{n:?}");
        }
    }

    #[test]
    fn lod_proxy_is_smaller_and_maps_to_real_triangles() {
        let input = sphere(1.0, 400, 800);
        let n = input.triangles.len();
        let mesh = PreparedMesh::build(input, 30.0);
        let positions = mesh.positions.clone();
        let lod = build_lod(&positions, &mesh.triangles, mesh.bounds, 64.0);
        assert!(lod.triangles.len() < n / 2 && !lod.triangles.is_empty());
        assert!(lod.source.iter().all(|&s| (s as usize) < n));
    }

    #[test]
    fn quad_diagonals_are_not_mesh_edges() {
        let mut input = cube();
        input.triangle_face = (0..12).map(|t| t / 2).collect();
        let mesh = PreparedMesh::build(input, 30.0);
        assert_eq!(mesh.all_edges.len(), 12);
    }

    #[test]
    fn thin_meshes_report_their_flat_axis() {
        let mut input = cube();
        for p in &mut input.positions {
            p[2] *= 0.001;
        }
        assert_eq!(PreparedMesh::build(input, 30.0).thin_axis(), Some(2));
    }
}
