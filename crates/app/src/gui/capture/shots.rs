//! Every screenshot of the User Guide: how to put the app in its state.

use super::demo;
use super::*;
use crate::project::{Project, Units};
use crate::screens::general_settings::GeneralSettings;
use crate::screens::history_trust::{RESOLVE_BUTTON, SUPPRESS_BUTTON};
use crate::screens::run_monitoring::RUN_BUTTON;
use case_writer::wizard_state::SolverFamily;
use stub_backend::StubBackend;

/// Every shot, in the order the guide shows them.
pub(super) static ALL: &[Shot] = &[
    Shot {
        name: "main-window",
        setup: main_window,
        crops: &[Crop {
            name: "main-window-crop-workflow-bar",
            rect: [0.0, 0.0, 1140.0, 42.0],
        }],
    },
    Shot {
        name: "first-run-check",
        setup: first_run_check,
        crops: &[],
    },
    Shot {
        name: "about",
        setup: about,
        crops: &[],
    },
    Shot {
        name: "settings-openfoam",
        setup: settings_openfoam,
        crops: &[],
    },
    Shot {
        name: "s01-geometry-empty",
        setup: s01_empty,
        crops: &[],
    },
    Shot {
        name: "s01-geometry-loading",
        setup: s01_loading,
        crops: &[],
    },
    Shot {
        name: "s01-geometry-populated",
        setup: s01_populated,
        crops: &[Crop {
            name: "s01-geometry-crop-patch-list",
            rect: [16.0, 130.0, 232.0, 300.0],
        }],
    },
    Shot {
        name: "s01-geometry-error",
        setup: s01_error,
        crops: &[],
    },
    Shot {
        name: "s02-mesh-empty",
        setup: s02_empty,
        crops: &[],
    },
    Shot {
        name: "s02-mesh-loading",
        setup: s02_loading,
        crops: &[],
    },
    Shot {
        name: "s02-mesh-populated",
        setup: s02_populated,
        crops: &[
            Crop {
                name: "s02-mesh-crop-summary-strip",
                rect: [0.0, 128.0, 1600.0, 84.0],
            },
            Crop {
                name: "s02-mesh-crop-viewport",
                rect: [0.0, 216.0, 1600.0, 534.0],
            },
        ],
    },
    Shot {
        name: "s02-mesh-error",
        setup: s02_error,
        crops: &[],
    },
    Shot {
        name: "s02-mesh-gate-failed",
        setup: s02_gate_failed,
        crops: &[],
    },
    Shot {
        name: "s02-mesh-quality-checks",
        setup: s02_quality_checks,
        crops: &[Crop {
            name: "s02-mesh-crop-quality-table",
            rect: [0.0, 120.0, 1600.0, 480.0],
        }],
    },
    Shot {
        name: "s03-case-setup-empty",
        setup: s03_empty,
        crops: &[Crop {
            name: "s03-case-setup-crop-solver-family",
            rect: [0.0, 100.0, 760.0, 195.0],
        }],
    },
    Shot {
        name: "s03-case-setup-step1",
        setup: s03_step1,
        crops: &[Crop {
            name: "s03-case-setup-crop-patch-roles",
            rect: [0.0, 96.0, 790.0, 320.0],
        }],
    },
    Shot {
        name: "s03-case-setup-step2",
        setup: s03_step2,
        crops: &[],
    },
    Shot {
        name: "s03-case-setup-step3",
        setup: s03_step3,
        crops: &[],
    },
    Shot {
        name: "s03-case-setup-step4",
        setup: s03_step4,
        crops: &[],
    },
    Shot {
        name: "s04-run-idle",
        setup: s04_idle,
        crops: &[],
    },
    Shot {
        name: "s04-run-running",
        setup: s04_running,
        crops: &[Crop {
            name: "s04-run-crop-residual-plot",
            rect: [0.0, 388.0, 1600.0, 248.0],
        }],
    },
    Shot {
        name: "s04-run-converged",
        setup: s04_converged,
        crops: &[],
    },
    Shot {
        name: "s04-run-failed",
        setup: s04_failed,
        crops: &[],
    },
    Shot {
        name: "s05-post-empty",
        setup: s05_empty,
        crops: &[],
    },
    Shot {
        name: "s05-post-populated",
        setup: s05_populated,
        crops: &[],
    },
    Shot {
        name: "s06-history-empty",
        setup: s06_empty,
        crops: &[],
    },
    Shot {
        name: "s06-history-populated",
        setup: s06_populated,
        crops: &[Crop {
            name: "s06-history-crop-history-table",
            rect: [0.0, 100.0, 1600.0, 500.0],
        }],
    },
    Shot {
        name: "s06-history-rollback-dialog",
        setup: s06_rollback_dialog,
        crops: &[],
    },
    Shot {
        name: "s06-history-dependency-dialog",
        setup: s06_dependency_dialog,
        crops: &[],
    },
    Shot {
        name: "command-palette",
        setup: command_palette,
        crops: &[],
    },
    Shot {
        name: "detached-window",
        setup: detached_window,
        crops: &[],
    },
    Shot {
        name: "workspace-layouts",
        setup: workspace_layouts,
        crops: &[],
    },
    Shot {
        name: "viewer-menus",
        setup: viewer_view_menu,
        crops: &[],
    },
    Shot {
        name: "viewer-menu-colour",
        setup: viewer_colour_menu,
        crops: &[],
    },
    Shot {
        name: "viewer-menu-select",
        setup: viewer_select_menu,
        crops: &[],
    },
    Shot {
        name: "viewer-image-export",
        setup: viewer_image_export,
        crops: &[],
    },
    Shot {
        name: "s05-post-field",
        setup: s05_field,
        crops: &[],
    },
    Shot {
        name: "help-panel",
        setup: help_panel,
        crops: &[],
    },
    Shot {
        name: "paraview-settings",
        setup: paraview_settings,
        crops: &[],
    },
    Shot {
        name: "paraview-split-button",
        setup: paraview_split_button,
        crops: &[],
    },
    Shot {
        name: "paraview-catalyst",
        setup: paraview_catalyst,
        crops: &[],
    },
];

