//! Derived quantities Post-Processing can display on top of the raw `U`/`p` fields:
//! total pressure, vorticity, Q-criterion, wall shear stress, and y+. TOR-05-qfryvEN.
//!
//! **Gradient approximation (Key Decision):** vorticity and Q-criterion need the velocity
//! gradient tensor. Rather than a flux-based Green-Gauss reconstruction (which needs a face
//! value at every face, including boundary faces with no stored boundary-condition type here),
//! each gradient component is a directional divided difference along the dominant axis of each
//! `cell_neighbours` link: a central difference when both a "+axis" and "-axis" neighbour exist,
//! a one-sided difference when only one does, and zero when neither does. A one-sided divided
//! difference of a truly affine (linear) field is exact regardless of step size — unlike a
//! flux-balance reconstruction, it needs no boundary face value at all — so this is exact for
//! the locally-affine reference fields this epic's TOR is verified against, and a reasonable
//! approximation for the smoothly-varying fields real post-processing displays, on the
//! structured/near-structured hex meshes this MVP's `snappyHexMesh` produces.

use crate::poly_mesh::{PolyMesh, WallFace};
use crate::PostProcessingError;

/// TOR-05-qfryvEN: total (kinematic) pressure — static kinematic pressure plus dynamic head.
pub fn total_pressure(p: f64, u: [f64; 3]) -> f64 {
    p + 0.5 * (u[0] * u[0] + u[1] * u[1] + u[2] * u[2])
}

/// The divided-difference gradient of one scalar field at `cell`, using only `cell_neighbours`
/// connectivity (no face values) — see this module's Key Decision.
pub fn scalar_gradient(
    cell: usize,
    cell_centers: &[[f64; 3]],
    cell_neighbours: &[Vec<usize>],
    values: &[f64],
) -> [f64; 3] {
    // Defensive against a malformed mesh on disk (an out-of-range index in `owner`/`neighbour`,
    // or a cell with no recorded center/value): never panic, just contribute nothing.
    let Some(center) = cell_centers.get(cell).copied() else {
        return [0.0; 3];
    };
    let Some(&value) = values.get(cell) else {
        return [0.0; 3];
    };
    let neighbours = cell_neighbours.get(cell).map(Vec::as_slice).unwrap_or(&[]);
    let mut grad = [0.0_f64; 3];
    for axis in 0..3 {
        let mut pos: Option<(f64, f64)> = None;
        let mut neg: Option<(f64, f64)> = None;
        for &n in neighbours {
            let (Some(&neighbour_center), Some(&neighbour_value)) =
                (cell_centers.get(n), values.get(n))
            else {
                continue;
            };
            let d = [
                neighbour_center[0] - center[0],
                neighbour_center[1] - center[1],
                neighbour_center[2] - center[2],
            ];
            let Some(dominant) = (0..3).max_by(|&a, &b| d[a].abs().total_cmp(&d[b].abs())) else {
                continue;
            };
            if dominant != axis {
                continue;
            }
            if d[axis] > 0.0 {
                pos = Some((d[axis], neighbour_value));
            } else if d[axis] < 0.0 {
                neg = Some((d[axis], neighbour_value));
            }
        }
        grad[axis] = match (pos, neg) {
            (Some((dp, vp)), Some((dn, vn))) => (vp - vn) / (dp - dn),
            (Some((dp, vp)), None) => (vp - value) / dp,
            (None, Some((dn, vn))) => (vn - value) / dn,
            (None, None) => 0.0,
        };
    }
    grad
}

/// TOR-05-z7SkUGs: a scalar field's value at an arbitrary `point`, reconstructed linearly from
/// `cell` (the caller passes the cell whose centre is nearest the point — on the hex meshes
/// this MVP produces, the cell containing it): `phi(x) = phi_c + grad(phi)_c . (x - x_c)`,
/// with this module's divided-difference gradient. Exact for an affine field, and the standard
/// second-order cell-centred reconstruction otherwise. `None` if `cell` is out of range.
pub fn reconstruct_scalar_at(
    point: [f64; 3],
    cell: usize,
    poly_mesh: &PolyMesh,
    values: &[f64],
) -> Option<f64> {
    let centre = *poly_mesh.cell_centers.get(cell)?;
    let value = *values.get(cell)?;
    let grad = scalar_gradient(
        cell,
        &poly_mesh.cell_centers,
        &poly_mesh.cell_neighbours,
        values,
    );
    Some(
        value
            + grad[0] * (point[0] - centre[0])
            + grad[1] * (point[1] - centre[1])
            + grad[2] * (point[2] - centre[2]),
    )
}

