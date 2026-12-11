//! ParaView integration in the shell: the "Open in ParaView" split button on Mesh (S-02),
//! Run & Monitor (S-04) and Post-Processing (S-05), View > Open in ParaView (Ctrl+Shift+O),
//! File > ParaView Settings…, and the background jobs behind them (writing the state file and
//! starting ParaView, foamToVTK and CGNS exports, pvbatch image renders, the Catalyst toggle).
//!
//! The screens only hand over what they show (case, field, time, camera, cut plane, failed
//! cells); every file is written and every program started on a background thread, so the UI
//! thread never waits on ParaView, WSL or the disk. ParaView is the user's own install, started
//! as a separate program with an argument list (`paraview_bridge::launch`); nothing here is
//! linked to it.

use super::StokesFoamApp;
use crate::screens::paraview_settings::ParaViewSettings;
use crate::screens::post_processing::ScreenState as PostState;
use crate::widgets::error_banner::ErrorBanner;
use crate::widgets::skippable;
use paraview_bridge::colour::{ColourMap, Theme};
use paraview_bridge::discovery::Program;
use paraview_bridge::export::{self, TimeSelection, VtkExportOptions};
use paraview_bridge::job::{self, JobHandle, JobOutcome};
use paraview_bridge::launch::{self, LaunchCommand};
use paraview_bridge::view::{
    Association, CameraSpec, CaseType, Component, FieldSpec, FilterSpec, HighlightSpec, ViewSpec,
};
use paraview_bridge::{catalyst, foam_case, paths, pvsm, python, render, ParaViewInstall};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What Open in ParaView says on a tab with nothing to open.
pub(super) const NOTHING_TO_OPEN_PROBLEM: &str =
    "There is nothing to open in ParaView on this screen.";

/// View > Open in ParaView, and its shortcut (shown in the menu, read from egui's input).
pub(super) const OPEN_MENU_TEXT: &str = "Open in ParaView";
pub(super) const OPEN_ACCELERATOR: (muda::accelerator::Modifiers, muda::accelerator::Code) = (
    muda::accelerator::Modifiers::CONTROL.union(muda::accelerator::Modifiers::SHIFT),
    muda::accelerator::Code::KeyO,
);
pub(super) const SETTINGS_MENU_TEXT: &str = "ParaView Settings…";
/// The folder inside the case where StokesFOAM keeps what it writes for ParaView.
pub const CASE_SUBDIR: &str = "stokesfoam-paraview";

pub(super) fn open_shortcut_pressed(input: &egui::InputState) -> bool {
    input.key_pressed(egui::Key::O) && input.modifiers.command && input.modifiers.shift
}

/// Which screen a command comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    Mesh,
    Run,
    Post,
}

/// What the split button and the menu can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    /// The current view: S-05's field, time, camera and cut plane; S-02's mesh; S-04 the latest
    /// results with live reload.
    OpenView,
    /// The mesh alone, with cell edges.
    OpenMesh,
    /// S-02's failed-check cells highlighted over the mesh.
    OpenFailedCells,
    ExportVtk,
    ExportCgns,
    SaveState,
    SavePython,
    RenderImages,
    /// `paraview --live=<port>` for the Catalyst stream.
    ConnectLive,
}

impl Command {
    pub(super) fn label(self) -> &'static str {
        match self {
            Command::OpenView => "Open current view",
            Command::OpenMesh => "Open mesh",
            Command::OpenFailedCells => "Open failed cells",
            Command::ExportVtk => "Export VTK…",
            Command::ExportCgns => "Export CGNS…",
            Command::SaveState => "Save ParaView state…",
            Command::SavePython => "ParaView Python script…",
            Command::RenderImages => "Render images",
            Command::ConnectLive => "Connect ParaView (Catalyst live)",
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Command::OpenView => {
                "Opens ParaView on this case with the same field, time, camera, colour map and \
                 cut plane as here (Ctrl+Shift+O)."
            }
            Command::OpenMesh => "Opens the mesh in ParaView: every boundary patch, cell edges on.",
            Command::OpenFailedCells => {
                "Opens the mesh in ParaView with the cells of the selected failed quality check \
                 drawn in the highlight colour."
            }
            Command::ExportVtk => {
                "Runs foamToVTK on the case (in WSL2, with Cancel) and writes VTK files ParaView \
                 and other viewers open. Same cell count as the case."
            }
            Command::ExportCgns => {
                "Writes the results as CGNS through ParaView's CGNS writer (OpenFOAM has no \
                 foamToCGNS)."
            }
            Command::SaveState => {
                "Saves a ParaView state file (.pvsm) of this view, to open later with File > \
                 Load State."
            }
            Command::SavePython => {
                "Saves a ParaView Python script that rebuilds this view (run it with pvpython, \
                 or in ParaView's Python Shell)."
            }
            Command::RenderImages => {
                "Renders the view and each filter to PNG with pvbatch, in the background, and \
                 attaches the images to the Post-Processing report."
            }
            Command::ConnectLive => {
                "Starts ParaView listening for the solver's Catalyst stream (port 22222), so \
                 you see each time step while it is computed."
            }
        }
    }
}

/// Starts a program for good (ParaView's own window); tests record the command instead.
pub(super) type Launcher = Arc<dyn Fn(&LaunchCommand) -> std::io::Result<()> + Send + Sync>;
/// Asks where to save (file name, extension, filter label).
pub(super) type SavePicker = Box<dyn FnMut(&str, &str, &str) -> Option<PathBuf>>;

fn save_dialog(name: &str, ext: &str, label: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter(label, &[ext])
        .save_file()
}

/// Extra filters the split button's menu can add to "Open current view".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Extras {
    pub contours: bool,
    pub streamlines: bool,
    pub glyphs: bool,
    pub clip: bool,
}

/// The Catalyst toggle's state (S-04).
#[derive(Default)]
pub(super) struct CatalystState {
    /// Whether libcatalystFoam was found (`None`: not checked yet).
    pub adaptor: Option<bool>,
    pub checking: Option<std::sync::mpsc::Receiver<Result<bool, String>>>,
    pub enabled: bool,
    pub problem: Option<String>,
}

pub(super) struct ParaViewIntegration {
    pub settings: ParaViewSettings,
    pub job: Option<JobHandle>,
    pub job_command: Option<Command>,
    /// The last finished job: what it was, how it ended, its log.
    pub finished: Option<(String, JobOutcome, Vec<String>)>,
    pub banner: Option<ErrorBanner>,
    pub launcher: Launcher,
    pub save_picker: SavePicker,
    pub colour_map: Option<ColourMap>,
    pub extras: Extras,
    pub legacy_vtk: bool,
    pub all_times: bool,
    pub resolution: usize,
    pub transparent: bool,
    pub catalyst: CatalystState,
    pub log_open: bool,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    detection_started: bool,
}

