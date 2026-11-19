//! The Post-Processing screen (S-05) — reads a converged run's result fields straight from
//! disk (never from any in-app run metadata, so a case solved from a plain WSL terminal reads
//! identically to one solved through the GUI), shows them on the case's own mesh and as a
//! per-field summary, lets the user add a cut plane and read the field values at a picked
//! point, and exports a report. TOR-05-jOrfkkV / TOR-05-z7SkUGs / TOR-05-7Bqk6Wh /
//! TOR-05-QgkX7gX / TOR-05-NdYX1ws. Also the field selector's five derived fields and the
//! Force Breakdown table: TOR-05-qfryvEN / TOR-05-2qbyXRx.
//!
//! The case is loaded on a background thread (`post_processing::case_loader`), so the screen
//! shows a real Loading state with a spinner from its first frame and offers Cancel once the
//! load has taken 10 seconds (UX Baseline "Screen states" / "Progress feedback").

use crate::theme;
use crate::viewport::MeshViewport;
use crate::widgets::error_banner::ErrorBanner;
use geometry::mesh::TriangleMesh;
use post_processing::case_loader::{self, CaseLoadError, LoadedCase};
use post_processing::cut_plane::{self, CutPlane};
use post_processing::derived_fields;
use post_processing::field_reader::ResultFields;
use post_processing::forces_reader::{self, PatchForces};
use post_processing::poly_mesh::PolyMesh;
use post_processing::report::{self, ReportContent};
use run_control::history::{RunHistory, RunStatusRecord};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// TOR-05-QgkX7gX: the Empty state's text and its link to Run & Monitoring (S-04).
pub const EMPTY_TEXT: &str = "No converged run to inspect yet.";
pub const GO_TO_RUN_LINK: &str = "Go to Run & Monitor";
pub const LOADING_TEXT: &str = "Loading fields…";
pub const CANCEL_LABEL: &str = "Cancel";
pub const RETRY_LABEL: &str = "Retry";
pub const ADD_CUT_PLANE_LABEL: &str = "Add Cut Plane";
pub const EXPORT_REPORT_LABEL: &str = "Export Report…";
/// Keyboard & focus: the keyboard alternative to clicking a point in the viewport.
pub const PICK_CENTRE_LABEL: &str = "Pick at Plane Centre";
pub const PICK_HINT: &str = "Click a point in the viewport to read a field value there.";
/// How the point readout's values are obtained (TOR-05-z7SkUGs "at that exact point").
pub const SAMPLING_NOTE: &str = "Point values are reconstructed linearly at the point from the \
     cell whose centre is nearest it: the cell value plus its gradient times the offset.";
/// UX Baseline "Progress feedback": a load lasting this long offers Cancel.
pub const CANCEL_AFTER: Duration = Duration::from_secs(10);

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

/// TOR-05-QgkX7gX: what the project's Run History says about this case's latest run — the
/// converged-run signal S-05's Empty state is based on (shared with Run & Monitoring's
/// history, Epic YptOlU9), never a guess from the folder alone.
#[derive(Clone, Debug, PartialEq)]
pub enum RunSignal {
    /// No run of this case is recorded — e.g. it was solved from a plain WSL terminal
    /// (TOR-05-jOrfkkV). Its results on disk are then the only evidence, and are opened.
    NoRecord,
    /// The latest recorded run of this case: its 1-based row in the Run History table, its
    /// status, and the iteration it ended at.
    Latest {
        position: usize,
        status: RunStatusRecord,
        final_iteration: Option<u32>,
    },
}

impl RunSignal {
    /// The latest record in `history` that solved `case_dir` (a record written before case
    /// directories were recorded counts as this project's case).
    pub fn from_history(history: &RunHistory, case_dir: &Path) -> Self {
        history
            .records
            .iter()
            .enumerate()
            .rfind(|(_, r)| r.case_dir.as_deref().is_none_or(|d| d == case_dir))
            .map(|(i, r)| RunSignal::Latest {
                position: i + 1,
                status: r.status,
                final_iteration: r.final_iteration,
            })
            .unwrap_or(RunSignal::NoRecord)
    }

    fn converged(&self) -> bool {
        matches!(
            self,
            RunSignal::Latest {
                status: RunStatusRecord::Converged,
                ..
            }
        )
    }
}

/// Loads one case — `case_loader::load_case` in the app; tests substitute a loader they hold
/// open to exercise the Loading state and Cancel.
pub type CaseLoader =
    Arc<dyn Fn(&Path, &AtomicBool) -> Result<LoadedCase, CaseLoadError> + Send + Sync>;

struct LoadJob {
    rx: mpsc::Receiver<Result<LoadedCase, CaseLoadError>>,
    cancel: Arc<AtomicBool>,
    started_at: Instant,
}

/// What the Populated state's controls asked the app to do this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PopulatedAction {
    pub export_report: bool,
}

pub struct PostProcessing {
    pub state: ScreenState,
    pub error: Option<ErrorBanner>,
    pub case_dir: PathBuf,
    pub case_name: String,
    pub poly_mesh: Option<PolyMesh>,
    pub fields: Option<ResultFields>,
    /// The final time directory's name, e.g. `"1000"`.
    pub time_name: String,
    /// The `application` entry of `system/controlDict`, or the problem reading it.
    pub solver: Result<String, String>,
    /// The run this screen was opened for.
    pub run: RunSignal,
    /// The (case, run signal) the Empty/open decision was last made for — re-decided only
    /// when either changes or the tab is entered, so the Empty state never re-reads the case
    /// folder every frame.
    decided_for: Option<(PathBuf, RunSignal)>,
    pub cut_plane: Option<CutPlane>,
    pub picked_point: Option<[f64; 3]>,
    /// Why the last click picked nothing (e.g. it missed the cut plane).
    pub pick_message: Option<String>,
    /// TOR-05-qfryvEN: the field selector's current choice.
    pub selected_field: DerivedField,
    /// The raw field the viewport's mesh surface is coloured by.
    pub color_field: String,
    /// The case's kinematic viscosity — `constant/transportProperties` (OpenFOAM v2406) or
    /// `constant/physicalProperties` (OpenFOAM 11), see
    /// `derived_fields::read_case_kinematic_viscosity`. `None` when neither file is readable or
    /// parses to a positive value; wall shear stress and y+ then show a named unavailable
    /// message (`selected_field_value_text`), never a silent default.
    pub nu: Option<f64>,
    /// The viewport needs the (re)coloured mesh surface (`take_mesh_update`).
    mesh_dirty: bool,
    /// Where the viewport was drawn on the last frame.
    pub viewport_rect: Option<egui::Rect>,
    /// TOR-05-7Bqk6Wh: the last export's outcome — a success line, or a failure banner.
    pub report_status: Option<String>,
    pub report_banner: Option<ErrorBanner>,
    job: Option<LoadJob>,
    pub loader: CaseLoader,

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
            case_dir: PathBuf::new(),
            case_name: String::new(),
            poly_mesh: None,
            fields: None,
            time_name: String::new(),
            solver: Err("no case is open".to_string()),
            run: RunSignal::NoRecord,
            decided_for: None,
            cut_plane: None,
            picked_point: None,
            pick_message: None,
            selected_field: DerivedField::TotalPressure,
            color_field: "p".to_string(),
            nu: None,
            mesh_dirty: false,
            viewport_rect: None,
            report_status: None,
            report_banner: None,
            job: None,
            loader: Arc::new(case_loader::load_case),