/// `reconstruct_scalar_at`, component by component, for a vector field.
pub fn reconstruct_vector_at(
    point: [f64; 3],
    cell: usize,
    poly_mesh: &PolyMesh,
    values: &[[f64; 3]],
) -> Option<[f64; 3]> {
    let mut out = [0.0; 3];
    for (i, slot) in out.iter_mut().enumerate() {
        let component: Vec<f64> = values.iter().map(|v| v[i]).collect();
        *slot = reconstruct_scalar_at(point, cell, poly_mesh, &component)?;
    }
    Some(out)
}

/// The velocity-gradient (Jacobian) tensor at `cell`: `jacobian[i][j]` is `d(U_i)/d(x_j)`.
pub fn velocity_jacobian(
    cell: usize,
    poly_mesh: &PolyMesh,
    velocities: &[[f64; 3]],
) -> [[f64; 3]; 3] {
    let mut jacobian = [[0.0_f64; 3]; 3];
    for (i, component) in jacobian.iter_mut().enumerate() {
        let scalar: Vec<f64> = velocities.iter().map(|u| u[i]).collect();
        *component = scalar_gradient(
            cell,
            &poly_mesh.cell_centers,
            &poly_mesh.cell_neighbours,
            &scalar,
        );
    }
    jacobian
}

/// `curl(U) = (dw/dy - dv/dz, du/dz - dw/dx, dv/dx - du/dy)`, as a magnitude.
pub fn vorticity_magnitude(jacobian: [[f64; 3]; 3]) -> f64 {
    let wx = jacobian[2][1] - jacobian[1][2];
    let wy = jacobian[0][2] - jacobian[2][0];
    let wz = jacobian[1][0] - jacobian[0][1];
    (wx * wx + wy * wy + wz * wz).sqrt()
}

/// `Q = 1/2 (||Omega||^2 - ||S||^2)`, the velocity-gradient tensor split into its symmetric
/// (strain-rate `S`) and antisymmetric (rotation-rate `Omega`) parts, Frobenius norm squared.
pub fn q_criterion(jacobian: [[f64; 3]; 3]) -> f64 {
    let mut s_norm_sq = 0.0;
    let mut omega_norm_sq = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            let s = 0.5 * (jacobian[i][j] + jacobian[j][i]);
            let omega = 0.5 * (jacobian[i][j] - jacobian[j][i]);
            s_norm_sq += s * s;
            omega_norm_sq += omega * omega;
        }
    }
    0.5 * (omega_norm_sq - s_norm_sq)
}

/// Parses an `nu [dims] <value>;` entry — the kinematic viscosity wall shear stress and y+
/// need, from either `constant/transportProperties` (OpenFOAM v2406) or
/// `constant/physicalProperties` (OpenFOAM 11 — see `read_case_kinematic_viscosity`). `[dims]`
/// is optional (plain `nu <value>;` also parses). A non-positive value is rejected — `nu` is
/// always a positive physical quantity, and a silent fallback could otherwise mask a malformed
/// file as a measured zero (`CLAUDE.md`: "No Silent Fallbacks").
pub fn parse_kinematic_viscosity(text: &str) -> Result<f64, PostProcessingError> {
    let cleaned = crate::poly_mesh::strip_comments(text);
    for line in cleaned.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("nu") else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) && !rest.starts_with('[') {
            continue; // e.g. a different key merely starting with "nu" (none exist here, but be safe)
        }
        let rest = rest.trim_end_matches(';').trim();
        let value_text = match rest.rfind(']') {
            Some(idx) => rest[idx + 1..].trim(),
            None => rest,
        };
        let value = value_text
            .parse::<f64>()
            .map_err(|_| PostProcessingError::Incomplete)?;
        return if value > 0.0 {
            Ok(value)
        } else {
            Err(PostProcessingError::Incomplete)
        };
    }
    Err(PostProcessingError::Incomplete)
}

