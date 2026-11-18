//! TOR-05-z7SkUGs: an axis-aligned cut plane and ray–plane intersection against it. No TOR or
//! wireframe control names plane orientation, so this is the simplest plane that still makes
//! the point-pick well-defined.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutPlane {
    pub axis: Axis,
    pub offset: f64,
}

/// A Z-axis plane through the mesh's own center — a reasonable default with no control panel
/// input required yet.
pub fn default_cut_plane(center: [f64; 3]) -> CutPlane {
    CutPlane {
        axis: Axis::Z,
        offset: center[2],
    }
}

/// `None` when the ray is parallel to the plane, or the intersection is behind the ray's origin.
pub fn ray_plane_intersection(
    origin: [f64; 3],
    direction: [f64; 3],
    plane: CutPlane,
) -> Option<[f64; 3]> {
    let i = plane.axis.index();
    let denom = direction[i];
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = (plane.offset - origin[i]) / denom;
    if t < 0.0 {
        return None;
    }
    Some([
        origin[0] + direction[0] * t,
        origin[1] + direction[1] * t,
        origin[2] + direction[2] * t,
    ])
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// A linear scan, not an accelerated spatial lookup — documented as acceptable for this
/// epic's scale; a real large mesh's lookup performance is a later concern no TOR raises.
pub fn nearest_cell(point: [f64; 3], cell_centers: &[[f64; 3]]) -> Option<usize> {
    cell_centers
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            distance_squared(point, **a)
                .partial_cmp(&distance_squared(point, **b))
                .unwrap()
        })
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-05-z7SkUGs: a ray straight down the Z axis hits a Z-plane at exactly the plane's
    /// offset, at the ray's own X/Y.
    #[test]
    fn test_ray_plane_intersection_on_axis_aligned_plane() {
        let plane = CutPlane {
            axis: Axis::Z,
            offset: 2.0,
        };
        let hit = ray_plane_intersection([1.0, 3.0, -5.0], [0.0, 0.0, 1.0], plane).unwrap();
        assert_eq!(hit, [1.0, 3.0, 2.0]);

        // Parallel to the plane: no intersection.
        assert!(ray_plane_intersection([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], plane).is_none());
        // Behind the ray's origin: no intersection.
        assert!(ray_plane_intersection([0.0, 0.0, 10.0], [0.0, 0.0, 1.0], plane).is_none());
    }

    #[test]
    fn test_nearest_cell_picks_the_closest_center() {
        let centers = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [5.0, 5.0, 0.0]];
        assert_eq!(nearest_cell([9.0, 0.5, 0.0], &centers), Some(1));
        assert_eq!(nearest_cell([0.1, 0.1, 0.0], &centers), Some(0));
    }
}
