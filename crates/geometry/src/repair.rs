//! Repair: closes open-edge loops by fan-triangulating them, and reports the fixed count and
//! the resulting volume change. TOR-01-Qok6h54.

use crate::mesh::TriangleMesh;
use crate::watertight::{open_edge_loops, OpenEdgeLoop};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepairReport {
    pub loops_fixed: usize,
    pub volume_before: f64,
    pub volume_after: f64,
    pub remaining_open_loops: usize,
}

impl RepairReport {
    pub fn volume_change_percent(&self) -> f64 {
        if self.volume_before == 0.0 {
            0.0
        } else {
            ((self.volume_after - self.volume_before) / self.volume_before).abs() * 100.0
        }
    }
}

/// Closes one open-edge loop by fan-triangulating it from its first vertex — valid for a
/// roughly planar or convex hole (the common case for a small injected hole); appends the new
/// triangles to the mesh in place.
pub fn close_loop(mesh: &mut TriangleMesh, loop_: &OpenEdgeLoop) {
    let verts = &loop_.vertices;
    if verts.len() < 3 {
        return;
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
    let volume_before = mesh.signed_volume();
    let loops = open_edge_loops(mesh);
    let loops_fixed = loops.len();

    for loop_ in &loops {
        close_loop(mesh, loop_);
    }

    let volume_after = mesh.signed_volume();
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
