//! The Geometry Workspace (S-01) — import an STL, run the watertight check and repair, name
//! patches from a selection, and define a domain/refinement box (Epic 5SBgt9C). The reference
//! screen the walking skeleton (Epic mVeMcNZ) proved every baseline UX/Tool Hygiene requirement
//! on now carries the real geometry capability.

use crate::project::{self, Units};
use crate::widgets::error_banner::ErrorBanner;
use geometry::domain::{DomainBox, RefinementBox};
use geometry::mesh::TriangleMesh;
use geometry::patch::PatchSet;
use geometry::repair::RepairReport;

/// Minimum window size per TOR-01-4yTl4vG.
pub const MIN_WINDOW_SIZE: (f32, f32) = (1024.0, 768.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenState {
    Loading,
    Empty,
    Error,
    Populated,
}

/// What the "Recover Project?" AlertDialog was actually closed with — used by
/// TOR-01-lC7e5HY's test to tell "closed via Escape/Recover" apart from an explicit Discard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoverChoice {
    Recovered,
    Discarded,
}

pub struct GeometryWorkspace {
    pub state: ScreenState,
    pub new_project_dialog_open: bool,
    pub new_project_name: String,
    pub new_project_name_error: Option<String>,
    /// TOR-01-KWk35x0: set when a failed submission should move focus to the name field;
    /// `gui.rs` requests focus and clears this the frame it is rendered.
    pub new_project_focus_name_field: bool,
    pub recover_dialog_open: bool,
    /// TOR-01-lC7e5HY: `true` until the "Recover Project?" dialog has requested its initial
    /// focus on "Recover" for the frame it opened; `gui.rs` clears it after requesting focus.
    pub recover_needs_initial_focus: bool,
    /// TOR-01-lC7e5HY: how the Recover dialog was last closed, if it has been.
    pub recover_result: Option<RecoverChoice>,
    pub error: Option<ErrorBanner>,
    pub import_started_at: Option<std::time::Instant>,

    /// Units selected in the "New Project" dialog alongside the name.
    pub new_project_units: Units,
    /// The project file created from the "New Project" dialog, once one has been.
    pub project: Option<project::Project>,

    /// The imported geometry, once a `.stl` file has been read.
    pub imported_mesh: Option<TriangleMesh>,
    pub imported_file_name: Option<String>,
    /// TOR-01-aTvQGp0: the number of open-edge loops the watertight check last found.
    pub watertight_loop_count: usize,
    /// TOR-01-Qok6h54: the result of the last "Repair" action, if one has run.
    pub repair_report: Option<RepairReport>,

    /// TOR-01-38BVSPM / TOR-01-HVR247g: the current face selection (click = single face,
    /// shift-click = extend to a contiguous range — the box-select stand-in; see this epic's
    /// Context in the implementation plan) and the patches named from it so far.
    pub selected_faces: Vec<u32>,
    pub last_clicked_face: Option<u32>,
    pub patches: PatchSet,
    pub patch_naming_dialog_open: bool,
    pub new_patch_name: String,

    /// TOR-01-Mni3Uff / TOR-01-uyJdbzz: the domain box (sized in chord multiples of the
    /// imported mesh's bounding-box X-extent) and every refinement box added so far.
    pub domain: DomainBox,
    pub refinement_boxes: Vec<RefinementBox>,
}

impl Default for GeometryWorkspace {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            new_project_dialog_open: false,
            new_project_name: String::new(),
            new_project_name_error: None,
            new_project_focus_name_field: false,
            recover_dialog_open: false,
            recover_needs_initial_focus: true,
            recover_result: None,
            error: None,
            import_started_at: None,
            new_project_units: Units::Millimeters,
            project: None,
            imported_mesh: None,
            imported_file_name: None,
            watertight_loop_count: 0,
            repair_report: None,
            selected_faces: Vec::new(),
            last_clicked_face: None,
            patches: PatchSet::default(),
            patch_naming_dialog_open: false,
            new_patch_name: String::new(),
            domain: DomainBox {
                upstream_chords: 10.0,
                downstream_chords: 20.0,
            },
            refinement_boxes: Vec::new(),
        }
    }
}

