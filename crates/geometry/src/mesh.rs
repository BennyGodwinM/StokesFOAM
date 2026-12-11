//! The shared triangle-mesh representation every geometry operation (import, watertight check,
//! repair, patches, domain sizing) reads and writes.

use parallel::prelude::*;

/// Triangles per fixed run of the volume sum (see `TriangleMesh::volume_magnitude`).
const VOLUME_RUN: usize = 8192;
/// Below this many triangles the volume runs are summed on the calling thread.
const VOLUME_PARALLEL_MIN: usize = 4 * VOLUME_RUN;
/// Below this many vertices the bounding box is folded on the calling thread.
const BBOX_PARALLEL_MIN: usize = 128 * 1024;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TriangleMesh {
    pub vertices: Vec<[f32; 3]>,
    /// Each triangle is three indices into `vertices`.
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundingBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl BoundingBox {
    pub fn extent(&self, axis: usize) -> f32 {
        self.max[axis] - self.min[axis]
    }

    pub fn center(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) / 2.0,
            (self.min[1] + self.max[1]) / 2.0,
            (self.min[2] + self.max[2]) / 2.0,
        ]
    }

    pub fn half_extents(&self) -> [f32; 3] {
        [
            self.extent(0) / 2.0,
            self.extent(1) / 2.0,
            self.extent(2) / 2.0,
        ]
    }
}

impl TriangleMesh {
    pub fn triangle_centroid(&self, tri: &[u32; 3]) -> [f32; 3] {
        let [a, b, c] = tri.map(|i| self.vertices[i as usize]);
        [
            (a[0] + b[0] + c[0]) / 3.0,
            (a[1] + b[1] + c[1]) / 3.0,
            (a[2] + b[2] + c[2]) / 3.0,
        ]
    }

    pub fn bounding_box(&self) -> BoundingBox {
        fn fold(vertices: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for v in vertices {
                for axis in 0..3 {
                    min[axis] = min[axis].min(v[axis]);
                    max[axis] = max[axis].max(v[axis]);
                }
            }
            (min, max)
        }
        // A min/max reduction gives the same box in any grouping, so splitting it across the
        // workers cannot change the result (a NaN coordinate is ignored either way).
        let (min, max) = if parallel::worth_parallel_over(self.vertices.len(), BBOX_PARALLEL_MIN) {
            parallel::install(|| {
                self.vertices
                    .par_chunks(parallel::balanced_chunk_len(self.vertices.len(), 8192))
                    .map(fold)
                    .reduce(
                        || ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
                        |(amin, amax), (bmin, bmax)| {
                            (
                                [0, 1, 2].map(|i| amin[i].min(bmin[i])),
                                [0, 1, 2].map(|i| amax[i].max(bmax[i])),
                            )
                        },
                    )
            })
        } else {
            fold(&self.vertices)
        };
        BoundingBox { min, max }
    }

