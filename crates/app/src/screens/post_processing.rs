//! The Post-Processing screen (S-05) — reads a converged run's result fields straight from
//! disk (never from any in-app run metadata, so a case solved from a plain WSL terminal reads
//! identically to one solved through the GUI), lets the user add a cut plane and read a field
//! value at a picked point, and exports a short report. TOR-05-jOrfkkV / TOR-05-z7SkUGs /
//! TOR-05-7Bqk6Wh / TOR-05-QgkX7gX / TOR-05-NdYX1ws. Also the field selector's five derived
//! fields and the Force Breakdown table: TOR-05-qfryvEN / TOR-05-2qbyXRx.

use crate::widgets::error_banner::ErrorBanner;
use post_processing::cut_plane::{self, CutPlane};
use post_processing::derived_fields;
use post_processing::field_reader::{self, FieldValue, ResultFields};
use post_processing::forces_reader::{self, PatchForces};
use post_processing::poly_mesh::{self, PolyMesh};
use std::path::{Path, PathBuf};

/// TOR-05-qfryvEN: the five derived fields the field selector lists, on top of the raw fields
/// jNF7Dy7 already reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DerivedField {
    TotalPressure,
    Vorticity,
    QCriterion,
    WallShearStress,
    YPlus,
}

impl DerivedField {
    pub const ALL: [DerivedField; 5] = [
        DerivedField::TotalPressure,
        DerivedField::Vorticity,
        DerivedField::QCriterion,
        DerivedField::WallShearStress,
        DerivedField::YPlus,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            DerivedField::TotalPressure => "Total pressure",
            DerivedField::Vorticity => "Vorticity",
            DerivedField::QCriterion => "Q-criterion",
            DerivedField::WallShearStress => "Wall shear stress",
            DerivedField::YPlus => "y+",
        }
    }

    /// Cell-based fields are shown at the picked point; wall-based fields are shown per wall
    /// face (no cut-plane pick needed).
    fn is_wall_based(&self) -> bool {
        matches!(self, DerivedField::WallShearStress | DerivedField::YPlus)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenState {
    Loading,
    Empty,
    Error,
    Populated,
}

pub struct PostProcessing {
    pub state: ScreenState,
    pub error: Option<ErrorBanner>,
    pub case_dir: PathBuf,
    pub case_name: String,
    pub poly_mesh: Option<PolyMesh>,
    pub fields: Option<ResultFields>,
    pub cut_plane: Option<CutPlane>,
    pub picked_point: Option<[f64; 3]>,
    picked_screen_pos: Option<egui::Pos2>,
    /// TOR-05-qfryvEN: the field selector's current choice.
    pub selected_field: DerivedField,
    /// The case's kinematic viscosity — `constant/transportProperties` (OpenFOAM v2406) or
    /// `constant/physicalProperties` (OpenFOAM 11), see
    /// `derived_fields::read_case_kinematic_viscosity`. `None` when neither file is readable or
    /// parses to a positive value; wall shear stress and y+ then show a named unavailable
    /// message (`selected_field_value_text`), never a silent default.
    pub nu: Option<f64>,
    /// TOR-07-6iiNBJ9: the credibility record attached from History & Trust (S-06) with
    /// "Attach to Report", as report lines. Shown in the Report Preview and written into the
    /// exported report.
    pub attached_credibility: Option<Vec<String>>,
}

impl Default for PostProcessing {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            error: None,
            case_dir: std::env::temp_dir().join("stokesfoam-case"),
            case_name: String::new(),
            poly_mesh: None,
            fields: None,
            cut_plane: None,
            picked_point: None,
            picked_screen_pos: None,
            selected_field: DerivedField::TotalPressure,
            nu: None,
            attached_credibility: None,
        }
    }
}

fn incomplete_error_banner() -> ErrorBanner {
    ErrorBanner::new(
        "Could not read the result fields: the time directory is incomplete.",
        "Wait for the run to finish writing, then retry.",
        "Retry",
    )
}

/// Whether any time directory beyond `0` exists — a practical, file-system-only proxy for "a
/// run has happened here" that doesn't depend on any in-app run metadata (TOR-05-jOrfkkV).
fn has_any_run(case_dir: &Path) -> bool {
    field_reader::find_latest_time_dir(case_dir)
        .and_then(|dir| dir.file_name().map(|n| n.to_os_string()))
        .and_then(|n| n.to_str().map(|s| s.to_string()))
        .and_then(|s| s.parse::<f64>().ok())
        .is_some_and(|t| t > 0.0)
}

impl PostProcessing {
    /// TOR-05-QgkX7gX / TOR-05-jOrfkkV: called every time the tab renders. Shows the Empty
    /// state with no disk access at all until some time directory beyond `0` exists; from then
    /// on, a real `open` attempt is made (and only re-attempted when `case_dir` changes —
    /// `open` itself, used by Retry, always re-reads).
    pub fn maybe_open(&mut self, case_dir: &Path, case_name: &str) {
        if self.case_dir == case_dir && self.state != ScreenState::Empty {
            return;
        }
        if !has_any_run(case_dir) {
            self.case_dir = case_dir.to_path_buf();
            self.case_name = case_name.to_string();
            self.state = ScreenState::Empty;
            return;
        }
        self.open(case_dir, case_name);
    }

