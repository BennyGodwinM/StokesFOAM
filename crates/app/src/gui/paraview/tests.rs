//! "Open in ParaView" and its jobs on a real (one-cell) OpenFOAM case written to disk, with the
//! launcher recording the command instead of starting ParaView. What ParaView itself makes of
//! the generated files is checked against a real ParaView in
//! `crates/paraview-bridge/tests/paraview_validation.rs`.

use super::*;
use crate::theme::Mode;
use paraview_bridge::discovery::InstallSource;
use paraview_bridge::InstallLocation;
use std::sync::Mutex;

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-pv-app-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn header(class: &str, object: &str) -> String {
    format!("FoamFile\n{{\n    version 2.0;\n    format ascii;\n    class {class};\n    object {object};\n}}\n\n")
}

/// A unit cube, one cell, six one-face patches; `p` and `U` at time 1 (and 0).
fn one_cell_case(dir: &Path) -> PathBuf {
    let case = dir.join("cube");
    let poly = case.join("constant/polyMesh");
    std::fs::create_dir_all(&poly).unwrap();
    std::fs::create_dir_all(case.join("system")).unwrap();
    std::fs::write(
        case.join("system/controlDict"),
        header("dictionary", "controlDict")
            + "application simpleFoam;\nendTime 1;\n\nfunctions\n{\n}\n",
    )
    .unwrap();
    let points =
        "8\n(\n(0 0 0)\n(1 0 0)\n(1 1 0)\n(0 1 0)\n(0 0 1)\n(1 0 1)\n(1 1 1)\n(0 1 1)\n)\n";
    std::fs::write(
        poly.join("points"),
        header("vectorField", "points") + points,
    )
    .unwrap();
    let faces = "6\n(\n4(0 3 2 1)\n4(4 5 6 7)\n4(0 1 5 4)\n4(3 7 6 2)\n4(0 4 7 3)\n4(1 2 6 5)\n)\n";
    std::fs::write(poly.join("faces"), header("faceList", "faces") + faces).unwrap();
    std::fs::write(
        poly.join("owner"),
        header("labelList", "owner") + "6\n(\n0\n0\n0\n0\n0\n0\n)\n",
    )
    .unwrap();
    std::fs::write(
        poly.join("neighbour"),
        header("labelList", "neighbour") + "0\n(\n)\n",
    )
    .unwrap();
    let mut boundary = header("polyBoundaryMesh", "boundary") + "6\n(\n";
    for (i, name) in ["bottom", "top", "front", "back", "inlet", "outlet"]
        .iter()
        .enumerate()
    {
        boundary += &format!("    {name}\n    {{\n        type patch;\n        nFaces 1;\n        startFace {i};\n    }}\n");
    }
    boundary += ")\n";
    std::fs::write(poly.join("boundary"), boundary).unwrap();
    for t in ["0", "1"] {
        std::fs::create_dir_all(case.join(t)).unwrap();
        std::fs::write(
            case.join(t).join("p"),
            header("volScalarField", "p") + "dimensions [0 2 -2 0 0 0 0];\ninternalField uniform 1;\nboundaryField\n{\n    \".*\"\n    {\n        type zeroGradient;\n    }\n}\n",
        )
        .unwrap();
    }
    case
}

fn native() -> ParaViewInstall {
    ParaViewInstall {
        location: InstallLocation::Native {
            bin_dir: PathBuf::from("/opt/ParaView-5.12.0/bin"),
        },
        source: InstallSource::ProgramFiles,
        version: paraview_bridge::ParaViewVersion::parse("5.12.0"),
        has_pvpython: true,
        has_pvbatch: true,
        has_para_foam: false,
    }
}

fn request(case_dir: &Path) -> ViewRequest {
    ViewRequest {
        case_dir: case_dir.to_path_buf(),
        field: Some(("p".into(), false, Some((-1.0, 2.0)))),
        time: Some(1.0),
        camera: Some(CameraSpec::from_orbit(0.6, 0.5, 3.0, [0.5, 0.5, 0.5])),
        cut_plane: Some(([0.5, 0.5, 0.5], [0.0, 0.0, 1.0])),
        bounds: Some(([0.0; 3], [1.0; 3])),
        failed: None,
        mesh_view: false,
        live: false,
        colour_map: None,
        extras: Extras::default(),
        theme: Theme::Dark,
    }
}

type Recorded = Arc<Mutex<Vec<Vec<String>>>>;

