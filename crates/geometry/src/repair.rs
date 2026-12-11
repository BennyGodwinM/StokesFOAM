//! Repair: closes open-edge loops by fan-triangulating them, and reports the fixed count and
//! the resulting volume change. TOR-01-Qok6h54.

use crate::mesh::TriangleMesh;
use crate::watertight::{open_edge_loops, OpenEdgeLoop};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RepairReport {
    pub loops_fixed: usize,
    pub volume_before: f64,
    pub volume_after: f64,
    pub remaining_open_loops: usize,
}

impl RepairReport {
    /// Percent change between `volume_before` and `volume_after`. When `volume_before` is zero
    /// (plausible for a mesh that was never watertight — the signed-tetrahedron-sum trick is
    /// only guaranteed meaningful for a closed mesh, so several open sheets can cancel out to
    /// ~0), a relative percentage is undefined; this reports `0.0` only if `volume_after` is
    /// also zero (no change happened) and `f64::INFINITY` otherwise, rather than silently
    /// claiming "0% change" when the volume may have grown from nothing to something.
    pub fn volume_change_percent(&self) -> f64 {
        if self.volume_before == 0.0 {
            if self.volume_after == 0.0 {
                0.0
            } else {
                f64::INFINITY
            }
        } else {
            ((self.volume_after - self.volume_before) / self.volume_before).abs() * 100.0
        }
    }
}

/// Closes one open-edge loop by fan-triangulating it from its first vertex — valid for a
/// roughly planar or convex hole (the common case for a small injected hole); appends the new
/// triangles to the mesh in place.
///
/// A loop that isn't `closed` (the watertight walk stopped at a non-manifold junction instead
/// of tracing a full ring) is not a safe shape to fan-triangulate — fanning a partial chain
/// would connect vertices that don't actually bound one hole. Such loops are left untouched and
/// still count against `remaining_open_loops` after repair.
pub fn close_loop(mesh: &mut TriangleMesh, loop_: &OpenEdgeLoop) {
    if !loop_.closed {
        return;
    }
    let verts = &loop_.vertices;
    if verts.len() < 3 {
        return;
    }
    // The loop's direction comes from the order boundary edges were found in, not from the
    // surface. The cap must cross each boundary edge opposite to the triangle that already
    // owns it, or its normals point inward and it subtracts its area's worth of volume. If a
    // triangle already runs verts[0] -> verts[1], walk the loop the other way.
    let (a, b) = (verts[0], verts[1]);
    let owner_runs_forward = mesh
        .triangles
        .iter()
        .any(|t| (0..3).any(|k| t[k] == a && t[(k + 1) % 3] == b));
    let ordered: Vec<u32> = if owner_runs_forward {
        verts.iter().rev().copied().collect()
    } else {
        verts.clone()
    };
    let anchor = ordered[0];
    for i in 1..(ordered.len() - 1) {
        mesh.triangles.push([anchor, ordered[i], ordered[i + 1]]);
    }
}

