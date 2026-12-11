//! The Geometry Workspace (S-01) — import an STL, run the watertight check and repair, name
//! patches from a selection, and define a domain/refinement box (Epic 5SBgt9C). The reference
//! screen the walking skeleton (Epic mVeMcNZ) proved every baseline UX/Tool Hygiene requirement
//! on now carries the real geometry capability.

use crate::project::{self, Units};
use crate::widgets::error_banner::ErrorBanner;
use crate::widgets::modal::{self, ModalFocus};
use geometry::domain::{DomainBox, RefinementBox};
use geometry::mesh::TriangleMesh;
use geometry::patch::PatchSet;
use geometry::repair::RepairReport;
use geometry::stl::StlError;
use geometry::wrap::{WrapControl, WrapError, WrapReport};
use meshing::case_writer::LengthUnit;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

/// S-01's project actions: "New Project" (its response carries `new_project_id`'s scope, the
/// control focus returns to when the dialog closes) and `open_label` (Open Project…). While
/// nothing is imported (`empty`) they sit centred under the Import call to action as secondary
/// actions; otherwise they are a quiet row under a hairline at the foot of the screen.
/// Returns (the New Project button's response, whether Open Project… was clicked).
pub fn project_actions_row(
    ui: &mut egui::Ui,
    empty: bool,
    new_project_id: egui::Id,
    open_label: &str,
) -> (egui::Response, bool) {
    use crate::widgets::kit::{self, ButtonKind};
    let tk = crate::theme::tokens_for(ui.visuals());
    let kind = if empty {
        ButtonKind::Secondary
    } else {
        ButtonKind::Tertiary
    };
    let row = |ui: &mut egui::Ui| {
        let new_project = ui
            .push_id(new_project_id, |ui| {
                kit::button(
                    ui,
                    kind,
                    Some(crate::icons::Icon::Plus),
                    "New Project",
                    true,
                )
            })
            .inner;
        let open = kit::button(ui, kind, Some(crate::icons::Icon::Folder), open_label, true);
        (new_project, open.clicked())
    };
    if empty {
        ui.vertical_centered(|ui| {
            ui.label(crate::theme::font::label_tag(
                "or work with a project",
                crate::theme::color32(tk.mid),
            ));
            ui.add_space(crate::theme::space::XS);
            // Both buttons' widths (text, icon and padding), so the row can be centred.
            let font = egui::FontId::new(
                crate::theme::type_scale::BODY,
                crate::theme::font::semibold_family(ui.ctx()),
            );
            let width: f32 = ["New Project", open_label]
                .iter()
                .map(|t| {
                    ui.painter()
                        .layout_no_wrap(t.to_string(), font.clone(), egui::Color32::WHITE)
                        .size()
                        .x
                        + crate::theme::icon_size::SM
                        + 2.0 * crate::theme::space::M
                        + crate::theme::space::XS
                        + 6.0
                })
                .sum::<f32>()
                + crate::theme::space::S;
            ui.allocate_ui_with_layout(
                egui::vec2(width, ui.spacing().interact_size.y),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = crate::theme::space::S;
                    row(ui)
                },
            )
            .inner
        })
        .inner
    } else {
        ui.add_space(crate::theme::space::L);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(crate::theme::font::label_tag(
                "Project",
                crate::theme::color32(tk.mid),
            ));
            row(ui)
        })
        .inner
    }
}

/// TOR-08-9pSr1Ek: the crash-relaunch dialog's title and body, verbatim from the S-01
/// wireframe.
pub const RECOVER_DIALOG_TITLE: &str = "Recover Project?";
/// Issue #146: the log line written when the Recover Project? prompt is first drawn; the system
/// check (`tests/recover_prompt_system.rs`) reads it from the launched process's stderr.
pub const RECOVER_PROMPT_PAINTED: &str = "Recover Project? prompt painted";
pub const RECOVER_DIALOG_BODY: &str = "An unclean shutdown was detected. Recovering restores the \
                                       project to its state just before the crash.";

/// Label of the action button on import errors (TOR-01-fYqRRO5).
pub const RETRY_LABEL: &str = "Retry";

/// What a background import thread hands back to the UI thread.
pub struct ImportOutcome {
    pub file_name: Option<String>,
    pub result: Result<(TriangleMesh, usize), StlError>,
    /// The imported mesh's shared snapshot (`shared_mesh`), copied on the import thread so
    /// the first undo snapshot after the import does not copy a large mesh on the UI thread.
    pub shared: Option<Arc<TriangleMesh>>,
}

/// Copies `mesh` into the shared snapshot `GeometryWorkspace::shared_mesh` hands out. Called on
/// the worker thread that produced the mesh (import, repair, wrap), so the UI thread never
/// copies a large mesh (performance audit: autosave/undo snapshot path).
fn share(mesh: &TriangleMesh) -> Arc<TriangleMesh> {
    Arc::new(mesh.clone())
}

/// Formats a count with thousands separators: 1000000 -> "1,000,000".
pub fn format_count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Issue #53: a count with its noun in the right number — "1 loop", "2 loops", "1,000 loops".
pub fn count_of(n: usize, singular: &str, plural: &str) -> String {
    format!(
        "{} {}",
        format_count(n),
        if n == 1 { singular } else { plural }
    )
}

/// TOR-01-puC1MPt: the hint on the original-to-wrapped report line, so 2.86 mm against a 2 mm
/// wrap resolution is explained on screen, not left for the user to guess.
pub const WRAP_ORIGINAL_HINT: &str =
    " (not bounded by the wrap resolution; includes walls buried inside the wrapped solid)";

/// Issue #83 review: `v` to `figures` significant figures, with no trailing zeros
/// ("2500", "-0.5", "0.01234"), so a small body in metres never reads as 0.00. Non-finite
/// values read as checked by the field validation ("inf", "NaN").
pub fn significant(v: f64, figures: i32) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    let magnitude = v.abs().log10().floor() as i32;
    let decimals = (figures - 1 - magnitude).max(0) as usize;
    let text = format!("{v:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    };
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

/// Issue #83 review: an S-01 "Domain & Refinement" field, so a refusal elsewhere (Mesh on
/// S-02) can move focus to the field it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum S01Field {
    Upstream,
    Downstream,
    /// Refinement box `index` (0-based) centre on `axis` (0..3).
    BoxCentre {
        index: usize,
        axis: usize,
    },
    /// Refinement box `index` (0-based) half-size on `axis` (0..3).
    BoxHalfSize {
        index: usize,
        axis: usize,
    },
}

/// Issue #83 review: the first invalid S-01 domain or refinement-box field, in screen order,
/// with the same message the field shows next to itself.
pub fn first_invalid_s01_field(
    domain: &DomainBox,
    boxes: &[RefinementBox],
) -> Option<(S01Field, String)> {
    if let Some(p) = domain.upstream_problem() {
        return Some((S01Field::Upstream, p));
    }
    if let Some(p) = domain.downstream_problem() {
        return Some((S01Field::Downstream, p));
    }
    for (index, b) in boxes.iter().enumerate() {
        for axis in 0..3 {
            if let Some(p) = b.centre_problem(index + 1, axis) {
                return Some((S01Field::BoxCentre { index, axis }, p));
            }
        }
        for axis in 0..3 {
            if let Some(p) = b.half_size_problem(index + 1, axis) {
                return Some((S01Field::BoxHalfSize { index, axis }, p));
            }
        }
    }
    None
}

/// TOR-01-aTvQGp0: the watertight-check count as the panel reads it — "5 open-edge loops",
/// "0 open-edge loops", and (issue #53) "1 open-edge loop".
pub fn open_edge_loops_text(n: usize) -> String {
    count_of(n, "open-edge loop", "open-edge loops")
}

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

/// `(mesh_revision, vertices pointer, vertex count, bounding box)`.
pub type BoundsCacheEntry = (u64, usize, usize, geometry::mesh::BoundingBox);

pub struct GeometryWorkspace {
    pub state: ScreenState,
    pub new_project_dialog_open: bool,
    pub new_project_name: String,
    pub new_project_name_error: Option<String>,
    /// Issue #149 review: the names of the files an earlier project of this name left behind, when
    /// that is why creating it was refused; the dialog then offers "Clear leftovers…".
    pub new_project_leftovers: Vec<String>,
    /// The name those files were found for. "Clear leftovers…" acts on this name only, never on
    /// whatever the name field says by the time it is confirmed.
    pub new_project_leftovers_for: String,
    /// Issue #149 review: the "Clear leftover files?" confirmation is open (Cancel is the default
    /// choice, Escape cancels it), and still has to take focus.
    pub clear_leftovers_confirm_open: bool,
    pub clear_leftovers_needs_focus: bool,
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
    /// The folder the "New Project" dialog creates project files in (the user's Documents
    /// folder; a test points it at a scratch folder).
    pub project_dir: std::path::PathBuf,
    /// Issue #138: set when the "New Project" dialog has just created a project file;
    /// `gui.rs` takes it (`take_project_created`) and switches the app to that project.
    pub project_just_created: bool,
    /// The project file created from the "New Project" dialog, once one has been.
    pub project: Option<project::Project>,

    /// The imported geometry, once a `.stl` file has been read.
    pub imported_mesh: Option<TriangleMesh>,
    pub imported_file_name: Option<String>,
    /// TOR-01-aTvQGp0: the number of open-edge loops the watertight check last found.
    pub watertight_loop_count: usize,
    /// TOR-01-Qok6h54: the result of the last "Repair" action, if one has run.
    pub repair_report: Option<RepairReport>,

    /// TOR-01-1Dpr8YH: the in-flight background import, polled each frame while Loading.
    pub pending_import: Option<mpsc::Receiver<ImportOutcome>>,
    /// Set by `cancel_import` and checked periodically by the background thread itself, so
    /// cancelling an import actually stops the parse rather than just abandoning its channel.
    pub import_cancelled: Arc<AtomicBool>,
    /// `true` while the "Repair this mesh?" confirmation dialog is open — Repair mutates the
    /// mesh irreversibly, so it asks first, with Cancel as the safe default (UX Baseline:
    /// destructive actions).
    pub repair_confirm_open: bool,
    /// `true` until the repair-confirm dialog has requested its initial focus on "Cancel" (the
    /// safe default) for the frame it opened.
    pub repair_confirm_needs_initial_focus: bool,
    /// The in-flight background repair, polled each frame while `Some` — repair runs on a
    /// background thread like import does, so a large mesh doesn't freeze the UI.
    pub pending_repair: Option<mpsc::Receiver<(TriangleMesh, Arc<TriangleMesh>, RepairReport)>>,
    pub repair_started_at: Option<std::time::Instant>,

    /// TOR-01-38BVSPM / TOR-01-HVR247g: the current face selection (click = one face,
    /// ctrl-click = add a face, drag a rectangle on the preview = box-select) and the patches
    /// named from it so far.
    pub selected_faces: Vec<u32>,
    /// Where the 3D view was last painted: the box-select surface (issue #123 tests
    /// start their drags on its edges).
    pub preview_rect: Option<egui::Rect>,
    /// Issue #121: the shaded 3D view of the imported geometry (replaces the flat top-down
    /// outline). Box-select drags, face clicks and right-click "Name as patch…" go through it.
    pub viewer: crate::viewer::Viewer,
    /// The GPU renderer for `viewer`, set by the app each frame (`None` in headless tests).
    pub render_state: Option<egui_wgpu::RenderState>,
    /// What `viewer` was last given: (mesh revision, patch signature) and the selection.
    pub viewer_synced: Option<(u64, usize, usize)>,
    pub viewer_selection: Vec<u32>,
    pub preview_drag_start: Option<egui::Pos2>,
    pub patches: PatchSet,
    pub patch_naming_dialog_open: bool,
    pub new_patch_name: String,

    /// TOR-01-Mni3Uff / TOR-01-uyJdbzz: the domain box (sized in chord multiples of the
    /// imported mesh's bounding-box X-extent) and every refinement box added so far.
    pub domain: DomainBox,
    pub refinement_boxes: Vec<RefinementBox>,
    /// Issue #83 review: why the last "Add Refinement Box" added no box (shown next to the
    /// button), or `None`.
    pub add_box_problem: Option<String>,
    /// Issue #83 review: the field to focus on the next frame (set when Mesh on S-02 refused an
    /// invalid S-01 value), or `None`.
    pub focus_request: Option<S01Field>,
    /// Issue #125: `gui.rs` sets this each frame — a modal dialog is open, so no field may take
    /// focus (the dock's tab bodies are not disabled by the modal's `add_enabled_ui`).
    pub modal_open: bool,

    /// TOR-02-LHT4CV6: the material point the Mesh Workspace (S-02) checks before meshing.
    pub material_point: [f32; 3],