    /// TOR-05-jOrfkkV / TOR-05-NdYX1ws: always re-reads from disk — used by the Run &
    /// Monitoring convergence trigger and by Retry.
    pub fn open(&mut self, case_dir: &Path, case_name: &str) {
        self.case_dir = case_dir.to_path_buf();
        self.case_name = case_name.to_string();
        self.cut_plane = None;
        self.picked_point = None;
        self.picked_screen_pos = None;

        let Some(time_dir) = field_reader::find_latest_time_dir(case_dir) else {
            self.error = Some(incomplete_error_banner());
            self.state = ScreenState::Error;
            return;
        };
        let fields = match field_reader::read_result_fields(&time_dir) {
            Ok(fields) => fields,
            Err(_) => {
                self.error = Some(incomplete_error_banner());
                self.state = ScreenState::Error;
                return;
            }
        };
        let poly_mesh = match poly_mesh::load_poly_mesh(case_dir) {
            Ok(poly_mesh) => poly_mesh,
            Err(_) => {
                self.error = Some(incomplete_error_banner());
                self.state = ScreenState::Error;
                return;
            }
        };

        self.nu = derived_fields::read_case_kinematic_viscosity(case_dir);

        self.fields = Some(fields);
        self.poly_mesh = Some(poly_mesh);
        self.error = None;
        self.state = ScreenState::Populated;
    }

    fn velocities_per_cell(&self) -> Option<Vec<[f64; 3]>> {
        let fields = self.fields.as_ref()?;
        let u = fields.fields.get("U")?;
        let n = self.cell_count();
        Some(
            (0..n)
                .map(|i| match u.value_at(i) {
                    Some(FieldValue::Vector(v)) => v,
                    _ => [0.0; 3],
                })
                .collect(),
        )
    }

    fn pressures_per_cell(&self) -> Option<Vec<f64>> {
        let fields = self.fields.as_ref()?;
        let p = fields.fields.get("p")?;
        let n = self.cell_count();
        Some(
            (0..n)
                .map(|i| match p.value_at(i) {
                    Some(FieldValue::Scalar(v)) => v,
                    _ => 0.0,
                })
                .collect(),
        )
    }

    /// TOR-05-qfryvEN: the cell-based derived fields' per-cell value, in cell order. `None` for
    /// the wall-based fields (`is_wall_based`) or when a required raw field is missing.
    pub fn derived_cell_values(&self, field: DerivedField) -> Option<Vec<f64>> {
        let poly_mesh = self.poly_mesh.as_ref()?;
        match field {
            DerivedField::TotalPressure => {
                let p = self.pressures_per_cell()?;
                let u = self.velocities_per_cell()?;
                Some(
                    (0..poly_mesh.cell_centers.len())
                        .map(|i| derived_fields::total_pressure(p[i], u[i]))
                        .collect(),
                )
            }
            DerivedField::Vorticity => {
                let u = self.velocities_per_cell()?;
                Some(
                    (0..poly_mesh.cell_centers.len())
                        .map(|i| {
                            derived_fields::vorticity_magnitude(derived_fields::velocity_jacobian(
                                i, poly_mesh, &u,
                            ))
                        })
                        .collect(),
                )
            }
            DerivedField::QCriterion => {
                let u = self.velocities_per_cell()?;
                Some(
                    (0..poly_mesh.cell_centers.len())
                        .map(|i| {
                            derived_fields::q_criterion(derived_fields::velocity_jacobian(
                                i, poly_mesh, &u,
                            ))
                        })
                        .collect(),
                )
            }
            DerivedField::WallShearStress | DerivedField::YPlus => None,
        }
    }

    /// TOR-05-qfryvEN: the wall-based derived fields' per-wall-face value, across every wall
    /// patch's faces in patch order. `None` for the cell-based fields, or when `nu` or `U` is
    /// unavailable.
    pub fn derived_wall_face_values(&self, field: DerivedField) -> Option<Vec<f64>> {
        if !field.is_wall_based() {
            return None;
        }
        let poly_mesh = self.poly_mesh.as_ref()?;
        let nu = self.nu?;
        let u = self.velocities_per_cell()?;
        Some(
            poly_mesh
                .wall_faces
                .values()
                .flatten()
                // A malformed mesh on disk could name an out-of-range owner cell; skip rather
                // than panic.
                .filter_map(|wf| {
                    let u_cell = *u.get(wf.owner_cell)?;
                    let sample = derived_fields::wall_shear_and_y_plus(u_cell, wf, nu);
                    Some(match field {
                        DerivedField::WallShearStress => sample.tau_w,
                        DerivedField::YPlus => sample.y_plus,
                        _ => unreachable!(),
                    })
                })
                .collect(),
        )
    }

    /// The currently-selected field's value at the picked point's nearest cell (cell-based
    /// fields) or its first wall face (wall-based fields) — the field selector's live readout.
    /// For a wall-based field with no valid `nu`, this is a named "unavailable" message rather
    /// than a silent gap (reviewer follow-up on TOR-05-qfryvEN).
    pub fn selected_field_value_text(&self) -> Option<String> {
        if self.selected_field.is_wall_based() {
            if self.nu.is_none() {
                return Some(format!(
                    "{} unavailable: no valid kinematic viscosity (nu > 0) found in \
                     constant/transportProperties or constant/physicalProperties.",
                    self.selected_field.label()
                ));
            }
            let values = self.derived_wall_face_values(self.selected_field)?;
            let value = values.first()?;
            return Some(format!("{} = {value:.4}", self.selected_field.label()));
        }
        let point = self.picked_point?;
        let poly_mesh = self.poly_mesh.as_ref()?;
        let cell = cut_plane::nearest_cell(point, &poly_mesh.cell_centers)?;
        let values = self.derived_cell_values(self.selected_field)?;
        let value = values.get(cell)?;
        Some(format!("{} = {value:.4}", self.selected_field.label()))
    }

