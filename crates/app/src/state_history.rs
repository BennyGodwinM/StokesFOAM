//! Issue #49 / TOR-06-euXu5ZG: the change-history entries for edits outside Case Setup — the
//! geometry (import, repair, wrap), named patches, the domain, refinement boxes, the material
//! point, the mesh settings, and the core count — each with its field, old value, new value, and
//! timestamp, in the order they were made.
//!
//! Case Setup records its own field edits (`CaseSetupWizard::take_pending_history`, the only
//! entries a suppression can leave out of a replay); a mesh run records its resolution
//! (`mesh_resolution`) and an override its justification. Those are not repeated here. The
//! entries made here have their own kind (`PROJECT_EDIT_KIND`), so the History & Trust replay,
//! which rebuilds Case Setup values, never takes them for Case Setup fields.

use crate::project_state::ProjectState;
use crate::screens::geometry_workspace::{count_of, open_edge_loops_text};
use change_history::ChangeEntry;
use std::collections::BTreeMap;

/// The kind of every entry made here.
pub const PROJECT_EDIT_KIND: &str = "project_edit";

/// What a field reads when it has no value (nothing imported, a patch that does not exist).
const NONE: &str = "—";

/// The suffix of a value that is still the geometry-derived default.
const DERIVED: &str = " (geometry-derived default)";

/// One field's value in a state, as the change history shows it.
type Fields = BTreeMap<String, String>;

fn number(v: f64) -> String {
    format!("{v}")
}

fn point(p: [f32; 3]) -> String {
    format!("({}, {}, {})", p[0], p[1], p[2])
}

/// Every recorded field of `state`, keyed by the name the history shows. Keys are ordered as
/// the user meets them on screen (geometry first) by a numeric prefix the table never shows.
fn fields(state: &ProjectState) -> Vec<(String, String)> {
    let g = &state.geometry;
    let m = &state.mesh;
    let mut out = Vec::new();
    let geometry = match &g.imported_mesh {
        None => NONE.to_string(),
        Some(mesh) => format!(
            "{} · {} · {}",
            g.imported_file_name.as_deref().unwrap_or("geometry"),
            count_of(mesh.triangles.len(), "triangle", "triangles"),
            open_edge_loops_text(g.watertight_loop_count)
        ),
    };
    out.push(("Geometry".to_string(), geometry));
    for patch in &g.patches.patches {
        out.push((
            format!("Patch '{}'", patch.name),
            count_of(patch.face_indices.len(), "face", "faces"),
        ));
    }
    out.push((
        "Domain upstream (chords)".to_string(),
        number(g.domain.upstream_chords),
    ));
    out.push((
        "Domain downstream (chords)".to_string(),
        number(g.domain.downstream_chords),
    ));
    for (i, b) in g.refinement_boxes.iter().enumerate() {
        out.push((
            format!("Refinement box {}", i + 1),
            format!(
                "centre {}, half-extents {}",
                point(b.center),
                point(b.half_extents)
            ),
        ));
    }
    out.push(("Material point".to_string(), point(g.material_point)));

    let s = &m.mesh_settings;
    if let Some(base) = s.base_cell_size {
        let derived = if s.base_cell_size_derived {
            DERIVED
        } else {
            ""
        };
        out.push(("Base cell size".to_string(), format!("{base}{derived}")));
    }
    for levels in &s.surface_levels {
        let derived = if levels.derived { DERIVED } else { "" };
        out.push((
            format!("Surface levels '{}'", levels.patch),
            format!("{}–{}{derived}", levels.min, levels.max),
        ));
    }
    for (i, zone) in s.zones.iter().enumerate() {
        out.push((
            format!("Refinement zone {}", i + 1),
            serde_json::to_string(zone).unwrap_or_default(),
        ));
    }
    for (i, level) in s.geometry_box_levels.iter().enumerate() {
        if let Some(level) = level {
            out.push((format!("Refinement box {} level", i + 1), level.to_string()));
        }
    }
    let l = &s.layers;
    out.push(("Layers".to_string(), l.n_surface_layers.to_string()));
    out.push((
        "Layer expansion ratio".to_string(),
        number(l.expansion_ratio),
    ));
    out.push((
        "Final layer thickness".to_string(),
        number(l.final_layer_thickness),
    ));
    out.push((
        "Minimum layer thickness".to_string(),
        number(l.min_thickness),
    ));
    if let Some(cores) = m.num_cores {
        out.push(("Core count".to_string(), cores.to_string()));
    }
    out
}