impl ParaViewIntegration {
    pub(super) fn new(settings: ParaViewSettings) -> Self {
        Self {
            settings,
            job: None,
            job_command: None,
            finished: None,
            banner: None,
            launcher: Arc::new(|c: &LaunchCommand| c.spawn_detached()),
            save_picker: Box::new(save_dialog),
            colour_map: None,
            extras: Extras::default(),
            legacy_vtk: false,
            all_times: false,
            resolution: 0,
            transparent: false,
            catalyst: CatalystState::default(),
            log_open: false,
            wake: None,
            detection_started: false,
        }
    }

    /// ParaView is looked for the first time a screen that offers it is drawn (or a command
    /// or Settings > ParaView needs it), not at startup: an idle window that never shows it
    /// starts no probe and gets no wake-up.
    /// Background results repaint the window that is waiting for them.
    pub(super) fn ensure_wake(&mut self, ctx: &egui::Context) {
        if self.wake.is_none() {
            let c = ctx.clone();
            let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
            self.settings.set_wake(Arc::clone(&wake));
            self.wake = Some(wake);
        }
    }

    pub(super) fn ensure_detection(&mut self) {
        if !self.detection_started {
            self.detection_started = true;
            self.settings.start_detection();
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(JobHandle::is_running)
    }
}

/// The coloured field: name, whether it is a vector, and its value range.
pub(super) type ColouredField = (String, bool, Option<(f64, f64)>);

/// Everything the background thread needs to write a view and start ParaView.
#[derive(Clone, Debug)]
pub(super) struct ViewRequest {
    pub case_dir: PathBuf,
    pub field: Option<ColouredField>,
    pub time: Option<f64>,
    pub camera: Option<CameraSpec>,
    pub cut_plane: Option<([f64; 3], [f64; 3])>,
    pub bounds: Option<([f64; 3], [f64; 3])>,
    pub failed: Option<(String, Vec<usize>)>,
    pub mesh_view: bool,
    pub live: bool,
    pub colour_map: Option<ColourMap>,
    pub extras: Extras,
    pub theme: Theme,
}

/// The view `prepare` built (paths in ParaView's path space).
pub(super) struct Prepared {
    pub view: ViewSpec,
}

fn out_dir(case_dir: &Path) -> PathBuf {
    case_dir.join(CASE_SUBDIR)
}

fn failure(problem: impl Into<String>, next: impl Into<String>) -> JobOutcome {
    JobOutcome::Failed {
        problem: problem.into(),
        next_action: next.into(),
    }
}

/// Builds the view (pure apart from reading the case's folder and, for failed cells, its mesh
/// and writing their `.vtk`).
pub(super) fn prepare(
    req: &ViewRequest,
    install: &ParaViewInstall,
) -> Result<Prepared, JobOutcome> {
    let to_pv = |p: &Path| {
        paths::for_paraview(p, &install.location).map_err(|e| {
            failure(
                e.to_string(),
                "Choose another ParaView in Settings > ParaView.",
            )
        })
    };
    if !req.case_dir.join("system").join("controlDict").is_file() {
        return Err(failure(
            "There is no OpenFOAM case to open yet (no system/controlDict).",
            "Mesh the geometry on the Mesh tab first, then open it in ParaView.",
        ));
    }
    let marker = foam_case::ensure_marker(&req.case_dir).map_err(|e| {
        failure(
            format!("The case marker file could not be written ({e})."),
            "Check that the case folder is writable, then try again.",
        )
    })?;
    let layout = foam_case::CaseLayout::read(&req.case_dir);
    let case_type = layout.default_case_type();
    let reader_name = marker
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "case.foam".into());
    let mut view = ViewSpec::new(to_pv(&marker)?, reader_name);
    view.case_type = case_type;
    view.times = if req.mesh_view {
        Vec::new()
    } else {
        layout.times(case_type).to_vec()
    };
    view.include_zero_time = layout.has_zero && !req.mesh_view;
    view.time = req.time.filter(|t| view.times.contains(t));
    view.theme = req.theme;
    view.camera = req.camera;
    if req.mesh_view {
        view.regions.internal_mesh = false;
        view.regions.patches = foam_case::patch_names(&req.case_dir);
        if view.regions.patches.is_empty() {
            view.regions.internal_mesh = true;
        }
        view.show_edges = true;
        view.scalar_bar = false;
    }
    if let Some((name, is_vector, range)) = &req.field {
        if !req.mesh_view {
            view.field = Some(FieldSpec {
                name: name.clone(),
                association: Association::Cells,
                component: Component::Magnitude,
                range: *range,
                is_vector: *is_vector,
            });
        }
    }
    view.colour_map =
        pvsm::suggested_colour_map(view.field.as_ref().and_then(|f| f.range), req.colour_map);
    if let Some((origin, normal)) = req.cut_plane {
        view.filters.push(FilterSpec::Slice { origin, normal });
        if req.extras.clip {
            view.filters.push(FilterSpec::Clip {
                origin,
                normal,
                invert: true,
            });
        }
    }
    if let (Some((lo, hi)), Some((name, is_vector, range))) = (req.bounds, &req.field) {
        let centre = [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ];
        let size = (0..3).map(|a| hi[a] - lo[a]).fold(0.0, f64::max);
        if req.extras.contours && !*is_vector {
            if let Some((a, b)) = range {
                view.filters.push(FilterSpec::Contour {
                    field: name.clone(),
                    values: [0.25, 0.5, 0.75].iter().map(|f| a + (b - a) * f).collect(),
                });
            }
        }
        if req.extras.streamlines && *is_vector {
            let x = lo[0] + 0.02 * (hi[0] - lo[0]);
            view.filters.push(FilterSpec::Streamlines {
                field: name.clone(),
                seed_start: [x, lo[1] + 0.05 * (hi[1] - lo[1]), centre[2]],
                seed_end: [x, hi[1] - 0.05 * (hi[1] - lo[1]), centre[2]],
                seeds: 50,
                max_length: 4.0 * size,
            });
        }
        if req.extras.glyphs && *is_vector {
            let peak = range.map_or(1.0, |r| r.1.abs().max(r.0.abs()).max(1e-12));
            view.filters.push(FilterSpec::Glyphs {
                field: name.clone(),
                scale: 0.05 * size / peak,
                max_glyphs: 2000,
            });
        }
    }
    if let Some((label, cells)) = &req.failed {
        let topo = meshing::poly_topology::PolyTopology::load(&req.case_dir).map_err(|e| {
            failure(
                format!("The mesh could not be read to draw the failed cells ({e})."),
                "Run Mesh again, then open the failed cells in ParaView.",
            )
        })?;
        let faces = paraview_bridge::vtk_legacy::faces_of_cells(
            topo.faces.iter(),
            &topo.owner,
            &topo.neighbour,
            cells,
        );
        let text = paraview_bridge::vtk_legacy::write_faces(label, &topo.points, &faces)
            .map_err(|e| failure(e, "Run Mesh again, then try again."))?;
        let file = out_dir(&req.case_dir).join("failed-cells.vtk");
        write(&file, &text)?;
        view.highlight = Some(HighlightSpec {
            file: to_pv(&file)?,
            label: label.clone(),
        });
    }
    view.validate()
        .map_err(|e| failure(e, "Fix the name in the case files, then try again."))?;
    Ok(Prepared { view })
}

