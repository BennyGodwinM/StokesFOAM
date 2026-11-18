//! The Post-Processing screen (S-05) — reads a converged run's result fields straight from
//! disk (never from any in-app run metadata, so a case solved from a plain WSL terminal reads
//! identically to one solved through the GUI), lets the user add a cut plane and read a field
//! value at a picked point, and exports a short report. TOR-05-jOrfkkV / TOR-05-z7SkUGs /
//! TOR-05-7Bqk6Wh / TOR-05-QgkX7gX / TOR-05-NdYX1ws.

use crate::widgets::error_banner::ErrorBanner;
use post_processing::cut_plane::{self, CutPlane};
use post_processing::field_reader::{self, FieldValue, ResultFields};
use post_processing::poly_mesh::{self, PolyMesh};
use std::path::{Path, PathBuf};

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

        self.fields = Some(fields);
        self.poly_mesh = Some(poly_mesh);
        self.error = None;
        self.state = ScreenState::Populated;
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
        ui.label(format!(
            "Case: {}, simpleFoam, {} cells.",
            self.case_name,
            self.cell_count()
        ));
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
}