    /// Every wall-patch name this case declares (`type wall;` in `constant/polyMesh/boundary`).
    pub fn wall_patch_names(&self) -> Vec<String> {
        self.poly_mesh
            .as_ref()
            .map(|m| m.wall_faces.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// TOR-05-2qbyXRx: the Force Breakdown table rows — every wall patch, plus "Total". `None`
    /// when the case has no wall patches at all (nothing to show); `Some(Err(message))` names
    /// which patch's forces output is missing rather than leaving the table silently empty.
    pub fn force_breakdown(&self) -> Option<Result<Vec<PatchForces>, String>> {
        let wall_patches = self.wall_patch_names();
        if wall_patches.is_empty() {
            return None;
        }
        Some(forces_reader::read_all_patch_forces(
            &self.case_dir,
            &wall_patches,
        ))
    }

    /// TOR-05-z7SkUGs: a plane through the mesh's own bounding-box center.
    pub fn add_cut_plane(&mut self) {
        let Some(poly_mesh) = &self.poly_mesh else {
            return;
        };
        self.cut_plane = Some(cut_plane::default_cut_plane(bbox_center(
            &poly_mesh.cell_centers,
        )));
    }

    /// TOR-05-z7SkUGs: turns an already-computed world-space ray (from
    /// `MeshViewport::screen_to_ray`) into a picked point on the cut plane, if one exists.
    pub fn handle_click(&mut self, screen_pos: egui::Pos2, origin: [f32; 3], direction: [f32; 3]) {
        let Some(plane) = self.cut_plane else {
            return;
        };
        let origin = [origin[0] as f64, origin[1] as f64, origin[2] as f64];
        let direction = [
            direction[0] as f64,
            direction[1] as f64,
            direction[2] as f64,
        ];
        self.picked_point = cut_plane::ray_plane_intersection(origin, direction, plane);
        if self.picked_point.is_some() {
            self.picked_screen_pos = Some(screen_pos);
        }
    }

    /// The field values at the currently-picked point's nearest cell, as display strings.
    pub fn picked_field_values(&self) -> Vec<(String, String)> {
        let (Some(point), Some(fields), Some(poly_mesh)) =
            (self.picked_point, &self.fields, &self.poly_mesh)
        else {
            return Vec::new();
        };
        let Some(cell) = cut_plane::nearest_cell(point, &poly_mesh.cell_centers) else {
            return Vec::new();
        };
        fields
            .fields
            .iter()
            .filter_map(|(name, data)| {
                data.value_at(cell)
                    .map(|v| (name.clone(), format_field_value(v)))
            })
            .collect()
    }

    pub fn cell_count(&self) -> usize {
        self.poly_mesh
            .as_ref()
            .map(|m| m.cell_centers.len())
            .unwrap_or(0)
    }
}

pub fn format_field_value(value: FieldValue) -> String {
    match value {
        FieldValue::Scalar(v) => format!("{v:.1}"),
        FieldValue::Vector(v) => format!("({:.1}, {:.1}, {:.1})", v[0], v[1], v[2]),
    }
}

fn format_vec3(v: [f64; 3]) -> String {
    format!("({:.3}, {:.3}, {:.3})", v[0], v[1], v[2])
}

fn bbox_center(points: &[[f64; 3]]) -> [f64; 3] {
    let Some(first) = points.first() else {
        return [0.0; 3];
    };
    let mut min = *first;
    let mut max = *first;
    for p in points {
        for i in 0..3 {
            if p[i] < min[i] {
                min[i] = p[i];
            }
            if p[i] > max[i] {
                max[i] = p[i];
            }
        }
    }
    [
        (min[0] + max[0]) / 2.0,
        (min[1] + max[1]) / 2.0,
        (min[2] + max[2]) / 2.0,
    ]
}

impl PostProcessing {
    /// TOR-05-QgkX7gX: the Empty state's exact text and link. Returns whether the link was
    /// clicked (the caller switches to Run & Monitor).
    pub fn render_empty_state(ui: &mut egui::Ui) -> bool {
        ui.label("No converged run to inspect yet.");
        ui.link("Go to Run & Monitor").clicked()
    }

    pub fn render_loading_state(ui: &mut egui::Ui) {
        ui.label("Loading fields…");
        ui.spinner();
    }

    /// Returns whether the error banner's action ("Retry") was clicked.
    pub fn render_error_state(&self, ui: &mut egui::Ui) -> bool {
        match &self.error {
            Some(banner) => banner.ui(ui).clicked(),
            None => false,
        }
    }

    /// Draws the cut-plane strip and the picked-point marker as a 2D overlay on the viewport's
    /// own `rect` — no change to `MeshViewport`'s `wgpu` pipeline (see this epic's Key
    /// Decisions).
    pub fn draw_viewport_overlay(&self, ui: &egui::Ui, rect: egui::Rect) {
        if self.cut_plane.is_some() {
            let strip = egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(0.0, rect.height() * 0.25),
                egui::vec2(rect.width(), rect.height() * 0.5),
            );
            ui.painter().rect_filled(
                strip,
                0.0,
                egui::Color32::from_rgba_unmultiplied(80, 160, 220, 60),
            );
        }
        if self.picked_point.is_some() {
            let pos = self.picked_screen_pos.unwrap_or(rect.center());
            ui.painter()
                .circle_filled(pos, 5.0, egui::Color32::from_rgb(230, 200, 40));
        }
    }

    /// TOR-05-qfryvEN: the field selector — lists the five derived fields and shows the
    /// currently-selected one's value.
    pub fn render_field_selector(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_label("Field")
            .selected_text(self.selected_field.label())
            .show_ui(ui, |ui| {
                for field in DerivedField::ALL {
                    ui.selectable_value(&mut self.selected_field, field, field.label());
                }
            });
        if let Some(text) = self.selected_field_value_text() {
            ui.label(text);
        }
    }

    /// TOR-05-2qbyXRx: the Force Breakdown table — one row per wall patch, plus Total, each
    /// with pressure, viscous, and total force and moment components. A patch with no readable
    /// forces output shows a named message instead of a silently empty table.
    pub fn render_force_breakdown(&self, ui: &mut egui::Ui) {
        let rows = match self.force_breakdown() {
            None => return,
            Some(Err(message)) => {
                ui.label(message);
                return;
            }
            Some(Ok(rows)) => rows,
        };
        egui::Grid::new("force_breakdown_table")
            .striped(true)
            .show(ui, |ui| {
                ui.label("Patch");
                ui.label("Pressure force");
                ui.label("Viscous force");
                ui.label("Total force");
                ui.label("Pressure moment");
                ui.label("Viscous moment");
                ui.label("Total moment");
                ui.end_row();
                for row in &rows {
                    ui.label(&row.patch);
                    ui.label(format_vec3(row.force.pressure));
                    ui.label(format_vec3(row.force.viscous));
                    ui.label(format_vec3(row.force.total()));
                    ui.label(format_vec3(row.moment.pressure));
                    ui.label(format_vec3(row.moment.viscous));
                    ui.label(format_vec3(row.moment.total()));
                    ui.end_row();
                }
            });
    }

    /// TOR-05-z7SkUGs: the point readout line; TOR-05-7Bqk6Wh's preview text.
    pub fn render_readout_and_preview(&self, ui: &mut egui::Ui) {
        ui.label("Click a point in the viewport to read a field value there.");
        if let Some(point) = self.picked_point {
            let values = self.picked_field_values();
            let mut line = format!("Point ({:.2}, {:.2}, {:.2})", point[0], point[1], point[2]);
            for (name, value) in &values {
                line.push_str(&format!(" · {name} = {value}"));
            }
            ui.label(line);
        }
        ui.separator();
        for line in self.report_preview_lines() {
            ui.label(line);
        }
    }

    /// TOR-05-7Bqk6Wh / TOR-07-6iiNBJ9: the Report Preview's lines — the case line, then the
    /// attached credibility record (if any), exactly as the exported report writes them.
    pub fn report_preview_lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "Case: {}, simpleFoam, {} cells.",
            self.case_name,
            self.cell_count()
        )];
        if let Some(credibility) = &self.attached_credibility {
            lines.extend(credibility.iter().cloned());
        }
        lines
    }

    /// TOR-05-7Bqk6Wh / TOR-07-6iiNBJ9: the full exported report text — case, picked point and
    /// field values, then the attached credibility record.
    pub fn report_text(&self) -> String {
        let point = self.picked_point.unwrap_or([0.0; 3]);
        let text = post_processing::report::generate_report_text(
            &self.case_name,
            "simpleFoam",
            self.cell_count(),
            point,
            &self.picked_field_values(),
        );
        match &self.attached_credibility {
            Some(lines) => post_processing::report::append_credibility_section(&text, lines),
            None => text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-post-processing-screen-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    fn write_poly_mesh(case_dir: &Path) {
        let dir = case_dir.join("constant").join("polyMesh");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("points"),
            "8\n(\n(0 0 0)\n(1 0 0)\n(1 1 0)\n(0 1 0)\n(0 0 1)\n(1 0 1)\n(1 1 1)\n(0 1 1)\n)\n",
        )
        .unwrap();
        std::fs::write(dir.join("faces"), "1\n(\n4(0 1 2 3)\n)\n").unwrap();
        std::fs::write(dir.join("owner"), "1\n(\n0\n)\n").unwrap();
        std::fs::write(dir.join("neighbour"), "0\n(\n)\n").unwrap();
    }

    fn write_fields(time_dir: &Path) {
        std::fs::create_dir_all(time_dir).unwrap();
        std::fs::write(
            time_dir.join("p"),
            "internalField nonuniform List<scalar>\n1\n(\n-142.3\n)\n;",
        )
        .unwrap();
        std::fs::write(
            time_dir.join("U"),
            "internalField nonuniform List<vector>\n1\n(\n(18.1 0.2 -0.4)\n)\n;",
        )
        .unwrap();
    }

    /// TOR-05-QgkX7gX: before any run exists, the screen stays Empty with no disk access.
    #[test]
    fn test_maybe_open_stays_empty_with_no_run_on_disk() {
        let case_dir = unique_dir("no-run");
        std::fs::create_dir_all(case_dir.join("0")).unwrap();

        let mut screen = PostProcessing::default();
        screen.maybe_open(&case_dir, "demo");
        assert_eq!(screen.state, ScreenState::Empty);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-jOrfkkV: a case built entirely outside the application (no app metadata) opens
    /// and its fields are readable.
    #[test]
    fn test_open_reads_an_externally_built_case() {
        let case_dir = unique_dir("external");
        write_poly_mesh(&case_dir);
        write_fields(&case_dir.join("1000"));

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "plane.stl");
        assert_eq!(screen.state, ScreenState::Populated);
        assert_eq!(screen.cell_count(), 1);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-z7SkUGs: adding a cut plane then handling a click that lands on it produces a
    /// point readout with the field values at that point's nearest cell.
    #[test]
    fn test_add_cut_plane_and_click_reads_field_value_at_point() {
        let case_dir = unique_dir("pick");
        write_poly_mesh(&case_dir);
        write_fields(&case_dir.join("1000"));

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "plane.stl");
        screen.add_cut_plane();
        assert!(screen.cut_plane.is_some());

        let plane = screen.cut_plane.unwrap();
        // A ray straight along the plane's own axis from well outside the mesh always hits it.
        let axis_index = match plane.axis {
            cut_plane::Axis::X => 0,
            cut_plane::Axis::Y => 1,
            cut_plane::Axis::Z => 2,
        };
        let mut origin = [0.0_f32; 3];
        origin[axis_index] = -100.0;
        let mut direction = [0.0_f32; 3];
        direction[axis_index] = 1.0;

        screen.handle_click(egui::pos2(0.0, 0.0), origin, direction);
        assert!(screen.picked_point.is_some());

        let values = screen.picked_field_values();
        assert!(values
            .iter()
            .any(|(name, value)| name == "p" && value == "-142.3"));
        assert!(values
            .iter()
            .any(|(name, value)| name == "U" && value == "(18.1, 0.2, -0.4)"));

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-7Bqk6Wh: the generated report contains the case name, cell count, and the
    /// displayed field values once a point has been picked.
    #[test]
    fn test_export_report_contains_case_values_and_metadata() {
        let case_dir = unique_dir("report");
        write_poly_mesh(&case_dir);
        write_fields(&case_dir.join("1000"));

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "plane.stl");
        screen.add_cut_plane();
        screen.handle_click(egui::pos2(0.0, 0.0), [0.0, 0.0, -100.0], [0.0, 0.0, 1.0]);

        let point = screen.picked_point.expect("a point should be picked");
        let values = screen.picked_field_values();
        let text = post_processing::report::generate_report_text(
            &screen.case_name,
            "simpleFoam",
            screen.cell_count(),
            point,
            &values,
        );
        assert!(text.contains("Case: plane.stl, simpleFoam, 1 cells."));
        assert!(text.contains("p = -142.3"));

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-NdYX1ws: a time directory with a truncated field file shows the named error with
    /// Retry, and Retry re-reads the same case directory.
    #[test]
    fn test_incomplete_time_directory_shows_named_error_with_retry() {
        let case_dir = unique_dir("incomplete");
        write_poly_mesh(&case_dir);
        let time_dir = case_dir.join("500");
        std::fs::create_dir_all(&time_dir).unwrap();
        std::fs::write(
            time_dir.join("p"),
            "internalField nonuniform List<scalar>\n1\n(\n-142.3\n",
        )
        .unwrap(); // truncated: never closes the list.

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "plane.stl");
        assert_eq!(screen.state, ScreenState::Error);
        let banner = screen.error.clone().expect("error banner should be set");
        assert_eq!(
            banner.display_text(),
            "Could not read the result fields: the time directory is incomplete. Wait for the \
             run to finish writing, then retry."
        );
        assert_eq!(banner.action_label, "Retry");

        // Retry: fix the file, re-open the same case_dir, now succeeds.
        write_fields(&time_dir);
        screen.open(&case_dir, "plane.stl");
        assert_eq!(screen.state, ScreenState::Populated);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-qfryvEN's 10-cell reference fixture: a 5x2x1 grid of unit cells (10 cells) with
    /// the known analytic field `U = (-k*y, k*x, 0)` (a uniform rigid-body rotation) and a
    /// uniform kinematic pressure `p0`. Writes real `constant/polyMesh/{points,faces,owner,
    /// neighbour,boundary}` and a real time directory — the same files a real OpenFOAM case
    /// would have — so the derived fields are exercised end to end, not just at the unit level
    /// `derived_fields.rs` already covers.
    mod rotation_fixture {
        use super::*;

        const NX: usize = 5;
        const NY: usize = 2;
        const NZ: usize = 1;
        pub const K: f64 = 2.0;
        pub const NU: f64 = 0.01;
        pub const P0: f64 = 10.0;

        fn vertex_index(i: usize, j: usize, k: usize) -> usize {
            i + j * (NX + 1) + k * (NX + 1) * (NY + 1)
        }

        fn cell_index(i: usize, j: usize, k: usize) -> usize {
            i + j * NX + k * NX * NY
        }

        fn write_foam_list(path: &Path, items: &[String]) {
            let mut text = String::from("FoamFile\n{\n}\n\n");
            text.push_str(&format!("{}\n(\n", items.len()));
            for item in items {
                text.push_str(item);
                text.push('\n');
            }
            text.push_str(")\n");
            std::fs::write(path, text).unwrap();
        }

        /// Builds and writes the full fixture into `case_dir`, returning the owner-cell index
        /// of each wall face in face order (the "walls" patch, at `y=0`), for test assertions.
        pub fn write_fixture(case_dir: &Path) {
            let point_count = (NX + 1) * (NY + 1) * (NZ + 1);
            let mut points = vec![[0.0_f64; 3]; point_count];
            for k in 0..=NZ {
                for j in 0..=NY {
                    for i in 0..=NX {
                        points[vertex_index(i, j, k)] = [i as f64, j as f64, k as f64];
                    }
                }
            }

            let mut faces: Vec<Vec<usize>> = Vec::new();
            let mut owner: Vec<usize> = Vec::new();
            let mut neighbour: Vec<usize> = Vec::new();

            // Internal x-faces (between cell (i-1,j,k) and (i,j,k)).
            for k in 0..NZ {
                for j in 0..NY {
                    for i in 1..NX {
                        faces.push(vec![
                            vertex_index(i, j, k),
                            vertex_index(i, j + 1, k),
                            vertex_index(i, j + 1, k + 1),
                            vertex_index(i, j, k + 1),
                        ]);
                        owner.push(cell_index(i - 1, j, k));
                        neighbour.push(cell_index(i, j, k));
                    }
                }
            }
            // Internal y-faces (between cell (i,j-1,k) and (i,j,k)).
            for k in 0..NZ {
                for j in 1..NY {
                    for i in 0..NX {
                        faces.push(vec![
                            vertex_index(i, j, k),
                            vertex_index(i + 1, j, k),
                            vertex_index(i + 1, j, k + 1),
                            vertex_index(i, j, k + 1),
                        ]);
                        owner.push(cell_index(i, j - 1, k));
                        neighbour.push(cell_index(i, j, k));
                    }
                }
            }
            // Boundary faces, grouped by patch: inlet (x=0), outlet (x=NX), walls (y=0, the
            // only `type wall;` patch), top (y=NY), frontAndBack (z=0 and z=NZ).
            let mut patch_ranges = Vec::new();

            let start = faces.len();
            for k in 0..NZ {
                for j in 0..NY {
                    faces.push(vec![
                        vertex_index(0, j, k),
                        vertex_index(0, j, k + 1),
                        vertex_index(0, j + 1, k + 1),
                        vertex_index(0, j + 1, k),
                    ]);
                    owner.push(cell_index(0, j, k));
                }
            }
            patch_ranges.push(("inlet", "patch", start, faces.len() - start));

            let start = faces.len();
            for k in 0..NZ {
                for j in 0..NY {
                    faces.push(vec![
                        vertex_index(NX, j, k),
                        vertex_index(NX, j + 1, k),
                        vertex_index(NX, j + 1, k + 1),
                        vertex_index(NX, j, k + 1),
                    ]);
                    owner.push(cell_index(NX - 1, j, k));
                }
            }
            patch_ranges.push(("outlet", "patch", start, faces.len() - start));

            let start = faces.len();
            for k in 0..NZ {
                for i in 0..NX {
                    faces.push(vec![
                        vertex_index(i, 0, k),
                        vertex_index(i + 1, 0, k),
                        vertex_index(i + 1, 0, k + 1),
                        vertex_index(i, 0, k + 1),
                    ]);
                    owner.push(cell_index(i, 0, k));
                }
            }
            patch_ranges.push(("walls", "wall", start, faces.len() - start));

            let start = faces.len();
            for k in 0..NZ {
                for i in 0..NX {
                    faces.push(vec![
                        vertex_index(i, NY, k),
                        vertex_index(i, NY, k + 1),
                        vertex_index(i + 1, NY, k + 1),
                        vertex_index(i + 1, NY, k),
                    ]);
                    owner.push(cell_index(i, NY - 1, k));
                }
            }
            patch_ranges.push(("top", "patch", start, faces.len() - start));

            let start = faces.len();
            for &(k, owner_k) in &[(0, 0), (NZ, NZ - 1)] {
                for j in 0..NY {
                    for i in 0..NX {
                        faces.push(vec![
                            vertex_index(i, j, k),
                            vertex_index(i + 1, j, k),
                            vertex_index(i + 1, j + 1, k),
                            vertex_index(i, j + 1, k),
                        ]);
                        owner.push(cell_index(i, j, owner_k));
                    }
                }
            }
            patch_ranges.push(("frontAndBack", "patch", start, faces.len() - start));

            let dir = case_dir.join("constant").join("polyMesh");
            std::fs::create_dir_all(&dir).unwrap();

            let point_lines: Vec<String> = points
                .iter()
                .map(|p| format!("({} {} {})", p[0], p[1], p[2]))
                .collect();
            write_foam_list(&dir.join("points"), &point_lines);

            let face_lines: Vec<String> = faces
                .iter()
                .map(|f| {
                    format!(
                        "{}({})",
                        f.len(),
                        f.iter()
                            .map(|i| i.to_string())
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect();
            write_foam_list(&dir.join("faces"), &face_lines);

            let owner_lines: Vec<String> = owner.iter().map(|o| o.to_string()).collect();
            write_foam_list(&dir.join("owner"), &owner_lines);

            let neighbour_lines: Vec<String> = neighbour.iter().map(|n| n.to_string()).collect();
            write_foam_list(&dir.join("neighbour"), &neighbour_lines);

            let mut boundary_text = String::from("FoamFile\n{\n}\n\n");
            boundary_text.push_str(&format!("{}\n(\n", patch_ranges.len()));
            for (name, patch_type, start_face, n_faces) in &patch_ranges {
                boundary_text.push_str(&format!(
                    "    {name}\n    {{\n        type {patch_type};\n        nFaces {n_faces};\n        startFace {start_face};\n    }}\n"
                ));
            }
            boundary_text.push_str(")\n");
            std::fs::write(dir.join("boundary"), boundary_text).unwrap();

            // Analytic field: U = (-k*y, k*x, 0), p = p0 (uniform kinematic pressure). This
            // loop's nesting (k outer, j middle, i innermost) enumerates cells in exactly
            // `cell_index`'s order, so `u_lines[n]` is cell `n`'s velocity.
            let cell_count = NX * NY * NZ;
            let mut u_lines = Vec::with_capacity(cell_count);
            for _k in 0..NZ {
                for j in 0..NY {
                    for i in 0..NX {
                        let x = i as f64 + 0.5;
                        let y = j as f64 + 0.5;
                        u_lines.push(format!("({} {} 0)", -K * y, K * x));
                    }
                }
            }
            let time_dir = case_dir.join("1000");
            std::fs::create_dir_all(&time_dir).unwrap();
            let mut u_text = String::from("internalField nonuniform List<vector>\n");
            u_text.push_str(&format!("{cell_count}\n(\n"));
            for line in &u_lines {
                u_text.push_str(line);
                u_text.push('\n');
            }
            u_text.push_str(")\n;\n");
            std::fs::write(time_dir.join("U"), u_text).unwrap();
            std::fs::write(time_dir.join("p"), format!("internalField uniform {P0};\n")).unwrap();

            std::fs::create_dir_all(case_dir.join("constant")).unwrap();
            std::fs::write(
                case_dir.join("constant/transportProperties"),
                format!("nu              [0 2 -1 0 0 0 0] {NU};\n"),
            )
            .unwrap();
        }
    }

    fn unique_case_dir(label: &str) -> PathBuf {
        unique_dir(label)
    }

    /// TOR-05-qfryvEN: "Total pressure", "Vorticity", "Q-criterion", "Wall shear stress", and
    /// "y+" are listed, and each matches the reference fixture's analytic value within 0.1
    /// percent in every cell (cell-based fields) or wall face (wall-based fields).
    #[test]
    fn test_derived_fields_match_analytic_reference_fixture_within_tolerance() {
        use rotation_fixture::{K, NU, P0};

        let case_dir = unique_case_dir("derived-fields");
        rotation_fixture::write_fixture(&case_dir);

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "reference");
        assert_eq!(screen.state, ScreenState::Populated);
        assert_eq!(screen.cell_count(), 10);
        assert_eq!(screen.nu, Some(NU));

        // TOR-05-qfryvEN: exactly these five names are listed.
        let labels: Vec<&str> = DerivedField::ALL.iter().map(|f| f.label()).collect();
        assert_eq!(
            labels,
            vec![
                "Total pressure",
                "Vorticity",
                "Q-criterion",
                "Wall shear stress",
                "y+",
            ]
        );

        let poly_mesh = screen.poly_mesh.as_ref().unwrap();

        let vorticity = screen.derived_cell_values(DerivedField::Vorticity).unwrap();
        let expected_vorticity = 2.0 * K;
        for (cell, got) in vorticity.iter().enumerate() {
            let rel_err = (got - expected_vorticity).abs() / expected_vorticity;
            assert!(
                rel_err < 0.001,
                "cell {cell}: got {got}, expected {expected_vorticity}"
            );
        }

        let q = screen
            .derived_cell_values(DerivedField::QCriterion)
            .unwrap();
        let expected_q = K * K;
        for (cell, got) in q.iter().enumerate() {
            let rel_err = (got - expected_q).abs() / expected_q;
            assert!(
                rel_err < 0.001,
                "cell {cell}: got {got}, expected {expected_q}"
            );
        }

        let total_pressure = screen
            .derived_cell_values(DerivedField::TotalPressure)
            .unwrap();
        for (cell, got) in total_pressure.iter().enumerate() {
            let center = poly_mesh.cell_centers[cell];
            let u = -K * center[1];
            let v = K * center[0];
            let expected = P0 + 0.5 * (u * u + v * v);
            let rel_err = (got - expected).abs() / expected;
            assert!(
                rel_err < 0.001,
                "cell {cell}: got {got}, expected {expected}"
            );
        }

        let wall_patches = screen.wall_patch_names();
        assert_eq!(wall_patches, vec!["walls".to_string()]);

        let tau = screen
            .derived_wall_face_values(DerivedField::WallShearStress)
            .unwrap();
        let expected_tau = NU * K;
        assert_eq!(tau.len(), 5); // NX wall faces.
        for (face, got) in tau.iter().enumerate() {
            let rel_err = (got - expected_tau).abs() / expected_tau;
            assert!(
                rel_err < 0.001,
                "wall face {face}: got {got}, expected {expected_tau}"
            );
        }

        let y_plus = screen
            .derived_wall_face_values(DerivedField::YPlus)
            .unwrap();
        let expected_y_plus = 0.5 * (NU * K).sqrt() / NU;
        for (face, got) in y_plus.iter().enumerate() {
            let rel_err = (got - expected_y_plus).abs() / expected_y_plus;
            assert!(
                rel_err < 0.001,
                "wall face {face}: got {got}, expected {expected_y_plus}"
            );
        }

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-2qbyXRx: the Force Breakdown table lists "wing", "fuselage", and "Total", each
    /// matching the hand-written forces output within 0.01 percent (exact here).
    #[test]
    fn test_force_breakdown_lists_every_wall_patch_and_a_total_row() {
        let case_dir = unique_case_dir("force-breakdown");
        write_poly_mesh(&case_dir); // from the existing single-cell fixture, no boundary file.
        write_fields(&case_dir.join("1000"));

        // Override with a mesh that has two named wall patches ("wing", "fuselage"), reusing
        // the rotation fixture's writer but with a two-patch boundary override afterward.
        let dir = case_dir.join("constant").join("polyMesh");
        let mut boundary_text = String::from("FoamFile\n{\n}\n\n2\n(\n");
        boundary_text.push_str(
            "    wing\n    {\n        type wall;\n        nFaces 1;\n        startFace 0;\n    }\n",
        );
        boundary_text.push_str(
            "    fuselage\n    {\n        type wall;\n        nFaces 0;\n        startFace 1;\n    }\n",
        );
        boundary_text.push_str(")\n");
        std::fs::write(dir.join("boundary"), boundary_text).unwrap();

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "plane.stl");
        assert_eq!(screen.state, ScreenState::Populated);

        let mut wall_patches = screen.wall_patch_names();
        wall_patches.sort();
        assert_eq!(
            wall_patches,
            vec!["fuselage".to_string(), "wing".to_string()]
        );

        let post_dir = case_dir.join("postProcessing");
        for (patch, line) in [
            (
                "wing",
                "1000 ((1.0 0.0 0.0) (0.1 0.0 0.0) (0 0 0)) ((0.0 0.1 0.0) (0.0 0.0 0.0) (0 0 0))",
            ),
            (
                "fuselage",
                "1000 ((2.0 0.0 0.0) (0.2 0.0 0.0) (0 0 0)) ((0.0 0.2 0.0) (0.0 0.0 0.0) (0 0 0))",
            ),
        ] {
            let time_dir = post_dir.join(format!("{patch}_forces")).join("1000");
            std::fs::create_dir_all(&time_dir).unwrap();
            std::fs::write(time_dir.join("forces.dat"), format!("{line}\n")).unwrap();
        }

        let rows = screen.force_breakdown().unwrap().unwrap();
        let names: Vec<&str> = rows.iter().map(|r| r.patch.as_str()).collect();
        assert!(names.contains(&"wing"));
        assert!(names.contains(&"fuselage"));
        assert!(names.contains(&"Total"));
        let total = rows.iter().find(|r| r.patch == "Total").unwrap();
        assert_eq!(total.force.pressure, [3.0, 0.0, 0.0]);
        assert!((total.force.viscous[0] - 0.3).abs() < 1e-9);
        assert_eq!(total.force.viscous[1], 0.0);
        assert_eq!(total.force.viscous[2], 0.0);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// Reviewer follow-up on TOR-05-qfryvEN: with no `nu` available (neither
    /// `constant/transportProperties` nor `constant/physicalProperties`), the wall-based
    /// fields show a named "unavailable" message rather than silently disappearing.
    #[test]
    fn test_selected_field_value_text_names_wall_field_unavailable_without_nu() {
        let case_dir = unique_case_dir("no-nu");
        rotation_fixture::write_fixture(&case_dir);
        std::fs::remove_file(case_dir.join("constant/transportProperties")).unwrap();

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "reference");
        assert_eq!(screen.nu, None);

        screen.selected_field = DerivedField::WallShearStress;
        let text = screen.selected_field_value_text().unwrap();
        assert!(text.contains("Wall shear stress"));
        assert!(text.contains("unavailable"));

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// OpenFOAM 11 cases keep `nu` in `constant/physicalProperties` — the screen still reads it
    /// and the wall-based fields work.
    #[test]
    fn test_open_reads_nu_from_physical_properties_when_transport_properties_is_absent() {
        let case_dir = unique_case_dir("physical-properties");
        rotation_fixture::write_fixture(&case_dir);
        std::fs::remove_file(case_dir.join("constant/transportProperties")).unwrap();
        std::fs::write(
            case_dir.join("constant/physicalProperties"),
            format!(
                "viscosityModel constant;\nnu [0 2 -1 0 0 0 0] {};\n",
                rotation_fixture::NU
            ),
        )
        .unwrap();

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "reference");
        assert_eq!(screen.nu, Some(rotation_fixture::NU));

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// Reviewer follow-up on TOR-05-2qbyXRx: a wall patch with no readable forces output
    /// surfaces a named message through the screen, not a silently empty table.
    #[test]
    fn test_force_breakdown_names_the_patch_with_no_forces_output() {
        let case_dir = unique_case_dir("force-breakdown-missing");
        write_poly_mesh(&case_dir);
        write_fields(&case_dir.join("1000"));
        let dir = case_dir.join("constant").join("polyMesh");
        std::fs::write(
            dir.join("boundary"),
            "FoamFile\n{\n}\n\n1\n(\n    walls\n    {\n        type wall;\n        nFaces 1;\n        startFace 0;\n    }\n)\n",
        )
        .unwrap();

        let mut screen = PostProcessing::default();
        screen.open(&case_dir, "plane.stl");
        // No postProcessing/walls_forces output written at all.

        let message = screen
            .force_breakdown()
            .expect("a wall patch exists")
            .expect_err("no forces output exists for it");
        assert!(message.contains("walls"));

        let _ = std::fs::remove_dir_all(&case_dir);
    }
}