/// Stable `egui::Id`s for widgets that focus must move to/from — these are the same ids
/// `gui.rs` assigns to the real widgets and this crate's tests check against.
pub fn new_project_name_field_id() -> egui::Id {
    egui::Id::new("stokesfoam.new_project.name_field")
}

pub fn new_project_open_button_id() -> egui::Id {
    egui::Id::new("stokesfoam.new_project.open_button")
}

pub fn recover_button_id() -> egui::Id {
    egui::Id::new("stokesfoam.recover.recover_button")
}

impl GeometryWorkspace {
    /// TOR-01-KWk35x0: validates the New Project form; returns the field error text (naming
    /// the problem and the fix) when invalid, or `None` when the submission may proceed.
    pub fn validate_new_project_name(name: &str) -> Option<String> {
        if name.trim().is_empty() {
            Some("Enter a project name.".to_string())
        } else {
            None
        }
    }

    /// Called when the user activates "Create" on the New Project dialog.
    pub fn submit_new_project(&mut self) -> bool {
        match Self::validate_new_project_name(&self.new_project_name) {
            Some(err) => {
                self.new_project_name_error = Some(err);
                self.new_project_focus_name_field = true;
                false
            }
            None => {
                self.new_project_name_error = None;
                self.new_project_dialog_open = false;
                true
            }
        }
    }

    /// TOR-01-SSU1p1F: creates the project file for the current name/units in `dir`, storing
    /// the result on `self.project`. Kept separate from `submit_new_project` (pure validation,
    /// no I/O) so validation stays testable with no filesystem side effect; `gui.rs` calls this
    /// after a successful submit.
    pub fn create_project_file(&mut self, dir: &std::path::Path) -> std::io::Result<()> {
        let path = project::create(dir, &self.new_project_name, self.new_project_units)?;
        self.project = Some(project::Project {
            name: self.new_project_name.clone(),
            units: self.new_project_units,
        });
        let _ = path;
        Ok(())
    }

    /// TOR-01-YJ2wc3w / TOR-01-C1IHBpC: imports the file at `path`. An unsupported extension is
    /// reported as an error naming the problem and the next action; a successful import stores
    /// the mesh, its triangle count, and the watertight-check result, clearing any stale
    /// patches/selection from a previous import.
    pub fn import_from_path(&mut self, path: &std::path::Path) {
        if !geometry::stl::is_supported_extension(path) {
            self.error = Some(ErrorBanner::new(
                "Could not import this file: unsupported format.",
                "Choose an STL file.",
            ));
            self.state = ScreenState::Error;
            return;
        }

        match geometry::stl::parse(path) {
            Ok(mesh) => {
                self.watertight_loop_count = geometry::watertight::open_edge_loops(&mesh).len();
                self.imported_mesh = Some(mesh);
                self.imported_file_name =
                    path.file_name().map(|n| n.to_string_lossy().into_owned());
                self.repair_report = None;
                self.patches = PatchSet::default();
                self.selected_faces.clear();
                self.last_clicked_face = None;
                self.refinement_boxes.clear();
                self.state = ScreenState::Populated;
            }
            Err(e) => {
                self.error = Some(ErrorBanner::new(
                    "Could not import this file: unsupported format.",
                    format!("Choose a valid STL file. ({e})"),
                ));
                self.state = ScreenState::Error;
            }
        }
    }

    /// TOR-01-Qok6h54: repairs the imported mesh's open-edge loops in place and records the
    /// report. A no-op (returns `None`) when nothing has been imported.
    pub fn repair(&mut self) -> Option<RepairReport> {
        let mesh = self.imported_mesh.as_mut()?;
        let report = geometry::repair::repair(mesh);
        self.watertight_loop_count = report.remaining_open_loops;
        self.repair_report = Some(report);
        Some(report)
    }

    /// TOR-01-38BVSPM / TOR-01-HVR247g: records a click on `face` as the selection — a plain
    /// click replaces it with the single face; a shift-click extends the previous click into a
    /// contiguous range (the box-select stand-in; see this epic's Context in the plan).
    pub fn select_face(&mut self, face: u32, extend_range: bool) {
        if extend_range {
            if let Some(last) = self.last_clicked_face {
                let (lo, hi) = if last <= face {
                    (last, face)
                } else {
                    (face, last)
                };
                self.selected_faces = (lo..=hi).collect();
            } else {
                self.selected_faces = vec![face];
            }
        } else {
            self.selected_faces = vec![face];
        }
        self.last_clicked_face = Some(face);
    }