            attached_credibility: None,
        }
    }
}

/// TOR-05-NdYX1ws: each way a case can fail to load, named with its own fix.
pub fn load_error_banner(error: CaseLoadError) -> ErrorBanner {
    let (problem, next_action) = match error {
        CaseLoadError::Incomplete => (
            "Could not read the result fields: the time directory is incomplete.",
            "Wait for the run to finish writing, then retry.",
        ),
        CaseLoadError::NoResults => (
            "Could not read the result fields: the case has no result time directory (only \
             the initial conditions in 0).",
            "Run the solver on Run & Monitor, then retry.",
        ),
        CaseLoadError::DecomposedOnly => (
            "Could not read the result fields: the results are only in the processor* \
             directories of a parallel run.",
            "Run reconstructPar in the case folder, then retry.",
        ),
        CaseLoadError::MeshMissing => (
            "Could not read the mesh: the case has no constant/polyMesh.",
            "Mesh the case on the Mesh tab, then retry.",
        ),
        CaseLoadError::MeshUnreadable => (
            "Could not read the mesh: constant/polyMesh is damaged or inconsistent.",
            "Re-run the mesher for this case, then retry.",
        ),
        CaseLoadError::Cancelled => (
            "Loading the result fields was cancelled.",
            "Click Retry to load them again.",
        ),
    };
    ErrorBanner::new(problem, next_action, RETRY_LABEL)
}