fn recorder() -> (Recorded, impl Fn(&LaunchCommand) -> std::io::Result<()>) {
    let calls: Recorded = Arc::default();
    let record = Arc::clone(&calls);
    (calls, move |c: &LaunchCommand| {
        let mut all = vec![c.program.clone()];
        all.extend(c.args.iter().cloned());
        record.lock().unwrap().push(all);
        Ok(())
    })
}

/// S-05 "Open current view": the case marker and a state file are written, and ParaView is
/// started with `--state=` on it; the state carries the field, colour map, camera and cut plane.
#[test]
fn test_open_current_view_writes_the_state_and_starts_paraview_on_it() {
    let case = one_cell_case(&scratch("open"));
    let (calls, launcher) = recorder();
    let outcome = open_in_paraview(&request(&case), &native(), &launcher);
    assert!(
        matches!(outcome, JobOutcome::Succeeded { .. }),
        "{outcome:?}"
    );
    assert!(case.join("cube.foam").is_file(), "the reader's marker file");
    let state = case.join(CASE_SUBDIR).join("view.pvsm");
    let text = std::fs::read_to_string(&state).unwrap();
    assert!(text.contains("name=\"Cut plane 1\""), "the cut plane");
    assert!(text.contains("p.PVLookupTable"), "coloured by p");
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0][0].ends_with(&Program::ParaView.native_file_name()));
    assert_eq!(calls[0][1], format!("--state={}", state.to_string_lossy()));
    // The field crosses zero: the brand diverging map is suggested.
    assert!(
        outcome.text().contains("opened cube.foam"),
        "{}",
        outcome.text()
    );
}

/// S-04: the live-reload script follows the solver (`--script=`), never a fixed time.
#[test]
fn test_run_tab_opens_the_live_reload_script() {
    let case = one_cell_case(&scratch("live"));
    let (calls, launcher) = recorder();
    let mut req = request(&case);
    req.live = true;
    let outcome = open_in_paraview(&req, &native(), &launcher);
    assert!(
        matches!(outcome, JobOutcome::Succeeded { .. }),
        "{outcome:?}"
    );
    let script = case.join(CASE_SUBDIR).join("live.py");
    assert!(std::fs::read_to_string(&script)
        .unwrap()
        .contains("ReloadFiles"));
    assert_eq!(
        calls.lock().unwrap()[0][1],
        format!("--script={}", script.to_string_lossy())
    );
    assert!(outcome.text().contains("reloads each new time step"));
}

/// S-02 "Open failed cells": the failed cells' faces are written as legacy VTK and drawn over
/// the mesh (all patches, edges on).
#[test]
fn test_failed_cells_are_written_and_highlighted() {
    let case = one_cell_case(&scratch("failed"));
    let (_, launcher) = recorder();
    let mut req = request(&case);
    req.mesh_view = true;
    req.failed = Some(("Failed cells: Max skewness".into(), vec![0]));
    let outcome = open_in_paraview(&req, &native(), &launcher);
    assert!(
        matches!(outcome, JobOutcome::Succeeded { .. }),
        "{outcome:?}"
    );
    let vtk = std::fs::read_to_string(case.join(CASE_SUBDIR).join("failed-cells.vtk")).unwrap();
    assert!(vtk.contains("POLYGONS 6 30"), "{vtk}");
    let state = std::fs::read_to_string(case.join(CASE_SUBDIR).join("view.pvsm")).unwrap();
    assert!(state.contains("Failed cells: Max skewness"));
    assert!(state.contains("patch/inlet"), "every patch is shown");
}

/// No case yet: refused with the problem and the next action; nothing is started.
#[test]
fn test_no_case_is_refused_with_the_next_action() {
    let dir = scratch("nocase");
    let (calls, launcher) = recorder();
    let outcome = open_in_paraview(&request(&dir.join("missing")), &native(), &launcher);
    let JobOutcome::Failed {
        problem,
        next_action,
    } = outcome
    else {
        panic!("refused")
    };
    assert!(problem.contains("no system/controlDict"), "{problem}");
    assert!(next_action.contains("Mesh tab"), "{next_action}");
    assert!(calls.lock().unwrap().is_empty());
}

/// "ParaView Python script…" and "Save ParaView state…" write where the user chose.
#[test]
fn test_save_state_and_python_script() {
    let dir = scratch("save");
    let case = one_cell_case(&dir);
    let py = dir.join("view.py");
    let outcome = save_view(&request(&case), &native(), &py, false);
    assert!(
        matches!(outcome, JobOutcome::Succeeded { .. }),
        "{outcome:?}"
    );
    let text = std::fs::read_to_string(&py).unwrap();
    assert!(text.contains("from paraview.simple import *"));
    assert!(
        !text.contains(&*std::env::temp_dir().to_string_lossy().replace('\\', "/"))
            || text.contains("cube.foam")
    );
    let pvsm = dir.join("view.pvsm");
    assert!(matches!(
        save_view(&request(&case), &native(), &pvsm, true),
        JobOutcome::Succeeded { .. }
    ));
    assert!(std::fs::read_to_string(&pvsm).unwrap().starts_with("<?xml"));
}