/// The entries for going from `before` to `after`: one per field whose value changed, in the
/// order the fields are shown (a field added or removed reads "—" on the side it is missing).
pub fn changes(before: &ProjectState, after: &ProjectState, timestamp: &str) -> Vec<ChangeEntry> {
    let old: Fields = fields(before).into_iter().collect();
    let new_fields = fields(after);
    let new: Fields = new_fields.iter().cloned().collect();
    // Fields in `after`'s order, then any that only `before` had (removed ones).
    let mut order: Vec<String> = new_fields.into_iter().map(|(k, _)| k).collect();
    for (key, _) in fields(before) {
        if !new.contains_key(&key) {
            order.push(key);
        }
    }
    // A geometry-derived default following the geometry is not an edit; an edit is a change to
    // or from a value the user set.
    let user_set = |v: Option<&String>| v.is_some_and(|v| !v.ends_with(DERIVED));
    order
        .into_iter()
        .filter(|key| old.get(key) != new.get(key))
        .filter(|key| user_set(old.get(key)) || user_set(new.get(key)))
        .map(|field| {
            let old_value = old.get(&field).cloned().unwrap_or_else(|| NONE.to_string());
            let new_value = new.get(&field).cloned().unwrap_or_else(|| NONE.to_string());
            ChangeEntry {
                timestamp: timestamp.to_string(),
                kind: PROJECT_EDIT_KIND.to_string(),
                description: format!("{field}: {old_value} → {new_value}"),
                justification: None,
                field: Some(field),
                old_value: Some(old_value),
                new_value: Some(new_value),
                ..ChangeEntry::default()
            }
        })
        .collect()
}

/// Entries waiting to be written, with consecutive edits of one field (a drag, a value typed
/// key by key) merged into one entry: its first old value and its latest new value and time.
/// An edit that ends where it started is dropped.
#[derive(Default)]
pub struct PendingEdits {
    entries: Vec<ChangeEntry>,
}

impl PendingEdits {
    pub fn push(&mut self, entries: Vec<ChangeEntry>) {
        for entry in entries {
            match self.entries.last_mut() {
                Some(last) if last.field == entry.field => {
                    last.new_value = entry.new_value;
                    last.timestamp = entry.timestamp;
                    last.description = format!(
                        "{}: {} → {}",
                        last.field.as_deref().unwrap_or_default(),
                        last.old_value.as_deref().unwrap_or(NONE),
                        last.new_value.as_deref().unwrap_or(NONE)
                    );
                    if last.old_value == last.new_value {
                        self.entries.pop();
                    }
                }
                _ => self.entries.push(entry),
            }
        }
    }

    /// The entries waiting to be written, oldest first.
    pub fn entries(&self) -> &[ChangeEntry] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn take(&mut self) -> Vec<ChangeEntry> {
        std::mem::take(&mut self.entries)
    }