/// Finds and closes every open-edge loop in the mesh, returning a report of what changed.
/// Re-runs the watertight check afterward so `remaining_open_loops` reflects reality rather
/// than an assumption that fan triangulation always succeeds.
pub fn repair(mesh: &mut TriangleMesh) -> RepairReport {
    let volume_before = mesh.volume_magnitude();
    let loops = open_edge_loops(mesh);
    let loops_fixed = loops.iter().filter(|l| l.closed).count();

    for loop_ in &loops {
        close_loop(mesh, loop_);
    }

    let volume_after = mesh.volume_magnitude();
    let remaining_open_loops = open_edge_loops(mesh).len();

    RepairReport {
        loops_fixed,
        volume_before,
        volume_after,
        remaining_open_loops,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::TriangleMesh;

    fn cube_with_one_hole() -> TriangleMesh {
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
        // Remove one of the 12 triangles to open a single triangular hole.
        triangles.remove(0);
        TriangleMesh {
            vertices,
            triangles,
        }
    }

    /// TOR-01-Qok6h54: repairing a mesh with one open-edge loop closes it (0 remaining), and
    /// the volume change for a small hole in a unit cube is well under 0.1%.
    #[test]
    fn test_repair_closes_hole_with_small_volume_change() {
        let mut mesh = cube_with_one_hole();
        assert_eq!(
            open_edge_loops(&mesh).len(),
            1,
            "fixture should start with one open loop"
        );

        let report = repair(&mut mesh);

        assert_eq!(report.loops_fixed, 1);
        assert_eq!(report.remaining_open_loops, 0);
        assert!(
            report.volume_change_percent() < 0.1,
            "expected volume change < 0.1%, got {}",
            report.volume_change_percent()
        );
    }

    /// Whichever triangle of the cube is missing, the cap is wound like the surface around it:
    /// the repaired volume is the cube's and every edge is crossed once in each direction.
    #[test]
    fn test_repair_cap_matches_the_surface_winding_for_every_hole() {
        for removed in 0..12 {
            let mut mesh = cube_with_one_hole();
            mesh.triangles.insert(0, [0, 1, 2]); // the full cube again
            let original = mesh.triangles.remove(removed);
            let report = repair(&mut mesh);
            assert_eq!(report.remaining_open_loops, 0, "hole {original:?}");
            // The repaired cube is the unit cube again. (`volume_change_percent` compares with
            // the open mesh's volume, which depends on where the hole sits relative to the
            // origin, so it is not the measure here.)
            assert!(
                (mesh.volume_magnitude() - 1.0).abs() < 1e-9,
                "hole {original:?}: repaired volume {}",
                mesh.volume_magnitude()
            );
            let mut directed = std::collections::HashSet::new();
            for t in &mesh.triangles {
                for k in 0..3 {
                    assert!(
                        directed.insert((t[k], t[(k + 1) % 3])),
                        "hole {original:?}: edge {}->{} used twice in one direction",
                        t[k],
                        t[(k + 1) % 3]
                    );
                }
            }
        }
    }

    /// Two holes sharing one vertex (a non-manifold junction) must not be fan-triangulated as
    /// if they were one ring: repair() must leave them open rather than silently splicing and
    /// closing them into corrupted geometry.
    #[test]
    fn test_repair_does_not_splice_holes_sharing_a_junction_vertex() {
        let vertices = vec![
            [0.0, 0.0, 0.0], // 0
            [1.0, 0.0, 0.0], // 1
            [1.0, 1.0, 0.0], // 2 (shared junction)
            [2.0, 1.0, 0.0], // 3
            [2.0, 2.0, 0.0], // 4
        ];
        let triangles = vec![[0, 1, 2], [2, 3, 4]];
        let mut mesh = TriangleMesh {
            vertices,
            triangles,
        };
        let triangle_count_before = mesh.triangles.len();

        let report = repair(&mut mesh);

        assert_eq!(
            report.loops_fixed, 0,
            "a junction-spanning chain must not be counted as a safely-closed loop"
        );
        assert!(
            report.remaining_open_loops > 0,
            "the junction's edges must still be reported open, not silently closed"
        );
        assert_eq!(
            mesh.triangles.len(),
            triangle_count_before,
            "no fan-triangulated triangles should have been added for an unclosed chain"
        );
    }

    /// When `volume_before` is zero but `volume_after` is not, the percent change must not be
    /// masked as 0% — that would hide a real volume change from the user.
    #[test]
    fn test_volume_change_percent_does_not_mask_change_from_zero_before() {
        let report = RepairReport {
            loops_fixed: 1,
            volume_before: 0.0,
            volume_after: 2.5,
            remaining_open_loops: 0,
        };
        assert!(report.volume_change_percent().is_infinite());
    }

    #[test]
    fn test_volume_change_percent_is_zero_when_both_volumes_are_zero() {
        let report = RepairReport {
            loops_fixed: 0,
            volume_before: 0.0,
            volume_after: 0.0,
            remaining_open_loops: 0,
        };
        assert_eq!(report.volume_change_percent(), 0.0);
    }

    #[test]
    fn test_repair_on_already_closed_mesh_is_a_no_op() {
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let triangles = vec![[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]];
        let mut mesh = TriangleMesh {
            vertices,
            triangles,
        };
        let report = repair(&mut mesh);
        assert_eq!(report.loops_fixed, 0);
        assert_eq!(report.remaining_open_loops, 0);
    }
}