/// The Catalyst toggle adds exactly one include line and its two files, and turning it off
/// leaves controlDict as it was.
#[test]
fn test_catalyst_toggle_round_trips_control_dict() {
    let case = one_cell_case(&scratch("catalyst"));
    let control = case.join("system/controlDict");
    let before = std::fs::read_to_string(&control).unwrap();
    apply_catalyst(&case, true, catalyst::LiveHost::WindowsHost).unwrap();
    let on = std::fs::read_to_string(&control).unwrap();
    assert_eq!(on.matches(catalyst::INCLUDE_LINE).count(), 1);
    assert!(case.join("system").join(catalyst::INCLUDE_FILE).is_file());
    assert!(case.join("system").join(catalyst::SCRIPT_FILE).is_file());
    apply_catalyst(&case, true, catalyst::LiveHost::WindowsHost).unwrap();
    assert_eq!(
        std::fs::read_to_string(&control)
            .unwrap()
            .matches(catalyst::INCLUDE_LINE)
            .count(),
        1,
        "idempotent"
    );
    apply_catalyst(&case, false, catalyst::LiveHost::WindowsHost).unwrap();
    assert_eq!(std::fs::read_to_string(&control).unwrap(), before);
}

fn app() -> StokesFoamApp {
    StokesFoamApp::from_persisted(Default::default(), Mode::Dark, false, None)
}

fn run_frame(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 900.0),
        )),
        events,
        ..Default::default()
    };
    eframe::App::raw_input_hook(app, ctx, &mut input);
    ctx.run(input, |ctx| app.ui_frame(ctx, None))
}

fn texts(output: &egui::FullOutput) -> String {
    fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &output.shapes {
        collect(&c.shape, &mut out);
    }
    out.join("\n")
}

/// Ctrl+Shift+O on Post-Processing with no ParaView installed refuses with the install prompt
/// and the download address (as text; nothing is opened).
#[test]
fn test_shortcut_with_no_paraview_names_the_install_prompt() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.active_tab = 4;
    for _ in 0..50 {
        run_frame(&ctx, &mut app, vec![]);
        if !app.paraview.settings.is_busy()
            && app.paraview.settings.listed().is_empty()
            && matches!(
                app.paraview.settings.detection,
                crate::screens::paraview_settings::DetectionState::Done(_)
            )
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // A converged run would be needed for the view; with none, the reason is named first.
    app.paraview_open_command();
    let banner = app.paraview.banner.clone().expect("refused");
    assert!(
        banner
            .problem
            .contains("Open current view is not available"),
        "{banner:?}"
    );
    // On the Mesh tab the missing ParaView itself is named, with the download address.
    app.active_tab = 1;
    app.paraview_open_command();
    let banner = app.paraview.banner.clone().expect("refused");
    assert!(
        banner.next_action.contains(paraview_bridge::INSTALL_PROMPT),
        "{banner:?}"
    );
    assert!(banner.next_action.contains(paraview_bridge::DOWNLOAD_URL));
    assert!(app.paraview.job.is_none(), "nothing started");
    let out = run_frame(&ctx, &mut app, vec![]);
    let shown = texts(&out);
    assert!(
        shown.contains(OPEN_MENU_TEXT),
        "the split button is on the Mesh tab: {shown}"
    );
    assert!(
        shown.contains("ParaView: not installed"),
        "the status chip: {shown}"
    );
}

/// The native menu has View > Open in ParaView with its shortcut and File > ParaView Settings…,
/// which opens the settings dialog.
#[test]
fn test_menu_items_route_to_paraview() {
    let ctx = egui::Context::default();
    let mut app = app();
    let id = app.native_menu.paraview_settings_id.clone();
    app.handle_menu_event(&id, false);
    assert!(app.paraview.settings.open);
    run_frame(&ctx, &mut app, vec![]);
    let out = run_frame(&ctx, &mut app, vec![]);
    assert!(texts(&out).contains(crate::screens::paraview_settings::SETTINGS_TITLE));
    assert!(app.any_modal_open(), "the dialog is modal");
    assert_eq!(OPEN_ACCELERATOR.1, muda::accelerator::Code::KeyO);
}
