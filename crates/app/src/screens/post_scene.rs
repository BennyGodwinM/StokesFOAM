//! The one seam between the `post-processing` crate's case data and the 3D viewer, for
//! Post-Processing (S-05): the boundary surface with every result field per triangle (so the
//! viewer's colour map, range, log scale, bands and legend work on real results), and the
//! volume mesh (so its slice and 2D side view can cut through the cells).
//!
//! Only this file knows how `PolyMesh` and the polyMesh readers lay their data out, so a change
//! there (the CSR face layout, streamed readers) changes this file and nothing else. Both
//! functions run on the S-05 loader thread, never on the UI thread, and both check every index
//! they follow: a mesh file read while the solver is still writing it gives a named `Err` or a
//! scene without the bad faces, never a panic or an out-of-range read.

use crate::viewer::{scene::MeshInput, Field, VolumeMesh};
use post_processing::field_reader::ResultFields;
use post_processing::poly_mesh::PolyMesh;
use std::path::Path;

/// What the S-05 viewer shows: the case's boundary surface (each polygonal boundary face fanned
/// into triangles, `triangle_cell` its owner cell, `triangle_face` the face) and one viewer
/// field per readable result field, in `names` order.
#[derive(Clone, Debug, Default)]
pub struct PostScene {
    pub surface: MeshInput,
    pub fields: Vec<Field>,
    /// The raw field name of each entry of `fields` (`"U"` for the field shown as `|U|`).
    pub field_names: Vec<String>,
}

/// Builds the viewer scene for the loaded case: the boundary surface and, for each of `names`
/// the case has, its per-cell values (a vector field by magnitude) and each triangle's owner
/// cell value. `None` when the mesh has no boundary face the scene can draw.
pub fn viewer_scene(mesh: &PolyMesh, fields: &ResultFields, names: &[&str]) -> Option<PostScene> {
    let cells = mesh.cell_centers.len();
    let points = mesh.points.len();
    let mut surface = MeshInput {
        positions: mesh
            .points
            .iter()
            .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
            .collect(),
        ..Default::default()
    };
    for (f, face) in mesh.boundary_faces.iter().enumerate() {
        let usable = face.owner_cell < cells
            && face.vertices.len() >= 3
            && face.vertices.iter().all(|&v| v < points);
        if !usable {
            continue;
        }
        for k in 1..face.vertices.len() - 1 {
            surface.triangles.push([
                face.vertices[0] as u32,
                face.vertices[k] as u32,
                face.vertices[k + 1] as u32,
            ]);
            surface.triangle_cell.push(face.owner_cell as u32);
            surface.triangle_face.push(f as u32);
        }
    }
    if surface.triangles.is_empty() {
        return None;
    }
    let mut scene = PostScene {
        surface,
        ..Default::default()
    };
    for &name in names {
        let (shown, cell_values) = if let Some(v) = fields.scalar_values(name, cells) {
            (name.to_string(), v)
        } else if let Some(v) = fields.vector_values(name, cells) {
            (
                format!("|{name}|"),
                post_processing::field_stats::magnitudes(&v),
            )
        } else {
            continue;
        };
        let cell_values: Vec<f32> = cell_values.iter().map(|&v| v as f32).collect();
        let values = scene
            .surface
            .triangle_cell
            .iter()
            .map(|&c| cell_values[c as usize])
            .collect();
        let unit = fields.unit(name);
        let unit = if unit == post_processing::field_reader::UNITS_UNKNOWN {
            String::new()
        } else {
            unit.to_string()
        };
        scene.fields.push(Field {
            name: shown,
            unit,
            values,
            cell_values,
        });
        scene.field_names.push(name.to_string());
    }
    Some(scene)
}