/// A value for display: at most 3 decimals, trailing zeros trimmed (`-142.3`, `100.825`, `0`).
pub fn format_number(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

fn with_unit(value: String, unit: &str) -> String {
    if unit.is_empty() {
        value
    } else {
        format!("{value} {unit}")
    }
}

fn format_vector(v: [f64; 3]) -> String {
    format!(
        "({}, {}, {})",
        format_number(v[0]),
        format_number(v[1]),
        format_number(v[2])
    )
}

fn format_vec3(v: [f64; 3]) -> String {
    format!("({:.3}, {:.3}, {:.3})", v[0], v[1], v[2])
}

/// The order fields are listed in: pressure first, then velocity, then turbulence.
const DISPLAY_ORDER: [&str; 4] = ["p", "U", "k", "epsilon"];

impl PostProcessing {
    /// TOR-05-QgkX7gX / TOR-05-jOrfkkV: called every frame the tab renders. Decides between
    /// the Empty state and opening the case — only when the case, or its latest run's record,
    /// changed, or the user just entered the tab (`entered`) — so the Empty state costs no
    /// disk access per frame. A converged latest run opens; any other latest run (running,
    /// failed, stopped, finished unconverged) is Empty; with no record at all, results on
    /// disk (a run from outside the application) open.
    pub fn sync(
        &mut self,
        case_dir: &Path,
        case_name: &str,
        signal: RunSignal,
        entered: bool,
        now: Instant,
    ) {
        let decided = self
            .decided_for
            .as_ref()
            .is_some_and(|(dir, s)| dir == case_dir && *s == signal);
        if decided && !(entered && self.state == ScreenState::Empty) {
            return;
        }
        let should_open = match &signal {
            RunSignal::Latest { .. } => signal.converged(),
            RunSignal::NoRecord => case_loader::has_results_on_disk(case_dir),
        };
        if should_open {
            self.open(case_dir, case_name, signal, now);
        } else {
            self.cancel_job();
            self.clear_case(case_dir, case_name, signal.clone());
            self.decided_for = Some((case_dir.to_path_buf(), signal));
            self.state = ScreenState::Empty;
        }
    }

    fn clear_case(&mut self, case_dir: &Path, case_name: &str, signal: RunSignal) {
        self.case_dir = case_dir.to_path_buf();
        self.case_name = case_name.to_string();
        self.run = signal;
        self.poly_mesh = None;
        self.fields = None;
        self.time_name.clear();
        self.solver = Err("no case is open".to_string());
        self.nu = None;
        self.cut_plane = None;
        self.picked_point = None;
        self.pick_message = None;
        self.report_status = None;
        self.report_banner = None;
        self.error = None;
    }

    fn cancel_job(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// TOR-05-jOrfkkV / TOR-05-NdYX1ws: (re)loads the case on a background thread — used by
    /// the Run & Monitoring convergence trigger, by `sync`, and by Retry. The screen is in
    /// Loading from this call until `poll` receives the result.
    pub fn open(&mut self, case_dir: &Path, case_name: &str, signal: RunSignal, now: Instant) {
        self.cancel_job();
        self.clear_case(case_dir, case_name, signal.clone());
        self.decided_for = Some((case_dir.to_path_buf(), signal));

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let loader = Arc::clone(&self.loader);
        let thread_cancel = Arc::clone(&cancel);
        let dir = case_dir.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("post-processing-load".to_string())
            .spawn(move || {
                let _ = tx.send(loader(&dir, &thread_cancel));
            });
        match spawned {
            Ok(_) => {
                self.job = Some(LoadJob {
                    rx,
                    cancel,
                    started_at: now,
                });
                self.state = ScreenState::Loading;
            }
            Err(e) => {
                tracing::error!("post-processing: could not start the loader thread: {e}");
                self.error = Some(ErrorBanner::new(
                    "Could not start loading the result fields: the system refused a new \
                     thread.",
                    "Close other programs, then click Retry.",
                    RETRY_LABEL,
                ));
                self.state = ScreenState::Error;
            }
        }
    }

    /// Retry: loads the same case again.
    pub fn retry(&mut self, now: Instant) {
        let (dir, name, run) = (
            self.case_dir.clone(),
            self.case_name.clone(),
            self.run.clone(),
        );
        self.open(&dir, &name, run, now);
    }

    /// Called every frame: applies the background load's result once it arrives.
    pub fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        match job.rx.try_recv() {
            Ok(result) => {
                self.job = None;
                self.apply(result);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.job = None;
                tracing::error!("post-processing: the loader thread stopped without a result");
                self.error = Some(ErrorBanner::new(
                    "Could not read the result fields: the loader stopped unexpectedly.",
                    "Click Retry to load them again.",
                    RETRY_LABEL,
                ));
                self.state = ScreenState::Error;
            }
        }
    }

    /// Tests: blocks until the background load delivers, then applies it — the frame-level
    /// equivalent of the user waiting for the spinner to finish.
    #[cfg(test)]
    pub(crate) fn wait_for_load(&mut self) {
        if let Some(job) = self.job.take() {
            let result = job
                .rx
                .recv_timeout(Duration::from_secs(30))
                .expect("the case loader never delivered");
            self.apply(result);
        }
    }

    /// UX Baseline "Progress feedback": Cancel on a load that has run 10 s or more.
    pub fn cancel_loading(&mut self) {
        if self.job.is_none() {
            return;
        }
        self.cancel_job();
        tracing::info!("post-processing: loading cancelled by the user");
        self.error = Some(load_error_banner(CaseLoadError::Cancelled));
        self.state = ScreenState::Error;
    }

    /// How long the current load has been running at `now`.
    pub fn loading_elapsed(&self, now: Instant) -> Option<Duration> {
        self.job
            .as_ref()
            .map(|j| now.saturating_duration_since(j.started_at))
    }

    fn apply(&mut self, result: Result<LoadedCase, CaseLoadError>) {
        match result {
            Ok(loaded) => {
                tracing::info!(
                    "post-processing: loaded {} cells, final time {}",
                    loaded.poly_mesh.cell_centers.len(),
                    loaded.time_name
                );
                self.poly_mesh = Some(loaded.poly_mesh);
                self.fields = Some(loaded.fields);
                self.time_name = loaded.time_name;
                self.nu = loaded.nu;
                self.solver = loaded.solver;
                if !self.field_names().contains(&self.color_field) {
                    self.color_field = "p".to_string();
                }
                self.mesh_dirty = true;
                self.error = None;
                self.state = ScreenState::Populated;
            }
            Err(e) => {
                tracing::warn!("post-processing: case could not be loaded: {e:?}");
                self.error = Some(load_error_banner(e));
                self.state = ScreenState::Error;
            }
        }
    }

    pub fn cell_count(&self) -> usize {
        self.poly_mesh
            .as_ref()
            .map(|m| m.cell_centers.len())
            .unwrap_or(0)
    }

    /// The loaded raw fields, in display order.
    pub fn field_names(&self) -> Vec<String> {
        let Some(fields) = &self.fields else {
            return Vec::new();
        };
        DISPLAY_ORDER
            .iter()
            .filter(|n| fields.fields.contains_key(**n))
            .map(|n| n.to_string())
            .collect()
    }

    fn is_vector_field(&self, name: &str) -> bool {
        self.fields
            .as_ref()
            .and_then(|f| f.vector_values(name, self.cell_count()))
            .is_some()
    }

    /// A field's per-cell scalar (or, for a vector field, magnitude) values.
    fn cell_magnitudes(&self, name: &str) -> Option<Vec<f64>> {
        let fields = self.fields.as_ref()?;
        let n = self.cell_count();
        if let Some(values) = fields.scalar_values(name, n) {
            return Some(values);
        }
        fields.vector_values(name, n).map(|vs| {
            vs.iter()
                .map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
                .collect()
        })
    }

    fn display_name(&self, name: &str) -> String {
        if self.is_vector_field(name) {
            format!("|{name}|")
        } else {
            name.to_string()
        }
    }

    fn unit_of(&self, name: &str) -> String {
        self.fields
            .as_ref()
            .map(|f| f.unit(name).to_string())
            .unwrap_or_default()
    }

    /// TOR-05-jOrfkkV: one line per field of the final time directory — its minimum, maximum,
    /// and unweighted mean over the cells, with the field's own units (vector fields by
    /// magnitude), e.g. `p: min 100.25 · max 101.35 · mean 100.8 Pa`.
    pub fn field_summary_lines(&self) -> Vec<String> {
        self.field_names()
            .iter()
            .filter_map(|name| {
                let values = self.cell_magnitudes(name)?;
                if values.is_empty() {
                    return None;
                }
                let min = values.iter().copied().fold(f64::INFINITY, f64::min);
                let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let mean = values.iter().sum::<f64>() / values.len() as f64;
                Some(with_unit(
                    format!(
                        "{}: min {} · max {} · mean {}",
                        self.display_name(name),
                        format_number(min),
                        format_number(max),
                        format_number(mean)
                    ),
                    &self.unit_of(name),
                ))
            })
            .collect()
    }

    /// TOR-05-jOrfkkV: the case's boundary surface (each polygonal boundary face fanned into
    /// triangles) and one colour per triangle — its owner cell's `color_field` value on the
    /// theme colour map, scaled between that field's minimum and maximum.
    pub fn boundary_surface(&self) -> Option<(TriangleMesh, Vec<[f32; 3]>)> {
        let mesh = self.poly_mesh.as_ref()?;
        let values = self.cell_magnitudes(&self.color_field)?;
        let min = values.iter().copied().fold(f64::INFINITY, f64::min);
        let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let span = max - min;
        let vertices = mesh
            .points
            .iter()
            .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
            .collect();
        let mut triangles = Vec::new();
        let mut colors = Vec::new();
        for face in &mesh.boundary_faces {
            let value = *values.get(face.owner_cell)?;
            let t = if span > 0.0 {
                ((value - min) / span) as f32
            } else {
                0.5
            };
            let color = theme::colormap(t);
            for k in 1..face.vertices.len().saturating_sub(1) {
                triangles.push([
                    face.vertices[0] as u32,
                    face.vertices[k] as u32,
                    face.vertices[k + 1] as u32,
                ]);
                colors.push(color);
            }
        }
        Some((
            TriangleMesh {
                vertices,
                triangles,
            },
            colors,
        ))
    }

    /// The coloured surface, once after each load or colour-field change — the caller hands
    /// it to the viewport (`MeshViewport::set_colored_mesh`).
    pub fn take_mesh_update(&mut self) -> Option<(TriangleMesh, Vec<[f32; 3]>)> {
        if !self.mesh_dirty {
            return None;
        }
        self.mesh_dirty = false;
        self.boundary_surface()
    }

    /// The viewport legend: which field colours the surface, over which range.
    pub fn color_legend(&self) -> Option<String> {
        let values = self.cell_magnitudes(&self.color_field)?;
        let min = values.iter().copied().fold(f64::INFINITY, f64::min);
        let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Some(with_unit(
            format!(
                "Colour: {} from {} (low) to {} (high)",
                self.display_name(&self.color_field),
                format_number(min),
                format_number(max)
            ),
            &self.unit_of(&self.color_field),
        ))
    }

    /// The bounding box of the mesh's points.
    fn mesh_bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        cut_plane::bounds(&self.poly_mesh.as_ref()?.points)
    }

    /// TOR-05-z7SkUGs: a plane normal to z through the mesh's own bounding-box centre.
    pub fn add_cut_plane(&mut self) {
        let Some((min, max)) = self.mesh_bounds() else {
            return;
        };
        self.cut_plane = Some(cut_plane::default_cut_plane([
            (min[0] + max[0]) / 2.0,
            (min[1] + max[1]) / 2.0,
            (min[2] + max[2]) / 2.0,
        ]));
        self.picked_point = None;
        self.pick_message = None;
    }

    /// The cut plane's description, e.g. `z = 0.5 m` (OpenFOAM meshes are in metres).
    pub fn cut_plane_text(&self) -> Option<String> {
        self.cut_plane
            .map(|p| format!("{} = {} m", p.axis.name(), format_number(p.offset)))
    }

    /// TOR-05-z7SkUGs: picks where a world-space ray (from `MeshViewport::screen_to_ray`)
    /// crosses the cut plane, if it crosses it inside the mesh's bounds.
    pub fn pick_on_ray(&mut self, origin: [f32; 3], direction: [f32; 3]) {
        let (Some(plane), Some(bounds)) = (self.cut_plane, self.mesh_bounds()) else {
            return;
        };
        let origin = origin.map(f64::from);
        let direction = direction.map(f64::from);
        let extent = (0..3)
            .map(|i| bounds.1[i] - bounds.0[i])
            .fold(0.0_f64, f64::max);
        match cut_plane::ray_plane_intersection(origin, direction, plane)
            .filter(|p| cut_plane::within_bounds(*p, bounds, extent * 1e-6))
        {
            Some(point) => {
                self.picked_point = Some(point);
                self.pick_message = None;
            }
            None => {
                self.picked_point = None;
                self.pick_message = Some(
                    "That click missed the cut plane. Click inside the outlined plane, or use \
                     Pick at Plane Centre."
                        .to_string(),
                );
            }
        }
    }

    /// Keyboard & focus: picks the cut plane's centre (the "Pick at Plane Centre" button, and
    /// Enter/Space on the focused viewport).
    pub fn pick_plane_centre(&mut self) {
        let (Some(plane), Some(bounds)) = (self.cut_plane, self.mesh_bounds()) else {
            self.pick_message = Some("Add a cut plane first, then pick a point on it.".to_string());
            return;
        };
        self.picked_point = Some(cut_plane::plane_centre(plane, bounds));
        self.pick_message = None;
    }

    /// TOR-05-z7SkUGs: every raw field's value at the picked point, reconstructed linearly
    /// from the nearest-centred cell (`SAMPLING_NOTE`), as (name, display text with units).
    pub fn picked_field_values(&self) -> Vec<(String, String)> {
        let (Some(point), Some(fields), Some(mesh)) =
            (self.picked_point, &self.fields, &self.poly_mesh)
        else {
            return Vec::new();
        };
        let Some(cell) = cut_plane::nearest_cell(point, &mesh.cell_centers) else {
            return Vec::new();
        };
        let n = self.cell_count();
        self.field_names()
            .into_iter()
            .map(|name| {
                let unit = fields.unit(&name).to_string();
                let text = if let Some(values) = fields.scalar_values(&name, n) {
                    derived_fields::reconstruct_scalar_at(point, cell, mesh, &values)
                        .map(format_number)
                } else {
                    fields.vector_values(&name, n).and_then(|values| {
                        derived_fields::reconstruct_vector_at(point, cell, mesh, &values)
                            .map(format_vector)
                    })
                };
                let text = match text {
                    Some(t) => with_unit(t, &unit),
                    None => "unavailable".to_string(),
                };
                (name, text)
            })
            .collect()
    }

    /// TOR-05-z7SkUGs: the point readout line, e.g.
    /// `Point (1.20, 0.00, 0.35) · p = -142.3 Pa · U = (18.1, 0.2, -0.4) m/s`.
    pub fn point_readout(&self) -> Option<String> {
        let point = self.picked_point?;
        let mut line = format!("Point ({:.2}, {:.2}, {:.2})", point[0], point[1], point[2]);
        for (name, value) in self.picked_field_values() {
            line.push_str(&format!(" · {name} = {value}"));
        }
        Some(line)
    }

    /// The wireframe's run line: `Run 21 · Converged at iteration 1,204`.
    pub fn run_line(&self) -> String {
        match &self.run {
            RunSignal::Latest {
                position,
                status: RunStatusRecord::Converged,
                final_iteration: Some(iteration),
            } => format!(
                "Run {position} · Converged at iteration {}",
                report::format_thousands(*iteration as usize)
            ),
            RunSignal::Latest {
                position, status, ..
            } => format!("Run {position} · {}", status.label()),
            RunSignal::NoRecord => format!(
                "Run outside StokesFOAM (not in this project's Run History) · final time {}",
                self.time_name
            ),
        }
    }

    /// The Report Preview's first line, with the solver from `system/controlDict`.
    pub fn case_line(&self) -> String {
        match &self.solver {
            Ok(solver) => report::case_line(&self.case_name, solver, self.cell_count()),
            Err(problem) => format!(
                "Case: {}, solver unknown ({problem}), {} cells.",
                self.case_name,
                report::format_thousands(self.cell_count())
            ),
        }
    }

    /// TOR-05-7Bqk6Wh: everything on screen, as report content. A case whose solver cannot
    /// be read from `system/controlDict` is refused with the fix, never reported as a guess.
    pub fn report_content(&self) -> Result<ReportContent, ErrorBanner> {
        let solver = self.solver.clone().map_err(|problem| {
            ErrorBanner::new(
                format!("Could not export the report: the solver is unknown ({problem})."),
                "Add an application entry to the case's system/controlDict, then click Export \
                 Report… again.",
                "Dismiss",
            )
        })?;
        Ok(self.report_content_with_solver(solver))
    }

    fn report_content_with_solver(&self, solver: String) -> ReportContent {
        ReportContent {
            case_name: self.case_name.clone(),
            solver,
            cell_count: self.cell_count(),
            run_line: self.run_line(),
            final_time: self.time_name.clone(),
            converged: self.run.converged(),
            cut_plane: self.cut_plane_text(),
            field_summary: self.field_summary_lines(),
            point_readout: self.point_readout(),
        }
    }

    /// TOR-05-7Bqk6Wh / TOR-07-6iiNBJ9: the Report Preview's lines — the case line, the
    /// convergence line, then the attached credibility record (if any), exactly as the
    /// exported report writes them.
    pub fn report_preview_lines(&self) -> Vec<String> {
        let mut lines = vec![self.case_line()];
        if self.run.converged() {
            lines.push("Residuals converged.".to_string());
        }
        if let Some(credibility) = &self.attached_credibility {
            lines.extend(credibility.iter().cloned());
        }
        lines
    }

    /// TOR-05-7Bqk6Wh / TOR-07-6iiNBJ9: the full report text — case, run, cut plane, field
    /// summary and point readout, then the attached credibility record. A solver that cannot
    /// be read is written as unknown with its reason, as the preview shows it; exporting such
    /// a case is refused (`export_report_to`).
    pub fn report_text(&self) -> String {
        let solver = match &self.solver {
            Ok(solver) => solver.clone(),
            Err(problem) => format!("solver unknown ({problem})"),
        };
        let text = report::generate_report_text(&self.report_content_with_solver(solver));
        match &self.attached_credibility {
            Some(lines) => report::append_credibility_section(&text, lines),
            None => text,
        }
    }

    /// TOR-05-7Bqk6Wh: writes the report to `path`. The outcome is shown on screen (a success
    /// line, or a banner naming the problem and the next action) and logged without the path.
    pub fn export_report_to(&mut self, path: &Path) -> Result<(), ErrorBanner> {
        let result = self.report_content().and_then(|_| {
            report::write_report(path, &self.report_text()).map_err(|e| {
                tracing::error!("post-processing: report could not be written: {e}");
                ErrorBanner::new(
                    format!("Could not write the report ({e})."),
                    "Choose a folder you can write to, then click Export Report… again.",
                    "Dismiss",
                )
            })
        });
        match &result {
            Ok(()) => {
                tracing::info!("post-processing: report written");
                self.report_banner = None;
                self.report_status = Some(format!("Report written to {}.", path.display()));
            }
            Err(banner) => {
                self.report_status = None;
                self.report_banner = Some(banner.clone());
            }
        }
        result
    }

    /// TOR-05-qfryvEN: the cell-based derived fields' per-cell value, in cell order. `None` for
    /// the wall-based fields (`is_wall_based`) or when a required raw field is missing.
    pub fn derived_cell_values(&self, field: DerivedField) -> Option<Vec<f64>> {
        let poly_mesh = self.poly_mesh.as_ref()?;
        let fields = self.fields.as_ref()?;
        let n = poly_mesh.cell_centers.len();
        let u = fields.vector_values("U", n)?;
        match field {
            DerivedField::TotalPressure => {
                let p = fields.scalar_values("p", n)?;
                Some(
                    (0..n)
                        .map(|i| derived_fields::total_pressure(p[i], u[i]))
                        .collect(),
                )
            }
            DerivedField::Vorticity => Some(
                (0..n)
                    .map(|i| {
                        derived_fields::vorticity_magnitude(derived_fields::velocity_jacobian(
                            i, poly_mesh, &u,
                        ))
                    })
                    .collect(),
            ),
            DerivedField::QCriterion => Some(
                (0..n)
                    .map(|i| {
                        derived_fields::q_criterion(derived_fields::velocity_jacobian(
                            i, poly_mesh, &u,
                        ))
                    })
                    .collect(),
            ),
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
        let u = self
            .fields
            .as_ref()?
            .vector_values("U", poly_mesh.cell_centers.len())?;
        poly_mesh
            .wall_faces
            .values()
            .flatten()
            .map(|wf| {
                // The loader validated every owner index against the cell count; an
                // out-of-range one is still refused rather than skipped.
                let u_cell = *u.get(wf.owner_cell)?;
                let sample = derived_fields::wall_shear_and_y_plus(u_cell, wf, nu);
                Some(match field {
                    DerivedField::WallShearStress => sample.tau_w,
                    _ => sample.y_plus,
                })
            })
            .collect()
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
}

impl PostProcessing {
    /// TOR-05-QgkX7gX: the Empty state's exact text and link. Returns whether the link was
    /// clicked (the caller switches to Run & Monitor).
    pub fn render_empty_state(ui: &mut egui::Ui) -> bool {
        ui.label(EMPTY_TEXT);
        ui.link(GO_TO_RUN_LINK).clicked()
    }

    /// UX Baseline "Screen states" / "Progress feedback": the Loading state — its text and a
    /// spinner from the first frame, the elapsed time, and Cancel once the load has run 10 s.
    /// Returns whether Cancel was clicked.
    pub fn render_loading_state(&self, ui: &mut egui::Ui, now: Instant) -> bool {
        let elapsed = self.loading_elapsed(now).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(LOADING_TEXT);
        });
        ui.label(format!("Elapsed: {} s", elapsed.as_secs()));
        elapsed >= CANCEL_AFTER && ui.button(CANCEL_LABEL).clicked()
    }

    /// Returns whether the error banner's action ("Retry") was clicked.
    pub fn render_error_state(&self, ui: &mut egui::Ui) -> bool {
        match &self.error {
            Some(banner) => banner.ui(ui).clicked(),
            None => false,
        }
    }

    /// TOR-05-z7SkUGs: draws the cut plane (its in-mesh rectangle, projected through the
    /// viewport's own camera) and the picked-point marker over the viewport, in theme tokens.
    pub fn draw_viewport_overlay(&self, ui: &egui::Ui, viewport: &MeshViewport, rect: egui::Rect) {
        let tokens = theme::tokens_for(ui.visuals());
        let painter = ui.painter_at(rect);
        let to_screen =
            |p: [f64; 3]| viewport.world_to_screen([p[0] as f32, p[1] as f32, p[2] as f32], rect);
        if let (Some(plane), Some(bounds)) = (self.cut_plane, self.mesh_bounds()) {
            let corners: Option<Vec<egui::Pos2>> = cut_plane::plane_corners(plane, bounds)
                .into_iter()
                .map(to_screen)
                .collect();
            if let Some(corners) = corners {
                let (r, g, b) = tokens.cut_plane;
                painter.add(egui::Shape::convex_polygon(
                    corners,
                    egui::Color32::from_rgba_unmultiplied(r, g, b, 48),
                    egui::Stroke::new(2.0_f32, theme::color32(tokens.cut_plane)),
                ));
            }
        }
        if let Some(pos) = self.picked_point.and_then(to_screen) {
            painter.circle(
                pos,
                5.0,
                theme::color32(tokens.pick_marker),
                egui::Stroke::new(2.0_f32, theme::color32(tokens.viewport_bg)),
            );
        }
    }

    /// TOR-05-jOrfkkV / TOR-05-z7SkUGs / TOR-05-7Bqk6Wh: the Populated state — actions, run
    /// line, the coloured mesh with its cut plane and pick, the point readout, the field
    /// summary, the report preview, the derived-field selector, and the Force Breakdown.
    pub fn render_populated(
        &mut self,
        ui: &mut egui::Ui,
        viewport: &mut MeshViewport,
        render_state: Option<&egui_wgpu::RenderState>,
    ) -> PopulatedAction {
        let mut action = PopulatedAction::default();
        ui.horizontal(|ui| {
            if ui.button(ADD_CUT_PLANE_LABEL).clicked() {
                self.add_cut_plane();
            }
            if ui
                .button(EXPORT_REPORT_LABEL)
                .on_hover_text("Ctrl+E")
                .clicked()
            {
                action.export_report = true;
            }
            // Always enabled: a disabled button would break Tab traversal in egui 0.28
            // (see the workflow bar); without a cut plane it says what to do instead.
            if ui.button(PICK_CENTRE_LABEL).clicked() {
                self.pick_plane_centre();
            }
        });
        ui.label(self.run_line());
        if let Some(status) = &self.report_status {
            ui.label(status);
        }
        if let Some(banner) = self.report_banner.clone() {
            if ui
                .push_id("report_banner", |ui| banner.ui(ui))
                .inner
                .clicked()
            {
                self.report_banner = None;
            }
        }

        let names = self.field_names();
        let mut color_field = self.color_field.clone();
        egui::ComboBox::from_label("Colour by")
            .selected_text(self.display_name(&color_field))
            .show_ui(ui, |ui| {
                for name in &names {
                    ui.selectable_value(&mut color_field, name.clone(), self.display_name(name));
                }
            });
        if color_field != self.color_field {
            self.color_field = color_field;
            self.mesh_dirty = true;
        }

        let response = viewport.ui_with_response(ui, render_state);
        let rect = response.rect;
        self.viewport_rect = Some(rect);
        if response.clicked() && self.cut_plane.is_some() {
            match response.interact_pointer_pos() {
                Some(pos) => {
                    let (origin, direction) = viewport.screen_to_ray(pos, rect);
                    self.pick_on_ray(origin, direction);
                }
                // Keyboard activation (Enter/Space on the focused viewport) has no pointer.
                None => self.pick_plane_centre(),
            }
        }
        self.draw_viewport_overlay(ui, viewport, rect);
        if let Some(legend) = self.color_legend() {
            ui.label(legend);
        }
        if let Some(text) = self.cut_plane_text() {
            ui.label(format!("Cut plane: {text}"));
        }

        ui.label(PICK_HINT);
        if let Some(message) = &self.pick_message {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        if let Some(line) = self.point_readout() {
            ui.label(line);
            ui.label(SAMPLING_NOTE);
        }

        ui.separator();
        ui.label(
            egui::RichText::new(format!(
                "Fields at time {} (final time directory)",
                self.time_name
            ))
            .strong(),
        );
        for line in self.field_summary_lines() {
            ui.label(line);
        }

        ui.separator();
        ui.label(egui::RichText::new("Report Preview").strong());
        for line in self.report_preview_lines() {
            ui.label(line);
        }

        ui.separator();
        self.render_field_selector(ui);
        self.render_force_breakdown(ui);
        action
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
}

/// Hand-written OpenFOAM case fixtures — the same files a case solved from a plain WSL
/// terminal leaves behind (FoamFile headers, `dimensions`, `boundaryField`), with no
/// application metadata. Shared by this screen's tests and the app-level S-05 tests.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::path::Path;

    pub const NX: usize = 5;
    pub const NY: usize = 2;
    pub const NZ: usize = 1;
    pub const NU: f64 = 0.01;
    /// Kinematic pressure (incompressible solvers such as simpleFoam).
    pub const KINEMATIC: &str = "[0 2 -2 0 0 0 0]";
    /// Static pressure in pascals (compressible solvers such as rhoSimpleFoam).
    pub const PASCALS: &str = "[1 -1 -2 0 0 0 0]";

    fn vertex_index(i: usize, j: usize, k: usize) -> usize {
        i + j * (NX + 1) + k * (NX + 1) * (NY + 1)
    }

    fn cell_index(i: usize, j: usize, k: usize) -> usize {
        i + j * NX + k * NX * NY
    }

    fn header(class: &str, object: &str) -> String {
        format!(
            "FoamFile\n{{\n    version     2.0;\n    format      ascii;\n    class       {class};\n    object      {object};\n}}\n// * * * * * * * //\n\n"
        )
    }

    fn write_foam_list(path: &Path, class: &str, items: &[String]) {
        let object = path.file_name().unwrap().to_string_lossy().to_string();
        let mut text = header(class, &object);
        text.push_str(&format!("{}\n(\n", items.len()));
        for item in items {
            text.push_str(item);
            text.push('\n');
        }
        text.push_str(")\n");
        std::fs::write(path, text).unwrap();
    }

    /// Every cell centre of the grid, in cell order.
    pub fn cell_centres() -> Vec<[f64; 3]> {
        let mut out = Vec::new();
        for k in 0..NZ {
            for j in 0..NY {
                for i in 0..NX {
                    out.push([i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5]);
                }
            }
        }
        out
    }

    /// How many boundary faces the grid has (each drawn as two triangles).
    pub const BOUNDARY_FACES: usize = 2 * (NY * NZ + NX * NZ + NX * NY);

    /// Writes a complete solved case into `case_dir`: an `NX` x `NY` x `NZ` grid of unit hex
    /// cells (`constant/polyMesh` with a boundary whose `walls` patch at y = 0 is the only
    /// `type wall;` patch), `system/controlDict` naming `application`, `nu` in
    /// `constant/transportProperties`, the initial-conditions directory `0`, and the final
    /// time directory `1000` holding `p` (with `p_dims`) and `U` evaluated at every cell
    /// centre.
    pub fn write_grid_case(
        case_dir: &Path,
        application: &str,
        p_dims: &str,
        p_of: impl Fn([f64; 3]) -> f64,
        u_of: impl Fn([f64; 3]) -> [f64; 3],
    ) {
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
        let mut patches = Vec::new();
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
        patches.push(("inlet", "patch", start, faces.len() - start));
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
        patches.push(("outlet", "patch", start, faces.len() - start));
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
        patches.push(("walls", "wall", start, faces.len() - start));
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
        patches.push(("top", "patch", start, faces.len() - start));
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
        patches.push(("frontAndBack", "empty", start, faces.len() - start));

        let dir = case_dir.join("constant").join("polyMesh");
        std::fs::create_dir_all(&dir).unwrap();
        let point_lines: Vec<String> = points
            .iter()
            .map(|p| format!("({} {} {})", p[0], p[1], p[2]))
            .collect();
        write_foam_list(&dir.join("points"), "vectorField", &point_lines);
        let face_lines: Vec<String> = faces
            .iter()
            .map(|f| {
                let ids: Vec<String> = f.iter().map(|i| i.to_string()).collect();
                format!("{}({})", f.len(), ids.join(" "))
            })
            .collect();
        write_foam_list(&dir.join("faces"), "faceList", &face_lines);
        let owner_lines: Vec<String> = owner.iter().map(|o| o.to_string()).collect();
        write_foam_list(&dir.join("owner"), "labelList", &owner_lines);
        let neighbour_lines: Vec<String> = neighbour.iter().map(|n| n.to_string()).collect();
        write_foam_list(&dir.join("neighbour"), "labelList", &neighbour_lines);
        let mut boundary = header("polyBoundaryMesh", "boundary");
        boundary.push_str(&format!("{}\n(\n", patches.len()));
        for (name, patch_type, start_face, n_faces) in &patches {
            boundary.push_str(&format!(
                "    {name}\n    {{\n        type {patch_type};\n        nFaces {n_faces};\n        startFace {start_face};\n    }}\n"
            ));
        }
        boundary.push_str(")\n");
        std::fs::write(dir.join("boundary"), boundary).unwrap();

        std::fs::write(
            case_dir.join("constant/transportProperties"),
            format!(
                "{}transportModel  Newtonian;\nnu              [0 2 -1 0 0 0 0] {NU};\n",
                header("dictionary", "transportProperties")
            ),
        )
        .unwrap();
        std::fs::create_dir_all(case_dir.join("system")).unwrap();
        std::fs::write(
            case_dir.join("system/controlDict"),
            format!(
                "{}application     {application};\nstartFrom       latestTime;\nendTime         1000;\n",
                header("dictionary", "controlDict")
            ),
        )
        .unwrap();

        let centres = cell_centres();
        for (time, final_values) in [("0", false), ("1000", true)] {
            let time_dir = case_dir.join(time);
            std::fs::create_dir_all(&time_dir).unwrap();
            let mut p_text = header("volScalarField", "p");
            p_text.push_str(&format!("dimensions      {p_dims};\n\n"));
            let mut u_text = header("volVectorField", "U");
            u_text.push_str("dimensions      [0 1 -1 0 0 0 0];\n\n");
            if final_values {
                p_text.push_str(&format!(
                    "internalField   nonuniform List<scalar>\n{}\n(\n",
                    centres.len()
                ));
                u_text.push_str(&format!(
                    "internalField   nonuniform List<vector>\n{}\n(\n",
                    centres.len()
                ));
                for c in &centres {
                    p_text.push_str(&format!("{}\n", p_of(*c)));
                    let u = u_of(*c);
                    u_text.push_str(&format!("({} {} {})\n", u[0], u[1], u[2]));
                }
                p_text.push_str(")\n;\n");
                u_text.push_str(")\n;\n");
            } else {
                p_text.push_str("internalField   uniform 0;\n");
                u_text.push_str("internalField   uniform (0 0 0);\n");
            }
            p_text.push_str(
                "\nboundaryField\n{\n    walls\n    {\n        type zeroGradient;\n    }\n}\n",
            );
            u_text
                .push_str("\nboundaryField\n{\n    walls\n    {\n        type noSlip;\n    }\n}\n");
            std::fs::write(time_dir.join("p"), p_text).unwrap();
            std::fs::write(time_dir.join("U"), u_text).unwrap();
        }
    }

    /// The linear reference fields the point-readout tests use: affine in x and y, so the
    /// linear reconstruction at any point is exact.
    pub fn linear_p(c: [f64; 3]) -> f64 {
        100.0 + 0.2 * c[0] + 0.3 * c[1]
    }

    pub fn linear_u(c: [f64; 3]) -> [f64; 3] {
        [1.0 + 0.1 * c[0], 2.0 - 0.1 * c[1], 0.0]
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{self, linear_p, linear_u, KINEMATIC, PASCALS};
    use super::*;
    use std::sync::atomic::AtomicU32;

    fn unique_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-post-processing-screen-test-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    impl PostProcessing {
        /// Opens `case_dir` as a run from outside the application and waits for the load.
        fn open_now(&mut self, case_dir: &Path, case_name: &str) {
            self.open(case_dir, case_name, RunSignal::NoRecord, Instant::now());
            self.wait_for_load();
        }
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
            "dimensions [1 -1 -2 0 0 0 0];\ninternalField nonuniform List<scalar>\n1\n(\n-142.3\n)\n;",
        )
        .unwrap();
        std::fs::write(
            time_dir.join("U"),
            "dimensions [0 1 -1 0 0 0 0];\ninternalField nonuniform List<vector>\n1\n(\n(18.1 0.2 -0.4)\n)\n;",
        )
        .unwrap();
    }

    fn converged_record(case_dir: &Path, status: RunStatusRecord) -> RunHistory {
        let mut history = RunHistory::default();
        history.push(run_control::history::RunRecord {
            id: "run-1".to_string(),
            started_at: "2026-11-18T09:00:00Z".to_string(),
            status,
            source: run_control::history::RunSource::Interactive,
            log_path: None,
            locked: false,
            case_dir: Some(case_dir.to_path_buf()),
            final_iteration: Some(1204),
        });
        history
    }

    /// TOR-05-QgkX7gX: no record and nothing past `0` on disk is Empty; a record whose latest
    /// run is still running (or failed) is Empty even with complete fields on disk; a
    /// converged record opens.
    #[test]
    fn test_sync_is_empty_until_the_latest_run_has_converged() {
        let case_dir = unique_dir("no-run");
        std::fs::create_dir_all(case_dir.join("0")).unwrap();
        let mut screen = PostProcessing::default();
        screen.sync(&case_dir, "demo", RunSignal::NoRecord, true, Instant::now());
        assert_eq!(screen.state, ScreenState::Empty);

        fixtures::write_grid_case(&case_dir, "simpleFoam", KINEMATIC, linear_p, linear_u);
        for status in [RunStatusRecord::Running, RunStatusRecord::Failed] {
            let signal = RunSignal::from_history(&converged_record(&case_dir, status), &case_dir);
            screen.sync(&case_dir, "demo", signal, true, Instant::now());
            assert_eq!(screen.state, ScreenState::Empty, "{status:?}");
        }
        let signal = RunSignal::from_history(
            &converged_record(&case_dir, RunStatusRecord::Converged),
            &case_dir,
        );
        screen.sync(&case_dir, "demo", signal, false, Instant::now());
        assert_eq!(screen.state, ScreenState::Loading);
        screen.wait_for_load();
        assert_eq!(screen.state, ScreenState::Populated);
        assert_eq!(screen.run_line(), "Run 1 · Converged at iteration 1,204");

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-jOrfkkV: a case built entirely outside the application (no app metadata) opens,
    /// its fields are summarised with their own units, and its boundary surface is coloured.
    #[test]
    fn test_open_reads_an_externally_built_case() {
        let case_dir = unique_dir("external");
        write_poly_mesh(&case_dir);
        write_fields(&case_dir.join("1000"));

        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "plane.stl");
        assert_eq!(screen.state, ScreenState::Populated);
        assert_eq!(screen.cell_count(), 1);
        assert_eq!(
            screen.field_summary_lines(),
            vec![
                "p: min -142.3 · max -142.3 · mean -142.3 Pa".to_string(),
                format!(
                    "|U|: min {0} · max {0} · mean {0} m/s",
                    format_number((18.1f64 * 18.1 + 0.2 * 0.2 + 0.4 * 0.4).sqrt())
                ),
            ]
        );
        let (mesh, colors) = screen.take_mesh_update().expect("a surface to draw");
        assert_eq!(mesh.triangles.len(), 2);
        assert_eq!(colors.len(), 2);
        assert!(screen.take_mesh_update().is_none(), "handed over once");

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-z7SkUGs (unit): a ray through a known point of the cut plane reads the affine
    /// reference fields' exact values there, in the fields' own units.
    #[test]
    fn test_pick_on_ray_reads_the_exact_value_at_the_point() {
        let case_dir = unique_dir("pick");
        fixtures::write_grid_case(&case_dir, "simpleFoam", KINEMATIC, linear_p, linear_u);
        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "grid");
        screen.add_cut_plane();
        assert_eq!(screen.cut_plane_text().as_deref(), Some("z = 0.5 m"));

        screen.pick_on_ray([2.25, 1.25, 10.0], [0.0, 0.0, -1.0]);
        assert_eq!(
            screen.point_readout().as_deref(),
            Some("Point (2.25, 1.25, 0.50) · p = 100.825 m²/s² · U = (1.225, 1.875, 0) m/s")
        );

        // A ray missing the plane's in-mesh rectangle picks nothing and says so.
        screen.pick_on_ray([20.0, 1.25, 10.0], [0.0, 0.0, -1.0]);
        assert_eq!(screen.picked_point, None);
        assert!(screen.pick_message.is_some());

        // Keyboard alternative: the plane centre.
        screen.pick_plane_centre();
        assert_eq!(screen.picked_point, Some([2.5, 1.0, 0.5]));

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-07-6iiNBJ9 (unit): a credibility record attached from History & Trust is shown in
    /// the Report Preview and written, after the case and field lines, into the exported file.
    #[test]
    fn test_tor_07_6iinbj9_exported_report_includes_attached_credibility() {
        let case_dir = unique_dir("report-credibility");
        fixtures::write_grid_case(&case_dir, "simpleFoam", KINEMATIC, linear_p, linear_u);
        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "grid");
        let lines = vec![
            "Credibility record — run run-1".to_string(),
            "Validation basis: Not Done".to_string(),
        ];
        screen.attached_credibility = Some(lines.clone());

        let preview = screen.report_preview_lines();
        assert_eq!(preview[0], screen.case_line());
        let path = case_dir.join("report.txt");
        screen.export_report_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let summary = text.find("Field summary").expect("field summary");
        for line in &lines {
            assert!(preview.contains(line), "preview is missing '{line}'");
            let at = text
                .find(line.as_str())
                .expect("line in the exported report");
            assert!(at > summary, "credibility comes after the field lines");
        }
        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-7Bqk6Wh (unit): the report holds the case values and metadata; without a picked
    /// point it says so; a missing solver name is refused with the fix.
    #[test]
    fn test_export_report_to_writes_values_and_metadata() {
        let case_dir = unique_dir("report");
        fixtures::write_grid_case(&case_dir, "rhoSimpleFoam", PASCALS, linear_p, linear_u);
        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "grid");
        screen.add_cut_plane();

        let path = case_dir.join("report.txt");
        screen.export_report_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("Case: grid, rhoSimpleFoam, 10 cells.\n"),
            "{text}"
        );
        assert!(text.contains("Cut plane: z = 0.5 m\n"), "{text}");
        assert!(
            text.contains("  p: min 100.25 · max 101.35 · mean 100.8 Pa\n"),
            "{text}"
        );
        assert!(text.contains("Point readout: no point picked on the cut plane.\n"));
        assert!(!text.contains("Point ("), "no fabricated origin");

        std::fs::write(
            case_dir.join("system/controlDict"),
            "startFrom latestTime;\n",
        )
        .unwrap();
        screen.retry(Instant::now());
        screen.wait_for_load();
        let banner = screen.export_report_to(&path).unwrap_err();
        assert_eq!(
            banner.problem,
            "Could not export the report: the solver is unknown (system/controlDict has no \
             application entry)."
        );
        assert_eq!(screen.report_banner, Some(banner));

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
        screen.open_now(&case_dir, "plane.stl");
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
        screen.retry(Instant::now());
        screen.wait_for_load();
        assert_eq!(screen.state, ScreenState::Populated);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-NdYX1ws caveat: `p` written but `U` not yet is incomplete, not Populated.
    #[test]
    fn test_time_directory_with_p_but_no_u_is_incomplete() {
        let case_dir = unique_dir("p-only");
        write_poly_mesh(&case_dir);
        write_fields(&case_dir.join("1000"));
        std::fs::remove_file(case_dir.join("1000/U")).unwrap();

        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "plane.stl");
        assert_eq!(screen.state, ScreenState::Error);
        assert_eq!(
            screen.error.as_ref().unwrap().problem,
            "Could not read the result fields: the time directory is incomplete."
        );
        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// A missing mesh, a damaged mesh, and a decomposed-only run each get their own message
    /// and fix — not "the time directory is incomplete".
    #[test]
    fn test_mesh_and_decomposed_failures_are_named_accurately() {
        let case_dir = unique_dir("named-failures");
        write_fields(&case_dir.join("1000"));
        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "plane.stl");
        assert_eq!(
            screen.error.as_ref().unwrap().display_text(),
            "Could not read the mesh: the case has no constant/polyMesh. Mesh the case on the \
             Mesh tab, then retry."
        );

        write_poly_mesh(&case_dir);
        std::fs::write(case_dir.join("constant/polyMesh/owner"), "1\n(\n").unwrap();
        screen.retry(Instant::now());
        screen.wait_for_load();
        assert_eq!(
            screen.error.as_ref().unwrap().display_text(),
            "Could not read the mesh: constant/polyMesh is damaged or inconsistent. Re-run the \
             mesher for this case, then retry."
        );
        let _ = std::fs::remove_dir_all(&case_dir);

        let case_dir = unique_dir("decomposed");
        write_fields(&case_dir.join("processor0").join("1000"));
        write_fields(&case_dir.join("processor1").join("1000"));
        screen.sync(
            &case_dir,
            "plane.stl",
            RunSignal::NoRecord,
            true,
            Instant::now(),
        );
        screen.wait_for_load();
        assert_eq!(
            screen.error.as_ref().unwrap().display_text(),
            "Could not read the result fields: the results are only in the processor* \
             directories of a parallel run. Run reconstructPar in the case folder, then retry."
        );
        let _ = std::fs::remove_dir_all(&case_dir);
    }

    #[test]
    fn test_format_number_trims_and_rounds() {
        assert_eq!(format_number(-142.3), "-142.3");
        assert_eq!(format_number(100.825_000_1), "100.825");
        assert_eq!(format_number(2.0), "2");
        assert_eq!(format_number(-0.0001), "0");
    }

    mod rotation_fixture {
        use super::*;
        pub const K: f64 = 2.0;
        pub const NU: f64 = fixtures::NU;
        pub const P0: f64 = 10.0;

        /// TOR-05-qfryvEN's 10-cell reference fixture: the 5x2x1 grid with the known analytic
        /// field `U = (-k*y, k*x, 0)` (a uniform rigid-body rotation) and a uniform kinematic
        /// pressure `p0`.
        pub fn write_fixture(case_dir: &Path) {
            fixtures::write_grid_case(
                case_dir,
                "simpleFoam",
                KINEMATIC,
                |_| P0,
                |c| [-K * c[1], K * c[0], 0.0],
            );
        }
    }

    /// TOR-05-qfryvEN: "Total pressure", "Vorticity", "Q-criterion", "Wall shear stress", and
    /// "y+" are listed, and each matches the reference fixture's analytic value within 0.1
    /// percent in every cell (cell-based fields) or wall face (wall-based fields).
    #[test]
    fn test_derived_fields_match_analytic_reference_fixture_within_tolerance() {
        use rotation_fixture::{K, NU, P0};

        let case_dir = unique_dir("derived-fields");
        rotation_fixture::write_fixture(&case_dir);

        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "reference");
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
        let case_dir = unique_dir("force-breakdown");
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
        screen.open_now(&case_dir, "plane.stl");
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
        let case_dir = unique_dir("no-nu");
        rotation_fixture::write_fixture(&case_dir);
        std::fs::remove_file(case_dir.join("constant/transportProperties")).unwrap();

        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "reference");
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
        let case_dir = unique_dir("physical-properties");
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
        screen.open_now(&case_dir, "reference");
        assert_eq!(screen.nu, Some(rotation_fixture::NU));

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// Reviewer follow-up on TOR-05-2qbyXRx: a wall patch with no readable forces output
    /// surfaces a named message through the screen, not a silently empty table.
    #[test]
    fn test_force_breakdown_names_the_patch_with_no_forces_output() {
        let case_dir = unique_dir("force-breakdown-missing");
        write_poly_mesh(&case_dir);
        write_fields(&case_dir.join("1000"));
        let dir = case_dir.join("constant").join("polyMesh");
        std::fs::write(
            dir.join("boundary"),
            "FoamFile\n{\n}\n\n1\n(\n    walls\n    {\n        type wall;\n        nFaces 1;\n        startFace 0;\n    }\n)\n",
        )
        .unwrap();

        let mut screen = PostProcessing::default();
        screen.open_now(&case_dir, "plane.stl");
        // No postProcessing/walls_forces output written at all.

        let message = screen
            .force_breakdown()
            .expect("a wall patch exists")
            .expect_err("no forces output exists for it");
        assert!(message.contains("walls"));

        let _ = std::fs::remove_dir_all(&case_dir);
    }
}