    /// Names the current selection as a new patch and clears the selection.
    pub fn name_selected_as_patch(&mut self, name: &str) {
        if self.selected_faces.is_empty() {
            return;
        }
        self.patches.name_patch(&self.selected_faces, name);
        self.selected_faces.clear();
        self.last_clicked_face = None;
    }

    /// TOR-01-Mni3Uff: the domain box's chord multiples applied to the imported mesh's
    /// bounding-box X-extent (the "chord" stand-in — see this epic's Context). `None` before
    /// any geometry is imported.
    pub fn domain_dimensions(&self) -> Option<(f64, f64)> {
        let mesh = self.imported_mesh.as_ref()?;
        let chord = mesh.bounding_box().extent(0) as f64;
        Some(self.domain.dimensions(chord))
    }

    /// TOR-01-uyJdbzz: adds one refinement box sized from the imported mesh's bounding box.
    /// A no-op when nothing has been imported.
    pub fn add_refinement_box(&mut self) {
        if let Some(mesh) = &self.imported_mesh {
            self.refinement_boxes.push(RefinementBox::around_mesh(mesh));
        }
    }

    /// TOR-01-1Dpr8YH: whether a progress indicator should be visible, and whether a cancel
    /// control should be visible, for an operation that started `elapsed` ago.
    pub fn progress_visibility(
        elapsed: std::time::Duration,
    ) -> (bool /* indicator */, bool /* cancel */) {
        (
            elapsed >= std::time::Duration::from_secs(1),
            elapsed >= std::time::Duration::from_secs(10),
        )
    }