    /// The mesh's enclosed volume magnitude, computed from the sum of signed tetrahedron
    /// volumes formed by each triangle and the origin, then made non-negative. Correct for a
    /// closed (watertight) mesh regardless of the origin's position; used only to measure the
    /// *change* in volume before/after repair, so an open mesh's "volume" here is just a
    /// consistent scalar to diff, not a physical claim. Named `_magnitude`, not `signed_*`,
    /// because the tetrahedron sum's sign (which would indicate winding/orientation) is
    /// discarded below — callers must not rely on this ever being negative.
    ///
    /// The sum is taken in fixed runs of `VOLUME_RUN` triangles whose subtotals are then added
    /// in order, so it is the same number on every machine and for every thread count (floating
    /// point addition is not associative, so the grouping is part of the definition). A mesh of
    /// at most `VOLUME_RUN` triangles is summed in one left-to-right run, exactly as before; a
    /// larger one differs from a single running sum only by rounding (and is the more accurate).
    pub fn volume_magnitude(&self) -> f64 {
        fn run_volume(mesh: &TriangleMesh, run: &[[u32; 3]]) -> f64 {
            let mut volume = 0.0_f64;
            for tri in run {
                let a = mesh.vertices[tri[0] as usize];
                let b = mesh.vertices[tri[1] as usize];
                let c = mesh.vertices[tri[2] as usize];
                // Scalar triple product a . (b x c), divided by 6.
                let cross = [
                    b[1] as f64 * c[2] as f64 - b[2] as f64 * c[1] as f64,
                    b[2] as f64 * c[0] as f64 - b[0] as f64 * c[2] as f64,
                    b[0] as f64 * c[1] as f64 - b[1] as f64 * c[0] as f64,
                ];
                let dot = a[0] as f64 * cross[0] + a[1] as f64 * cross[1] + a[2] as f64 * cross[2];
                volume += dot / 6.0;
            }
            volume
        }
        let subtotals: Vec<f64> =
            if parallel::worth_parallel_over(self.triangles.len(), VOLUME_PARALLEL_MIN) {
                parallel::install(|| {
                    self.triangles
                        .par_chunks(VOLUME_RUN)
                        .map(|run| run_volume(self, run))
                        .collect()
                })
            } else {
                self.triangles
                    .chunks(VOLUME_RUN)
                    .map(|run| run_volume(self, run))
                    .collect()
            };
        subtotals.iter().sum::<f64>().abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_cube() -> TriangleMesh {
        // 8 corners of a unit cube, 12 triangles (2 per face), consistently wound.
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let triangles = vec![
            // bottom (z=0)
            [0, 1, 2],
            [0, 2, 3],
            // top (z=1)
            [4, 6, 5],
            [4, 7, 6],
            // front (y=0)
            [0, 5, 1],
            [0, 4, 5],
            // back (y=1)
            [3, 2, 6],
            [3, 6, 7],
            // left (x=0)
            [0, 3, 7],
            [0, 7, 4],
            // right (x=1)
            [1, 5, 6],
            [1, 6, 2],
        ];
        TriangleMesh {
            vertices,
            triangles,
        }
    }

    #[test]
    fn test_bounding_box_of_unit_cube() {
        let bbox = unit_cube().bounding_box();
        assert_eq!(bbox.min, [0.0, 0.0, 0.0]);
        assert_eq!(bbox.max, [1.0, 1.0, 1.0]);
        assert!((bbox.extent(0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_volume_magnitude_of_unit_cube_is_one() {
        let volume = unit_cube().volume_magnitude();
        assert!((volume - 1.0).abs() < 1e-4, "expected ~1.0, got {volume}");
    }

    /// Property: on meshes large enough to be reduced in parallel, the volume agrees with the
    /// plain left-to-right sum to rounding, the bounding box is exactly the serial fold's, and
    /// both are repeatable.
    #[test]
    fn test_parallel_volume_and_bounds_agree_with_a_serial_reference() {
        for (lat, lon) in [(60, 120), (150, 300), (300, 600)] {
            let mut sphere = crate::fixtures::uv_sphere(lat, lon);
            // Off-origin and anisotropic, so the sums are not trivially symmetric.
            for v in &mut sphere.vertices {
                *v = [v[0] * 3.0 + 10.0, v[1] * 0.5 - 4.0, v[2] * 1.5 + 0.25];
            }
            let mut serial = 0.0_f64;
            for tri in &sphere.triangles {
                let [a, b, c] = tri.map(|i| sphere.vertices[i as usize].map(f64::from));
                serial += (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0;
            }
            let volume = sphere.volume_magnitude();
            assert!(
                (volume - serial.abs()).abs() <= 1e-9 * serial.abs(),
                "{lat}x{lon}: {volume} vs {serial}"
            );
            assert_eq!(volume, sphere.volume_magnitude(), "repeatable");

            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for v in &sphere.vertices {
                for k in 0..3 {
                    min[k] = min[k].min(v[k]);
                    max[k] = max[k].max(v[k]);
                }
            }
            let bbox = sphere.bounding_box();
            assert_eq!((bbox.min, bbox.max), (min, max));
        }
    }
}