fn write(file: &Path, text: &str) -> Result<(), JobOutcome> {
    let result = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| project_store::atomic_write::atomic_write(file, text.as_bytes()));
    result.map_err(|e| {
        failure(
            format!("{} could not be written ({e}).", foam_display(file)),
            "Check that the case folder is writable, then try again.",
        )
    })
}

/// A file named for messages and logs: its name only (paths can hold the user name).
fn foam_display(file: &Path) -> String {
    file.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Runs `work` on a background thread as a job.
fn spawn_task(
    title: &str,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    work: impl FnOnce() -> JobOutcome + Send + 'static,
) -> JobHandle {
    let (handle, tx, _cancel) = JobHandle::channel(title);
    std::thread::Builder::new()
        .name("stokesfoam-paraview-open".into())
        .spawn(move || {
            let outcome = work();
            let _ = tx.send(job::JobEvent::Finished(outcome));
            if let Some(wake) = wake {
                wake();
            }
        })
        .expect("a job thread can always be started");
    handle
}

impl StokesFoamApp {
    /// Once per frame: keeps the detection, jobs and Catalyst check moving, and draws
    /// Settings > ParaView over whichever tab is open.
    pub(super) fn paraview_frame(&mut self, ctx: &egui::Context) {
        let pv = &mut self.paraview;
        pv.ensure_wake(ctx);
        // The chosen OpenFOAM environment, so paraFoam and a ThirdParty ParaView are found.
        if let Some(chosen) = &self.openfoam.choice.chosen {
            pv.settings.openfoam_bashrc.insert(
                chosen.distribution.clone(),
                format!("{}/etc/bashrc", chosen.path.trim_end_matches('/')),
            );
        }
        pv.settings.render(ctx);
        if let Some(job) = &mut pv.job {
            job.poll();
            if job.is_running() {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            } else if let Some(outcome) = job.outcome.clone() {
                let title = job.title.clone();
                let log = job.log.clone();
                tracing::info!("ParaView job '{title}' ended: {}", outcome_kind(&outcome));
                if pv.job_command == Some(Command::RenderImages) {
                    if let JobOutcome::Succeeded { .. } = outcome {
                        let images = render::images_in(&log);
                        let names: Vec<String> = images
                            .iter()
                            .map(|i| i.rsplit(['/', '\\']).next().unwrap_or(i).to_string())
                            .collect();
                        self.post_processing.attached_paraview_images = names;
                    }
                }
                pv.finished = Some((title, outcome, log));
                pv.job = None;
                pv.job_command = None;
            }
        }
        if let Some(rx) = &pv.catalyst.checking {
            if let Ok(result) = rx.try_recv() {
                pv.catalyst.checking = None;
                match result {
                    Ok(found) => pv.catalyst.adaptor = Some(found),
                    Err(problem) => pv.catalyst.problem = Some(problem),
                }
            }
        }
    }

    /// The command for the open tab (View > Open in ParaView, Ctrl+Shift+O).
    pub(super) fn paraview_open_command(&mut self) {
        let origin = match self.active_tab {
            1 => Origin::Mesh,
            3 => Origin::Run,
            4 => Origin::Post,
            _ => {
                // The tab stays as it is: the banner shows above every tab. A banner already
                // there (a failed save, say) is not replaced; the message goes to a toast then.
                let banner = ErrorBanner::new(
                    NOTHING_TO_OPEN_PROBLEM,
                    "Open the Mesh, Run & Monitor or Post-Processing tab, then choose View > \
                     Open in ParaView again.",
                    "Dismiss",
                );
                if self.project_banner.is_none() || self.project_banner == self.undo_refusal {
                    self.undo_refusal = None;
                    self.project_banner = Some(banner);
                } else {
                    super::chrome::queue_toast(
                        crate::theme::Status::Warn,
                        format!("{} {}", banner.problem, banner.next_action),
                    );
                }
                return;
            }
        };
        self.paraview_run(origin, Command::OpenView);
    }

    /// Whether `command` can run from `origin` now, and if not, why (problem and next action).
    pub(super) fn paraview_available(
        &self,
        origin: Origin,
        command: Command,
    ) -> Result<(), String> {
        let install = self
            .paraview
            .settings
            .usable()
            .map_err(|(p, n)| format!("{p} {n}"));
        let caps = install.as_ref().map(|i| i.capabilities());
        let need = |cap: fn(
            &paraview_bridge::Capabilities,
        ) -> &Result<(), paraview_bridge::version::Unavailable>|
         -> Result<(), String> {
            match &caps {
                Ok(c) => cap(c).clone().map_err(|u| u.text()),
                Err(e) => Err(e.to_string()),
            }
        };
        if self.paraview.busy() {
            return Err(format!(
                "{} is still running. Wait for it, or choose Cancel.",
                self.paraview
                    .job
                    .as_ref()
                    .map_or("A ParaView job", |j| j.title.as_str())
            ));
        }
        let post_ready = self.post_processing.state == PostState::Populated;
        match command {
            Command::OpenView | Command::OpenMesh | Command::SaveState | Command::SavePython => {
                if command != Command::OpenMesh && origin == Origin::Post && !post_ready {
                    return Err(
                        "Post-Processing has no results open yet. Open a converged run \
                                first."
                            .into(),
                    );
                }
                if command == Command::OpenView && origin == Origin::Run {
                    need(|c| &c.live_reload)?;
                }
                if matches!(command, Command::OpenView | Command::OpenMesh) {
                    need(|c| &c.open_state)
                } else {
                    install.map(|_| ())
                }
            }
            Command::OpenFailedCells => {
                if self.failed_check().is_none() {
                    return Err(
                        "No quality check failed, so there are no failed cells to show. \
                                Run Mesh first if the mesh has not been checked."
                            .into(),
                    );
                }
                need(|c| &c.open_state)
            }
            Command::ExportVtk => self
                .openfoam
                .usable()
                .map(|_| ())
                .map_err(|r| r.banner().display_text()),
            Command::ExportCgns => {
                if !post_ready {
                    return Err(
                        "There are no results to export yet. Open a converged run in \
                                Post-Processing first."
                            .into(),
                    );
                }
                export::cgns_available(caps.as_ref().ok()).map_err(|u| u.text())
            }
            Command::RenderImages => {
                if !post_ready {
                    return Err(
                        "There are no results to render yet. Open a converged run in \
                                Post-Processing first."
                            .into(),
                    );
                }
                need(|c| &c.batch)
            }
            Command::ConnectLive => need(|c| &c.catalyst_live),
        }
    }

    /// The failed check S-02 shows (the highlighted one, else the first failed), and its cells.
    fn failed_check(&self) -> Option<(String, Vec<usize>)> {
        let checks = &self.mesh.last_outcome.as_ref()?.checks;
        let failed =
            |c: &&meshing::quality_parser::QualityCheck| !c.passed && !c.failed_cells.is_empty();
        let check = self
            .mesh
            .highlighted_check
            .and_then(|i| checks.get(i))
            .filter(failed)
            .or_else(|| checks.iter().find(failed))?;
        Some((
            format!("Failed cells: {}", check.name),
            check.failed_cells.clone(),
        ))
    }

    /// What S-05 shows, as a view request.
    fn paraview_request(&self, origin: Origin, command: Command) -> ViewRequest {
        let pp = &self.post_processing;
        let post = origin == Origin::Post && pp.state == PostState::Populated;
        let mut field = None;
        let mut bounds = None;
        let mut cut_plane = None;
        let mut camera = None;
        let mut time = None;
        if post {
            if let (Some(fields), Some(mesh)) = (&pp.fields, &pp.poly_mesh) {
                let n = mesh.cell_centers.len();
                let name = pp.color_field.clone();
                if let Some(values) = fields.scalar_values(&name, n) {
                    field = Some((name, false, min_max(values.into_iter())));
                } else if let Some(values) = fields.vector_values(&name, n) {
                    let mags = values
                        .into_iter()
                        .map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
                    field = Some((name, true, min_max(mags)));
                }
                bounds = bounding_box(&mesh.cell_centers);
            }
            if let Some(plane) = &pp.cut_plane {
                let axis = match plane.axis {
                    post_processing::cut_plane::Axis::X => 0,
                    post_processing::cut_plane::Axis::Y => 1,
                    post_processing::cut_plane::Axis::Z => 2,
                };
                let mut origin = bounds.map_or([0.0; 3], |(lo, hi)| {
                    [
                        (lo[0] + hi[0]) / 2.0,
                        (lo[1] + hi[1]) / 2.0,
                        (lo[2] + hi[2]) / 2.0,
                    ]
                });
                origin[axis] = plane.offset;
                let mut normal = [0.0; 3];
                normal[axis] = 1.0;
                cut_plane = Some((origin, normal));
            }
            // The viewer's camera as the user left it: eye, target and up carry over as-is.
            let c = &self.post_viewport.viewer.camera;
            let f = |v: glam::Vec3| [v.x as f64, v.y as f64, v.z as f64];
            camera = Some(CameraSpec {
                position: f(c.eye()),
                focal_point: f(c.target),
                view_up: f(c.camera_up()),
                view_angle: crate::viewer::camera::FOV_Y.to_degrees() as f64,
            });
            time = foam_case::time_value(&pp.time_name);
        }
        let failed = (command == Command::OpenFailedCells)
            .then(|| self.failed_check())
            .flatten();
        ViewRequest {
            case_dir: self.mesh.case_dir.clone(),
            field,
            time,
            camera,
            cut_plane,
            bounds,
            failed: failed.clone(),
            mesh_view: command == Command::OpenMesh || failed.is_some() || origin == Origin::Mesh,
            live: origin == Origin::Run && command == Command::OpenView,
            colour_map: self.paraview.colour_map,
            extras: self.paraview.extras,
            theme: match self.mode {
                crate::theme::Mode::Dark => Theme::Dark,
                crate::theme::Mode::Light => Theme::Light,
            },
        }
    }

    /// Runs `command` from `origin` (refusing, with the reason, when it cannot run now).
    pub(super) fn paraview_run(&mut self, origin: Origin, command: Command) {
        self.paraview.ensure_detection();
        if let Err(why) = self.paraview_available(origin, command) {
            self.paraview.banner = Some(ErrorBanner::new(
                format!(
                    "{} is not available.",
                    command.label().trim_end_matches('…')
                ),
                why,
                "Dismiss",
            ));
            return;
        }
        self.paraview.banner = None;
        self.paraview.finished = None;
        let wake = self.paraview.wake.clone();
        let install = self.paraview.settings.usable().ok();
        let req = self.paraview_request(origin, command);
        let case_name = self.post_processing.case_name.clone();
        let stem = if case_name.is_empty() {
            "case".to_string()
        } else {
            render::slug(&case_name)
        };
        let launcher = Arc::clone(&self.paraview.launcher);
        let job = match command {
            Command::OpenView | Command::OpenMesh | Command::OpenFailedCells => {
                let install = install.expect("checked by paraview_available");
                tracing::info!("opening the case in {}", install.version_text());
                spawn_task("Opening ParaView", wake, move || {
                    open_in_paraview(&req, &install, &*launcher)
                })
            }
            Command::SaveState | Command::SavePython => {
                let (ext, label) = if command == Command::SaveState {
                    ("pvsm", "ParaView state")
                } else {
                    ("py", "ParaView Python script")
                };
                let Some(path) = (self.paraview.save_picker)(&format!("{stem}.{ext}"), ext, label)
                else {
                    return;
                };
                let install = install.expect("checked by paraview_available");
                spawn_task(command.label(), wake, move || {
                    save_view(&req, &install, &path, command == Command::SaveState)
                })
            }
            Command::ConnectLive => {
                let install = install.expect("checked by paraview_available");
                let port = catalyst::DEFAULT_PORT;
                // The summary as of now; it is re-read from the run every frame it shows
                // (`catalyst_live_text`), as a run starts or stops after ParaView is listening.
                let summary = catalyst_live_text(port, false, self.paraview.catalyst.enabled);
                spawn_task(CONNECT_LIVE_TITLE, wake, move || {
                    match launcher(&launch::connect_live(&install, port)) {
                        Ok(()) => JobOutcome::Succeeded { summary },
                        Err(e) => failure(
                            format!("ParaView could not be started ({e})."),
                            "Open Settings > ParaView, choose Verify, then try again.",
                        ),
                    }
                })
            }
            Command::ExportVtk => match self.paraview_export_vtk(origin) {
                Ok(job) => job,
                Err(outcome) => {
                    self.paraview.finished = Some(("Export VTK".into(), outcome, Vec::new()));
                    return;
                }
            },
            Command::ExportCgns => {
                let install = install.expect("checked by paraview_available");
                let time = req.time;
                let fields: Vec<String> = self
                    .post_processing
                    .fields
                    .as_ref()
                    .map(|f| f.fields.keys().cloned().collect())
                    .unwrap_or_default();
                let all_times = self.paraview.all_times;
                self.python_job(
                    "Exporting CGNS",
                    Program::PvPython,
                    &req,
                    &install,
                    move |view, dir| {
                        let times = if all_times {
                            view.times.clone()
                        } else {
                            vec![time.unwrap_or_else(|| view.shown_time())]
                        };
                        export::cgns_script(&export::CgnsExportOptions {
                            foam_file: view.foam_file.clone(),
                            case_type: view.case_type,
                            times,
                            fields,
                            output_dir: dir.to_string(),
                            stem: stem.clone(),
                        })
                        .map_err(|u| u.text())
                    },
                )
            }
            Command::RenderImages => {
                let install = install.expect("checked by paraview_available");
                let (_, w, h) = render::RESOLUTIONS
                    [self.paraview.resolution.min(render::RESOLUTIONS.len() - 1)];
                let transparent = self.paraview.transparent;
                self.python_job(
                    "Rendering images",
                    Program::PvBatch,
                    &req,
                    &install,
                    move |view, dir| {
                        render::render_script(
                            view,
                            &render::RenderOptions {
                                output_dir: dir.to_string(),
                                stem: stem.clone(),
                                width: w,
                                height: h,
                                transparent,
                                each_filter: true,
                            },
                        )
                    },
                )
            }
        };
        self.paraview.job = Some(job);
        self.paraview.job_command = Some(command);
    }

    /// A pvpython/pvbatch job: prepares the view, writes the script `make` builds (given the
    /// view and the output folder in ParaView's path space), and runs it with progress and
    /// Cancel.
    fn python_job(
        &self,
        title: &str,
        program: Program,
        req: &ViewRequest,
        install: &ParaViewInstall,
        make: impl FnOnce(&ViewSpec, &str) -> Result<String, String> + Send + 'static,
    ) -> JobHandle {
        let (handle, tx, cancel) = JobHandle::channel(title);
        let wake = self.paraview.wake.clone();
        let req = req.clone();
        let install = install.clone();
        let title = title.to_string();
        std::thread::spawn(move || {
            let finish = |o: JobOutcome| {
                let _ = tx.send(job::JobEvent::Finished(o));
                if let Some(w) = &wake {
                    w();
                }
            };
            let prepared = match prepare(&req, &install) {
                Ok(p) => p,
                Err(o) => return finish(o),
            };
            let kind = if program == Program::PvBatch {
                "images"
            } else {
                "cgns"
            };
            let dir = out_dir(&req.case_dir).join(kind);
            let script_file = out_dir(&req.case_dir).join(format!("{kind}.py"));
            let to_pv =
                |p: &Path| paths::for_paraview(p, &install.location).map_err(|e| e.to_string());
            let built = (|| -> Result<(String, String), String> {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let dir_pv = to_pv(&dir)?;
                Ok((make(&prepared.view, &dir_pv)?, to_pv(&script_file)?))
            })();
            let (script, script_pv) = match built {
                Ok(s) => s,
                Err(e) => return finish(failure(e, "Fix the problem named, then try again.")),
            };
            if let Err(o) = write(&script_file, &script) {
                return finish(o);
            }
            if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                return finish(JobOutcome::Cancelled);
            }
            let command = launch::run_python(&install, program, &script_pv, &[]);
            let finisher = if program == Program::PvBatch {
                render::render_finisher()
            } else {
                cgns_finisher()
            };
            let parser: Box<dyn job::ProgressParser> = if program == Program::PvBatch {
                Box::new(render::ImageCollector)
            } else {
                Box::new(job::MarkerProgress)
            };
            let mut inner = job::spawn_process(title, command, parser, finisher, None);
            loop {
                if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                    inner.cancel();
                }
                // Forward progress and lines.
                let before = inner.log.len();
                inner.poll();
                for line in inner.log.iter().skip(before) {
                    let _ = tx.send(job::JobEvent::Line(line.clone()));
                }
                if let Some(p) = inner.progress.take() {
                    let _ = tx.send(job::JobEvent::Progress(p));
                }
                if let Some(o) = inner.outcome.clone() {
                    return finish(o);
                }
                if let Some(w) = &wake {
                    w();
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        handle
    }

    /// foamToVTK through the OpenFOAM bridge: the mesh alone from S-02, results from S-04/S-05.
    fn paraview_export_vtk(&mut self, origin: Origin) -> Result<JobHandle, JobOutcome> {
        let installation = self.openfoam.usable().map_err(|r| {
            let b = r.banner();
            failure(b.problem.clone(), b.next_action.clone())
        })?;
        if self.paraview.legacy_vtk {
            export::legacy_toggle(installation.version)
                .map_err(|u| failure(u.problem, u.next_action))?;
        }
        let case_dir = self.mesh.case_dir.clone();
        let case_wsl = paths::for_paraview(
            &case_dir,
            &paraview_bridge::InstallLocation::Wsl {
                distribution: installation.distribution.clone(),
                bin_dir: String::new(),
            },
        )
        .map_err(|e| failure(e.to_string(), "Move the case to a folder WSL2 can reach."))?;
        let times = if origin == Origin::Mesh {
            TimeSelection::MeshOnly
        } else if self.paraview.all_times {
            TimeSelection::All
        } else {
            TimeSelection::Latest
        };
        let options = VtkExportOptions {
            times,
            legacy: self.paraview.legacy_vtk,
            all_patches: foam_case::patch_names(&case_dir),
            ..VtkExportOptions::default()
        };
        let args = export::foam_to_vtk_args(installation.version, &case_wsl, &options)
            .map_err(|u| failure(u.problem, u.next_action))?;
        let total = export::time_count(&options, &foam_case::time_dirs(&case_dir));
        let backend = (self.mesh_backend)(&installation);
        tracing::info!("exporting VTK with foamToVTK ({total} time(s))");
        Ok(job::spawn_backend(
            "Exporting VTK",
            backend,
            job::BackendCommand {
                distribution: installation.distribution.clone(),
                program: "foamToVTK".into(),
                args,
            },
            Box::new(export::FoamToVtkProgress::new(total)),
            export::foam_to_vtk_finisher("the case's VTK folder".into()),
            self.paraview.wake.clone(),
        ))
    }

    /// S-04: re-applies the Catalyst include before a run (Case Setup may have rewritten
    /// controlDict since it was turned on).
    pub(super) fn paraview_before_run(&mut self) {
        if self.paraview.catalyst.enabled {
            if let Err(problem) = apply_catalyst(&self.mesh.case_dir, true, self.paraview_host()) {
                self.paraview.catalyst.problem = Some(problem);
            }
        }
    }

    fn paraview_host(&self) -> catalyst::LiveHost {
        match self.paraview.settings.usable() {
            Ok(i) if i.is_wsl() => catalyst::LiveHost::SameDistribution,
            _ => catalyst::LiveHost::WindowsHost,
        }
    }

    /// The Catalyst toggle's availability: OpenFOAM v2406 with its adaptor, and a ParaView
    /// 5.10+ to connect.
    fn catalyst_availability(&self) -> Result<(), String> {
        let installation = self
            .openfoam
            .usable()
            .map_err(|r| r.banner().display_text())?;
        catalyst::availability(installation.version, self.paraview.catalyst.adaptor)
            .map_err(|u| u.text())
    }

    /// Looks for libcatalystFoam in the OpenFOAM environment (background thread, `wsl.exe`).
    fn check_catalyst_adaptor(&mut self) {
        let Ok(installation) = self.openfoam.usable() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = self.paraview.wake.clone();
        std::thread::spawn(move || {
            let bashrc = format!("{}/etc/bashrc", installation.path.trim_end_matches('/'));
            let mut cmd = std::process::Command::new("wsl.exe");
            cmd.args(catalyst::adaptor_probe_argv(
                &installation.distribution,
                &bashrc,
            ));
            launch::hide_console(&mut cmd);
            let result = paraview_bridge::discovery::output_within(
                cmd,
                paraview_bridge::discovery::PROBE_TIMEOUT,
            )
            .map(|out| {
                catalyst::parse_adaptor_probe(&wsl2_bridge::installation::decode_wsl_text(
                    &out.stdout,
                ))
            })
            .ok_or_else(|| {
                format!(
                    "The OpenFOAM environment in WSL2 distribution '{}' could not be checked. \
                     Make sure 'wsl -d {}' starts, then choose Check again.",
                    installation.distribution, installation.distribution
                )
            });
            let _ = tx.send(result);
            if let Some(w) = wake {
                w();
            }
        });
        self.paraview.catalyst.checking = Some(rx);
        self.paraview.catalyst.problem = None;
    }

    /// The split button, the status chip and the job row, drawn at the top of S-02, S-04 and
    /// S-05 (one call each from those screens' render functions).
    pub(super) fn paraview_bar(&mut self, ui: &mut egui::Ui, origin: Origin) {
        self.paraview.ensure_wake(ui.ctx());
        self.paraview.ensure_detection();
        let mut run: Option<Command> = None;
        ui.horizontal_wrapped(|ui| {
            let main = Command::OpenView;
            let main_state = self.paraview_available(origin, main);
            let primary = skippable::add_enabled_skippable(
                ui,
                main_state.is_ok(),
                egui::Button::new(OPEN_MENU_TEXT),
            )
            .on_hover_text(main.tooltip())
            .on_disabled_hover_text(main_state.clone().err().unwrap_or_default());
            if primary.clicked() {
                run = Some(main);
            }
            let commands: &[Command] = match origin {
                Origin::Mesh => &[
                    Command::OpenView,
                    Command::OpenMesh,
                    Command::OpenFailedCells,
                    Command::ExportVtk,
                    Command::SaveState,
                    Command::SavePython,
                ],
                Origin::Run => &[
                    Command::OpenView,
                    Command::OpenMesh,
                    Command::ExportVtk,
                    Command::ConnectLive,
                ],
                Origin::Post => &[
                    Command::OpenView,
                    Command::OpenMesh,
                    Command::ExportVtk,
                    Command::ExportCgns,
                    Command::SaveState,
                    Command::SavePython,
                    Command::RenderImages,
                ],
            };
            ui.menu_button("More…", |ui| {
                ui.set_min_width(260.0);
                for &c in commands {
                    let state = self.paraview_available(origin, c);
                    let b = skippable::add_enabled_skippable(
                        ui,
                        state.is_ok(),
                        egui::Button::new(c.label()),
                    )
                    .on_hover_text(c.tooltip())
                    .on_disabled_hover_text(state.err().unwrap_or_default());
                    if b.clicked() {
                        run = Some(c);
                        ui.close_menu();
                    }
                }
                ui.separator();
                self.paraview_options(ui, origin);
            })
            .response
            .on_hover_text("More ParaView commands and options");
            let chip = self.paraview.settings.chip_text();
            let settings = ui
                .add(egui::Button::new(egui::RichText::new(chip).small()).frame(false))
                .on_hover_text(
                    "The ParaView StokesFOAM starts. Click to open Settings > ParaView.",
                );
            if settings.clicked() {
                self.paraview.settings.open_screen(Some(settings.id));
            }
        });
        if origin == Origin::Run {
            self.paraview_catalyst_row(ui);
        }
        self.paraview_job_row(ui);
        if let Some(c) = run {
            self.paraview_run(origin, c);
        }
    }

    fn paraview_options(&mut self, ui: &mut egui::Ui, origin: Origin) {
        let pv = &mut self.paraview;
        let current = pv.colour_map.unwrap_or_default();
        egui::ComboBox::from_label("Colour map")
            .selected_text(current.label())
            .show_ui(ui, |ui| {
                for map in ColourMap::ALL {
                    crate::widgets::selectable::selectable_value(
                        ui,
                        &mut pv.colour_map,
                        Some(map),
                        map.label(),
                    )
                    .on_hover_text(map.tooltip());
                }
            })
            .response
            .on_hover_text("The colour map ParaView uses (the brand maps and perceptual ones).");
        if origin == Origin::Post {
            ui.checkbox(&mut pv.extras.contours, "Add contours (iso-surfaces)")
                .on_hover_text(
                    "Three iso-surfaces of the coloured scalar, at 25, 50 and 75 % of its range.",
                );
            ui.checkbox(&mut pv.extras.streamlines, "Add streamlines")
                .on_hover_text(
                    "Streamlines of the coloured vector field, seeded across the inlet side.",
                );
            ui.checkbox(&mut pv.extras.glyphs, "Add vector arrows")
                .on_hover_text("Arrows of the coloured vector field, scaled by its magnitude.");
            ui.checkbox(&mut pv.extras.clip, "Clip at the cut plane")
                .on_hover_text("Also cut the case away on one side of the cut plane.");
            egui::ComboBox::from_label("Image size")
                .selected_text(
                    render::RESOLUTIONS[pv.resolution.min(render::RESOLUTIONS.len() - 1)].0,
                )
                .show_ui(ui, |ui| {
                    for (i, (label, _, _)) in render::RESOLUTIONS.iter().enumerate() {
                        crate::widgets::selectable::selectable_value(
                            ui,
                            &mut pv.resolution,
                            i,
                            *label,
                        );
                    }
                })
                .response
                .on_hover_text("The size of the images Render images writes.");
            ui.checkbox(&mut pv.transparent, "Transparent background")
                .on_hover_text("Render images with a transparent background (PNG alpha).");
        }
        if origin != Origin::Mesh {
            ui.checkbox(&mut pv.all_times, "Export every time step")
                .on_hover_text(
                    "VTK and CGNS exports write every time the run wrote, not only the latest.",
                );
        }
        let legacy_state = self
            .openfoam
            .usable()
            .ok()
            .map(|i| export::legacy_toggle(i.version));
        let pv = &mut self.paraview;
        let enabled = !matches!(legacy_state, Some(Err(_)));
        let tip = match &legacy_state {
            Some(Err(u)) => u.text(),
            _ => "Write legacy .vtk files instead of XML (.vtu/.vtp/.vtm).".to_string(),
        };
        if enabled {
            ui.checkbox(&mut pv.legacy_vtk, "Legacy VTK format")
                .on_hover_text(tip);
        } else {
            // Not a Tab stop while disabled (`widgets::skippable`); the reason is on hover.
            skippable::add_disabled_label(ui, "Legacy VTK format (not available)")
                .on_hover_text(tip);
        }
    }

    fn paraview_catalyst_row(&mut self, ui: &mut egui::Ui) {
        let availability = self.catalyst_availability();
        ui.horizontal_wrapped(|ui| {
            let mut on = self.paraview.catalyst.enabled;
            let can = availability.is_ok() && !self.run_monitoring.is_running();
            let reason = match &availability {
                Err(why) => why.clone(),
                Ok(()) => "Stop the run to change this; the solver reads it when it starts.".into(),
            };
            const CATALYST_LABEL: &str = "Stream to ParaView while solving (Catalyst)";
            let changed = if can {
                ui.checkbox(&mut on, CATALYST_LABEL)
                    .on_hover_text(
                        "Adds OpenFOAM's catalyst function object to the case, so a ParaView \
                         started with \"Connect ParaView (Catalyst live)\" shows every time step \
                         as it is computed.",
                    )
                    .changed()
            } else {
                // Not a Tab stop while disabled (`widgets::skippable`); the reason is on hover.
                let state = if on { "on" } else { "off" };
                skippable::add_disabled_label(ui, format!("{CATALYST_LABEL}: {state}"))
                    .on_hover_text(reason);
                false
            };
            if changed {
                match apply_catalyst(&self.mesh.case_dir, on, self.paraview_host()) {
                    Ok(()) => {
                        self.paraview.catalyst.enabled = on;
                        self.paraview.catalyst.problem = None;
                    }
                    Err(problem) => self.paraview.catalyst.problem = Some(problem),
                }
            }
            if self.paraview.catalyst.adaptor.is_none() {
                let checking = self.paraview.catalyst.checking.is_some();
                if checking {
                    ui.spinner();
                    ui.label("Checking for the Catalyst adaptor…");
                } else if ui
                    .button("Check")
                    .on_hover_text(
                        "Look for OpenFOAM's Catalyst adaptor (libcatalystFoam) in WSL2.",
                    )
                    .clicked()
                {
                    self.check_catalyst_adaptor();
                }
            }
        });
        if let Err(why) = &availability {
            ui.label(egui::RichText::new(why).small());
        }
        if let Some(problem) = &self.paraview.catalyst.problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
    }

    fn paraview_job_row(&mut self, ui: &mut egui::Ui) {
        if let Some(banner) = self.paraview.banner.clone() {
            if ui
                .push_id("paraview_banner", |ui| banner.ui(ui))
                .inner
                .clicked()
            {
                self.paraview.banner = None;
            }
        }
        let mut cancel = false;
        if let Some(job) = &self.paraview.job {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                let text = match &job.progress {
                    Some(p) if p.total > 0 => {
                        format!("{}: {} ({} of {})", job.title, p.message, p.done, p.total)
                    }
                    Some(p) => format!("{}: {}", job.title, p.message),
                    None => format!("{}…", job.title),
                };
                ui.label(text);
                if let Some(f) = job.progress.as_ref().and_then(|p| p.fraction()) {
                    ui.add(egui::ProgressBar::new(f).desired_width(160.0));
                }
                cancel = skippable::add_enabled_skippable(
                    ui,
                    !job.cancel_requested(),
                    egui::Button::new("Cancel"),
                )
                .on_hover_text("Stop this ParaView job. Files already written are kept.")
                .clicked();
            });
        }
        if cancel {
            if let Some(job) = &self.paraview.job {
                job.cancel();
            }
        }
        if let Some((title, outcome, log)) = &self.paraview.finished {
            let text = match outcome {
                // ParaView listening for the Catalyst stream: what that means (and what to do
                // next) depends on the run as it is now, not as it was when ParaView started.
                JobOutcome::Succeeded { .. } if title == CONNECT_LIVE_TITLE => catalyst_live_line(
                    catalyst::DEFAULT_PORT,
                    self.run_monitoring.is_running(),
                    self.paraview.catalyst.enabled,
                ),
                _ => format!("{title}: {}", outcome.text()),
            };
            ui.horizontal_wrapped(|ui| {
                match outcome {
                    JobOutcome::Failed { .. } => {
                        ui.colored_label(ui.visuals().error_fg_color, text);
                    }
                    _ => {
                        ui.label(text);
                    }
                }
                if !log.is_empty() {
                    let label = if self.paraview.log_open {
                        "Hide log"
                    } else {
                        "View log"
                    };
                    if ui
                        .button(label)
                        .on_hover_text("Show the job's output.")
                        .clicked()
                    {
                        self.paraview.log_open = !self.paraview.log_open;
                    }
                }
            });
            if self.paraview.log_open {
                egui::ScrollArea::vertical()
                    .id_source("paraview_job_log")
                    .max_height(160.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in log {
                            ui.monospace(line);
                        }
                    });
            }
        }
    }
}