    /// Put back entries a failed write did not save, ahead of any made since.
    pub fn requeue(&mut self, mut entries: Vec<ChangeEntry>) {
        entries.append(&mut self.entries);
        self.entries = entries;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::domain::RefinementBox;

    fn edited(f: impl FnOnce(&mut ProjectState)) -> (ProjectState, ProjectState) {
        let before = ProjectState::default();
        let mut after = before.clone();
        f(&mut after);
        (before, after)
    }

    #[test]
    fn test_issue_49_each_changed_field_is_one_entry_with_old_and_new() {
        let (before, after) = edited(|s| {
            s.geometry.domain.upstream_chords = 5.0;
            s.geometry.material_point = [1.0, 2.0, 3.0];
            s.mesh.num_cores = Some(4);
        });
        let entries = changes(&before, &after, "2026-11-22T10:00:00Z");
        let rows: Vec<(String, String, String)> = entries
            .iter()
            .map(|e| {
                (
                    e.field.clone().unwrap(),
                    e.old_value.clone().unwrap(),
                    e.new_value.clone().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("Domain upstream (chords)".into(), "0".into(), "5".into()),
                (
                    "Material point".into(),
                    "(0, 0, 0)".into(),
                    "(1, 2, 3)".into()
                ),
                ("Core count".into(), "—".into(), "4".into()),
            ]
        );
        assert!(entries.iter().all(|e| e.kind == PROJECT_EDIT_KIND
            && e.timestamp == "2026-11-22T10:00:00Z"
            && !e.is_suppressible()));
    }

    #[test]
    fn test_issue_49_added_and_removed_items_read_dash_on_the_missing_side() {
        let (before, after) = edited(|s| {
            s.geometry.patches.name_patch(&[0, 1], "wing");
            s.geometry.refinement_boxes.push(RefinementBox {
                center: [0.5, 0.5, 0.0],
                half_extents: [0.5, 0.5, 0.1],
            });
        });
        let entries = changes(&before, &after, "t");
        let row = |field: &str| {
            let e = entries
                .iter()
                .find(|e| e.field.as_deref() == Some(field))
                .unwrap_or_else(|| panic!("{field} in {entries:?}"));
            (e.old_value.clone().unwrap(), e.new_value.clone().unwrap())
        };
        assert_eq!(row("Patch 'wing'"), ("—".into(), "2 faces".into()));
        assert_eq!(
            row("Refinement box 1"),
            (
                "—".into(),
                "centre (0.5, 0.5, 0), half-extents (0.5, 0.5, 0.1)".into()
            )
        );
        let back = changes(&after, &before, "t");
        assert!(back
            .iter()
            .any(|e| e.field.as_deref() == Some("Patch 'wing'")
                && e.new_value.as_deref() == Some("—")));
    }

    #[test]
    fn test_issue_49_a_derived_default_following_the_geometry_is_not_an_edit() {
        let (before, after) = edited(|s| {
            s.mesh.mesh_settings.base_cell_size = Some(0.5);
            s.mesh.mesh_settings.base_cell_size_derived = true;
        });
        assert!(changes(&before, &after, "t").is_empty());
        let mut set = after.clone();
        set.mesh.mesh_settings.base_cell_size = Some(0.3);
        set.mesh.mesh_settings.base_cell_size_derived = false;
        let entries = changes(&after, &set, "t");
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].old_value.as_deref(),
            Some("0.5 (geometry-derived default)")
        );
        assert_eq!(entries[0].new_value.as_deref(), Some("0.3"));
    }

    #[test]
    fn test_issue_49_case_setup_and_mesh_runs_are_not_repeated_here() {
        let (before, after) = edited(|s| {
            s.case_setup.solved = true;
            s.case_setup.wizard.inlet_velocity_text = "25".into();
            s.mesh.override_recorded = true;
        });
        assert!(changes(&before, &after, "t").is_empty());
    }

    #[test]
    fn test_issue_49_consecutive_edits_of_one_field_merge_and_a_round_trip_drops() {
        let entry = |field: &str, old: &str, new: &str, t: &str| ChangeEntry {
            timestamp: t.into(),
            kind: PROJECT_EDIT_KIND.into(),
            field: Some(field.into()),
            old_value: Some(old.into()),
            new_value: Some(new.into()),
            ..ChangeEntry::default()
        };
        let mut pending = PendingEdits::default();
        pending.push(vec![entry("Domain upstream (chords)", "2", "2.1", "t1")]);
        pending.push(vec![entry("Domain upstream (chords)", "2.1", "3", "t2")]);
        pending.push(vec![entry(
            "Material point",
            "(0, 0, 0)",
            "(1, 0, 0)",
            "t3",
        )]);
        pending.push(vec![entry("Domain upstream (chords)", "3", "4", "t4")]);
        pending.push(vec![entry("Core count", "2", "3", "t5")]);
        pending.push(vec![entry("Core count", "3", "2", "t6")]);
        let taken = pending.take();
        let rows: Vec<_> = taken
            .iter()
            .map(|e| {
                (
                    e.field.clone().unwrap(),
                    e.old_value.clone().unwrap(),
                    e.new_value.clone().unwrap(),
                    e.timestamp.clone(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                (
                    "Domain upstream (chords)".into(),
                    "2".into(),
                    "3".into(),
                    "t2".into()
                ),
                (
                    "Material point".into(),
                    "(0, 0, 0)".into(),
                    "(1, 0, 0)".into(),
                    "t3".into()
                ),
                (
                    "Domain upstream (chords)".into(),
                    "3".into(),
                    "4".into(),
                    "t4".into()
                ),
            ]
        );
        assert!(pending.is_empty());
    }
}
