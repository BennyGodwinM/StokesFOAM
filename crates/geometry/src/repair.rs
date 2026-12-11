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
/// The cap is wound to match the surrounding mesh: each cap edge runs opposite to the
/// existing triangle that owns it, so the closed mesh stays consistently oriented and its
/// volume is the enclosed volume rather than the volume with the cap counted backwards.
///
/// A loop that isn't `closed` (the watertight walk stopped at a non-manifold junction instead
/// of tracing a full ring) is not a safe shape to fan-triangulate — fanning a partial chain
/// would connect vertices that don't actually bound one hole. Such loops are left untouched and
/// still count against `remaining_open_loops` after repair.
pub fn close_loop(mesh: &mut TriangleMesh, loop_: &OpenEdgeLoop) {
    if !loop_.closed || loop_.vertices.len() < 3 {
        return;
    }
    let reverse = loop_order_matches_mesh(mesh, loop_);
    close_loop_with_orientation(mesh, loop_, reverse);
}

/// Whether the loop's vertex order runs the same way as the mesh's own triangle winding on
/// the loop's first edge (in which case the cap must walk the loop backwards).
fn loop_order_matches_mesh(mesh: &TriangleMesh, loop_: &OpenEdgeLoop) -> bool {
    let (a, b) = (loop_.vertices[0], loop_.vertices[1]);
    mesh.triangles
        .iter()
        .any(|t| (0..3).any(|i| t[i] == a && t[(i + 1) % 3] == b))
}

fn close_loop_with_orientation(mesh: &mut TriangleMesh, loop_: &OpenEdgeLoop, reverse: bool) {
    if !loop_.closed || loop_.vertices.len() < 3 {
        return;
    }
    let mut verts = loop_.vertices.clone();
    if reverse {
        verts.reverse();
    }
    let anchor = verts[0];
    for i in 1..(verts.len() - 1) {
        mesh.triangles.push([anchor, verts[i], verts[i + 1]]);
    }
}

/// Finds and closes every open-edge loop in the mesh, returning a report of what changed.
/// Re-runs the watertight check afterward so `remaining_open_loops` reflects reality rather
/// than an assumption that fan triangulation always succeeds.
pub fn repair(mesh: &mut TriangleMesh) -> RepairReport {
    let volume_before = mesh.volume_magnitude();
    let loops = open_edge_loops(mesh);
    let loops_fixed = loops.iter().filter(|l| l.closed).count();

    // One pass over the triangles decides every loop's cap winding, rather than one pass per
    // loop: for each closed loop's first edge, record whether the mesh traverses it in the
    // loop's own order.
    let mut first_edges: std::collections::HashMap<(u32, u32), Vec<usize>> =
        std::collections::HashMap::new();
    for (index, loop_) in loops.iter().enumerate() {
        if loop_.closed && loop_.vertices.len() >= 3 {
            let (a, b) = (loop_.vertices[0], loop_.vertices[1]);
            first_edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push(index);
        }
    }
    let mut reverse = vec![false; loops.len()];
    for tri in &mesh.triangles {
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            if let Some(indices) = first_edges.get(&(a.min(b), a.max(b))) {
                for &index in indices {
                    if loops[index].vertices[0] == a && loops[index].vertices[1] == b {
                        reverse[index] = true;
                    }
                }
            }
        }
    }

    for (loop_, reverse) in loops.iter().zip(reverse) {
        close_loop_with_orientation(mesh, loop_, reverse);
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

    /// TOR-01-Qok6h54: repairing a mesh with one open-edge loop closes it (0 remaining) and
    /// the volume afterwards is the true enclosed volume of the cube.
    #[test]
    fn test_repair_closes_hole_and_restores_closed_volume() {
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
            (report.volume_after - 1.0).abs() < 1e-9,
            "closed cube volume should be 1, got {}",
            report.volume_after
        );
    }

    /// Every directed edge of a consistently wound closed mesh appears exactly once.
    fn assert_consistently_wound(mesh: &TriangleMesh) {
        let mut seen = std::collections::HashSet::new();
        for tri in &mesh.triangles {
            for i in 0..3 {
                let edge = (tri[i], tri[(i + 1) % 3]);
                assert!(
                    seen.insert(edge),
                    "directed edge {edge:?} used twice: the cap is wound against its neighbours"
                );
            }
        }
    }

    /// #122: closing a hole winds the cap to match the surrounding mesh, whichever way the
    /// loop was traced and whichever way the mesh itself is wound; otherwise the repaired
    /// volume counts the cap backwards and the reported change is wrong.
    #[test]
    fn test_repair_cap_winding_matches_surrounding_mesh() {
        // Remove each of the 12 faces in turn, with the mesh wound both ways.
        for flip in [false, true] {
            for removed in 0..12 {
                let mut mesh = cube_with_one_hole();
                // Restore the full cube, then remove a different triangle.
                let full: Vec<[u32; 3]> = {
                    let m = cube_with_one_hole();
                    let mut all = m.triangles.clone();
                    all.insert(0, [0, 1, 2]);
                    all
                };
                mesh.triangles = full;
                mesh.triangles.remove(removed);
                if flip {
                    for t in &mut mesh.triangles {
                        t.swap(1, 2);
                    }
                }
                let report = repair(&mut mesh);
                assert_eq!(report.remaining_open_loops, 0);
                assert_consistently_wound(&mesh);
                assert!(
                    (report.volume_after - 1.0).abs() < 1e-9,
                    "flip={flip} removed={removed}: repaired volume {}",
                    report.volume_after
                );
            }
        }
    }

    /// #122: the open mesh's reported volume change must not depend on the coordinate origin.
    /// The same open cube translated far from (and around) the origin must report the same
    /// before/after volumes and percent change as the untranslated one.
    #[test]
    fn test_repair_volume_change_is_independent_of_coordinate_origin() {
        let reference = repair(&mut cube_with_one_hole());
        assert!(
            reference.volume_before < reference.volume_after,
            "an open cube must measure smaller than the closed one"
        );

        for offset in [
            [5.0_f32, 0.0, 0.0],
            [0.0, 0.0, 3.0],
            [-4.0, 7.0, 2.0],
            [1000.0, -250.0, 64.0],
        ] {
            let mut mesh = cube_with_one_hole();
            for v in &mut mesh.vertices {
                for axis in 0..3 {
                    v[axis] += offset[axis];
                }
            }
            let report = repair(&mut mesh);
            assert_eq!(report.loops_fixed, reference.loops_fixed);
            assert!(
                (report.volume_before - reference.volume_before).abs() < 1e-6,
                "volume_before moved with origin {offset:?}: {} vs {}",
                report.volume_before,
                reference.volume_before
            );
            assert!(
                (report.volume_change_percent() - reference.volume_change_percent()).abs() < 1e-4,
                "volume change moved with origin {offset:?}: {} vs {}",
                report.volume_change_percent(),
                reference.volume_change_percent()
            );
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