/// The job title of "Connect ParaView (Catalyst live)".
pub(super) const CONNECT_LIVE_TITLE: &str = "Connecting ParaView";

/// What a ParaView listening for the Catalyst stream on `port` means for the run, and the next
/// action: no run yet (with Catalyst on or off), a run going without Catalyst (it streams
/// nothing until restarted), or a run streaming live. `catalyst_on` is S-04's toggle, which
/// cannot change while a run is going (the solver reads it when it starts).
pub(super) fn catalyst_live_text(port: u16, running: bool, catalyst_on: bool) -> String {
    match (running, catalyst_on) {
        (false, true) => format!(
            "ParaView is waiting for the solver's Catalyst stream on port {port}. Start the run \
             (F5) to stream each time step to it."
        ),
        (false, false) => format!(
            "ParaView is waiting for the solver's Catalyst stream on port {port}. Turn on \
             \"Stream to ParaView while solving (Catalyst)\", then start the run (F5)."
        ),
        (true, false) => format!(
            "ParaView is waiting on port {port}, but this run was started without Catalyst, so \
             nothing is streamed. Stop the run, turn on \"Stream to ParaView while solving \
             (Catalyst)\", then start it again (F5)."
        ),
        (true, true) => format!(
            "ParaView is receiving each time step from the running solver on port {port}. Watch \
             the run in ParaView's window; stop the run to end the stream."
        ),
    }
}