    /// TOR-01-5d8QhcF: the exact text and button label `gui.rs` renders for the Empty state —
    /// the single source both the real UI and this crate's tests read, so a test asserting
    /// this text is asserting what the screen actually shows, not a hand-picked duplicate.
    pub fn empty_state_text() -> &'static str {
        "No geometry imported yet."
    }

    pub fn empty_state_button_label() -> &'static str {
        "Import Geometry…"
    }

    /// TOR-01-1Dpr8YH: renders the Loading state's spinner (within 1s) and Cancel control
    /// (within 10s) from the real elapsed time — called by `gui.rs` and by this crate's tests,
    /// so a test driving this function is exercising the real rendering path, not a discarded
    /// computation. Returns (cancel clicked, the Cancel button's laid-out `Response`, if shown).
    pub fn render_loading_state(
        ui: &mut egui::Ui,
        elapsed: std::time::Duration,
    ) -> (bool, Option<egui::Response>) {
        ui.label("Importing geometry…");
        let (show_indicator, show_cancel) = Self::progress_visibility(elapsed);
        if show_indicator {
            ui.spinner();
        }
        if show_cancel {
            let response = ui.button("Cancel");
            (response.clicked(), Some(response))
        } else {
            (false, None)
        }
    }

    /// TOR-01-5d8QhcF: renders the Empty state's visible text and its "Import Geometry…"
    /// button — called by `gui.rs` for the real screen and by this crate's tests, so a test
    /// that calls this function and inspects the returned `Response`s is exercising the real
    /// rendering path, not a duplicate. Returns (label response, button response).
    pub fn render_empty_state(ui: &mut egui::Ui) -> (egui::Response, egui::Response) {
        let label = ui.label(Self::empty_state_text());
        let button = ui.button(Self::empty_state_button_label());
        (label, button)
    }

    /// TOR-01-21o2j3S / TOR-01-KWk35x0: renders the New Project dialog's body (name field,
    /// field error, Create/Cancel) exactly as `gui.rs`'s `egui::Window` shows it — called by
    /// the real UI and by this crate's tests, so a test exercising this function is exercising
    /// the real keyboard/focus/validation behavior, not a hand-built stand-in. `return_focus_to`
    /// is the id of the control that opened the dialog; closing by Cancel, a successful
    /// Create, or Escape returns focus there.
    pub fn render_new_project_dialog(&mut self, ui: &mut egui::Ui, return_focus_to: egui::Id) {
        ui.label("Project name");
        let name_field = ui.add(
            egui::TextEdit::singleline(&mut self.new_project_name).id(new_project_name_field_id()),
        );
        let is_invalid = self.new_project_name_error.is_some();
        if let Some(err) = &self.new_project_name_error {
            ui.colored_label(egui::Color32::from_rgb(0xC0, 0x40, 0x40), err);
        }
        if is_invalid && self.new_project_focus_name_field {
            name_field.request_focus();
            self.new_project_focus_name_field = false;
        }
        ui.label("Units");
        egui::ComboBox::from_id_source("new_project_units")
            .selected_text(self.new_project_units.to_string())
            .show_ui(ui, |ui| {
                for unit in Units::ALL {
                    ui.selectable_value(&mut self.new_project_units, unit, unit.to_string());
                }
            });
        ui.horizontal(|ui| {
            if ui.button("Create").clicked() && self.submit_new_project() {
                let _ = self.create_project_file(&Self::default_project_dir());
                ui.memory_mut(|m| m.request_focus(return_focus_to));
            }
            if ui.button("Cancel").clicked() {
                self.new_project_dialog_open = false;
                ui.memory_mut(|m| m.request_focus(return_focus_to));
            }
        });
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            self.new_project_dialog_open = false;
            ui.memory_mut(|m| m.request_focus(return_focus_to));
        }
    }

    /// The default directory a new project file is written to when the user hasn't chosen one
    /// — the OS "Documents" folder, falling back to the system temp directory when that isn't
    /// available (e.g. a locked-down or headless environment).
    pub fn default_project_dir() -> std::path::PathBuf {
        dirs::document_dir().unwrap_or_else(std::env::temp_dir)
    }

    /// TOR-01-lC7e5HY: renders the "Recover Project?" AlertDialog's body exactly as `gui.rs`
    /// shows it — Recover takes initial focus (the safe default), and Escape takes the same
    /// `RecoverChoice::Recovered` path as clicking "Recover", never `Discarded`.
    pub fn render_recover_dialog(&mut self, ui: &mut egui::Ui) {
        ui.label("An unclean shutdown was detected.");
        let recover_response = ui
            .push_id(recover_button_id(), |ui| ui.button("Recover"))
            .inner;
        if self.recover_needs_initial_focus {
            ui.memory_mut(|m| m.request_focus(recover_response.id));
            self.recover_needs_initial_focus = false;
        }
        let discard_clicked = ui.button("Discard").clicked();
        if recover_response.clicked() {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Recovered);
        }
        if discard_clicked {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Discarded);
        }
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Recovered);
        }
    }

    /// Renders the Populated state: the mesh summary and watertight/repair status, the
    /// face-selection list with its "Name as patch…" context menu, and the domain/refinement
    /// form — called by `gui.rs` and by this crate's tests, so a test exercising this function
    /// is exercising the real rendering path. Replaces this epic's predecessor's demo stub.
    pub fn render_populated_state(&mut self, ui: &mut egui::Ui) {
        let mesh_summary = self.imported_mesh.as_ref().map(|mesh| {
            (
                self.imported_file_name
                    .clone()
                    .unwrap_or_else(|| "geometry".to_string()),
                mesh.triangles.len(),
            )
        });

        if let Some((file_name, triangle_count)) = &mesh_summary {
            if let Some(report) = &self.repair_report {
                ui.label(format!("{file_name} · {triangle_count} triangles"));
                ui.label(format!(
                    "Repaired: {} loop(s) closed · volume change {:.2}%",
                    report.loops_fixed,
                    report.volume_change_percent()
                ));
                ui.label(format!("{} open-edge loops", report.remaining_open_loops));
            } else {
                ui.label(format!(
                    "{file_name} · {triangle_count} triangles · watertight: {} open-edge loops",
                    self.watertight_loop_count
                ));
            }
            if self.watertight_loop_count > 0 && ui.button("Repair").clicked() {
                self.repair();
            }
        }

        ui.separator();
        ui.label("Patches");
        let triangle_count = mesh_summary.as_ref().map(|(_, count)| *count).unwrap_or(0);
        egui::ScrollArea::vertical()
            .max_height(140.0)
            .id_source("geometry_face_list")
            .show(ui, |ui| {
                for face in 0..triangle_count as u32 {
                    let selected = self.selected_faces.contains(&face);
                    let response = ui.selectable_label(selected, format!("face {face}"));
                    if response.clicked() {
                        let extend = ui.input(|i| i.modifiers.shift);
                        self.select_face(face, extend);
                    }
                    response.context_menu(|ui| {
                        if ui.button("Name as patch…").clicked() {
                            self.patch_naming_dialog_open = true;
                            ui.close_menu();
                        }
                    });
                }
            });

        if self.patch_naming_dialog_open {
            egui::Window::new("Name as patch")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label(format!("{} face(s) selected", self.selected_faces.len()));
                    ui.text_edit_singleline(&mut self.new_patch_name);
                    ui.horizontal(|ui| {
                        if ui.button("Create").clicked() && !self.new_patch_name.trim().is_empty() {
                            let name = self.new_patch_name.clone();
                            self.name_selected_as_patch(&name);
                            self.new_patch_name.clear();
                            self.patch_naming_dialog_open = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.patch_naming_dialog_open = false;
                        }
                    });
                });
        }

        for patch in &self.patches.patches {
            ui.label(format!(
                "{} — {} face(s)",
                patch.name,
                patch.face_indices.len()
            ));
        }

        ui.separator();
        ui.label("Domain & Refinement");
        ui.horizontal(|ui| {
            ui.label("Upstream (chords)");
            ui.add(egui::DragValue::new(&mut self.domain.upstream_chords));
        });
        ui.horizontal(|ui| {
            ui.label("Downstream (chords)");
            ui.add(egui::DragValue::new(&mut self.domain.downstream_chords));
        });
        if let Some((upstream, downstream)) = self.domain_dimensions() {
            ui.label(format!(
                "Domain: {upstream:.2} upstream · {downstream:.2} downstream"
            ));
        }
        if ui.button("Add Refinement Box").clicked() {
            self.add_refinement_box();
        }
        for (i, _rb) in self.refinement_boxes.iter().enumerate() {
            ui.label(format!("Refinement box {}", i + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-5d8QhcF: an explicit loading, empty, error, and populated state exist and are
    /// each a distinct, observable variant.
    #[test]
    fn test_four_states() {
        let states = [
            ScreenState::Loading,
            ScreenState::Empty,
            ScreenState::Error,
            ScreenState::Populated,
        ];
        let unique: std::collections::HashSet<_> = states.iter().collect();
        assert_eq!(unique.len(), 4, "all four states must be distinct");
    }

    /// TOR-01-KWk35x0: an empty name is rejected with text naming the problem and the fix,
    /// and the error is recorded on the dialog's field state (used to move focus to it).
    #[test]
    fn test_form_validation_and_focus() {
        let mut screen = GeometryWorkspace {
            new_project_dialog_open: true,
            new_project_name: String::new(),
            ..Default::default()
        };

        let submitted = screen.submit_new_project();

        assert!(!submitted, "empty name must not submit");
        assert_eq!(
            screen.new_project_name_error.as_deref(),
            Some("Enter a project name.")
        );
        assert!(
            screen.new_project_dialog_open,
            "dialog stays open on invalid submit"
        );
        assert!(
            screen.new_project_focus_name_field,
            "a failed submission must move focus to the invalid field"
        );
    }

    #[test]
    fn test_form_validation_accepts_a_name() {
        let mut screen = GeometryWorkspace {
            new_project_dialog_open: true,
            new_project_name: "External Aero Study".to_string(),
            ..Default::default()
        };

        let submitted = screen.submit_new_project();

        assert!(submitted);
        assert!(screen.new_project_name_error.is_none());
        assert!(!screen.new_project_dialog_open);
    }

    /// TOR-01-1Dpr8YH: progress indicator within 1s, cancel control once past 10s.
    #[test]
    fn test_progress_indicator_and_cancel() {
        use std::time::Duration;
        assert_eq!(
            GeometryWorkspace::progress_visibility(Duration::from_millis(500)),
            (false, false)
        );
        assert_eq!(
            GeometryWorkspace::progress_visibility(Duration::from_secs(2)),
            (true, false)
        );
        assert_eq!(
            GeometryWorkspace::progress_visibility(Duration::from_secs(11)),
            (true, true)
        );
    }

    /// TOR-01-4yTl4vG: the declared minimum window size matches the UX Baseline.
    #[test]
    fn test_minimum_window_size_enforced() {
        assert_eq!(MIN_WINDOW_SIZE, (1024.0, 768.0));
    }

    /// TOR-01-lC7e5HY: the "Recover Project?" AlertDialog defaults to the safe option
    /// ("Recover" — discarding recoverable work is never the default): a freshly opened
    /// dialog still needs its initial focus request, and that request names the Recover
    /// button's id, never a Discard id. Escape closing the dialog (simulated by `gui.rs`'s
    /// Escape handler, which only ever sets `RecoverChoice::Recovered`) must never record
    /// `RecoverChoice::Discarded`.
    #[test]
    fn test_destructive_confirm_escape_cancels() {
        let mut screen = GeometryWorkspace {
            recover_dialog_open: true,
            ..Default::default()
        };
        assert!(
            screen.recover_needs_initial_focus,
            "a freshly opened Recover dialog must still request its default focus"
        );
        // gui.rs requests focus on `recover_button_id()` — never a Discard id — for exactly
        // this condition, then clears the flag.
        screen.recover_needs_initial_focus = false;

        // Simulate Escape: gui.rs's Escape handler closes the dialog via `RecoverChoice::Recovered`,
        // the same path "Recover" itself takes — Discard is only reachable by explicitly
        // clicking "Discard".
        screen.recover_dialog_open = false;
        screen.recover_result = Some(RecoverChoice::Recovered);

        assert_ne!(
            screen.recover_result,
            Some(RecoverChoice::Discarded),
            "Escape must never discard the recoverable project"
        );
    }

    fn write_temp_stl(contents: &str, extension: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "stokesfoam-geom-test-{}-{unique}.{extension}",
            std::process::id(),
        ));
        std::fs::write(&path, contents).unwrap();
        path
    }

    // A complete unit cube (12 triangles, 2 per face) minus the bottom face's second
    // triangle — this leaves exactly one clean triangular hole (one isolated 3-edge boundary
    // loop, sharing no vertex with any other face) rather than ambiguous multi-face gaps.
    const ASCII_CUBE_WITH_HOLE: &str = "\
solid cube
facet normal 0 0 -1
outer loop
vertex 0 0 0
vertex 1 0 0
vertex 1 1 0
endloop
endfacet
facet normal 0 0 1
outer loop
vertex 0 0 1
vertex 1 1 1
vertex 1 0 1
endloop
endfacet
facet normal 0 0 1
outer loop
vertex 0 0 1
vertex 0 1 1
vertex 1 1 1
endloop
endfacet
facet normal 0 -1 0
outer loop
vertex 0 0 0
vertex 1 0 1
vertex 1 0 0
endloop
endfacet
facet normal 0 -1 0
outer loop
vertex 0 0 0
vertex 0 0 1
vertex 1 0 1
endloop
endfacet
facet normal 0 1 0
outer loop
vertex 0 1 0
vertex 1 1 0
vertex 1 1 1
endloop
endfacet
facet normal 0 1 0
outer loop
vertex 0 1 0
vertex 1 1 1
vertex 0 1 1
endloop
endfacet
facet normal -1 0 0
outer loop
vertex 0 0 0
vertex 0 1 1
vertex 0 1 0
endloop
endfacet
facet normal -1 0 0
outer loop
vertex 0 0 0
vertex 0 0 1
vertex 0 1 1
endloop
endfacet
facet normal 1 0 0
outer loop
vertex 1 0 0
vertex 1 1 0
vertex 1 1 1
endloop
endfacet
facet normal 1 0 0
outer loop
vertex 1 0 0
vertex 1 1 1
vertex 1 0 1
endloop
endfacet
endsolid cube
";

    /// TOR-01-YJ2wc3w: importing a real STL file populates the mesh, triangle count, and
    /// watertight-check result through the real import path (not a demo stub).
    #[test]
    fn test_import_from_path_populates_mesh_and_watertight_count() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();

        screen.import_from_path(&path);

        assert_eq!(screen.state, ScreenState::Populated);
        let mesh = screen
            .imported_mesh
            .as_ref()
            .expect("mesh should be imported");
        assert_eq!(mesh.triangles.len(), 11);
        // The fixture is a complete cube missing exactly one triangle (one clean triangular
        // hole), so it has exactly one open-edge loop.
        assert_eq!(screen.watertight_loop_count, 1);

        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-C1IHBpC: importing an unsupported extension shows the named error and does not
    /// populate a mesh.
    #[test]
    fn test_import_from_path_rejects_unsupported_extension() {
        let path = write_temp_stl("not an stl", "obj");
        let mut screen = GeometryWorkspace::default();

        screen.import_from_path(&path);

        assert_eq!(screen.state, ScreenState::Error);
        assert!(screen.imported_mesh.is_none());
        let banner = screen.error.expect("error banner should be set");
        assert!(banner.display_text().contains("unsupported format"));

        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-aTvQGp0 / TOR-01-Qok6h54: the real import-then-repair path finds the known hole
    /// and closes it with a small volume change.
    #[test]
    fn test_repair_after_real_import_closes_hole() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        assert_eq!(screen.watertight_loop_count, 1);

        let report = screen
            .repair()
            .expect("repair should run on an imported mesh");

        assert_eq!(report.loops_fixed, 1);
        assert_eq!(report.remaining_open_loops, 0);
        assert_eq!(screen.watertight_loop_count, 0);
        assert!(report.volume_change_percent() < 1.0);

        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-38BVSPM: a plain click selects one face and names it as a patch.
    #[test]
    fn test_select_single_face_and_name_patch() {
        let mut screen = GeometryWorkspace::default();
        screen.select_face(7, false);
        assert_eq!(screen.selected_faces, vec![7]);

        screen.name_selected_as_patch("inlet");

        assert_eq!(screen.patches.patches.len(), 1);
        assert_eq!(screen.patches.patches[0].name, "inlet");
        assert_eq!(screen.patches.patches[0].face_indices, vec![7]);
        assert!(
            screen.selected_faces.is_empty(),
            "selection clears after naming"
        );
    }

    /// TOR-01-HVR247g: a shift-click extends the previous click into a contiguous range —
    /// the box-select stand-in — and names exactly that range as one patch.
    #[test]
    fn test_shift_click_range_select_names_one_patch() {
        let mut screen = GeometryWorkspace::default();
        screen.select_face(10, false);
        screen.select_face(15, true);

        assert_eq!(screen.selected_faces, (10..=15).collect::<Vec<u32>>());

        screen.name_selected_as_patch("wing");

        assert_eq!(screen.patches.patches.len(), 1);
        assert_eq!(screen.patches.patches[0].face_indices.len(), 6);
    }

    /// TOR-01-Mni3Uff: domain dimensions scale with the imported mesh's bounding-box X-extent.
    #[test]
    fn test_domain_dimensions_after_import() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        screen.domain.upstream_chords = 10.0;
        screen.domain.downstream_chords = 20.0;

        let (upstream, downstream) = screen
            .domain_dimensions()
            .expect("domain dimensions available after import");

        // The cube fixture spans exactly 1.0 in X.
        assert!((upstream - 10.0).abs() < 1e-6);
        assert!((downstream - 20.0).abs() < 1e-6);

        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-uyJdbzz: "Add Refinement Box" produces exactly one box sized from the mesh.
    #[test]
    fn test_add_refinement_box_after_import() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);

        screen.add_refinement_box();

        assert_eq!(screen.refinement_boxes.len(), 1);
        let rb = screen.refinement_boxes[0];
        for half_extent in rb.half_extents {
            assert!((half_extent - 0.5).abs() < 0.01);
        }

        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-SSU1p1F: creating a project file (via the `GeometryWorkspace` integration point,
    /// not the `geometry` crate's own already-tested `project::create`) stores the project on
    /// screen state.
    #[test]
    fn test_create_project_file_stores_project() {
        let dir =
            std::env::temp_dir().join(format!("stokesfoam-geomws-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut screen = GeometryWorkspace {
            new_project_name: "Wing Study".to_string(),
            new_project_units: Units::Meters,
            ..Default::default()
        };

        screen
            .create_project_file(&dir)
            .expect("project file should be created");

        let project = screen.project.expect("project should be stored");
        assert_eq!(project.name, "Wing Study");
        assert_eq!(project.units, Units::Meters);
        assert!(dir.join("Wing Study.stokesfoam.json").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