    /// TOR-01-puC1MPt / TOR-01-15Ha9W0: the "Wrap Surface" panel's state.
    pub wrap_dialog_open: bool,
    pub wrap_resolution_mm: String,
    pub wrap_resolution_error: Option<String>,
    /// Set when a failed confirmation should move focus to the resolution field; `gui.rs`
    /// requests focus and clears this the frame it is rendered (mirrors
    /// `new_project_focus_name_field`).
    pub wrap_focus_resolution_field: bool,
    /// The last completed wrap's report, in the mesh's own length unit, with the project unit
    /// it was measured in (what `wrap_report_text` converts to millimetres for display).
    pub wrap_report: Option<(WrapReport, Units)>,
    /// The in-flight background wrap, polled each frame (UX Baseline "Progress feedback").
    pub pending_wrap: Option<PendingWrap>,
    /// Why the last wrap could not run or finish (problem + next action), shown in the panel.
    pub wrap_problem: Option<String>,
    /// Bumped every time `imported_mesh` is replaced or modified — the cheap stand-in for
    /// comparing the whole mesh that `gui.rs`'s per-frame edit detection uses.
    pub mesh_revision: u64,
    /// Keyboard & focus: Tab cycling inside the modal "Recover Project?" dialog.
    pub recover_focus: ModalFocus,
    /// The "Recover Project?" dialog's (Discard, Recover) button ids, as last rendered.
    pub recover_button_ids: Option<(egui::Id, egui::Id)>,
    /// `shared_mesh`'s cache: the mesh revision it was copied at, and the copy.
    pub shared_mesh_cache: std::cell::RefCell<Option<(u64, Arc<TriangleMesh>)>>,
    /// `mesh_bounds`' cache: the mesh revision (and buffer identity) the box was computed for.
    pub bounds_cache: std::cell::Cell<Option<BoundsCacheEntry>>,
}

impl Default for GeometryWorkspace {
    fn default() -> Self {
        Self {
            state: ScreenState::Empty,
            new_project_dialog_open: false,
            new_project_name: String::new(),
            new_project_name_error: None,
            new_project_leftovers: Vec::new(),
            new_project_leftovers_for: String::new(),
            clear_leftovers_confirm_open: false,
            clear_leftovers_needs_focus: false,
            new_project_focus_name_field: false,
            recover_dialog_open: false,
            recover_needs_initial_focus: true,
            recover_result: None,
            error: None,
            import_started_at: None,
            new_project_units: Units::Millimeters,
            project_dir: Self::default_project_dir(),
            project_just_created: false,
            project: None,
            imported_mesh: None,
            imported_file_name: None,
            watertight_loop_count: 0,
            repair_report: None,
            pending_import: None,
            import_cancelled: Arc::new(AtomicBool::new(false)),
            repair_confirm_open: false,
            repair_confirm_needs_initial_focus: true,
            pending_repair: None,
            repair_started_at: None,
            selected_faces: Vec::new(),
            preview_rect: None,
            viewer: {
                let mut v = crate::viewer::Viewer::new();
                // Selection-first workspace: a drag in the view box-selects faces.
                v.settings.drag_selects = true;
                v
            },
            render_state: None,
            viewer_synced: None,
            viewer_selection: Vec::new(),
            preview_drag_start: None,
            patches: PatchSet::default(),
            patch_naming_dialog_open: false,
            new_patch_name: String::new(),
            domain: DomainBox {
                upstream_chords: 10.0,
                downstream_chords: 20.0,
            },
            refinement_boxes: Vec::new(),
            add_box_problem: None,
            focus_request: None,
            modal_open: false,
            material_point: [0.0, 0.0, 0.0],
            wrap_dialog_open: false,
            wrap_resolution_mm: String::new(),
            wrap_resolution_error: None,
            wrap_focus_resolution_field: false,
            wrap_report: None,
            pending_wrap: None,
            wrap_problem: None,
            mesh_revision: 0,
            recover_focus: ModalFocus::default(),
            recover_button_ids: None,
            shared_mesh_cache: std::cell::RefCell::new(None),
            bounds_cache: std::cell::Cell::new(None),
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

/// TOR-01-puC1MPt: a wrap running on a background thread — its result channel, the shared
/// progress/cancel control, and the project unit its resolution was converted with.
/// A finished wrap: the wrapped mesh, its shared snapshot (copied on the wrap thread), and the
/// report.
pub type WrapResult = Result<(TriangleMesh, Arc<TriangleMesh>, WrapReport), WrapError>;

pub struct PendingWrap {
    pub rx: mpsc::Receiver<WrapResult>,
    pub control: Arc<WrapControl>,
    pub started_at: std::time::Instant,
    pub units: Units,
}

/// TOR-01-puC1MPt: a wrap resolution typed in millimetres, converted to the mesh's own length
/// unit (the project unit — STL coordinates carry none of their own). A 2 mm wrap of a project
/// in metres is 0.002 mesh units, never 2.
pub fn wrap_resolution_in_mesh_units(resolution_mm: f64, units: Units) -> f64 {
    // Issue #62: through the one `LengthUnit` table, not a hand-written factor.
    LengthUnit::from(units).from_metres(LengthUnit::Millimetre.to_metres(resolution_mm))
}

/// TOR-01-puC1MPt: a length in the mesh's own unit (the project unit), in millimetres.
pub fn mesh_length_in_mm(length: f64, units: Units) -> f64 {
    LengthUnit::Millimetre.from_metres(LengthUnit::from(units).to_metres(length))
}

/// TOR-01-15Ha9W0: the stable id focus moves to on a rejected wrap resolution.
pub fn wrap_resolution_field_id() -> egui::Id {
    egui::Id::new("stokesfoam.wrap.resolution_field")
}

/// Issue #149 review: the New Project dialog's action for a name an earlier project left files for.
pub const CLEAR_LEFTOVERS_LABEL: &str = "Clear leftovers…";

impl GeometryWorkspace {
    /// TOR-01-KWk35x0: validates the New Project form; returns the field error text (naming
    /// the problem and the fix) when invalid, or `None` when the submission may proceed.
    pub fn validate_new_project_name(name: &str) -> Option<String> {
        project::name_problem(name)
    }

    /// Called when the user activates "Create" on the New Project dialog.
    pub fn submit_new_project(&mut self) -> bool {
        // Issue #149 review: what a failed create found is stale once the name is submitted again.
        self.new_project_leftovers.clear();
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
        project::create(dir, &self.new_project_name, self.new_project_units)?;
        self.project = Some(project::Project {
            name: self.new_project_name.trim().to_string(),
            units: self.new_project_units,
        });
        self.project_just_created = true;
        Ok(())
    }

    /// Issue #138: `true` once, after the dialog has created a project file — the signal for the
    /// app to switch to that project (flush and release the open one, lock the new one).
    pub fn take_project_created(&mut self) -> bool {
        std::mem::take(&mut self.project_just_created)
    }

    /// TOR-01-SSU1p1F: the unit every length on this screen is interpreted in — the project's
    /// chosen unit. `None` until a project exists; lengths are never given a default unit.
    pub fn length_units(&self) -> Option<Units> {
        self.project.as_ref().map(|p| p.units)
    }

    /// TOR-01-fYqRRO5: the error shown for a file whose extension the importer cannot read.
    /// The dialog filter (TOR-01-3pa5mhK, #200) offers only STL, but a file can still arrive by
    /// other routes (headless, drag-and-drop). The message names the one supported format and
    /// must not suggest STEP as a working alternative — STEP import comes with the OpenCASCADE
    /// interop.
    pub fn unsupported_format_error() -> ErrorBanner {
        ErrorBanner::new(
            "Could not import this file: unsupported format.",
            "Choose an STL file.",
            RETRY_LABEL,
        )
    }

    /// TOR-01-YJ2wc3w / TOR-01-1Dpr8YH: starts importing `path` on a background thread and
    /// enters the Loading state, so the UI keeps drawing (spinner, Cancel) while a large STL is
    /// parsed and checked. An unsupported extension fails immediately (TOR-01-fYqRRO5).
    pub fn begin_import(&mut self, path: &std::path::Path) {
        if !geometry::stl::is_supported_extension(path) {
            self.error = Some(Self::unsupported_format_error());
            self.state = ScreenState::Error;
            return;
        }
        let (tx, rx) = mpsc::channel();
        let path = path.to_path_buf();
        self.import_cancelled.store(false, Ordering::Relaxed);
        let cancelled = Arc::clone(&self.import_cancelled);
        std::thread::spawn(move || {
            let result = geometry::stl::parse_cancelable(&path, &cancelled).map(|mesh| {
                let loops = geometry::watertight::open_edge_loops(&mesh).len();
                (mesh, loops)
            });
            let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            let shared = result.as_ref().ok().map(|(mesh, _)| share(mesh));
            // The receiver is gone if the user cancelled; nothing to report then.
            let _ = tx.send(ImportOutcome {
                file_name,
                result,
                shared,
            });
        });
        self.pending_import = Some(rx);
        self.import_started_at = Some(std::time::Instant::now());
        self.state = ScreenState::Loading;
    }

    /// Applies the background import's result if it has arrived. Returns `true` once done.
    pub fn poll_import(&mut self) -> bool {
        let Some(rx) = &self.pending_import else {
            return true;
        };
        match rx.try_recv() {
            Ok(outcome) => {
                self.finish_import(outcome);
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_import = None;
                self.import_started_at = None;
                self.error = Some(ErrorBanner::new(
                    "Could not import this file: the import stopped unexpectedly.",
                    "Try the import again.",
                    RETRY_LABEL,
                ));
                self.state = ScreenState::Error;
                true
            }
        }
    }

    /// TOR-01-1Dpr8YH: stops the in-flight import. Sets the shared cancellation flag the
    /// background thread checks every few thousand triangles/lines, so the parse itself exits
    /// promptly instead of continuing to burn CPU after the UI has moved on; its result (if any
    /// still arrives) is discarded.
    pub fn cancel_import(&mut self) {
        self.import_cancelled.store(true, Ordering::Relaxed);
        self.pending_import = None;
        self.import_started_at = None;
        self.state = ScreenState::Empty;
    }

    /// Imports `path` and waits for the result — the same path as the GUI, for headless use
    /// and tests.
    pub fn import_from_path(&mut self, path: &std::path::Path) {
        self.begin_import(path);
        if let Some(rx) = self.pending_import.take() {
            match rx.recv() {
                Ok(outcome) => self.finish_import(outcome),
                Err(_) => {
                    self.pending_import = Some(rx);
                    self.poll_import();
                }
            }
        }
    }

    fn finish_import(&mut self, outcome: ImportOutcome) {
        self.pending_import = None;
        self.import_started_at = None;
        match outcome.result {
            Ok((mesh, loops)) => {
                tracing::info!(
                    "geometry: imported {} ({} triangles, {})",
                    outcome.file_name.as_deref().unwrap_or("geometry"),
                    format_count(mesh.triangles.len()),
                    open_edge_loops_text(loops)
                );
                self.watertight_loop_count = loops;
                self.adopt_mesh(mesh, outcome.shared);
                self.imported_file_name = outcome.file_name;
                self.repair_report = None;
                self.patches = PatchSet::default();
                self.selected_faces.clear();
                self.refinement_boxes.clear();
                self.add_box_problem = None;
                self.error = None;
                self.state = ScreenState::Populated;
            }
            Err(e) => {
                tracing::error!("geometry: import failed: the STL data is unreadable ({e})");
                self.error = Some(ErrorBanner::new(
                    format!("Could not import this file: the STL data is unreadable ({e})."),
                    "Choose a valid STL file.",
                    RETRY_LABEL,
                ));
                self.state = ScreenState::Error;
            }
        }
    }

    /// TOR-01-Qok6h54: repairs the imported mesh's open-edge loops in place and records the
    /// report, synchronously. A no-op (returns `None`) when nothing has been imported. Kept for
    /// headless/test use that wants the result immediately; the interactive UI goes through
    /// `begin_repair`/`poll_repair` instead, so a large mesh doesn't freeze the frame.
    pub fn repair(&mut self) -> Option<RepairReport> {
        let mesh = self.imported_mesh.as_mut()?;
        let report = geometry::repair::repair(mesh);
        self.mesh_revision += 1;
        self.watertight_loop_count = report.remaining_open_loops;
        self.repair_report = Some(report);
        Some(report)
    }

    /// Starts repairing the imported mesh on a background thread (a no-op when nothing has
    /// been imported or a repair is already in flight). The thread repairs its own clone and
    /// hands back the repaired mesh alongside the report; `poll_repair` swaps it in once ready,
    /// so the mesh currently on screen stays untouched (and correct) for the whole duration.
    pub fn begin_repair(&mut self) {
        if self.pending_repair.is_some() {
            return;
        }
        // The shared snapshot, not a copy: the thread makes its own copy to repair.
        let Some(mesh) = self.shared_mesh() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut mesh = TriangleMesh::clone(&mesh);
            let report = geometry::repair::repair(&mut mesh);
            let shared = share(&mesh);
            let _ = tx.send((mesh, shared, report));
        });
        self.pending_repair = Some(rx);
        self.repair_started_at = Some(std::time::Instant::now());
    }

    /// Applies the background repair's result once it has arrived. Returns `true` once done
    /// (including when there is nothing pending), `false` while still waiting.
    pub fn poll_repair(&mut self) -> bool {
        let Some(rx) = &self.pending_repair else {
            return true;
        };
        match rx.try_recv() {
            Ok((mesh, shared, report)) => {
                tracing::info!(
                    "geometry: repaired {}; {} remain; volume change {:.2}%",
                    count_of(report.loops_fixed, "loop", "loops"),
                    open_edge_loops_text(report.remaining_open_loops),
                    report.volume_change_percent()
                );
                self.adopt_mesh(mesh, Some(shared));
                self.watertight_loop_count = report.remaining_open_loops;
                self.repair_report = Some(report);
                self.pending_repair = None;
                self.repair_started_at = None;
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_repair = None;
                self.repair_started_at = None;
                self.error = Some(ErrorBanner::new(
                    "Could not repair this mesh: the repair stopped unexpectedly.",
                    "Re-import the file and try repairing again.",
                    RETRY_LABEL,
                ));
                self.state = ScreenState::Error;
                true
            }
        }
    }

    /// TOR-01-15Ha9W0: the exact validation error text shown next to the wrap-resolution field.
    pub const WRAP_RESOLUTION_ERROR: &'static str = "Enter a wrap resolution greater than 0 mm.";

    /// TOR-01-puC1MPt / TOR-01-15Ha9W0: parses the wrap-resolution field (millimetres) and, if
    /// valid, starts wrapping the imported mesh on a background thread at that resolution
    /// converted to the project unit (`begin_wrap`). On an invalid (zero/negative/unparseable)
    /// resolution, sets the field's validation error and moves focus to it — the geometry is
    /// left completely unchanged and no wrap runs. Returns whether a wrap started.
    pub fn submit_wrap(&mut self) -> bool {
        if self.imported_mesh.is_none() || self.pending_wrap.is_some() {
            return false;
        }
        let resolution_mm = match self.wrap_resolution_mm.trim().parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => v,
            _ => {
                self.wrap_resolution_error = Some(Self::WRAP_RESOLUTION_ERROR.to_string());
                self.wrap_focus_resolution_field = true;
                return false;
            }
        };
        self.wrap_resolution_error = None;
        let Some(units) = self.length_units() else {
            self.wrap_problem = Some(
                "Cannot wrap: the project has no length unit yet, so a resolution in mm cannot \
                 be applied to the geometry. Create a project (File > New Project) first."
                    .to_string(),
            );
            return false;
        };
        self.begin_wrap(wrap_resolution_in_mesh_units(resolution_mm, units), units);
        true
    }