/// TOR-05-qfryvEN: tries `constant/transportProperties` (OpenFOAM v2406) first, then
/// `constant/physicalProperties` (OpenFOAM 11) — `CLAUDE.md` names both versions as targets,
/// and they keep `nu` in different files. `None` (never a silent default) when neither file
/// exists or parses to a positive value.
pub fn read_case_kinematic_viscosity(case_dir: &std::path::Path) -> Option<f64> {
    for file in [
        "constant/transportProperties",
        "constant/physicalProperties",
    ] {
        if let Ok(text) = std::fs::read_to_string(case_dir.join(file)) {
            if let Ok(value) = parse_kinematic_viscosity(&text) {
                return Some(value);
            }
        }
    }
    None
}

/// TOR-05-qfryvEN's wall shear stress (kinematic, `tau_w`) and y+ at one wall face: a no-slip
/// wall is assumed, so the tangential velocity is taken to vary linearly from zero at the face
/// to the owner cell's center value — this epic's documented simplification, exact when the
/// true near-wall profile is itself locally affine (as the reference fixture's analytic field
/// is), and a first-order approximation otherwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallShearSample {
    pub tau_w: f64,
    pub y_plus: f64,
}

pub fn wall_shear_and_y_plus(u_cell: [f64; 3], wall_face: &WallFace, nu: f64) -> WallShearSample {
    let n = wall_face.normal;
    let un = u_cell[0] * n[0] + u_cell[1] * n[1] + u_cell[2] * n[2];
    let tangential = [
        u_cell[0] - un * n[0],
        u_cell[1] - un * n[1],
        u_cell[2] - un * n[2],
    ];
    let mag = (tangential[0] * tangential[0]
        + tangential[1] * tangential[1]
        + tangential[2] * tangential[2])
        .sqrt();
    let distance = wall_face.distance.max(f64::EPSILON);
    let tau_w = nu * mag / distance;
    let u_tau = tau_w.max(0.0).sqrt();
    let y_plus = wall_face.distance * u_tau / nu;
    WallShearSample { tau_w, y_plus }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_total_pressure_adds_dynamic_head_to_kinematic_static_pressure() {
        assert!((total_pressure(10.0, [2.0, 0.0, 0.0]) - 12.0).abs() < 1e-12);
    }

    /// A 5x2 grid of unit cells (10 cells total — this epic's reference fixture topology),
    /// linear field `U = (-k*y, k*x, 0)` — a uniform rigid-body rotation. The divided-difference
    /// gradient should reconstruct `dv/dx = k` and `du/dy = -k` exactly in every cell, including
    /// the grid's edge cells (TOR-05-qfryvEN's "every cell ... within 0.1 percent").
    fn rotation_grid_fixture(k: f64) -> (PolyMesh, Vec<[f64; 3]>) {
        let mut cell_centers = Vec::new();
        for j in 0..2 {
            for i in 0..5 {
                cell_centers.push([i as f64 + 0.5, j as f64 + 0.5, 0.5]);
            }
        }
        let mut cell_neighbours = vec![Vec::new(); cell_centers.len()];
        let index = |i: usize, j: usize| j * 5 + i;
        for j in 0..2 {
            for i in 0..5 {
                let me = index(i, j);
                if i + 1 < 5 {
                    let other = index(i + 1, j);
                    cell_neighbours[me].push(other);
                    cell_neighbours[other].push(me);
                }
                if j + 1 < 2 {
                    let other = index(i, j + 1);
                    cell_neighbours[me].push(other);
                    cell_neighbours[other].push(me);
                }
            }
        }
        let poly_mesh = PolyMesh {
            cell_centers: cell_centers.clone(),
            cell_neighbours,
            wall_faces: Default::default(),
            ..Default::default()
        };
        let velocities: Vec<[f64; 3]> = cell_centers
            .iter()
            .map(|c| [-k * c[1], k * c[0], 0.0])
            .collect();
        (poly_mesh, velocities)
    }

    #[test]
    fn test_vorticity_magnitude_matches_analytic_value_in_every_cell_of_rotation_fixture() {
        let k = 2.0;
        let (poly_mesh, velocities) = rotation_grid_fixture(k);
        let expected = 2.0 * k; // curl of rigid rotation (0,0,2k).
        for cell in 0..poly_mesh.cell_centers.len() {
            let jacobian = velocity_jacobian(cell, &poly_mesh, &velocities);
            let got = vorticity_magnitude(jacobian);
            assert!(
                (got - expected).abs() / expected < 0.001,
                "cell {cell}: got {got}, expected {expected}"
            );
        }
    }

    #[test]
    fn test_q_criterion_matches_analytic_value_in_every_cell_of_rotation_fixture() {
        let k = 2.0;
        let (poly_mesh, velocities) = rotation_grid_fixture(k);
        let expected = k * k; // pure rotation: Q = k^2 (zero strain).
        for cell in 0..poly_mesh.cell_centers.len() {
            let jacobian = velocity_jacobian(cell, &poly_mesh, &velocities);
            let got = q_criterion(jacobian);
            assert!(
                (got - expected).abs() / expected < 0.001,
                "cell {cell}: got {got}, expected {expected}"
            );
        }
    }

    #[test]
    fn test_parse_kinematic_viscosity_reads_value_after_dimension_brackets() {
        let text = "FoamFile\n{\n    object transportProperties;\n}\nnu              [0 2 -1 0 0 0 0] 0.01;\n";
        assert_eq!(parse_kinematic_viscosity(text), Ok(0.01));
    }

    #[test]
    fn test_parse_kinematic_viscosity_reads_bare_value_with_no_dimensions() {
        let text = "nu 0.01;\n";
        assert_eq!(parse_kinematic_viscosity(text), Ok(0.01));
    }

    /// `nu` is always positive — a zero or negative value (a malformed file, not a measured
    /// quantity) is rejected rather than silently accepted.
    #[test]
    fn test_parse_kinematic_viscosity_rejects_non_positive_values() {
        assert_eq!(
            parse_kinematic_viscosity("nu 0;\n"),
            Err(PostProcessingError::Incomplete)
        );
        assert_eq!(
            parse_kinematic_viscosity("nu -0.01;\n"),
            Err(PostProcessingError::Incomplete)
        );
    }

    fn unique_case_dir(label: &str) -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-derived-fields-nu-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// TOR-05-qfryvEN: OpenFOAM 11 cases keep `nu` in `constant/physicalProperties`, not
    /// `constant/transportProperties` — the fallback finds it there.
    #[test]
    fn test_read_case_kinematic_viscosity_falls_back_to_physical_properties() {
        let case_dir = unique_case_dir("physical-properties");
        std::fs::create_dir_all(case_dir.join("constant")).unwrap();
        std::fs::write(
            case_dir.join("constant/physicalProperties"),
            "viscosityModel constant;\nnu [0 2 -1 0 0 0 0] 0.02;\n",
        )
        .unwrap();

        assert_eq!(read_case_kinematic_viscosity(&case_dir), Some(0.02));

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    #[test]
    fn test_read_case_kinematic_viscosity_is_none_when_neither_file_exists() {
        let case_dir = unique_case_dir("missing");
        assert_eq!(read_case_kinematic_viscosity(&case_dir), None);
    }

    /// TOR-05-qfryvEN: a linear-to-zero-at-the-wall tangential profile — `U = (-k*y, k*x, 0)`
    /// again, with the wall at y=0 (u=0 there automatically) — makes the simplified wall model
    /// exact: analytic `tau_w = nu*k`, analytic `y_plus = distance * sqrt(nu*k) / nu`.
    #[test]
    fn test_wall_shear_and_y_plus_match_analytic_linear_profile_within_tolerance() {
        let k = 2.0;
        let nu = 0.01;
        let distance = 0.5;
        let u_cell = [-k * distance, k * 1.5, 0.0]; // cell center at (1.5, 0.5, 0.5)
        let wall_face = WallFace {
            owner_cell: 0,
            normal: [0.0, -1.0, 0.0], // outward from the domain, pointing to -y
            distance,
        };
        let sample = wall_shear_and_y_plus(u_cell, &wall_face, nu);

        let expected_tau_w = nu * k;
        assert!((sample.tau_w - expected_tau_w).abs() / expected_tau_w < 0.001);

        let expected_y_plus = distance * (nu * k).sqrt() / nu;
        assert!((sample.y_plus - expected_y_plus).abs() / expected_y_plus < 0.001);
    }
}