/// The whole job-row line for a ParaView listening for the Catalyst stream: headed "Catalyst
/// live" while a run streams to it, "Connecting ParaView" while it still waits.
pub(super) fn catalyst_live_line(port: u16, running: bool, catalyst_on: bool) -> String {
    let title = if running && catalyst_on {
        "Catalyst live"
    } else {
        CONNECT_LIVE_TITLE
    };
    format!(
        "{title}: {}",
        catalyst_live_text(port, running, catalyst_on)
    )
}

fn outcome_kind(o: &JobOutcome) -> &'static str {
    match o {
        JobOutcome::Succeeded { .. } => "succeeded",
        JobOutcome::Failed { .. } => "failed",
        JobOutcome::Cancelled => "cancelled",
    }
}

fn min_max(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    values
        .filter(|v| v.is_finite())
        .fold(None, |acc, v| match acc {
            None => Some((v, v)),
            Some((a, b)) => Some((a.min(v), b.max(v))),
        })
}

fn bounding_box(points: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
    let mut it = points.iter();
    let first = *it.next()?;
    Some(it.fold((first, first), |(mut lo, mut hi), p| {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
        (lo, hi)
    }))
}

/// Writes the view and starts ParaView on it: a state file (`--state`), or for S-04 the
/// live-reload script (`--script`) that follows the solver's new time steps.
pub(super) fn open_in_paraview(
    req: &ViewRequest,
    install: &ParaViewInstall,
    launcher: &dyn Fn(&LaunchCommand) -> std::io::Result<()>,
) -> JobOutcome {
    let prepared = match prepare(req, install) {
        Ok(p) => p,
        Err(o) => return o,
    };
    let dir = out_dir(&req.case_dir);
    let to_pv = |p: &Path| paths::for_paraview(p, &install.location);
    let (file, text) = if req.live {
        let case_pv = match to_pv(&req.case_dir) {
            Ok(c) => c,
            Err(e) => {
                return failure(
                    e.to_string(),
                    "Choose another ParaView in Settings > ParaView.",
                )
            }
        };
        let mut view = prepared.view.clone();
        view.time = None;
        (
            dir.join("live.py"),
            python::write_live_script(&view, &case_pv, None),
        )
    } else {
        let version = install
            .version
            .unwrap_or(paraview_bridge::version::STATE_FORMAT);
        (
            dir.join("view.pvsm"),
            pvsm::write_state(&prepared.view, version),
        )
    };
    let text = match text {
        Ok(t) => t,
        Err(e) => return failure(e, "Fix the problem named, then try again."),
    };
    if let Err(o) = write(&file, &text) {
        return o;
    }
    let file_pv = match to_pv(&file) {
        Ok(f) => f,
        Err(e) => {
            return failure(
                e.to_string(),
                "Choose another ParaView in Settings > ParaView.",
            )
        }
    };
    let command = if req.live {
        launch::open_script(install, &file_pv)
    } else {
        launch::open_state(install, &file_pv)
    };
    match launcher(&command) {
        Ok(()) => JobOutcome::Succeeded {
            summary: format!(
                "{} opened {}{}{}.",
                install.version_text(),
                prepared.view.reader_name,
                match prepared.view.case_type {
                    CaseType::Decomposed => " (decomposed case)",
                    CaseType::Reconstructed => "",
                },
                if req.live {
                    "; it reloads each new time step the solver writes"
                } else if prepared.view.times.len() > 1 {
                    "; the animation steps through every written time"
                } else {
                    ""
                }
            ),
        },
        Err(e) => failure(
            format!("ParaView could not be started ({e})."),
            "Open Settings > ParaView, choose Verify, then try again.",
        ),
    }
}