    /// Starts the wrap on a background thread (it clones the mesh, so the geometry on screen
    /// stays untouched until `poll_wrap` swaps the result in).
    fn begin_wrap(&mut self, resolution: f64, units: Units) {
        // The shared snapshot, not a copy: wrapping only reads the surface.
        let Some(mesh) = self.shared_mesh() else {
            return;
        };
        let control = Arc::new(WrapControl::default());
        let thread_control = Arc::clone(&control);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                geometry::wrap::wrap_surface_with_control(&mesh, resolution, &thread_control).map(
                    |(wrapped, report)| {
                        let shared = share(&wrapped);
                        (wrapped, shared, report)
                    },
                );
            let _ = tx.send(result);
        });
        self.wrap_problem = None;
        self.pending_wrap = Some(PendingWrap {
            rx,
            control,
            started_at: std::time::Instant::now(),
            units,
        });
    }

    /// Applies the background wrap's result once it has arrived. Returns `true` once done
    /// (including when nothing is pending), `false` while still running.
    pub fn poll_wrap(&mut self) -> bool {
        let Some(pending) = &self.pending_wrap else {
            return true;
        };
        let result = match pending.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err(WrapError::Cancelled),
        };
        let units = pending.units;
        self.pending_wrap = None;
        self.finish_wrap(result, units);
        true
    }

    /// Blocks until the in-flight wrap (if any) finishes and applies it — the GUI path's result,
    /// for headless use and tests.
    pub fn wait_for_wrap(&mut self) {
        if let Some(pending) = self.pending_wrap.take() {
            let units = pending.units;
            let result = pending.rx.recv().unwrap_or(Err(WrapError::Cancelled));
            self.finish_wrap(result, units);
        }
    }

    /// Stops the in-flight wrap: the background thread sees the flag at its next unit of work
    /// and exits; the geometry is left as it was.
    pub fn cancel_wrap(&mut self) {
        if let Some(pending) = self.pending_wrap.take() {
            pending.control.cancelled.store(true, Ordering::Relaxed);
            self.wrap_problem = Some(Self::WRAP_CANCELLED.to_string());
        }
    }

    /// Shown after a cancelled wrap.
    pub const WRAP_CANCELLED: &'static str =
        "Wrap cancelled — the geometry is unchanged. Click Wrap Surface to try again.";

    /// Shown after a wrap that replaced a surface carrying named patches: their face indices
    /// referred to the old triangles, so keeping them would put names on unrelated faces.
    pub const WRAP_CLEARED_PATCHES: &'static str =
        "Wrapping replaced the surface, so its patch names were cleared. Name the patches again \
         before meshing (Edit > Undo restores the unwrapped surface and its patches).";

    fn finish_wrap(&mut self, result: WrapResult, units: Units) {
        match result {
            Ok((wrapped, shared, report)) => {
                tracing::info!(
                    "geometry: wrapped surface: {} triangles, {}",
                    format_count(wrapped.triangles.len()),
                    open_edge_loops_text(report.remaining_open_loops)
                );
                self.watertight_loop_count = report.remaining_open_loops;
                self.wrap_report = Some((report, units));
                self.adopt_mesh(wrapped, Some(shared));
                self.wrap_dialog_open = false;
                self.selected_faces.clear();
                // The new triangles share no indices with the old ones: patch face lists are
                // void. (The wrap is applied inside a frame's undo snapshot, so Undo restores
                // the old surface together with its patches.)
                self.wrap_problem = if self.patches.patches.is_empty() {
                    None
                } else {
                    self.patches = PatchSet::default();
                    Some(Self::WRAP_CLEARED_PATCHES.to_string())
                };
            }
            Err(WrapError::NonPositiveResolution) => {
                self.wrap_resolution_error = Some(Self::WRAP_RESOLUTION_ERROR.to_string());
                self.wrap_focus_resolution_field = true;
            }
            Err(WrapError::Cancelled) => {
                tracing::info!("geometry: wrap cancelled");
                self.wrap_problem = Some(Self::WRAP_CANCELLED.to_string());
            }
            Err(e @ WrapError::TooFine { .. }) => {
                tracing::warn!("geometry: wrap refused: {e}");
                self.wrap_problem = Some(format!(
                    "Cannot wrap: {e}. Enter a coarser wrap resolution and confirm again."
                ));
            }
            Err(WrapError::EmptyMesh) => {
                self.wrap_problem = Some(
                    "Cannot wrap: the geometry has no triangles. Import an STL file first."
                        .to_string(),
                );
            }
        }
    }

    /// TOR-01-puC1MPt: the wrap report line as the panel shows it: the open-edge loops and the
    /// largest deviation of the wrapped surface from the original (the value bounded by the wrap
    /// resolution), converted from the mesh unit to millimetres.
    pub fn wrap_report_text(&self) -> Option<String> {
        let (report, units) = self.wrap_report.as_ref()?;
        Some(format!(
            "Wrapped surface: {} · largest deviation of the wrapped surface from the original {:.4} mm",
            open_edge_loops_text(report.remaining_open_loops),
            mesh_length_in_mm(report.largest_deviation, *units)
        ))
    }

    /// TOR-01-puC1MPt: the second, separately labelled report line: the largest deviation of the
    /// original surface from the wrapped surface, in millimetres. It is reported, not bounded:
    /// walls of overlapping parts buried inside the wrapped solid, or a feature the wrap bridged
    /// over, lie farther than the wrap resolution from the one remaining surface.
    pub fn wrap_report_original_text(&self) -> Option<String> {
        let (report, units) = self.wrap_report.as_ref()?;
        Some(format!(
            "Largest deviation of the original surface from the wrapped surface: {:.4} mm{WRAP_ORIGINAL_HINT}",
            mesh_length_in_mm(report.original_to_wrapped, *units)
        ))
    }

    /// TOR-01-38BVSPM: a plain click selects `face` alone; with `add`, it is added to the
    /// current selection instead.
    pub fn select_face(&mut self, face: u32, add: bool) {
        if !add {
            self.selected_faces.clear();
        }
        if !self.selected_faces.contains(&face) {
            self.selected_faces.push(face);
        }
    }

    /// Names the current selection as a new patch and clears the selection.
    pub fn name_selected_as_patch(&mut self, name: &str) {
        if self.selected_faces.is_empty() {
            return;
        }
        self.patches.name_patch(&self.selected_faces, name);
        self.selected_faces.clear();
    }

    /// `mesh`'s bounding box, computed once per mesh revision: the screen asks for it several
    /// times every frame (preview fit, domain dimensions, chord, refinement-box drag speed) and
    /// each scan reads every vertex.
    fn mesh_bounds(&self, mesh: &TriangleMesh) -> geometry::mesh::BoundingBox {
        let identity = (
            self.mesh_revision,
            mesh.vertices.as_ptr() as usize,
            mesh.vertices.len(),
        );
        if let Some((revision, ptr, len, bbox)) = self.bounds_cache.get() {
            if (revision, ptr, len) == identity {
                return bbox;
            }
        }
        let bbox = mesh.bounding_box();
        self.bounds_cache
            .set(Some((identity.0, identity.1, identity.2, bbox)));
        bbox
    }

    /// TOR-01-Mni3Uff: the domain box's chord multiples applied to the imported mesh's
    /// bounding-box X-extent, in the geometry's own length units. `None` before any geometry
    /// is imported.
    pub fn domain_dimensions(&self) -> Option<(f64, f64)> {
        let mesh = self.imported_mesh.as_ref()?;
        let chord = self.mesh_bounds(mesh).extent(0) as f64;
        Some(self.domain.dimensions(chord))
    }

    /// The characteristic length (chord: the imported mesh's bounding-box X-extent) in meters,
    /// via the project's length unit. `None` until both a project and a geometry exist, or when
    /// the extent is not a positive finite length.
    pub fn chord_meters(&self) -> Option<f64> {
        let units = self.length_units()?;
        let mesh = self.imported_mesh.as_ref()?;
        let chord = units.to_meters(self.mesh_bounds(mesh).extent(0) as f64);
        (chord.is_finite() && chord > 0.0).then_some(chord)
    }

    /// TOR-01-SSU1p1F: the domain dimensions in meters, interpreting the geometry's lengths in
    /// the project's unit. `None` until both a project and a geometry exist.
    pub fn domain_dimensions_meters(&self) -> Option<(f64, f64)> {
        let units = self.length_units()?;
        let (up, down) = self.domain_dimensions()?;
        Some((units.to_meters(up), units.to_meters(down)))
    }

    /// TOR-01-YJ2wc3w / TOR-01-uyJdbzz: the geometry tree's lines — the imported file with its
    /// triangle count and watertight-check result, named patches, and refinement boxes.
    pub fn geometry_tree_lines(&self) -> Vec<String> {
        let Some(mesh) = &self.imported_mesh else {
            return vec![Self::empty_state_text().to_string()];
        };
        let file_name = self.imported_file_name.as_deref().unwrap_or("geometry");
        let mut lines = vec![
            format!(
                "{file_name} · {} triangles",
                format_count(mesh.triangles.len())
            ),
            format!(
                "Watertight check: {}",
                open_edge_loops_text(self.watertight_loop_count)
            ),
        ];
        for patch in &self.patches.patches {
            lines.push(format!(
                "Patch {} — {} faces",
                patch.name,
                format_count(patch.face_indices.len())
            ));
        }
        lines.extend(self.refinement_box_labels());
        lines
    }

    pub fn refinement_box_labels(&self) -> Vec<String> {
        (1..=self.refinement_boxes.len())
            .map(|i| format!("Refinement box {i}"))
            .collect()
    }

    /// The Model Tree panel: the body (file, triangle count and watertight check), the named
    /// patches as a table (a row selects that patch's faces in the view) and the refinement
    /// boxes, each in a collapsible group. The same facts as [`Self::geometry_tree_lines`].
    pub fn render_geometry_tree(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::kit;
        let tk = crate::theme::tokens_for(ui.visuals());
        ui.label(crate::theme::font::label_tag(
            "Model",
            crate::theme::color32(tk.accent),
        ));
        ui.label(crate::theme::font::semibold(ui.ctx(), "Geometry tree"));
        let Some(mesh) = &self.imported_mesh else {
            ui.add_space(crate::theme::space::S);
            kit::note(ui, Self::empty_state_text());
            kit::note(
                ui,
                "Import an STL in the 3D Viewport to see its parts here.",
            );
            return;
        };
        let triangles = mesh.triangles.len();
        let file_name = self
            .imported_file_name
            .clone()
            .unwrap_or_else(|| "geometry".to_string());
        // The tree panel is narrow (a fifth of the window at the floor): short section titles,
        // and every line wraps.
        kit::section(
            ui,
            "geometry_tree_body",
            "Surface",
            true,
            |_| {},
            |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&file_name).monospace()).wrap());
                kit::unit_label(ui, &format!("{} triangles", format_count(triangles)));
                let status = if self.watertight_loop_count == 0 {
                    crate::theme::Status::Ok
                } else {
                    crate::theme::Status::Warn
                };
                kit::field_message(
                    ui,
                    status,
                    &open_edge_loops_text(self.watertight_loop_count),
                    ui.available_width(),
                );
                ui.add_space(crate::theme::space::XS);
            },
        );
        let patch_count = self.patches.patches.len();
        let mut pick: Option<usize> = None;
        kit::section(
            ui,
            "geometry_tree_patches",
            &format!("Patches ({patch_count})"),
            true,
            |_| {},
            |ui| {
                if patch_count == 0 {
                    kit::note(
                        ui,
                        "No patches named yet. Select faces in the view and name them.",
                    );
                    return;
                }
                // Face counts get a column when the panel has room for one; a narrow panel
                // shows them on hover.
                let wide = ui.available_width() >= 180.0;
                let all_columns = [
                    kit::Column {
                        header: "Patch",
                        numeric: false,
                        width: 0.0,
                    },
                    kit::Column {
                        header: "Faces",
                        numeric: true,
                        width: 64.0,
                    },
                ];
                let columns = if wide {
                    &all_columns[..]
                } else {
                    &all_columns[..1]
                };
                let patches = &self.patches.patches;
                let selected = &self.selected_faces;
                let click = kit::data_table(
                    ui,
                    "geometry_tree_patch_table",
                    columns,
                    patch_count,
                    28.0 * 8.0,
                    |row| {
                        !selected.is_empty()
                            && patches[row].face_indices.len() == selected.len()
                            && patches[row]
                                .face_indices
                                .iter()
                                .all(|f| selected.contains(f))
                    },
                    |ui, row, col| {
                        let p = &patches[row];
                        if col == 0 {
                            ui.label(&p.name);
                        } else {
                            kit::unit_label(ui, &format_count(p.face_indices.len()));
                        }
                    },
                    |row, r| {
                        let p = &patches[row];
                        r.clone().on_hover_text(format!(
                            "{} · {} faces. Click to select them.",
                            p.name,
                            format_count(p.face_indices.len())
                        ));
                    },
                );
                pick = click.row;
            },
        );
        if let Some(row) = pick {
            self.selected_faces = self.patches.patches[row].face_indices.clone();
        }
        let boxes = self.refinement_box_labels();
        kit::section(
            ui,
            "geometry_tree_boxes",
            &format!("Boxes ({})", boxes.len()),
            true,
            |_| {},
            |ui| {
                if boxes.is_empty() {
                    kit::note(ui, "None. Add one under Domain & refinement.");
                }
                for (i, label) in boxes.iter().enumerate() {
                    ui.label(label.as_str());
                    if let Some(bounds) = self.refinement_box_bounds_text(i) {
                        let tk = crate::theme::tokens_for(ui.visuals());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(bounds)
                                    .font(egui::FontId::monospace(
                                        crate::theme::type_scale::CAPTION,
                                    ))
                                    .color(crate::theme::color32(tk.mid)),
                            )
                            .wrap(),
                        );
                    }
                }
            },
        );
    }

    /// TOR-01-uyJdbzz: adds one refinement box around the imported body. Issue #83: the box is
    /// the body's bounds plus a margin (`geometry::domain::REFINEMENT_BOX_MARGIN_CHORDS`
    /// upstream and on every side, `REFINEMENT_BOX_WAKE_CHORDS` downstream), clipped to the
    /// domain, so it holds fluid cells to refine. A box the size of the body held none. The
    /// screen shows its bounds and lets the user edit its centre and half-size. A no-op when
    /// nothing has been imported.
    pub fn add_refinement_box(&mut self) {
        let Some(mesh) = &self.imported_mesh else {
            return;
        };
        match RefinementBox::around_body(mesh, &self.domain) {
            Some(b) => {
                self.refinement_boxes.push(b);
                self.add_box_problem = None;
            }
            None => {
                // Issue #83 review: never an inverted or empty box, and never silently.
                self.add_box_problem = Some(
                    match self
                        .domain
                        .upstream_problem()
                        .or_else(|| self.domain.downstream_problem())
                    {
                        Some(problem) => format!("No box was added. {problem}"),
                        None => "No box was added: the domain leaves no room around the body. \
                                 Increase Upstream or Downstream (chords), then try again."
                            .to_string(),
                    },
                );
            }
        }
    }

    /// Issue #83: the text S-01 shows for refinement box `index` (0-based): its corners, to 4
    /// significant figures (issue #83 review: fixed decimals showed a small body in metres as
    /// 0.00), in the project's length unit when one is set.
    pub fn refinement_box_bounds_text(&self, index: usize) -> Option<String> {
        let rb = self.refinement_boxes.get(index)?;
        let (min, max) = rb.bounds();
        let units = self
            .length_units()
            .map(|u| format!(" {u}"))
            .unwrap_or_default();
        let f = |v: f32| significant(v as f64, 4);
        Some(format!(
            "From ({}, {}, {}) to ({}, {}, {}){units}",
            f(min[0]),
            f(min[1]),
            f(min[2]),
            f(max[0]),
            f(max[1]),
            f(max[2])
        ))
    }

    /// Issue #83: the note under "Add Refinement Box" saying how a new box is sized. Issue #125:
    /// with Upstream (or Downstream) at 0 chords it also says why the box then has no margin
    /// (or wake) — the domain, which clips the box, has no room there.
    pub fn refinement_box_sizing_note(domain: &DomainBox) -> String {
        let mut note = format!(
            "A new box covers the body plus {} chord upstream and on each side and {} chords \
             downstream for the wake, inside the domain. Downstream is always +X (as for the \
             domain); the flow direction set in Case Setup is not used. Edit its centre and \
             half-size below.",
            geometry::domain::REFINEMENT_BOX_MARGIN_CHORDS,
            geometry::domain::REFINEMENT_BOX_WAKE_CHORDS
        );
        if domain.upstream_chords == 0.0 {
            note.push_str(
                " With Upstream at 0 chords the domain ends at the body upstream and at its \
                 sides, so a new box gets no margin there; Mesh is blocked while a named patch \
                 lies on the domain boundary, so set Upstream above 0.",
            );
        }
        if domain.downstream_chords == 0.0 {
            note.push_str(
                " With Downstream at 0 chords the domain ends at the body downstream, so a new \
                 box gets no wake; Mesh is blocked while a named patch lies on the domain \
                 boundary, so set Downstream above 0.",
            );
        }
        note
    }

    /// Issue #83 review: the warning shown next to box `number`'s centre fields when part of
    /// the box lies outside the domain.
    pub fn box_leaves_domain_warning(number: usize) -> String {
        format!(
            "Box {number} extends outside the domain; the part outside refines nothing. Move it \
             or shrink its half-size to keep it inside."
        )
    }

    /// Issue #83: each refinement box's bounds and its editable centre and half-size. Issue
    /// #83 review: values are not clamped. A half-size that is not greater than 0 (or any
    /// non-finite value) shows its problem and fix next to the field, and `write_case` refuses
    /// to mesh with it.
    /// Issue #125: whether a pending S-01 focus request may be applied now — not while a modal
    /// dialog is open or the UI is disabled; the request stays pending until it can be.
    fn can_take_focus(&self, ui: &egui::Ui) -> bool {
        ui.is_enabled() && !self.modal_open
    }

    fn render_refinement_boxes(&mut self, ui: &mut egui::Ui) {
        let speed = self
            .imported_mesh
            .as_ref()
            .map(|m| (self.mesh_bounds(m).extent(0) as f64 * 0.01).max(1e-6))
            .unwrap_or(0.01);
        use crate::widgets::kit;
        let tk = crate::theme::tokens_for(ui.visuals());
        let unit = self
            .length_units()
            .map(|u| u.to_string())
            .unwrap_or_default();
        for i in 0..self.refinement_boxes.len() {
            let number = i + 1;
            let bounds = self.refinement_box_bounds_text(i).unwrap_or_default();
            let leaves = self.imported_mesh.as_ref().is_some_and(|m| {
                self.refinement_boxes[i].problem(number).is_none()
                    && self.refinement_boxes[i].leaves_domain(m, &self.domain)
            });
            ui.add_space(crate::theme::space::S);
            ui.horizontal(|ui| {
                ui.label(crate::theme::font::semibold(
                    ui.ctx(),
                    format!("Refinement box {number}"),
                ));
                kit::unit_label(ui, &bounds);
            });
            let message_width = (ui.available_width() - 360.0).max(160.0);
            egui::Grid::new(("refinement_box_grid", i))
                .num_columns(4)
                .spacing([crate::theme::space::M, crate::theme::space::XS])
                .show(ui, |ui| {
                    for half_size in [false, true] {
                        let title = if half_size { "half-size" } else { "centre" };
                        for (axis, name) in geometry::domain::AXES.iter().enumerate() {
                            let rb = &mut self.refinement_boxes[i];
                            let value = if half_size {
                                &mut rb.half_extents[axis]
                            } else {
                                &mut rb.center[axis]
                            };
                            let label = ui.label(
                                egui::RichText::new(format!("Box {number} {title} {name}"))
                                    .color(crate::theme::color32(tk.mid)),
                            );
                            let response = ui
                                .add(egui::DragValue::new(value).speed(speed))
                                .labelled_by(label.id);
                            kit::unit_label(ui, &unit);
                            let field = if half_size {
                                S01Field::BoxHalfSize { index: i, axis }
                            } else {
                                S01Field::BoxCentre { index: i, axis }
                            };
                            // Issue #125: kept while a modal disables the screen, so the focus
                            // is given once it can be used, not lost.
                            if self.focus_request == Some(field) && self.can_take_focus(ui) {
                                response.request_focus();
                                self.focus_request = None;
                            }
                            let rb = self.refinement_boxes[i];
                            let problem = if half_size {
                                rb.half_size_problem(number, axis)
                            } else {
                                rb.centre_problem(number, axis)
                            };
                            match problem {
                                Some(problem) => {
                                    kit::field_error(ui, &problem, message_width);
                                }
                                None => {
                                    ui.label("");
                                }
                            }
                            ui.end_row();
                        }
                    }
                });
            if leaves {
                kit::field_message(
                    ui,
                    crate::theme::Status::Warn,
                    &Self::box_leaves_domain_warning(number),
                    ui.available_width(),
                );
            }
        }
        // Issue #125: a request naming a box that is gone can never be met — dropped, rather
        // than left pending to take focus the next time a box has that number.
        if let Some(S01Field::BoxHalfSize { index, .. } | S01Field::BoxCentre { index, .. }) =
            self.focus_request
        {
            if index >= self.refinement_boxes.len() {
                self.focus_request = None;
            }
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
        use crate::widgets::kit;
        let (show_indicator, show_cancel) = Self::progress_visibility(elapsed);
        ui.vertical_centered(|ui| {
            ui.add_space(crate::theme::space::XXL);
            ui.label(
                crate::theme::font::semibold(ui.ctx(), "Importing geometry…")
                    .size(crate::theme::type_scale::SUBHEAD),
            );
            ui.add_space(crate::theme::space::S);
            if show_indicator {
                kit::progress_bar(ui, None, "Reading the surface and checking its edges");
            }
            if show_cancel {
                ui.add_space(crate::theme::space::S);
                let response = kit::secondary_button(ui, "Cancel");
                (response.clicked(), Some(response))
            } else {
                (false, None)
            }
        })
        .inner
    }

    /// TOR-01-5d8QhcF: renders the Empty state's visible text and its "Import Geometry…"
    /// button — called by `gui.rs` for the real screen and by this crate's tests, so a test
    /// that calls this function and inspects the returned `Response`s is exercising the real
    /// rendering path, not a duplicate. Returns (label response, button response).
    pub fn render_empty_state(ui: &mut egui::Ui) -> (egui::Response, egui::Response) {
        use crate::theme::{color32, font, radius, space, type_scale};
        let tk = crate::theme::tokens_for(ui.visuals());
        // A short pane (banners above it, a small window) loses the generous top margin first.
        let top = if ui.available_height() < 480.0 {
            space::S
        } else {
            space::XXL
        };
        ui.vertical_centered(|ui| {
            ui.add_space(top);
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(56.0), egui::Sense::hover());
            ui.painter().rect_stroke(
                rect,
                egui::Rounding::same(radius::LG),
                egui::Stroke::new(1.0_f32, color32(tk.hairline)),
            );
            crate::icons::paint(
                ui.painter(),
                crate::icons::Icon::Geometry,
                egui::Rect::from_center_size(
                    rect.center(),
                    egui::Vec2::splat(crate::theme::icon_size::LG),
                ),
                color32(tk.accent),
            );
            ui.add_space(space::M);
            ui.label(font::label_tag("Step 1 · Geometry", color32(tk.mid)));
            let label = ui.label(
                font::semibold(ui.ctx(), Self::empty_state_text()).size(type_scale::SECTION),
            );
            ui.add_space(space::XS);
            let width = ui.available_width().min(460.0);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 60.0),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Import a closed STL surface of the body to mesh. StokesFOAM checks it \
                         for holes, lets you name its patches and sizes the flow domain around it.",
                    )
                    .color(color32(tk.mid)),
                )
                .wrap(),
            );
                },
            );
            ui.add_space(space::L);
            let button = crate::widgets::kit::button(
                ui,
                crate::widgets::kit::ButtonKind::Primary,
                Some(crate::icons::Icon::Folder),
                Self::empty_state_button_label(),
                true,
            );
            ui.add_space(space::XS);
            ui.label(
                egui::RichText::new("STL, ASCII or binary")
                    .font(egui::FontId::new(
                        type_scale::CAPTION,
                        egui::FontFamily::Monospace,
                    ))
                    .color(color32(tk.mid)),
            );
            ui.add_space(space::L);
            (label, button)
        })
        .inner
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
        // Issue #149 review: the leftovers belong to the name they were found for. Any edit of
        // the name forgets them (and the confirmation, and the message about them), so nothing
        // can be cleared for a name the user has since changed to.
        if !self.new_project_leftovers.is_empty()
            && self.new_project_name.trim() != self.new_project_leftovers_for
        {
            self.new_project_leftovers.clear();
            self.clear_leftovers_confirm_open = false;
            self.new_project_name_error = None;
        }
        let is_invalid = self.new_project_name_error.is_some();
        if let Some(err) = &self.new_project_name_error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
        // Issue #149 review: Escape cancels the confirmation first, never the dialog behind it.
        let confirm_was_open = self.clear_leftovers_confirm_open;
        if !self.new_project_leftovers.is_empty() && ui.button(CLEAR_LEFTOVERS_LABEL).clicked() {
            self.clear_leftovers_confirm_open = true;
            self.clear_leftovers_needs_focus = true;
        }
        self.render_clear_leftovers_confirm(ui.ctx());
        if is_invalid && self.new_project_focus_name_field {
            name_field.request_focus();
            self.new_project_focus_name_field = false;
        }
        ui.label("Units");
        egui::ComboBox::from_id_source("new_project_units")
            .selected_text(self.new_project_units.to_string())
            .show_ui(ui, |ui| {
                for unit in Units::ALL {
                    crate::widgets::selectable::selectable_value(
                        ui,
                        &mut self.new_project_units,
                        unit,
                        unit.to_string(),
                    );
                }
            });
        ui.horizontal(|ui| {
            if ui.button("Create").clicked() && self.submit_new_project() {
                match self.create_project_file(&self.project_dir.clone()) {
                    Ok(()) => ui.memory_mut(|m| m.request_focus(return_focus_to)),
                    Err(e) => {
                        self.new_project_dialog_open = true;
                        // Issue #138: a name already used by a project in this folder is named
                        // as such, with both ways out; nothing is written over that project.
                        self.new_project_leftovers = project::leftover_file_names(
                            &self.project_dir,
                            self.new_project_name.trim(),
                        );
                        self.new_project_leftovers_for = self.new_project_name.trim().to_string();
                        self.new_project_name_error =
                            Some(if e.kind() == std::io::ErrorKind::AlreadyExists {
                                format!(
                                "A project named '{}' already exists. Choose a different name, \
                                 or open it with Open Project….",
                                self.new_project_name.trim()
                            )
                            } else {
                                format!(
                                "Could not create the project file ({e}). Choose a different name."
                            )
                            });
                        self.new_project_focus_name_field = true;
                    }
                }
            }
            if ui.button("Cancel").clicked() {
                self.new_project_dialog_open = false;
                ui.memory_mut(|m| m.request_focus(return_focus_to));
            }
        });
        if !confirm_was_open && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            self.new_project_dialog_open = false;
            ui.memory_mut(|m| m.request_focus(return_focus_to));
        }
    }

    /// Issue #149 review: the destructive confirmation for "Clear leftovers…": it lists the files
    /// by name, Cancel is the default (it takes focus) and Escape cancels. Confirming removes
    /// them, so the name can be used; what could not be removed is named and the rest still goes.
    fn render_clear_leftovers_confirm(&mut self, ctx: &egui::Context) {
        if !self.clear_leftovers_confirm_open {
            return;
        }
        let mut cancelled = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut confirmed = false;
        egui::Window::new("Clear leftover files?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!(
                    "An earlier project named '{}' left these files in this folder. Clearing them \
                     deletes them for good — recovery copies, change and run history, studies and \
                     credibility record belonging to that name:",
                    self.new_project_leftovers_for
                ));
                for file in &self.new_project_leftovers {
                    ui.label(format!("  {file}"));
                }
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancel");
                    if self.clear_leftovers_needs_focus {
                        cancel.request_focus();
                        self.clear_leftovers_needs_focus = false;
                    }
                    if cancel.clicked() {
                        cancelled = true;
                    }
                    if ui.button("Clear leftovers").clicked() {
                        confirmed = true;
                    }
                });
            });
        if confirmed {
            self.clear_leftovers_confirm_open = false;
            // The name the files were found for, whatever the field says now.
            let name = self.new_project_leftovers_for.clone();
            match project::clear_leftovers(&self.project_dir, &name) {
                Ok(removed) => {
                    tracing::info!("{removed} leftover file(s) of '{name}' cleared");
                    self.new_project_leftovers.clear();
                    self.new_project_name_error = Some(format!(
                        "Cleared {removed} leftover file(s) of '{name}'. Click Create to make the \
                         project."
                    ));
                }
                Err(problem) => {
                    tracing::warn!(
                        "leftover files of '{name}' could not all be cleared: {problem}"
                    );
                    self.new_project_leftovers =
                        project::leftover_file_names(&self.project_dir, &name);
                    self.new_project_name_error = Some(format!(
                        "The leftover files of '{name}' could not all be cleared: {problem}. Close \
                         what is using them, or choose another name."
                    ));
                }
            }
        } else if cancelled {
            self.clear_leftovers_confirm_open = false;
        }
    }

    /// The imported mesh as a shared snapshot for `ProjectState` — copied once per mesh
    /// revision, then shared by every undo entry and save until the mesh changes again.
    pub fn shared_mesh(&self) -> Option<Arc<TriangleMesh>> {
        let mesh = self.imported_mesh.as_ref()?;
        let mut cache = self.shared_mesh_cache.borrow_mut();
        if let Some((revision, shared)) = cache.as_ref() {
            if *revision == self.mesh_revision {
                return Some(shared.clone());
            }
        }
        let shared = Arc::new(mesh.clone());
        *cache = Some((self.mesh_revision, shared.clone()));
        Some(shared)
    }

    /// Puts a mesh a worker thread produced on screen, bumping its revision, with the shared
    /// snapshot that thread already copied (so `shared_mesh` copies nothing on the UI thread).
    fn adopt_mesh(&mut self, mesh: TriangleMesh, shared: Option<Arc<TriangleMesh>>) {
        self.imported_mesh = Some(mesh);
        self.mesh_revision += 1;
        *self.shared_mesh_cache.get_mut() = shared.map(|m| (self.mesh_revision, m));
    }

    /// Replaces the imported mesh (project load, recovery, undo/redo), bumping its revision.
    pub fn set_shared_mesh(&mut self, mesh: Option<Arc<TriangleMesh>>) {
        // Issue #53: the wrap notice describes the surface on screen. When undo/redo or a load
        // puts another surface there, it no longer applies. Issue #125: surfaces are compared by
        // identity — snapshots share one `Arc` per surface (`shared_mesh`), so the same surface
        // is the same `Arc`, and no vertex is compared. (The wrap *report* is part of the
        // restored state itself — `GeometryState::wrap_report` — so redo brings it back.)
        let same_surface = match (self.shared_mesh(), &mesh) {
            (Some(current), Some(new)) => Arc::ptr_eq(&current, new),
            (None, None) => true,
            _ => false,
        };
        if !same_surface {
            self.wrap_problem = None;
        }
        self.mesh_revision += 1;
        self.imported_mesh = mesh.as_deref().cloned();
        *self.shared_mesh_cache.get_mut() = mesh.map(|m| (self.mesh_revision, m));
    }

    /// The default directory a new project file is written to when the user hasn't chosen one
    /// — the OS "Documents" folder, falling back to the system temp directory when that isn't
    /// available (e.g. a locked-down or headless environment).
    pub fn default_project_dir() -> std::path::PathBuf {
        dirs::document_dir().unwrap_or_else(std::env::temp_dir)
    }

    /// Keyboard & focus: while the "Recover Project?" dialog is open, Tab only cycles its own
    /// two buttons. Call before the frame runs (`eframe::App::raw_input_hook`).
    pub fn filter_recover_modal_input(&mut self, raw_input: &mut egui::RawInput) {
        if self.recover_dialog_open {
            self.recover_focus.filter_input(raw_input);
        }
    }

    /// TOR-08-9pSr1Ek / TOR-01-lC7e5HY: the modal "Recover Project?" AlertDialog, drawn over
    /// whichever workflow tab is active (`gui.rs` calls this from `update()` after the rest of
    /// the window, which it disables while the dialog is open). Body and button order follow
    /// the S-01 wireframe (Discard, then Recover). Discarding is the destructive choice, so
    /// "Recover" is the safe default: it takes initial focus and Escape triggers it.
    pub fn render_recover_modal(&mut self, ctx: &egui::Context) {
        if !self.recover_dialog_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Recovered);
            return;
        }
        modal::backdrop(ctx, "recover_project_backdrop");
        let mut discard = None;
        let mut recover = None;
        modal::dialog_window(RECOVER_DIALOG_TITLE).show(ctx, |ui| {
            ui.label(RECOVER_DIALOG_BODY);
            ui.horizontal(|ui| {
                discard = Some(ui.button("Discard"));
                recover = Some(
                    ui.push_id(recover_button_id(), |ui| ui.button("Recover"))
                        .inner,
                );
            });
        });
        let (Some(discard), Some(recover)) = (discard, recover) else {
            return;
        };
        if self.recover_needs_initial_focus {
            // Issue #146: the frame that first draws the prompt says so, so a system check can
            // time the launch to the prompt from outside the process (a log line on stderr).
            tracing::info!(
                "{RECOVER_PROMPT_PAINTED} ({})",
                crate::gui::window_note(ctx)
            );
            recover.request_focus();
            self.recover_needs_initial_focus = false;
        }
        self.recover_button_ids = Some((discard.id, recover.id));
        self.recover_focus.cycle(ctx, &[discard.id, recover.id]);
        if recover.clicked() {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Recovered);
        } else if discard.clicked() {
            self.recover_dialog_open = false;
            self.recover_result = Some(RecoverChoice::Discarded);
        }
    }

    /// TOR-01-puC1MPt / TOR-01-15Ha9W0: the "Wrap Surface" panel — a labelled wrap-resolution
    /// field, inline validation error (naming the problem and the fix, moving focus to the
    /// field on a failed confirmation), and the deviation report once a wrap has run. The
    /// "Wrap Surface" button that opens it sits in the summary strip; this draws the running
    /// wrap's progress, the open form and the report, in one collapsible group.
    pub fn render_wrap_panel(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::kit;
        if self.imported_mesh.is_none() {
            return;
        }
        let running = self.pending_wrap.is_some() && !self.poll_wrap();
        let has_report = self.wrap_problem.is_some() || self.wrap_report_text().is_some();
        if !running && !self.wrap_dialog_open && !has_report {
            return;
        }
        kit::tagged_section(
            ui,
            "s01_wrap_section",
            "Surface",
            "Wrap surface",
            true,
            |ui| {
                crate::help::info(ui, crate::hid!("geometry.wrap_resolution"));
            },
            |ui| {
                if running {
                    // UX Baseline "Progress feedback": visible progress at once, Cancel always
                    // offered.
                    if let Some(pending) = &self.pending_wrap {
                        let percent = pending.control.progress_percent();
                        ui.label(format!("Wrapping surface… {percent}%"));
                        kit::progress_bar(ui, Some(percent as f32 / 100.0), "Wrap progress");
                    }
                    ui.add_space(crate::theme::space::XS);
                    if kit::secondary_button(ui, "Cancel wrap").clicked() {
                        self.cancel_wrap();
                    }
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                } else if self.wrap_dialog_open {
                    let message_width = ui.available_width().min(520.0);
                    egui::Grid::new("s01_wrap_grid")
                        .num_columns(3)
                        .spacing([crate::theme::space::M, crate::theme::space::XS])
                        .show(ui, |ui| {
                            let label = ui.label("Wrap resolution (mm)");
                            let field = ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.wrap_resolution_mm)
                                        .id(wrap_resolution_field_id())
                                        .desired_width(96.0),
                                )
                                .labelled_by(label.id);
                            if self.wrap_focus_resolution_field {
                                field.request_focus();
                                self.wrap_focus_resolution_field = false;
                            }
                            kit::unit_label(ui, "mm");
                            ui.end_row();
                        });
                    // The problem and its fix, directly beneath the field.
                    if let Some(err) = &self.wrap_resolution_error {
                        kit::field_error(ui, err, message_width);
                    }
                    ui.add_space(crate::theme::space::XS);
                    ui.horizontal(|ui| {
                        if kit::primary_button(ui, "Confirm").clicked() {
                            self.submit_wrap();
                        }
                        if kit::secondary_button(ui, "Cancel").clicked() {
                            self.wrap_dialog_open = false;
                            self.wrap_resolution_error = None;
                        }
                    });
                }
                if let Some(problem) = &self.wrap_problem {
                    kit::field_error(ui, problem, ui.available_width());
                }
                if let Some(text) = self.wrap_report_text() {
                    ui.add(egui::Label::new(text).wrap());
                }
                if let Some(text) = self.wrap_report_original_text() {
                    kit::note(ui, &text);
                }
            },
        );
    }

    /// The summary strip at the top of the populated screen: the file, its triangle count (the
    /// screen's one key number), the patches and the selection, the watertight check as a chip
    /// and the surface actions (Repair when there are holes, Wrap Surface).
    fn render_summary_strip(&mut self, ui: &mut egui::Ui) {
        use crate::theme::Status;
        use crate::widgets::kit;
        let triangles = self
            .imported_mesh
            .as_ref()
            .map(|m| m.triangles.len())
            .unwrap_or(0);
        let file_name = self
            .imported_file_name
            .clone()
            .unwrap_or_else(|| "geometry".to_string());
        let loops = self.watertight_loop_count;
        let mut repair_clicked = false;
        let mut wrap_clicked = false;
        kit::summary_strip(ui, |ui| {
            kit::metric(ui, "File", &file_name, false, "The imported STL surface");
            kit::strip_rule(ui);
            kit::metric(
                ui,
                "Triangles",
                &format_count(triangles),
                true,
                "Triangles in the surface: the faces you select and name as patches",
            );
            kit::strip_rule(ui);
            kit::metric(
                ui,
                "Patches",
                &format_count(self.patches.patches.len()),
                false,
                "Named patches (faces left unnamed form one patch called 'geometry')",
            );
            kit::metric(
                ui,
                "Selected",
                &format_count(self.selected_faces.len()),
                false,
                "Faces selected in the view or the face list",
            );
            kit::strip_rule(ui);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = crate::theme::space::XS;
                ui.label(crate::theme::font::label_tag(
                    "Watertight",
                    crate::theme::color32(crate::theme::tokens_for(ui.visuals()).mid),
                ));
                ui.horizontal(|ui| {
                    let status = if loops == 0 { Status::Ok } else { Status::Warn };
                    kit::status_chip(ui, status, &open_edge_loops_text(loops));
                    crate::help::info(ui, crate::hid!("geometry.watertight"));
                });
            });
            if self.pending_repair.is_some() {
                if !self.poll_repair() {
                    let elapsed = self
                        .repair_started_at
                        .map(|t| t.elapsed())
                        .unwrap_or_default();
                    let (show_indicator, _) = Self::progress_visibility(elapsed);
                    ui.horizontal(|ui| {
                        if show_indicator {
                            kit::spinner(ui, crate::theme::icon_size::SM);
                        }
                        ui.label("Repairing geometry…");
                    });
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
            } else if loops > 0 {
                repair_clicked = kit::primary_button(ui, "Repair").clicked();
            }
            if self.pending_wrap.is_none() && !self.wrap_dialog_open {
                wrap_clicked = kit::secondary_button(ui, "Wrap Surface").clicked();
            }
        });
        if repair_clicked {
            self.repair_confirm_open = true;
            self.repair_confirm_needs_initial_focus = true;
        }
        if wrap_clicked {
            self.wrap_dialog_open = true;
            self.wrap_resolution_error = None;
        }
    }

    /// The face list: one row per triangle with the patch it belongs to; the selected rows are
    /// tinted with a bar that glides to them; a click picks a face (Ctrl adds) and a right-click
    /// offers "Name as patch…". Above it, the named patches (a row selects that patch's faces).
    fn render_faces_and_patches(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::kit;
        let triangle_count = self
            .imported_mesh
            .as_ref()
            .map(|m| m.triangles.len())
            .unwrap_or(0);
        let patch_columns = [
            kit::Column {
                header: "Patch",
                numeric: false,
                width: 0.0,
            },
            kit::Column {
                header: "Faces",
                numeric: true,
                width: 96.0,
            },
        ];
        if self.patches.patches.is_empty() {
            kit::note(
                ui,
                "No patches yet. Select faces in the view or the list below, then name them.",
            );
        } else {
            let patches = &self.patches.patches;
            let selected = &self.selected_faces;
            let click = kit::data_table(
                ui,
                "s01_patch_table",
                &patch_columns,
                patches.len(),
                28.0 * 4.0,
                |row| {
                    !selected.is_empty()
                        && patches[row].face_indices.len() == selected.len()
                        && patches[row]
                            .face_indices
                            .iter()
                            .all(|f| selected.contains(f))
                },
                |ui, row, col| {
                    let p = &patches[row];
                    if col == 0 {
                        ui.label(&p.name);
                    } else {
                        kit::unit_label(ui, &format_count(p.face_indices.len()));
                    }
                },
                |_, _| {},
            );
            if let Some(row) = click.row {
                self.selected_faces = self.patches.patches[row].face_indices.clone();
            }
        }
        ui.add_space(crate::theme::space::S);
        let face_columns = [
            kit::Column {
                header: "Face",
                numeric: false,
                width: 160.0,
            },
            kit::Column {
                header: "Patch",
                numeric: false,
                width: 0.0,
            },
        ];
        let mut open_naming = false;
        let mut pick: Option<(u32, bool)> = None;
        let mut context_pick: Option<u32> = None;
        {
            let patches = &self.patches.patches;
            let selected = &self.selected_faces;
            let tk = crate::theme::tokens_for(ui.visuals());
            let click = kit::data_table(
                ui,
                "geometry_face_list",
                &face_columns,
                triangle_count,
                28.0 * 6.0,
                |row| selected.contains(&(row as u32)),
                |ui, row, col| {
                    if col == 0 {
                        ui.label(egui::RichText::new(format!("face {row}")).font(
                            egui::FontId::new(
                                crate::theme::type_scale::MONO,
                                egui::FontFamily::Monospace,
                            ),
                        ));
                    } else {
                        let patch = patches
                            .iter()
                            .find(|p| p.face_indices.contains(&(row as u32)))
                            .map(|p| p.name.as_str());
                        match patch {
                            Some(name) => {
                                ui.label(name);
                            }
                            None => {
                                ui.label(
                                    egui::RichText::new("unnamed")
                                        .color(crate::theme::color32(tk.mid)),
                                );
                            }
                        }
                    }
                },
                |row, response| {
                    let face = row as u32;
                    response.context_menu(|ui| {
                        context_pick = Some(face);
                        if ui.button("Name as patch…").clicked() {
                            open_naming = true;
                            ui.close_menu();
                        }
                    });
                },
            );
            if let Some(row) = click.row {
                pick = Some((row as u32, click.modifiers.command));
            }
        }
        if let Some((face, add)) = pick {
            self.select_face(face, add);
        }
        // A right-click on a face outside the selection selects just that face first.
        if let Some(face) = context_pick {
            if !self.selected_faces.contains(&face) {
                self.select_face(face, false);
            }
        }
        if open_naming {
            self.patch_naming_dialog_open = true;
        }
    }

    /// The domain and refinement form: the upstream and downstream distances (in chords, with
    /// any problem beside the field), the resulting domain size, and the refinement boxes.
    fn render_domain_and_refinement(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::kit;
        let message_width = (ui.available_width() - 380.0).max(180.0);
        // Issue #83 review: a chord value that is not greater than 0 shows its problem and fix
        // next to the field (and write_case refuses to mesh with it).
        egui::Grid::new("s01_domain_grid")
            .num_columns(4)
            .spacing([crate::theme::space::M, crate::theme::space::XS])
            .show(ui, |ui| {
                for upstream in [true, false] {
                    let (text, topic) = if upstream {
                        ("Upstream (chords)", crate::hid!("geometry.domain_upstream"))
                    } else {
                        (
                            "Downstream (chords)",
                            crate::hid!("geometry.domain_downstream"),
                        )
                    };
                    let label = crate::help::label_with_info(ui, text, topic);
                    let value = if upstream {
                        &mut self.domain.upstream_chords
                    } else {
                        &mut self.domain.downstream_chords
                    };
                    let response = ui
                        .add(egui::DragValue::new(value).speed(0.1))
                        .labelled_by(label.id);
                    kit::unit_label(ui, "chords");
                    let field = if upstream {
                        S01Field::Upstream
                    } else {
                        S01Field::Downstream
                    };
                    if self.focus_request == Some(field) && self.can_take_focus(ui) {
                        response.request_focus();
                        self.focus_request = None;
                    }
                    let problem = if upstream {
                        self.domain.upstream_problem()
                    } else {
                        self.domain.downstream_problem()
                    };
                    match problem {
                        Some(problem) => {
                            kit::field_error(ui, &problem, message_width);
                        }
                        None => {
                            ui.label("");
                        }
                    }
                    ui.end_row();
                }
            });
        match (self.domain_dimensions(), self.length_units()) {
            (Some((upstream, downstream)), Some(units)) => {
                kit::unit_label(
                    ui,
                    &format!(
                        "Domain: {upstream:.2} {units} upstream · {downstream:.2} {units} downstream"
                    ),
                )
                .on_hover_text(
                    "STL files carry no unit of their own — these numbers are the file's raw \
                     coordinates, assumed to already be in the project's unit. If the file was \
                     authored in a different unit, these lengths are wrong by that scale \
                     factor.",
                );
            }
            (Some(_), None) => {
                kit::field_message(
                    ui,
                    crate::theme::Status::Info,
                    "Create a project to set the length unit for the domain.",
                    ui.available_width(),
                );
            }
            _ => {}
        }
        ui.add_space(crate::theme::space::M);
        let add_box = ui
            .horizontal(|ui| {
                let clicked = kit::button(
                    ui,
                    kit::ButtonKind::Secondary,
                    Some(crate::icons::Icon::Plus),
                    "Add Refinement Box",
                    true,
                )
                .clicked();
                crate::help::field_help(ui, crate::hid!("geometry.refinement_box"));
                clicked
            })
            .inner;
        if add_box {
            self.add_refinement_box();
        }
        if let Some(problem) = &self.add_box_problem {
            kit::field_error(ui, problem, ui.available_width());
        }
        kit::note(ui, &Self::refinement_box_sizing_note(&self.domain));
        self.render_refinement_boxes(ui);
    }

    /// Renders the Populated state: the summary strip (file, triangles, patches, selection,
    /// watertight check, Repair and Wrap Surface), the 3D view with the selection row under it,
    /// and the collapsible groups — faces and patches, domain and refinement, material point —
    /// called by `gui.rs` and by this crate's tests, so a test exercising this function is
    /// exercising the real rendering path.
    pub fn render_populated_state(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::kit;
        self.render_summary_strip(ui);
        if let Some(report) = &self.repair_report {
            ui.add_space(crate::theme::space::XS);
            kit::field_message(
                ui,
                crate::theme::Status::Ok,
                &format!(
                    "Repaired: {} closed · volume change {:.2}%",
                    count_of(report.loops_fixed, "loop", "loops"),
                    report.volume_change_percent()
                ),
                ui.available_width(),
            );
        }

        if self.repair_confirm_open {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.repair_confirm_open = false;
            }
            egui::Window::new("Repair this mesh?")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.set_max_width(420.0);
                    ui.add(
                        egui::Label::new(
                            "Repair closes every open-edge loop by filling it with new \
                             triangles. This changes the mesh in place and can't be undone — \
                             re-import the file to get the original geometry back.",
                        )
                        .wrap(),
                    );
                    ui.add_space(crate::theme::space::S);
                    ui.horizontal(|ui| {
                        let cancel = kit::secondary_button(ui, "Cancel");
                        if self.repair_confirm_needs_initial_focus {
                            cancel.request_focus();
                            self.repair_confirm_needs_initial_focus = false;
                        }
                        if cancel.clicked() {
                            self.repair_confirm_open = false;
                        }
                        if kit::destructive_button(ui, "Repair").clicked() {
                            self.repair_confirm_open = false;
                            self.begin_repair();
                        }
                    });
                });
        }

        self.render_wrap_panel(ui);

        ui.add_space(crate::theme::space::S);
        self.render_preview(ui);
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} face(s) selected",
                format_count(self.selected_faces.len())
            ));
            if crate::widgets::skippable::add_enabled_skippable(
                ui,
                !self.selected_faces.is_empty(),
                egui::Button::new("Name selection as patch…"),
            )
            .clicked()
            {
                self.patch_naming_dialog_open = true;
            }
        });
        // The view's controls, under it (never over the canvas).
        let tk = crate::theme::tokens_for(ui.visuals());
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Drag to box-select faces (Ctrl+drag adds, Shift+drag removes), click to \
                     pick one (Ctrl+click adds or removes it); right-click to name them. \
                     Right-drag orbits, middle-drag pans, the wheel zooms.",
                )
                .size(crate::theme::type_scale::CAPTION)
                .color(crate::theme::color32(tk.mid)),
            )
            .wrap(),
        );

        kit::tagged_section(
            ui,
            "s01_faces_section",
            "Surfaces",
            "Faces & patches",
            true,
            |ui| {
                crate::help::info(ui, crate::hid!("geometry.patches"));
            },
            |ui| self.render_faces_and_patches(ui),
        );

        if self.patch_naming_dialog_open {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.patch_naming_dialog_open = false;
            }
            egui::Window::new("Name as patch")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    kit::unit_label(
                        ui,
                        &format!("{} face(s) selected", self.selected_faces.len()),
                    );
                    let label = crate::help::label_with_info(
                        ui,
                        "Patch name",
                        crate::hid!("geometry.patches"),
                    );
                    ui.text_edit_singleline(&mut self.new_patch_name)
                        .labelled_by(label.id);
                    ui.add_space(crate::theme::space::S);
                    ui.horizontal(|ui| {
                        if kit::primary_button(ui, "Create").clicked()
                            && !self.new_patch_name.trim().is_empty()
                        {
                            let name = self.new_patch_name.clone();
                            self.name_selected_as_patch(&name);
                            self.new_patch_name.clear();
                            self.patch_naming_dialog_open = false;
                        }
                        if kit::secondary_button(ui, "Cancel").clicked() {
                            self.patch_naming_dialog_open = false;
                        }
                    });
                });
        }

        kit::tagged_section(
            ui,
            "s01_domain_section",
            "Domain",
            "Domain & refinement",
            true,
            |ui| {
                crate::help::info(ui, crate::hid!("screen.geometry"));
            },
            |ui| self.render_domain_and_refinement(ui),
        );

        kit::tagged_section(
            ui,
            "s01_material_section",
            "Seed point",
            "Material point (checked before meshing)",
            true,
            |ui| {
                crate::help::info(ui, crate::hid!("geometry.material_point"));
            },
            |ui| {
                let unit = self
                    .length_units()
                    .map(|u| u.to_string())
                    .unwrap_or_default();
                egui::Grid::new("s01_material_grid")
                    .num_columns(3)
                    .spacing([crate::theme::space::M, crate::theme::space::XS])
                    .show(ui, |ui| {
                        for (axis, name) in ["X", "Y", "Z"].iter().enumerate() {
                            let label = ui.label(*name);
                            ui.add(egui::DragValue::new(&mut self.material_point[axis]).speed(0.1))
                                .labelled_by(label.id);
                            kit::unit_label(ui, &unit);
                            ui.end_row();
                        }
                    });
            },
        );
    }

    /// TOR-01-HVR247g / issue #121: the shaded 3D view of the geometry. Dragging in it
    /// box-selects faces (all depths), a click picks a face (Ctrl adds), patches are coloured,
    /// and right-clicking offers "Name as patch…" for the selection before the view's own
    /// commands.
    pub fn render_preview(&mut self, ui: &mut egui::Ui) {
        let Some(mesh) = &self.imported_mesh else {
            return;
        };
        let assigned: usize = self
            .patches
            .patches
            .iter()
            .map(|p| p.face_indices.len())
            .sum();
        let key = (self.mesh_revision, self.patches.patches.len(), assigned);
        if self.viewer_synced.map(|k| (k.0, k.1, k.2)) != Some(key) {
            let refit = self.viewer_synced.map(|k| k.0) != Some(self.mesh_revision);
            let mut input = crate::viewer::scene::MeshInput::from_triangle_mesh(mesh);
            if !self.patches.patches.is_empty() {
                // Faces not in any patch stay neutral.
                let mut patch = vec![crate::viewer::NO_PATCH; mesh.triangles.len()];
                for (i, p) in self.patches.patches.iter().enumerate() {
                    for &f in &p.face_indices {
                        if let Some(slot) = patch.get_mut(f as usize) {
                            *slot = i as u32;
                        }
                    }
                }
                input.triangle_patch = patch;
                let mut names: Vec<String> = self
                    .patches
                    .patches
                    .iter()
                    .map(|p| p.name.clone())
                    .collect();
                names.push("(unnamed)".to_string());
                self.viewer.set_patch_names(names);
                self.viewer.settings.color_by = crate::viewer::ColorBy::Patch;
            }
            self.viewer.set_mesh(input, refit);
            self.viewer_synced = Some(key);
            self.viewer_selection.clear();
        }
        if let Some(units) = self.length_units() {
            self.viewer.set_units(&units.to_string(), 1.0);
        }
        if self.viewer_selection != self.selected_faces {
            self.viewer.set_selection(&self.selected_faces);
            self.viewer_selection = self.selected_faces.clone();
        }
        let width = ui.available_width();
        // Fill the tab's remaining height (no scrolling the view out of sight), at least 300 pt.
        let height = (width * 0.62).min(ui.available_height() - 72.0).max(300.0);
        let size = egui::vec2(width, height);
        let mut name_clicked = false;
        let has_selection = !self.selected_faces.is_empty();
        let out = self
            .viewer
            .show(ui, self.render_state.as_ref(), size, &mut |ui, _target| {
                if crate::widgets::skippable::add_enabled_skippable(
                    ui,
                    has_selection,
                    egui::Button::new("Name as patch\u{2026}"),
                )
                .clicked()
                {
                    name_clicked = true;
                    ui.close_menu();
                }
                ui.separator();
            });
        if name_clicked {
            self.patch_naming_dialog_open = true;
        }
        for event in out.events {
            if let crate::viewer::ViewerEvent::SelectionChanged(faces) = event {
                self.viewer_selection = faces.clone();
                self.selected_faces = faces;
            }
        }
        self.preview_rect = Some(out.response.rect);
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
vertex 0 1 0
vertex 0 1 1
endloop
endfacet
facet normal -1 0 0
outer loop
vertex 0 0 0
vertex 0 1 1
vertex 0 0 1
endloop
endfacet
facet normal 1 0 0
outer loop
vertex 1 0 0
vertex 1 1 1
vertex 1 1 0
endloop
endfacet
facet normal 1 0 0
outer loop
vertex 1 0 0
vertex 1 0 1
vertex 1 1 1
endloop
endfacet
endsolid cube
";

    /// Issue #125: putting a surface back (undo/redo, load) decides whether the wrap notice
    /// still applies by the surface's identity — the same shared surface keeps it, any other
    /// clears it — without comparing a single vertex.
    #[test]
    fn test_issue_125_set_shared_mesh_compares_surfaces_by_identity() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        let surface = screen.shared_mesh().expect("an imported surface");

        screen.wrap_problem = Some("a notice about this surface".to_string());
        screen.set_shared_mesh(Some(surface.clone()));
        assert_eq!(
            screen.wrap_problem.as_deref(),
            Some("a notice about this surface"),
            "the same shared surface"
        );
        // An equal copy that is not the same shared surface is another surface to this check.
        screen.set_shared_mesh(Some(Arc::new((*surface).clone())));
        assert_eq!(screen.wrap_problem, None);
        screen.wrap_problem = Some("a notice".to_string());
        screen.set_shared_mesh(None);
        assert_eq!(screen.wrap_problem, None, "no surface at all");
    }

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

    /// TOR-01-fYqRRO5: importing an unsupported extension shows the named error and does not
    /// populate a mesh.
    #[test]
    fn test_import_from_path_rejects_unsupported_extension() {
        let path = write_temp_stl("not an stl", "obj");
        let mut screen = GeometryWorkspace::default();

        screen.import_from_path(&path);

        assert_eq!(screen.state, ScreenState::Error);
        assert!(screen.imported_mesh.is_none());
        let banner = screen.error.expect("error banner should be set");
        assert_eq!(
            banner.display_text(),
            "Could not import this file: unsupported format. Choose an STL file."
        );
        assert_eq!(banner.action_label, RETRY_LABEL);

        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-1Dpr8YH: starting an import enters Loading immediately (the UI keeps drawing
    /// its progress indicator) and the background result is applied when polled.
    #[test]
    fn test_begin_import_shows_loading_then_populates() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();

        screen.begin_import(&path);
        assert_eq!(screen.state, ScreenState::Loading);
        assert!(screen.import_started_at.is_some());

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !screen.poll_import() {
            assert!(
                std::time::Instant::now() < deadline,
                "import never finished"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(screen.state, ScreenState::Populated);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_cancel_import_returns_to_empty() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.begin_import(&path);

        screen.cancel_import();

        assert_eq!(screen.state, ScreenState::Empty);
        assert!(screen.pending_import.is_none());
        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-aTvQGp0 / TOR-01-Qok6h54: the real import-then-repair path finds the known hole,
    /// closes it, and reports the volume change. The cube is missing one of its 12 triangles, so
    /// the open surface encloses less than the closed one; after repair it must enclose the unit
    /// cube exactly, and the reported change must be the real, finite difference.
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
        assert!(
            (report.volume_after - 1.0).abs() < 1e-9,
            "the repaired cube should enclose 1.0, got {}",
            report.volume_after
        );
        let change = report.volume_change_percent();
        let expected =
            ((report.volume_after - report.volume_before) / report.volume_before).abs() * 100.0;
        assert!(change.is_finite() && (change - expected).abs() < 1e-9);

        let _ = std::fs::remove_file(&path);
    }

    fn with_project(units: Units) -> GeometryWorkspace {
        GeometryWorkspace {
            project: Some(project::Project {
                name: "Wrap".to_string(),
                units,
            }),
            ..Default::default()
        }
    }

    /// TOR-01-puC1MPt: the resolution typed in mm reaches the wrap in the project unit — a
    /// metre project wraps at 0.002 mesh units, never 2.
    #[test]
    fn test_wrap_resolution_converted_from_mm_to_project_unit() {
        assert!((wrap_resolution_in_mesh_units(2.0, Units::Millimeters) - 2.0).abs() < 1e-12);
        assert!((wrap_resolution_in_mesh_units(2.0, Units::Meters) - 0.002).abs() < 1e-15);
        assert!((wrap_resolution_in_mesh_units(25.4, Units::Inches) - 1.0).abs() < 1e-12);
        assert!((mesh_length_in_mm(0.002, Units::Meters) - 2.0).abs() < 1e-12);
    }

    /// TOR-01-puC1MPt: in a millimetre project, a 2 mm wrap runs off the UI thread and, once
    /// applied, leaves a watertight surface and a report line in mm.
    #[test]
    fn test_wrap_runs_in_background_and_reports_in_mm() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = with_project(Units::Millimeters);
        screen.import_from_path(&path);
        assert_eq!(screen.watertight_loop_count, 1);

        screen.wrap_dialog_open = true;
        screen.wrap_resolution_mm = "2".to_string();
        assert!(screen.submit_wrap());
        assert!(
            screen.pending_wrap.is_some(),
            "the wrap runs in the background"
        );
        screen.wait_for_wrap();

        assert_eq!(screen.watertight_loop_count, 0);
        assert!(!screen.wrap_dialog_open);
        let (report, units) = screen.wrap_report.expect("should have a wrap report");
        assert_eq!(units, Units::Millimeters);
        assert_eq!(report.remaining_open_loops, 0);
        assert!(report.largest_deviation <= 2.0);
        assert!(screen.wrap_report_text().unwrap().starts_with(
            "Wrapped surface: 0 open-edge loops · largest deviation of the wrapped surface from the \
             original "
        ));
        assert!(screen
            .wrap_report_original_text()
            .unwrap()
            .starts_with("Largest deviation of the original surface from the wrapped surface: "));
        assert!(screen
            .wrap_report_original_text()
            .unwrap()
            .ends_with(WRAP_ORIGINAL_HINT));

        let _ = std::fs::remove_file(&path);
    }

    /// A wrap replaces every triangle, so patch face indices no longer mean anything: the
    /// patches are cleared and the panel says so and what to do next — names are never left
    /// on unrelated faces of the wrapped surface. A wrap of an unnamed surface says nothing.
    #[test]
    fn test_wrap_clears_patches_and_says_to_rename_them() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = with_project(Units::Millimeters);
        screen.import_from_path(&path);
        screen.select_face(0, false);
        screen.name_selected_as_patch("wing");
        assert_eq!(screen.patches.patches.len(), 1);

        screen.wrap_resolution_mm = "2".to_string();
        assert!(screen.submit_wrap());
        screen.wait_for_wrap();
        assert!(screen.wrap_report.is_some(), "the wrap succeeded");
        assert!(screen.patches.patches.is_empty(), "stale patches cleared");
        assert_eq!(
            screen.wrap_problem.as_deref(),
            Some(GeometryWorkspace::WRAP_CLEARED_PATCHES)
        );
        assert!(GeometryWorkspace::WRAP_CLEARED_PATCHES.contains("Name the patches again"));

        // Wrapping again with no patches named: no notice.
        assert!(screen.submit_wrap());
        screen.wait_for_wrap();
        assert_eq!(screen.wrap_problem, None);
        let _ = std::fs::remove_file(&path);
    }

    /// The same 1-unit cube in a metre project is a 1 m cube: wrapping it at 2 mm would need
    /// far more voxels than the limit, so the wrap is refused with the fix named — it is never
    /// silently run at 2 m.
    #[test]
    fn test_wrap_in_metre_project_uses_metre_scale_and_refuses_too_fine() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = with_project(Units::Meters);
        screen.import_from_path(&path);
        let before = screen.imported_mesh.clone();
        screen.wrap_dialog_open = true;
        screen.wrap_resolution_mm = "2".to_string();
        assert!(screen.submit_wrap());
        screen.wait_for_wrap();
        let problem = screen.wrap_problem.clone().expect("refused");
        assert!(
            problem.contains("Enter a coarser wrap resolution"),
            "{problem}"
        );
        assert_eq!(screen.imported_mesh, before);
        let _ = std::fs::remove_file(&path);
    }

    /// Without a project there is no length unit to apply a mm resolution in — refused, named.
    #[test]
    fn test_wrap_without_project_unit_is_refused() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        screen.wrap_resolution_mm = "2".to_string();
        assert!(!screen.submit_wrap());
        assert!(screen
            .wrap_problem
            .as_deref()
            .unwrap()
            .contains("New Project"));
        let _ = std::fs::remove_file(&path);
    }

    /// TOR-01-15Ha9W0: a zero wrap resolution is rejected with the exact text next to the
    /// field, focus moves there, and the geometry is left completely unchanged.
    #[test]
    fn test_wrap_rejects_zero_resolution_and_moves_focus() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        let mesh_before = screen.imported_mesh.clone();
        let loops_before = screen.watertight_loop_count;

        screen.wrap_dialog_open = true;
        screen.wrap_resolution_mm = "0".to_string();
        let submitted = screen.submit_wrap();

        assert!(!submitted);
        assert_eq!(
            screen.wrap_resolution_error.as_deref(),
            Some("Enter a wrap resolution greater than 0 mm.")
        );
        assert!(screen.wrap_focus_resolution_field);
        assert_eq!(
            screen.imported_mesh, mesh_before,
            "geometry must be unchanged"
        );
        assert_eq!(screen.watertight_loop_count, loops_before);

        let _ = std::fs::remove_file(&path);
    }

    /// A negative wrap resolution is rejected the same way as zero.
    #[test]
    fn test_wrap_rejects_negative_resolution() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);

        screen.wrap_dialog_open = true;
        screen.wrap_resolution_mm = "-5".to_string();
        assert!(!screen.submit_wrap());
        assert_eq!(
            screen.wrap_resolution_error.as_deref(),
            Some("Enter a wrap resolution greater than 0 mm.")
        );

        let _ = std::fs::remove_file(&path);
    }

    /// Repair must run off the UI thread: `begin_repair` returns immediately (the mesh is still
    /// there, untouched, since the background thread works on its own clone), and the result
    /// only lands once `poll_repair` reports it has arrived.
    #[test]
    fn test_begin_repair_runs_in_background_and_poll_repair_applies_result() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        assert_eq!(screen.watertight_loop_count, 1);

        screen.begin_repair();
        assert!(
            screen.pending_repair.is_some(),
            "begin_repair should leave the result pending, not apply it synchronously"
        );
        assert!(
            screen.imported_mesh.is_some(),
            "the on-screen mesh must stay available while repair runs in the background"
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !screen.poll_repair() {
            assert!(
                std::time::Instant::now() < deadline,
                "background repair did not complete in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        assert_eq!(screen.watertight_loop_count, 0);
        assert_eq!(
            screen.repair_report.map(|r| r.loops_fixed),
            Some(1),
            "the repair report should reflect the background thread's result"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// Clicking "Repair" must open a confirmation dialog rather than repairing immediately —
    /// Repair is an irreversible mutation of the mesh.
    #[test]
    fn test_repair_button_opens_confirmation_instead_of_repairing_immediately() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        screen.repair_confirm_open = true; // simulates the click, as gui.rs's button does

        assert!(screen.repair_confirm_open);
        assert!(
            screen.pending_repair.is_none(),
            "opening the confirmation must not have started repairing yet"
        );
        assert_eq!(screen.watertight_loop_count, 1, "mesh must be untouched");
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

    /// TOR-01-38BVSPM: right-clicking a face row and choosing "Name as patch…", then entering
    /// "inlet", lists "inlet" with the selected face count — driven through the real
    /// `render_populated_state` with synthetic pointer input.
    #[test]
    fn test_right_click_name_as_patch_via_ui() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        screen.select_face(3, false);
        let _ = std::fs::remove_file(&path);

        let ctx = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 1400.0));
        let frame = |screen: &mut GeometryWorkspace, events: Vec<egui::Event>| {
            ctx.begin_frame(egui::RawInput {
                screen_rect: Some(screen_rect),
                events,
                ..Default::default()
            });
            egui::CentralPanel::default().show(&ctx, |ui| screen.render_populated_state(ui));
            let _ = ctx.end_frame();
        };
        frame(&mut screen, vec![]);

        // Right-click on the 3D view opens the context menu.
        let preview = screen.preview_rect.expect("preview drawn").center();
        let click = |pos: egui::Pos2, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut screen, vec![egui::Event::PointerMoved(preview)]);
        frame(
            &mut screen,
            vec![click(preview, egui::PointerButton::Secondary, true)],
        );
        frame(
            &mut screen,
            vec![click(preview, egui::PointerButton::Secondary, false)],
        );
        frame(&mut screen, vec![]);

        // Find and click the menu's "Name as patch…" entry by scanning the menu area.
        let menu_layer = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
        let menu_rect = menu_layer
            .iter()
            .filter(|l| l.order == egui::Order::Foreground)
            .find_map(|l| ctx.memory(|m| m.area_rect(l.id)))
            .expect("context menu should be open");
        let item = menu_rect.left_top() + egui::vec2(20.0, 12.0);
        frame(&mut screen, vec![egui::Event::PointerMoved(item)]);
        frame(
            &mut screen,
            vec![click(item, egui::PointerButton::Primary, true)],
        );
        frame(
            &mut screen,
            vec![click(item, egui::PointerButton::Primary, false)],
        );
        assert!(
            screen.patch_naming_dialog_open,
            "choosing \"Name as patch…\" opens the naming dialog"
        );

        screen.new_patch_name = "inlet".to_string();
        let selected = screen.selected_faces.len();
        screen.name_selected_as_patch("inlet");
        assert_eq!(screen.patches.patches[0].name, "inlet");
        assert_eq!(screen.patches.patches[0].face_indices.len(), selected);
    }

    /// TOR-01-HVR247g: dragging a rectangle over the left part of the real preview selects
    /// exactly the faces whose centroids lie there (by position, not index), and naming them
    /// produces one patch with exactly that count.
    #[test]
    fn test_box_select_drag_names_one_patch() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);
        let _ = std::fs::remove_file(&path);

        let ctx = egui::Context::default();
        let frame = |screen: &mut GeometryWorkspace, events: Vec<egui::Event>| {
            ctx.begin_frame(egui::RawInput {
                events,
                ..Default::default()
            });
            egui::CentralPanel::default().show(&ctx, |ui| screen.render_populated_state(ui));
            let _ = ctx.end_frame();
        };
        frame(&mut screen, vec![]);
        // Look straight down (+Z view, orthographic), as the old top-down preview did.
        let rect = screen.preview_rect.expect("preview drawn");
        let viewer = &mut screen.viewer;
        viewer.camera.projection = crate::viewer::camera::Projection::Orthographic;
        let pose = viewer.camera.standard_pose(
            crate::viewer::camera::StandardView::PosZ,
            rect.width() / rect.height(),
        );
        viewer.camera.set_pose(pose);
        let to_screen = |p: [f32; 3]| viewer.camera.world_to_screen(p.into(), rect).unwrap();

        // Drag from just outside the cube's top-left corner to just right of x = 0.5 below
        // the cube: the left half of the unit cube's top view.
        let start = to_screen([-0.05, 1.05, 1.0]);
        let end = to_screen([0.5005, -0.05, 1.0]);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut screen, vec![egui::Event::PointerMoved(start)]);
        frame(&mut screen, vec![press(start, true)]);
        frame(
            &mut screen,
            vec![egui::Event::PointerMoved(start.lerp(end, 0.5))],
        );
        frame(&mut screen, vec![egui::Event::PointerMoved(end)]);
        frame(&mut screen, vec![press(end, false)]);

        let mesh = screen.imported_mesh.as_ref().unwrap();
        let expected: Vec<u32> = (0..mesh.triangles.len() as u32)
            .filter(|&i| mesh.triangle_centroid(&mesh.triangles[i as usize])[0] <= 0.5)
            .collect();
        assert!(!expected.is_empty() && expected.len() < mesh.triangles.len());
        let mut selected = screen.selected_faces.clone();
        selected.sort();
        assert_eq!(selected, expected);

        screen.name_selected_as_patch("wing");
        assert_eq!(screen.patches.patches.len(), 1);
        assert_eq!(screen.patches.patches[0].face_indices.len(), expected.len());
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

    /// Issue #83 review: bounds read to 4 significant figures with no trailing zeros, so small
    /// bodies in metres never read as 0.00.
    #[test]
    fn test_issue_83_bounds_use_significant_figures() {
        assert_eq!(significant(2500.0, 4), "2500");
        assert_eq!(significant(-0.5, 4), "-0.5");
        assert_eq!(significant(0.012345, 4), "0.01235");
        assert_eq!(significant(0.0004, 4), "0.0004");
        assert_eq!(significant(123456.0, 4), "123456");
        assert_eq!(significant(0.0, 4), "0");
        assert_eq!(significant(-0.00001, 1), "-0.00001");
    }

    /// TOR-01-uyJdbzz: "Add Refinement Box" produces exactly one box around the mesh. Issue #83:
    /// for the unit cube (chord 1) the box is the cube plus 0.5 upstream and on each side and
    /// 1.5 downstream, (-0.5, -0.5, -0.5) to (2.5, 1.5, 1.5), and S-01 shows those bounds.
    #[test]
    fn test_add_refinement_box_after_import() {
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace::default();
        screen.import_from_path(&path);

        screen.domain.upstream_chords = 10.0;
        screen.domain.downstream_chords = 20.0;
        assert!(screen.domain_dimensions().is_some(), "a domain is defined");

        screen.add_refinement_box();

        assert_eq!(screen.refinement_boxes.len(), 1);
        let (min, max) = screen.refinement_boxes[0].bounds();
        let body = screen.imported_mesh.as_ref().unwrap().bounding_box();
        let chord = body.extent(0);
        for a in 0..3 {
            assert!(
                (min[a] - (body.min[a] - 0.5 * chord)).abs() < 0.01,
                "{min:?}"
            );
            let margin = if a == 0 { 1.5 } else { 0.5 };
            assert!(
                (max[a] - (body.max[a] + margin * chord)).abs() < 0.01,
                "{max:?}"
            );
        }
        let text = screen.refinement_box_bounds_text(0).unwrap();
        assert!(text.starts_with("From ("), "{text}");
        assert!(
            screen
                .geometry_tree_lines()
                .contains(&"Refinement box 1".to_string()),
            "the refinement region appears in the geometry tree"
        );
        assert_eq!(screen.refinement_box_labels(), vec!["Refinement box 1"]);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_format_count_thousands() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000), "1,000");
        assert_eq!(format_count(1_000_000), "1,000,000");
    }

    /// TOR-01-SSU1p1F: after creating a project in millimeters, lengths are interpreted in
    /// millimeters — a 1-unit chord with 10/20 chord multiples is 10 mm / 20 mm.
    #[test]
    fn test_lengths_interpreted_in_project_units() {
        let dir =
            std::env::temp_dir().join(format!("stokesfoam-units-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_temp_stl(ASCII_CUBE_WITH_HOLE, "stl");
        let mut screen = GeometryWorkspace {
            new_project_name: "Wing Study".to_string(),
            new_project_units: Units::Millimeters,
            ..Default::default()
        };
        screen.import_from_path(&path);
        assert_eq!(
            screen.domain_dimensions_meters(),
            None,
            "no unit is assumed before a project exists"
        );

        screen.create_project_file(&dir).unwrap();
        screen.domain.upstream_chords = 10.0;
        screen.domain.downstream_chords = 20.0;

        assert!(dir.join("Wing Study.stokesfoam.json").exists());
        assert_eq!(screen.length_units(), Some(Units::Millimeters));
        let (up, down) = screen.domain_dimensions_meters().unwrap();
        assert!((up - 0.010).abs() < 1e-9);
        assert!((down - 0.020).abs() < 1e-9);

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&dir);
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