// ---- the app under test --------------------------------------------------------------------

/// A launch with nothing saved: the colours of `theme`, reduced motion on (no animation in a
/// still picture), the installations of the reference machine, 8 physical cores detected.
pub(super) fn fresh_app(theme: ThemeChoice) -> StokesFoamApp {
    let persisted = PersistedState {
        general: GeneralSettings {
            theme,
            default_unit: Units::Meters,
            ..GeneralSettings::default()
        },
        ..PersistedState::default()
    };
    let mode = match theme {
        ThemeChoice::Light => Mode::Light,
        _ => Mode::Dark,
    };
    let mut app = StokesFoamApp::from_persisted(persisted, mode, true, None);
    app.openfoam
        .set_probe(Arc::new(stub_backend::FixtureProbe::reference()));
    app.set_detected_physical_cores(Ok(8));
    // The ParaView installations of the demo, and a launcher that starts nothing.
    app.paraview
        .settings
        .set_probe(Arc::new(demo::DemoParaView));
    app.paraview.launcher = Arc::new(|_| Ok(()));
    app.state_saver = None;
    app.first_frame_logged = true;
    app
}

fn v2406() -> wsl2_bridge::OpenFoamInstallation {
    wsl2_bridge::OpenFoamInstallation::new(
        "Ubuntu",
        "/usr/lib/openfoam/openfoam2406",
        wsl2_bridge::OpenFoamVersion::V2406,
    )
}

