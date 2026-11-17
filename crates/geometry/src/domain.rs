//! Domain box (sized in chord multiples) and refinement box (sized from a mesh's bounding box).
//! TOR-01-Mni3Uff / TOR-01-uyJdbzz.

use crate::mesh::{BoundingBox, TriangleMesh};

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DomainBox {
    pub upstream_chords: f64,
    pub downstream_chords: f64,
}

impl DomainBox {
    /// Absolute (upstream, downstream) lengths for a given chord length. "Chord" is the
    /// mesh's bounding-box X-extent — see this epic's Context in the implementation plan for
    /// why a raw STL has no other chord definition available.
    pub fn dimensions(&self, chord: f64) -> (f64, f64) {
        (self.upstream_chords * chord, self.downstream_chords * chord)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RefinementBox {
    pub center: [f32; 3],
    pub half_extents: [f32; 3],
}

impl RefinementBox {
    /// A refinement box sized directly from the mesh's own bounding box.
    pub fn around_mesh(mesh: &TriangleMesh) -> Self {
        let bbox: BoundingBox = mesh.bounding_box();
        Self {
            center: bbox.center(),
            half_extents: bbox.half_extents(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::TriangleMesh;

    /// TOR-01-Mni3Uff: 10 chords upstream and 20 chords downstream against a known chord
    /// length produce dimensions within 0.01% of the expected values.
    #[test]
    fn test_domain_dimensions_match_chord_multiples() {
        let domain = DomainBox {
            upstream_chords: 10.0,
            downstream_chords: 20.0,
        };
        let chord = 2.5_f64; // e.g. a 2.5 m bounding-box X-extent
        let (upstream, downstream) = domain.dimensions(chord);

        let expected_upstream = 25.0;
        let expected_downstream = 50.0;
        assert!((upstream - expected_upstream).abs() / expected_upstream < 0.0001);
        assert!((downstream - expected_downstream).abs() / expected_downstream < 0.0001);
    }

    /// TOR-01-uyJdbzz: "Add Refinement Box" produces exactly one box whose extents match the
    /// mesh's bounding box within 1%.
    #[test]
    fn test_refinement_box_matches_mesh_bounding_box() {
        let mesh = TriangleMesh {
            vertices: vec![
                [0.0, 0.0, 0.0],
                [4.0, 0.0, 0.0],
                [0.0, 2.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            triangles: vec![[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]],
        };
        let refinement = RefinementBox::around_mesh(&mesh);

        let expected_half_extents = [2.0f32, 1.0, 0.5];
        for axis in 0..3 {
            let diff = (refinement.half_extents[axis] - expected_half_extents[axis]).abs();
            let tolerance = expected_half_extents[axis] * 0.01;
            assert!(
                diff <= tolerance,
                "axis {axis}: half_extent {} not within 1% of expected {}",
                refinement.half_extents[axis],
                expected_half_extents[axis]
            );
        }
    }
}