/// "Save ParaView state…" / "ParaView Python script…": the same view, written where the user
/// chose. Paths inside are the case's own (the marker and any highlight file), nothing else.
pub(super) fn save_view(
    req: &ViewRequest,
    install: &ParaViewInstall,
    path: &Path,
    state: bool,
) -> JobOutcome {
    let prepared = match prepare(req, install) {
        Ok(p) => p,
        Err(o) => return o,
    };
    let text = if state {
        pvsm::write_state(
            &prepared.view,
            install
                .version
                .unwrap_or(paraview_bridge::version::STATE_FORMAT),
        )
    } else {
        python::write_script(&prepared.view)
    };
    let text = match text {
        Ok(t) => t,
        Err(e) => return failure(e, "Fix the problem named, then try again."),
    };
    match write(path, &text) {
        Ok(()) => JobOutcome::Succeeded {
            summary: format!(
                "Saved {}. {}",
                foam_display(path),
                if state {
                    "Open it in ParaView with File > Load State."
                } else {
                    "Run it with pvpython, or in ParaView's View > Python Shell > Run Script."
                }
            ),
        },
        Err(o) => o,
    }
}

fn cgns_finisher() -> job::Finisher {
    Box::new(|code, tail| match code {
        Some(0) => {
            let files = tail
                .iter()
                .filter(|l| l.starts_with("STOKESFOAM_CELLS"))
                .count();
            JobOutcome::Succeeded {
                summary: format!(
                    "Exported {files} CGNS file{} to the case's {CASE_SUBDIR}/cgns folder.",
                    if files == 1 { "" } else { "s" }
                ),
            }
        }
        other => failure(
            match other {
                Some(c) => format!("ParaView's CGNS export exited with code {c}."),
                None => "ParaView's CGNS export ended unexpectedly.".to_string(),
            },
            "Choose View log for ParaView's output, then try again.",
        ),
    })
}