impl Stage<'_> {
    /// Runs frames until the open tab's heading is painted and the layout has stopped moving.
    pub fn settle_screen(&mut self) -> Result<egui::FullOutput, String> {
        let heading = page_heading_for_tab(self.app.active_tab);
        self.settle(&[heading])
    }

    /// One frame of the whole window in the shadow context, as `update()` runs it.
    pub fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, window_size())),
            events,
            ..Default::default()
        };
        eframe::App::raw_input_hook(self.app, self.shadow, &mut input);
        let app = &mut *self.app;
        self.shadow.run(input, |ctx| {
            // The window's fonts and spacing, as `update()` installs them: the shadow lays out
            // where the window draws (a menu opened here sits under its button there).
            crate::theme::install_style(ctx);
            app.ui_frame(ctx, None)
        })
    }

    /// Runs frames until every text of `wanted` is painted and the layout has stopped moving.
    pub fn settle(&mut self, wanted: &[&str]) -> Result<egui::FullOutput, String> {
        let mut previous: Option<Vec<(String, egui::Rect)>> = None;
        for _ in 0..80 {
            let output = self.frame(vec![]);
            let painted = texts(&output);
            let all_there = wanted.iter().all(|w| painted.iter().any(|(p, _)| p == w));
            if all_there && previous.as_ref() == Some(&painted) {
                return Ok(output);
            }
            previous = Some(painted);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err(format!("{wanted:?} never became visible and still"))
    }

    /// Clicks the painted text `label` (the lowest one when several) and runs a frame after.
    pub fn click(&mut self, label: &str) -> Result<egui::FullOutput, String> {
        let output = self.settle(&[label])?;
        let rect = texts(&output)
            .into_iter()
            .filter(|(t, _)| t == label)
            .map(|(_, r)| r)
            .max_by(|a, b| a.min.y.total_cmp(&b.min.y))
            .ok_or_else(|| format!("{label:?} is not on screen"))?;
        let pos = rect.center();
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)]);
        Ok(self.frame(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]))
    }

    /// Runs frames until `done` holds.
    pub fn wait_until(
        &mut self,
        what: &str,
        mut done: impl FnMut(&StokesFoamApp) -> bool,
    ) -> Result<(), String> {
        let started = Instant::now();
        while !done(self.app) {
            if started.elapsed() > std::time::Duration::from_secs(40) {
                return Err(format!("{what} did not happen within 40 s"));
            }
            self.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Ok(())
    }

    /// A fresh app with the project open, on its Geometry tab.
    pub fn new_project(&mut self) -> Result<(), String> {
        self.new_project_with_cores(Ok(8))
    }

    /// [`Self::new_project`] on a computer whose core detection gave `detected`. A failed
    /// detection leaves the core count unset, which is how a project starts with an empty
    /// change history (the default core count is the history's first entry).
    pub fn new_project_with_cores(&mut self, detected: Result<u32, String>) -> Result<(), String> {
        *self.app = fresh_app(self.theme);
        self.app.set_detected_physical_cores(detected);
        settle_detection(self.app)?;
        self.app.openfoam.choice.chosen = Some(v2406());
        // A project of its own for every picture: its change history and case start empty.
        let dir = self.root.join(demo::PROJECT_NAME);
        let case = self.root.join(demo::case_dir());
        for old in [&dir, &case] {
            if old.exists() {
                std::fs::remove_dir_all(old)
                    .map_err(|e| format!("could not clear the previous demo project: {e}"))?;
            }
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not create the project: {e}"))?;
        self.app.open_project(dir, demo::PROJECT_NAME.to_string());
        self.app.with_undo_snapshot(|app| {
            app.geometry.project = Some(Project {
                name: demo::PROJECT_NAME.to_string(),
                units: Units::Meters,
            });
        });
        self.settle_screen()?;
        self.settle_paraview()?;
        Ok(())
    }

    /// Finishes the ParaView detection now, so a screen with the ParaView bar shows the demo
    /// installation in its chip rather than "looking…".
    pub fn settle_paraview(&mut self) -> Result<(), String> {
        self.app.paraview.ensure_detection();
        self.wait_until("the ParaView detection", |app| {
            !app.paraview.settings.is_busy()
                && matches!(
                    app.paraview.settings.detection,
                    crate::screens::paraview_settings::DetectionState::Done(_)
                )
        })
    }

    /// Clicks the painted text `label`, then lets the screen settle with its menu or popup open
    /// (the window is given this state: [`Stage::share_ui`]).
    pub fn open_menu(&mut self, label: &str) -> Result<(), String> {
        self.share_ui = true;
        self.click(label)?;
        self.settle(&[label])?;
        Ok(())
    }

    /// Drags the painted text `label` (a window's title) by `by` points.
    pub fn drag(&mut self, label: &str, by: egui::Vec2) -> Result<(), String> {
        let output = self.settle(&[label])?;
        let from = texts(&output)
            .into_iter()
            .find(|(t, _)| t == label)
            .map(|(_, r)| r.center())
            .ok_or_else(|| format!("{label:?} is not on screen"))?;
        self.frame(vec![egui::Event::PointerMoved(from)]);
        self.frame(vec![pointer(from, true)]);
        for step in 1..=10 {
            let at = from + by * (step as f32 / 10.0);
            self.frame(vec![egui::Event::PointerMoved(at)]);
        }
        self.frame(vec![pointer(from + by, false)]);
        self.frame(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]);
        Ok(())
    }

    /// Scrolls the content under `at` by `delta` points (positive: towards the end; over a 3D
    /// view, negative zooms in).
    pub fn scroll(&mut self, at: egui::Pos2, delta: f32) {
        self.share_ui = true;
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -delta),
            modifiers: egui::Modifiers::NONE,
        }]);
        for _ in 0..40 {
            self.frame(vec![]);
        }
        self.frame(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]);
    }
}

/// Runs the startup installation detection to completion.
fn settle_detection(app: &mut StokesFoamApp) -> Result<(), String> {
    app.openfoam.start_detection();
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    while Instant::now() < deadline {
        let _ = app.openfoam.poll();
        if !app.openfoam.is_busy() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    Err("the installation detection never finished".to_string())
}

fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(t) => out.push((
            t.galley.text().to_string(),
            t.galley.rect.translate(t.pos.to_vec2()),
        )),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, out)),
        _ => {}
    }
}

/// Every text painted in a frame, with where.
pub(super) fn texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    let mut out = Vec::new();
    for clipped in &output.shapes {
        collect_texts(&clipped.shape, &mut out);
    }
    out
}

// ---- the shots -----------------------------------------------------------------------------

