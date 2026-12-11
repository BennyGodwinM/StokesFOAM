//! Named patches: a patch is a user-named group of face (triangle) indices.
//! TOR-01-38BVSPM / TOR-01-HVR247g.

use crate::mesh::TriangleMesh;
use parallel::prelude::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Patch {
    pub name: String,
    pub face_indices: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PatchSet {
    pub patches: Vec<Patch>,
}

impl PatchSet {
    /// Names the given selection (a clicked face, or a box-selected region) as a new patch.
    pub fn name_patch(&mut self, selected: &[u32], name: &str) -> &Patch {
        self.patches.push(Patch {
            name: name.to_string(),
            face_indices: selected.to_vec(),
        });
        self.patches.last().unwrap()
    }
}

/// Faces whose centroid, projected orthographically onto the (`u_axis`, `v_axis`) plane, lies
/// inside the rectangle `[min, max]` (model coordinates, inclusive). TOR-01-HVR247g.
pub fn faces_in_box(
    mesh: &TriangleMesh,
    u_axis: usize,
    v_axis: usize,
    min: [f32; 2],
    max: [f32; 2],
) -> Vec<u32> {
    let inside = |(i, tri): (usize, &[u32; 3])| {
        let c = mesh.triangle_centroid(tri);
        let (u, v) = (c[u_axis], c[v_axis]);
        (u >= min[0] && u <= max[0] && v >= min[1] && v <= max[1]).then_some(i as u32)
    };
    if parallel::worth_parallel(mesh.triangles.len()) {
        // An indexed parallel iterator collects in index order, so the faces come back in the
        // same ascending order as the serial scan.
        parallel::install(|| {
            mesh.triangles
                .par_iter()
                .enumerate()
                .filter_map(inside)
                .collect()
        })
    } else {
        mesh.triangles
            .iter()
            .enumerate()
            .filter_map(inside)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-HVR247g: a box drawn around one of two spatially separate clusters selects
    /// exactly that cluster's faces, regardless of how their indices are interleaved.
    #[test]
    fn test_box_select_picks_faces_by_position() {
        let mut mesh = TriangleMesh::default();
        for i in 0..10u32 {
            // Even faces near x=0, odd faces near x=100 — index order says nothing about place.
            let x = if i % 2 == 0 { 0.0 } else { 100.0 };
            let y = i as f32;
            let base = mesh.vertices.len() as u32;
            mesh.vertices.push([x, y, 0.0]);
            mesh.vertices.push([x + 1.0, y, 0.0]);
            mesh.vertices.push([x, y + 0.5, 0.0]);
            mesh.triangles.push([base, base + 1, base + 2]);
        }

        let selected = faces_in_box(&mesh, 0, 1, [-1.0, -1.0], [5.0, 20.0]);

        assert_eq!(selected, vec![0, 2, 4, 6, 8]);
    }

    /// TOR-01-38BVSPM: naming a single selected face produces a patch with exactly that one
    /// face.
    #[test]
    fn test_name_single_selection_as_patch() {
        let mut patches = PatchSet::default();
        patches.name_patch(&[42], "inlet");
        assert_eq!(patches.patches.len(), 1);
        assert_eq!(patches.patches[0].name, "inlet");
        assert_eq!(patches.patches[0].face_indices, vec![42]);
    }

    /// TOR-01-HVR247g: a box-selected set of faces names one patch with exactly that count.
    #[test]
    fn test_name_range_selection_as_one_patch() {
        let mut patches = PatchSet::default();
        let box_selected: Vec<u32> = (100..150).collect(); // 50 faces
        patches.name_patch(&box_selected, "wing");
        assert_eq!(patches.patches.len(), 1);
        assert_eq!(patches.patches[0].face_indices.len(), 50);
    }

    /// The parallel box select returns the same faces, in the same ascending order, as a plain
    /// serial filter over a mesh large enough to be scanned in parallel.
    #[test]
    fn test_box_select_on_a_large_mesh_matches_a_serial_filter() {
        let mesh = crate::fixtures::uv_sphere(200, 400);
        assert!(mesh.triangles.len() > parallel::MIN_PARALLEL_ELEMENTS);
        for (min, max) in [
            ([-0.5, -0.5], [0.5, 0.5]),
            ([0.0, -2.0], [2.0, 2.0]),
            ([5.0, 5.0], [6.0, 6.0]),
        ] {
            let expected: Vec<u32> = mesh
                .triangles
                .iter()
                .enumerate()
                .filter(|(_, tri)| {
                    let c = mesh.triangle_centroid(tri);
                    c[0] >= min[0] && c[0] <= max[0] && c[1] >= min[1] && c[1] <= max[1]
                })
                .map(|(i, _)| i as u32)
                .collect();
            assert_eq!(faces_in_box(&mesh, 0, 1, min, max), expected);
        }
    }
}