/// Turns the Catalyst function object on or off in the case: the include file and pipeline
/// script in `system/`, and one `#include` line in controlDict's `functions`.
pub(super) fn apply_catalyst(
    case_dir: &Path,
    on: bool,
    host: catalyst::LiveHost,
) -> Result<(), String> {
    let control = case_dir.join("system").join("controlDict");
    let text = std::fs::read_to_string(&control).map_err(|e| {
        format!(
            "The case's controlDict could not be read ({e}). Write the case in Case Setup, then \
             turn Catalyst on again."
        )
    })?;
    let new = if on {
        let fo = catalyst::function_object(&[]).map_err(|u| u.text())?;
        let script = catalyst::pipeline_script(host, catalyst::DEFAULT_PORT);
        let sys = case_dir.join("system");
        for (name, content) in [
            (catalyst::INCLUDE_FILE, fo),
            (catalyst::SCRIPT_FILE, script),
        ] {
            write(&sys.join(name), &content).map_err(|o| o.text())?;
        }
        catalyst::enable_in_control_dict(&text).map_err(|u| u.text())?
    } else {
        catalyst::disable_in_control_dict(&text)
    };
    if new != text {
        write(&control, &new).map_err(|o| o.text())?;
    }
    tracing::info!(
        "Catalyst function object turned {}",
        if on { "on" } else { "off" }
    );
    Ok(())
}

#[cfg(test)]
mod tests;