fn main_window(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

/// The very first launch: no project, and two OpenFOAM installations found with none chosen yet,
/// so the app asks which one to use.
fn first_run_check(st: &mut Stage) -> Result<Outcome, String> {
    *st.app = fresh_app(st.theme);
    settle_detection(st.app)?;
    st.app.openfoam.open_screen(None);
    st.settle(&["OpenFOAM installations"])
        .or_else(|_| st.settle_screen())?;
    Ok(Outcome::Ready)
}

fn about(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.app.show_about = true;
    st.settle(&["About StokesFOAM"])
        .or_else(|_| st.settle_screen())?;
    Ok(Outcome::Ready)
}

fn settings_openfoam(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.app.openfoam.open_screen(None);
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s01_empty(st: &mut Stage) -> Result<Outcome, String> {
    st.new_project()?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s01_loading(st: &mut Stage) -> Result<Outcome, String> {
    st.new_project()?;
    // An import that has been running for 12 s (the Cancel button shows after 10 s): the
    // receiving end of the channel waits and its sender is never used.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::mem::forget(sender);
    st.app.geometry.pending_import = Some(receiver);
    st.app.geometry.import_started_at = Some(Instant::now() - std::time::Duration::from_secs(12));
    st.app.geometry.state = ScreenState::Loading;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s01_populated(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s01_error(st: &mut Stage) -> Result<Outcome, String> {
    st.new_project()?;
    let bad = st.root.join("wing-broken.stl");
    std::fs::write(
        &bad,
        "solid wing\nfacet normal 0 0 0\n outer loop\n  vertex 0 0 zero\n",
    )
    .map_err(|e| format!("could not write the broken STL: {e}"))?;
    st.app.geometry.import_from_path(&bad);
    if st.app.geometry.state != ScreenState::Error {
        return Err("the broken STL did not give the Error state".to_string());
    }
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s02_empty(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.open_tab(1)?;
    Ok(Outcome::Ready)
}

fn s02_loading(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.set_mesh_backend(|| mesh_backend(MeshKind::Running));
    st.open_tab(1)?;
    st.click("Mesh")?;
    st.wait_until("the mesher to start", |app| {
        app.mesh.state == MeshScreenState::Loading
    })?;
    st.settle(&["Generating mesh…"])?;
    // The run has lasted 14 s: Cancel is offered.
    st.app.mesh.mesh_started_at = Some(Instant::now() - std::time::Duration::from_secs(14));
    st.settle(&["Cancel"])?;
    Ok(Outcome::Ready)
}

fn s02_populated(st: &mut Stage) -> Result<Outcome, String> {
    st.meshed(MeshKind::Passing)?;
    // The top of the Populated screen: the summary strip with Re-mesh.
    st.settle(&["Re-mesh"])?;
    Ok(Outcome::Ready)
}

fn s02_error(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    // The material point sits inside the wing: Mesh is refused with the problem and the fix.
    st.app.geometry.material_point = [0.3, 0.0, 1.0];
    st.open_tab(1)?;
    st.click("Mesh")?;
    st.wait_until("the refusal", |app| {
        app.mesh.state == MeshScreenState::Error
    })?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s02_gate_failed(st: &mut Stage) -> Result<Outcome, String> {
    st.meshed(MeshKind::GateFailed)?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s03_empty(st: &mut Stage) -> Result<Outcome, String> {
    st.meshed(MeshKind::Passing)?;
    st.open_tab(2)?;
    st.settle(&["Choose a solver family to begin."])?;
    Ok(Outcome::Ready)
}

fn s03_step1(st: &mut Stage) -> Result<Outcome, String> {
    st.case_setup_ready()?;
    st.show_step(0)?;
    Ok(Outcome::Ready)
}

fn s03_step2(st: &mut Stage) -> Result<Outcome, String> {
    st.case_setup_ready()?;
    st.show_step(1)?;
    Ok(Outcome::Ready)
}

fn s03_step3(st: &mut Stage) -> Result<Outcome, String> {
    st.case_setup_ready()?;
    st.show_step(2)?;
    Ok(Outcome::Ready)
}

fn s03_step4(st: &mut Stage) -> Result<Outcome, String> {
    st.case_setup_ready()?;
    st.show_step(3)?;
    Ok(Outcome::Ready)
}

fn s04_idle(st: &mut Stage) -> Result<Outcome, String> {
    st.solved_case()?;
    st.open_tab(3)?;
    st.settle(&[RUN_BUTTON])?;
    Ok(Outcome::Ready)
}

fn s04_running(st: &mut Stage) -> Result<Outcome, String> {
    st.solved_case()?;
    st.set_solver_backend(|| solver_backend(SolverKind::Running));
    st.open_tab(3)?;
    st.click(RUN_BUTTON)?;
    st.wait_until("160 iterations", |app| {
        app.run_monitoring.samples().len() >= RUNNING_ITERATIONS as usize
    })?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s04_converged(st: &mut Stage) -> Result<Outcome, String> {
    st.converged_run()?;
    // Convergence opened Post-Processing; back to the run.
    st.click("Run & Monitor")?;
    st.settle(&["Status: Converged"])
        .or_else(|_| st.settle_screen())?;
    Ok(Outcome::Ready)
}

fn s04_failed(st: &mut Stage) -> Result<Outcome, String> {
    st.solved_case()?;
    st.set_solver_backend(|| solver_backend(SolverKind::Diverging));
    st.open_tab(3)?;
    st.click(RUN_BUTTON)?;
    st.wait_until("the solver to stop", |app| {
        app.run_monitoring.state == RunScreenState::Error
    })?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s05_empty(st: &mut Stage) -> Result<Outcome, String> {
    // A project with no run yet: nothing to inspect.
    st.new_project()?;
    st.open_tab(4)?;
    Ok(Outcome::Ready)
}

fn s05_populated(st: &mut Stage) -> Result<Outcome, String> {
    st.converged_run()?;
    st.wait_until("the results to load", |app| {
        app.post_processing.state == PostProcessingScreenState::Populated
    })?;
    st.open_tab(4)?;
    Ok(Outcome::Ready)
}

fn s06_empty(st: &mut Stage) -> Result<Outcome, String> {
    // A project just created: nothing has been changed yet.
    st.new_project_with_cores(Err("not detected".to_string()))?;
    st.open_tab(5)?;
    Ok(Outcome::Ready)
}

fn s06_populated(st: &mut Stage) -> Result<Outcome, String> {
    st.solved_case()?;
    st.open_tab(5)?;
    st.settle(&["Time (UTC)"])?;
    Ok(Outcome::Ready)
}

/// "Roll back to here" and its confirmation (epic czhzI0d). The newest change has nothing to
/// roll back to, so the shot rolls back to the first one: the `domain` patch's role.
fn s06_rollback_dialog(st: &mut Stage) -> Result<Outcome, String> {
    const ROLL_BACK: &str = "Roll back to here";
    st.solved_case()?;
    st.open_tab(5)?;
    let output = st.settle(&["Time (UTC)"])?;
    if !texts(&output).iter().any(|(t, _)| t == ROLL_BACK) {
        return Ok(Outcome::Missing(format!(
            "this build's History & Trust table has no \"{ROLL_BACK}\" action"
        )));
    }
    st.click_field_button("Patch role (domain)", ROLL_BACK)?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

fn s06_dependency_dialog(st: &mut Stage) -> Result<Outcome, String> {
    st.solved_case()?;
    st.open_tab(5)?;
    st.settle(&["Time (UTC)"])?;
    // The role of the `domain` patch was set first; the inlet speed edits apply to it.
    st.click_field_button("Patch role (domain)", SUPPRESS_BUTTON)?;
    st.settle(&[RESOLVE_BUTTON])?;
    Ok(Outcome::Ready)
}

/// The gate-failed mesh, scrolled to its Mesh checks table (the failed checks in red).
fn s02_quality_checks(st: &mut Stage) -> Result<Outcome, String> {
    st.meshed(MeshKind::GateFailed)?;
    st.scroll(egui::pos2(800.0, 900.0), 720.0);
    st.settle(&["Mesh checks"])?;
    Ok(Outcome::Ready)
}

/// Ctrl+K with "lay" typed: the layout commands.
fn command_palette(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.share_ui = true;
    super::chrome::open_palette(st.shadow);
    st.frame(vec![]);
    st.frame(vec![]);
    st.frame(vec![egui::Event::Text("lay".to_string())]);
    st.settle(&["Reset Layout"])?;
    Ok(Outcome::Ready)
}

/// The Residuals tool torn off the Run & Monitor stage while the solver runs.
fn detached_window(st: &mut Stage) -> Result<Outcome, String> {
    st.solved_case()?;
    st.set_solver_backend(|| solver_backend(SolverKind::Running));
    st.open_tab(3)?;
    st.click(RUN_BUTTON)?;
    st.wait_until("160 iterations", |app| {
        app.run_monitoring.samples().len() >= RUNNING_ITERATIONS as usize
    })?;
    let app = &mut *st.app;
    app.workspace.detach(
        &mut app.dock_state,
        workspace::tools::RESIDUALS,
        3,
        None,
        None,
    );
    st.share_ui = true;
    st.settle(&["Dock Back"])?;
    // Inside the main window the tool opens over its middle; it is moved onto the right of the
    // window, clear of the run's plot, as a user would place it.
    let title = workspace::tools::window_title(workspace::tools::RESIDUALS);
    let area = egui::Id::new(("stokesfoam-detached-embedded", workspace::tools::RESIDUALS));
    let rect = st
        .shadow
        .memory(|m| m.area_rect(area))
        .ok_or("the detached Residuals window is not laid out")?;
    let target = egui::pos2(window_size().x - rect.width() - 16.0, 200.0);
    st.drag(&title, target - rect.min)?;
    st.settle(&["Dock Back"])?;
    Ok(Outcome::Ready)
}

/// View > Layouts… with two saved layouts.
fn workspace_layouts(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    for name in ["Wide viewport", "Two monitors"] {
        let layout = st.app.workspace.snapshot(&st.app.dock_state);
        st.app.workspace.named_layouts.push(workspace::NamedLayout {
            name: name.to_string(),
            layout,
        });
    }
    st.app.workspace.dialog.open();
    st.share_ui = true;
    st.settle(&["Wide viewport", "Two monitors"])?;
    Ok(Outcome::Ready)
}

/// The 3D viewer's View menu, on Geometry.
fn viewer_view_menu(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.open_menu("View")?;
    Ok(Outcome::Ready)
}

/// The 3D viewer's Colour menu on Post-Processing, where it lists the result fields.
fn viewer_colour_menu(st: &mut Stage) -> Result<Outcome, String> {
    st.post_processing_ready()?;
    st.open_menu("Colour")?;
    Ok(Outcome::Ready)
}

/// The 3D viewer's Select menu (the pick modes), on Geometry.
fn viewer_select_menu(st: &mut Stage) -> Result<Outcome, String> {
    st.wing_geometry()?;
    st.open_menu("Select")?;
    Ok(Outcome::Ready)
}

/// Image… on Post-Processing: the EXPORT IMAGE popover.
fn viewer_image_export(st: &mut Stage) -> Result<Outcome, String> {
    st.post_processing_ready()?;
    st.open_menu("Image\u{2026}")?;
    st.settle(&["EXPORT IMAGE"])?;
    Ok(Outcome::Ready)
}

/// Post-Processing with the velocity field on the section, zoomed in on the wing.
fn s05_field(st: &mut Stage) -> Result<Outcome, String> {
    st.post_processing_ready()?;
    st.click("Colour")?;
    st.click("|U| [m/s]")?;
    st.settle_screen()?;
    if let Some(rect) = st.app.post_processing.viewport_rect {
        st.scroll(rect.center(), -600.0);
    }
    st.share_ui = false;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

/// F1 on the Mesh screen, at the expansion ratio's topic.
fn help_panel(st: &mut Stage) -> Result<Outcome, String> {
    st.meshed(MeshKind::Passing)?;
    let topic = "mesh.expansion_ratio";
    st.app.help.open_at(topic);
    let title = crate::help::catalog::catalog()
        .get(topic)
        .map(|t| t.title.clone())
        .ok_or_else(|| format!("the help has no topic '{topic}'"))?;
    st.settle(&[title.as_str()])?;
    Ok(Outcome::Ready)
}

/// Settings > ParaView over the Mesh screen, with the demo's two installations.
fn paraview_settings(st: &mut Stage) -> Result<Outcome, String> {
    st.meshed(MeshKind::Passing)?;
    st.app.paraview.settings.open_screen(None);
    st.settle(&[crate::screens::paraview_settings::SETTINGS_TITLE])?;
    Ok(Outcome::Ready)
}

/// Post-Processing: the ParaView bar with its More… menu open.
fn paraview_split_button(st: &mut Stage) -> Result<Outcome, String> {
    st.post_processing_ready()?;
    st.open_menu("More\u{2026}")?;
    Ok(Outcome::Ready)
}

/// Run & Monitor with Catalyst on, ParaView started listening, and the solver running.
fn paraview_catalyst(st: &mut Stage) -> Result<Outcome, String> {
    st.solved_case()?;
    st.open_tab(3)?;
    st.app.paraview.catalyst.adaptor = Some(true);
    st.click("Stream to ParaView while solving (Catalyst)")?;
    if !st.app.paraview.catalyst.enabled {
        return Err(format!(
            "the Catalyst box did not turn on: {:?}",
            st.app.paraview.catalyst.problem
        ));
    }
    st.app.paraview_run(
        super::paraview::Origin::Run,
        super::paraview::Command::ConnectLive,
    );
    st.wait_until("ParaView to listen", |app| app.paraview.finished.is_some())?;
    st.set_solver_backend(|| solver_backend(SolverKind::Running));
    st.click(RUN_BUTTON)?;
    st.wait_until("160 iterations", |app| {
        app.run_monitoring.samples().len() >= RUNNING_ITERATIONS as usize
    })?;
    st.settle_screen()?;
    Ok(Outcome::Ready)
}

// ---- demo state ----------------------------------------------------------------------------

/// How the stub mesher's run ends.
#[derive(Clone, Copy)]
pub(super) enum MeshKind {
    /// Passes the quality gate (real `checkMesh` output of a snappyHexMesh wing box).
    Passing,
    /// Fails it (real `checkMesh` output of a sheared block: non-orthogonality 80.5, skewness 6).
    GateFailed,
    /// Never ends: the Loading state.
    Running,
}

fn mesh_backend(kind: MeshKind) -> StubBackend {
    let files = demo::o_grid().poly_mesh_files();
    let check = match kind {
        MeshKind::GateFailed => stub_backend::fixtures::CHECKMESH_ALLGEOMETRY_SHEARED_V2406,
        _ => stub_backend::fixtures::CHECKMESH_ALLGEOMETRY_SNAPPY_V2406,
    };
    // The golden snappyHexMesh log, without its second patch (this geometry has one).
    let snappy: Vec<String> =
        stub_backend::fixtures::lines(stub_backend::fixtures::SNAPPY_PARALLEL_LAYERS)
            .into_iter()
            .filter(|line| !line.starts_with("fuselage"))
            .collect();
    let backend = StubBackend::new()
        .with_simulated_decomposition(4, "constant/polyMesh")
        .with_program_output("snappyHexMesh", snappy)
        .with_program_output("checkMesh", stub_backend::fixtures::lines(check))
        .with_program_files("checkMesh", files);
    match kind {
        MeshKind::Running => backend.with_keeps_running_program("snappyHexMesh"),
        _ => backend,
    }
}

/// How the stub solver's run goes.
#[derive(Clone, Copy)]
pub(super) enum SolverKind {
    /// Residuals fall for [`RUNNING_ITERATIONS`] iterations; the solver is still iterating.
    Running,
    /// Residuals fall below the criteria and the solver ends.
    Converging,
    /// Residuals grow and the solver crashes.
    Diverging,
}

const RUNNING_ITERATIONS: u32 = 160;
const CONVERGING_ITERATIONS: u32 = 335;
const DIVERGING_ITERATIONS: u32 = 48;

/// simpleFoam's per-iteration output: `Time = N`, the momentum, pressure and turbulence solves,
/// `ExecutionTime`. `scale` multiplies the residuals.
fn iteration_lines(i: u32, kind: SolverKind) -> Vec<String> {
    let t = f64::from(i);
    let wobble = |period: f64, depth: f64| 1.0 + depth * (t / period).sin();
    let (ux, uy, p, k, omega) = match kind {
        SolverKind::Diverging => {
            let grow = (t / 9.0).exp();
            (
                1e-2 * grow * wobble(1.9, 0.2),
                8e-3 * grow * wobble(2.3, 0.2),
                2e-2 * grow * wobble(1.7, 0.2),
                5e-3 * grow,
                4e-3 * grow,
            )
        }
        _ => (
            0.9 * (-t / 36.0).exp() * wobble(2.7, 0.12) + 2e-6,
            0.7 * (-t / 36.0).exp() * wobble(3.1, 0.12) + 1.5e-6,
            0.6 * (-t / 46.0).exp() * wobble(2.3, 0.10) + 4e-5,
            0.3 * (-t / 52.0).exp() * wobble(3.3, 0.08) + 2e-6,
            0.25 * (-t / 50.0).exp() * wobble(2.9, 0.08) + 2e-6,
        ),
    };
    let solve = |solver: &str, field: &str, residual: f64, iterations: u32| {
        format!(
            "{solver}:  Solving for {field}, Initial residual = {residual:.6e}, Final residual = \
             {:.6e}, No Iterations {iterations}",
            residual * 0.04
        )
    };
    vec![
        format!("Time = {i}"),
        String::new(),
        solve("smoothSolver", "Ux", ux, 2),
        solve("smoothSolver", "Uy", uy, 2),
        solve("GAMG", "p", p, 4),
        "time step continuity errors : sum local = 1.2e-06, global = -2.1e-08, cumulative = 3.4e-07"
            .to_string(),
        solve("smoothSolver", "omega", omega, 1),
        solve("smoothSolver", "k", k, 1),
        format!("ExecutionTime = {:.2} s  ClockTime = {} s", t * 0.42, i / 2),
        String::new(),
    ]
}

fn solver_backend(kind: SolverKind) -> StubBackend {
    let iterations = match kind {
        SolverKind::Running => RUNNING_ITERATIONS,
        SolverKind::Converging => CONVERGING_ITERATIONS,
        SolverKind::Diverging => DIVERGING_ITERATIONS,
    };
    let batches: Vec<Vec<String>> = (1..=iterations).map(|i| iteration_lines(i, kind)).collect();
    let backend = StubBackend::new().with_output_per_poll(batches);
    match kind {
        SolverKind::Running => backend.with_keeps_running(),
        SolverKind::Converging => backend.with_exit_code(0),
        SolverKind::Diverging => backend.with_exit_code(139),
    }
}

/// The values the demo user types in Case Setup, in the order they type them: (field as the change
/// history names it, value).
const CASE_SETUP_EDITS: &[(&str, &str)] = &[
    ("Patch role (domain)", "Freestream"),
    ("Patch role (wing)", "Wall"),
    ("Inlet velocity (m/s)", "25"),
    ("Turbulence intensity (%)", "5"),
    ("Turbulence length scale (m)", "0.007"),
    ("Turbulence model", "kOmegaSST"),
    ("Inlet velocity (m/s)", "30"),
    ("Turbulence intensity (%)", "1"),
];

impl Stage<'_> {
    /// Opens workflow tab `index` and lets it settle.
    pub fn open_tab(&mut self, index: usize) -> Result<(), String> {
        self.app.active_tab = index;
        self.settle_screen()?;
        Ok(())
    }

    /// The mesher (and its checkMesh) the Mesh button is driven through: a fresh stub backend
    /// for every run.
    fn set_mesh_backend(&mut self, make: fn() -> StubBackend) {
        self.app.mesh_backend = Box::new(move |_| Box::new(make()));
    }

    fn set_solver_backend(&mut self, make: fn() -> StubBackend) {
        self.app.solver_backend = Box::new(move |_| Box::new(make()));
    }

    /// The project with the wing imported, its faces named as the `wing` patch, the material
    /// point set, and the case folder chosen; on S-01.
    pub fn wing_geometry(&mut self) -> Result<(), String> {
        self.new_project()?;
        let wing = demo::wing();
        let stl = self.root.join("wing.stl");
        std::fs::write(&stl, wing.stl).map_err(|e| format!("could not write the wing STL: {e}"))?;
        self.app.geometry.import_from_path(&stl);
        if self.app.geometry.state != ScreenState::Populated {
            return Err("the wing STL did not import".to_string());
        }
        if self.app.geometry.watertight_loop_count != 0 {
            return Err("the generated wing is not watertight".to_string());
        }
        let all: Vec<u32> = (0..wing.faces).collect();
        self.app.geometry.patches.name_patch(&all, "wing");
        self.app.geometry.material_point = [-2.0, 0.0, demo::SPAN / 2.0];
        self.app.mesh.case_dir = demo::case_dir();
        self.app.mesh.cores.set(4);
        self.app.active_tab = 0;
        self.settle_screen()?;
        Ok(())
    }

    /// The wing meshed through the Mesh button (stub backend), on S-02.
    pub(super) fn meshed(&mut self, kind: MeshKind) -> Result<(), String> {
        self.wing_geometry()?;
        let make: fn() -> StubBackend = match kind {
            MeshKind::GateFailed => || mesh_backend(MeshKind::GateFailed),
            _ => || mesh_backend(MeshKind::Passing),
        };
        self.set_mesh_backend(make);
        self.open_tab(1)?;
        self.click("Mesh")?;
        self.wait_until("the mesh run to finish", |app| {
            app.mesh.state != MeshScreenState::Loading
        })?;
        if self.app.mesh.state != MeshScreenState::Populated {
            return Err(format!(
                "the mesh run ended in {:?}: {:?}",
                self.app.mesh.state,
                self.app.mesh.error.as_ref().map(|e| e.display_text())
            ));
        }
        self.settle_screen()?;
        Ok(())
    }

    /// Case Setup with the solver family chosen and every value typed in (each edit committed
    /// and recorded in the change history, as it is when the user leaves a field), on the
    /// Patch Roles step.
    pub fn case_setup_ready(&mut self) -> Result<(), String> {
        self.meshed(MeshKind::Passing)?;
        self.open_tab(2)?;
        self.click("Select a solver family")?;
        self.click(SolverFamily::SteadyIncompressibleRans.label())?;
        self.settle_screen()?;
        if self.app.case_setup.wizard.solver_family.is_none() {
            return Err("choosing the solver family did not start the wizard".to_string());
        }
        for (field, value) in CASE_SETUP_EDITS {
            self.edit(field, value)?;
        }
        Ok(())
    }

    /// One committed Case Setup edit, through the API the wizard calls when an edit completes,
    /// then the frame that records it.
    fn edit(&mut self, field: &str, value: &str) -> Result<(), String> {
        let mut result = Ok(false);
        self.app.with_undo_snapshot(|app| {
            result = app.case_setup.wizard.apply_history_field(field, value);
        });
        match result {
            Ok(true) => {}
            Ok(false) => return Err(format!("the wizard has no field '{field}'")),
            Err(problem) => return Err(format!("could not set '{field}': {problem}")),
        }
        self.app.case_setup.commit_edits();
        self.frame(vec![]);
        Ok(())
    }

    /// Shows Case Setup's step `index` (0 = Patch Roles .. 3 = Review).
    pub fn show_step(&mut self, index: usize) -> Result<(), String> {
        self.app.case_setup.step_index = index;
        self.settle_screen()?;
        Ok(())
    }

    /// The case written by Case Setup's Solve button, ready to run (the Run & Monitor tab is
    /// enabled).
    pub fn solved_case(&mut self) -> Result<(), String> {
        self.case_setup_ready()?;
        self.show_step(3)?;
        self.click("Solve")?;
        if !self.app.case_setup.solved {
            return Err(format!(
                "Solve did not write the case: {:?}",
                self.app.case_setup.error_messages
            ));
        }
        // The solver runs on one core (the stub backend has no decomposed run to simulate).
        self.app.run_monitoring.cores.set(1);
        self.frame(vec![]);
        Ok(())
    }

    /// A run that has converged (the app then opens Post-Processing, as it does for a user).
    pub fn converged_run(&mut self) -> Result<(), String> {
        self.solved_case()?;
        // What the solver writes into the case: the fields at the iteration it ended on.
        demo::o_grid().write_results(&demo::case_dir(), CONVERGING_ITERATIONS)?;
        self.set_solver_backend(|| solver_backend(SolverKind::Converging));
        self.open_tab(3)?;
        self.click(RUN_BUTTON)?;
        self.wait_until("the run to converge", |app| app.active_tab == 4)?;
        Ok(())
    }

    /// A converged run with its results loaded, on Post-Processing.
    pub fn post_processing_ready(&mut self) -> Result<(), String> {
        self.converged_run()?;
        self.wait_until("the results to load", |app| {
            app.post_processing.state == PostProcessingScreenState::Populated
        })?;
        self.open_tab(4)?;
        Ok(())
    }

    /// Clicks the button `label` on the History & Trust row whose field is `field`.
    pub fn click_field_button(&mut self, field: &str, label: &str) -> Result<(), String> {
        let output = self.settle(&["Time (UTC)"])?;
        let all = texts(&output);
        let row = all
            .iter()
            .find(|(t, _)| t == field)
            .map(|(_, r)| *r)
            .ok_or_else(|| format!("no change of '{field}' is on screen"))?;
        // The row's actions can sit on their own line inside the row: take the nearest one
        // within a row's height of the field's text.
        let button = all
            .iter()
            .filter(|(t, r)| t == label && (r.center().y - row.center().y).abs() < 40.0)
            .min_by(|(_, a), (_, b)| {
                let da = (a.center().y - row.center().y).abs();
                let db = (b.center().y - row.center().y).abs();
                da.total_cmp(&db)
            })
            .map(|(_, r)| *r)
            .ok_or_else(|| format!("the change of '{field}' has no '{label}' button"))?;
        let pos = button.center();
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)]);
        self.frame(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]);
        Ok(())
    }
}