/// Reads the case's volume mesh (`constant/polyMesh` points, faces, owner, neighbour) for the
/// viewer's slice, through the crate's format-aware readers. A file that is still being
/// written, or a mesh that does not match the one already loaded (`cells` cells and `points`
/// points), is an `Err` naming the problem; S-05 then shows the surface without slices.
pub fn read_volume_mesh(
    case_dir: &Path,
    cells: usize,
    points: usize,
) -> Result<VolumeMesh, String> {
    use post_processing::foam_files::{read_faces, read_labels, read_points};
    let dir = case_dir.join("constant").join("polyMesh");
    let problem = |e: post_processing::foam_files::FileError| e.problem();
    let volume = VolumeMesh {
        points: read_points(&dir.join("points")).map_err(problem)?,
        faces: read_faces(&dir.join("faces")).map_err(problem)?,
        owner: read_labels(&dir.join("owner")).map_err(problem)?,
        neighbour: read_labels(&dir.join("neighbour")).map_err(problem)?,
    };
    let cell_count = volume
        .owner
        .iter()
        .chain(&volume.neighbour)
        .max()
        .map_or(0, |m| m + 1);
    let consistent = volume.points.len() == points
        && cell_count == cells
        && volume.owner.len() == volume.faces.len()
        && volume.neighbour.len() <= volume.faces.len()
        && volume
            .faces
            .iter()
            .all(|f| f.len() >= 3 && f.iter().all(|&p| p < points));
    if consistent {
        Ok(volume)
    } else {
        Err("the polyMesh files changed after the results were loaded, or do not agree".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use post_processing::field_reader::{FieldData, FieldValue};
    use post_processing::poly_mesh::BoundaryFace;

    /// One unit cube cell: six quad boundary faces owned by cell 0, plus a face naming a
    /// point that does not exist (as a half-written file could), which is left out.
    fn one_cell() -> PolyMesh {
        let points = vec![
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
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [0, 4, 7, 3],
            [1, 2, 6, 5],
        ];
        let mut boundary_faces: Vec<BoundaryFace> = quads
            .iter()
            .map(|q| BoundaryFace {
                vertices: q.to_vec(),
                owner_cell: 0,
            })
            .collect();
        boundary_faces.push(BoundaryFace {
            vertices: vec![0, 1, 99],
            owner_cell: 0,
        });
        PolyMesh {
            points,
            boundary_faces,
            cell_centers: vec![[0.5, 0.5, 0.5]],
            ..Default::default()
        }
    }

    #[test]
    fn the_scene_carries_each_field_per_triangle_and_per_cell() {
        let mut fields = ResultFields::default();
        fields.fields.insert(
            "p".into(),
            FieldData::NonUniform(vec![FieldValue::Scalar(7.0)]),
        );
        fields.fields.insert(
            "U".into(),
            FieldData::Uniform(FieldValue::Vector([3.0, 4.0, 0.0])),
        );
        fields.units.insert("p".into(), "m^2/s^2".into());
        fields.units.insert(
            "U".into(),
            post_processing::field_reader::UNITS_UNKNOWN.into(),
        );
        let scene = viewer_scene(&one_cell(), &fields, &["p", "U", "k"]).unwrap();
        assert_eq!(
            scene.surface.triangles.len(),
            12,
            "six quads, the bad face left out"
        );
        assert_eq!(scene.surface.triangle_cell, vec![0; 12]);
        assert_eq!(scene.field_names, ["p", "U"]);
        assert_eq!(scene.fields[0].name, "p");
        assert_eq!(scene.fields[0].unit, "m^2/s^2");
        assert_eq!(scene.fields[0].values, vec![7.0; 12]);
        assert_eq!(scene.fields[0].cell_values, vec![7.0]);
        assert_eq!(scene.fields[1].name, "|U|");
        assert_eq!(
            scene.fields[1].unit, "",
            "an unknown unit is not shown as one"
        );
        assert_eq!(scene.fields[1].values, vec![5.0; 12]);
    }

    #[test]
    fn a_field_shorter_than_the_mesh_is_left_out() {
        let mut mesh = one_cell();
        mesh.cell_centers.push([2.0, 0.0, 0.0]);
        let mut fields = ResultFields::default();
        fields.fields.insert(
            "p".into(),
            FieldData::NonUniform(vec![FieldValue::Scalar(1.0)]),
        );
        let scene = viewer_scene(&mesh, &fields, &["p"]).unwrap();
        assert!(scene.fields.is_empty());
        assert!(viewer_scene(&PolyMesh::default(), &fields, &["p"]).is_none());
    }
}
