//! Validation harness (test-only, never shipped): checks StokesFOAM's numbers and generated
//! files against an independent calculation in a real ParaView.
//!
//! - PST-03.1: the app's cut-plane point values, cell values and derived fields (total pressure,
//!   vorticity) against ParaView's Slice / probe / Calculator / Gradient — within 0.1 percent.
//! - MSH-35.1 / PST-13.1: the app's cell count against ParaView's OpenFOAM reader and the VTK
//!   files foamToVTK writes (XML and legacy) — exactly.
//! - INT-10.1: the CGNS export (ParaView's CGNSWriter) read back — exactly the same cell count.
//! - The generated `.pvsm` state, Python script, live-reload script, Catalyst pipeline and
//!   pvbatch render script all load and run in that ParaView.
//!
//! Every test here needs ParaView's `pvpython`/`pvbatch` (5.10+), so they are `#[ignore]`d:
//!
//! ```text
//! cargo test -p paraview-bridge --test paraview_validation -- --ignored --nocapture
//! ```
//!
//! `STOKESFOAM_PVPYTHON` / `STOKESFOAM_PVBATCH` name the programs (default: on `PATH`); on
//! Linux without a display they run under `xvfb-run`. The foamToVTK checks additionally need
//! OpenFOAM's `foamToVTK` on `PATH` (they report "skipped" otherwise).

mod support;

use paraview_bridge::colour::ColourMap;
use paraview_bridge::export::{self, TimeSelection, VtkExportOptions};
use paraview_bridge::view::{
    Association, CameraSpec, Component, FieldSpec, FilterSpec, HighlightSpec, ViewSpec,
};
use paraview_bridge::{pvsm, python, render, version, vtk_legacy};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

const REASON: &str = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists";

fn program(env: &str, name: &str) -> String {
    std::env::var(env).unwrap_or_else(|_| name.to_string())
}

/// Runs a ParaView Python program on `script` (under xvfb-run on a headless Linux).
/// Xvfb occasionally refuses the first connection on a busy machine; such runs are retried.
fn run_pv(prog: &str, script: &Path, args: &[&str]) -> (bool, String) {
    let mut last = (false, String::new());
    for _ in 0..3 {
        last = run_pv_once(prog, script, args);
        if last.0 || !last.1.contains("bad X server connection") {
            break;
        }
    }
    last
}

fn run_pv_once(prog: &str, script: &Path, args: &[&str]) -> (bool, String) {
    let headless = cfg!(unix)
        && std::env::var_os("DISPLAY").is_none()
        && Command::new("xvfb-run").arg("--help").output().is_ok();
    let mut command = if headless {
        let mut c = Command::new("xvfb-run");
        c.arg("-a").arg(prog);
        c
    } else {
        Command::new(prog)
    };
    // Crash reports (`*.btr`) land in the working folder: keep them with the scratch case.
    if let Some(dir) = script.parent() {
        command.current_dir(dir);
    }
    command.arg(script).args(args);
    let out = command
        .output()
        .unwrap_or_else(|e| panic!("could not start {prog}: {e} ({REASON})"));
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn pvpython(script: &Path, args: &[&str]) -> String {
    let (ok, text) = run_pv(&program("STOKESFOAM_PVPYTHON", "pvpython"), script, args);
    assert!(ok, "pvpython failed:\n{text}");
    text
}

/// `KEY value…` lines a driver script printed.
fn values(text: &str, key: &str) -> Vec<Vec<f64>> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix(key))
        .map(|rest| {
            rest.split_whitespace()
                .filter_map(|v| v.parse::<f64>().ok())
                .collect()
        })
        .collect()
}

fn percent(app: f64, pv: f64) -> f64 {
    let scale = pv.abs().max(1e-12);
    100.0 * (app - pv).abs() / scale
}

fn case(label: &str) -> (PathBuf, PathBuf) {
    let dir = support::scratch(label);
    let case = support::write_case(&dir.join("block"));
    let marker = paraview_bridge::foam_case::ensure_marker(&case).unwrap();
    (case, marker)
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// PST-03.1: cut-plane point values, cell values and derived fields within 0.1 percent of
/// ParaView's own calculation.
///
/// The comparison covers the points and cells where ParaView's own calculation is exact for the
/// fixture's affine fields: its point data (the reader's cell-to-point average) is inexact at
/// points on the domain's edges and corners, and its Gradient filter uses one-sided stencils in
/// cells that touch a boundary. Those boundary differences are reported, not asserted; the app's
/// own values are also checked against the exact fields everywhere.
#[test]
#[ignore = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists"]
fn pst_03_1_cut_plane_and_derived_values_match_paraview() {
    let (case, marker) = case("pst03");
    let loaded = post_processing::case_loader::load_case(&case, &AtomicBool::new(false)).unwrap();
    assert_eq!(loaded.time_name, "2");
    let mesh = &loaded.poly_mesh;
    let n = mesh.cell_centers.len();
    let p = loaded.fields.scalar_values("p", n).unwrap();
    let u = loaded.fields.vector_values("U", n).unwrap();
    let resolved = post_processing::derived_fields::resolved_axes(mesh);
    // Time 2 carries p + 1.
    let exact_p = |x: [f64; 3]| support::p(x) + 1.0;

    // The app's cut plane z = 0.6 and points on it, as S-05 reads them: one set away from the
    // domain's edges (asserted), one on the corners (reported).
    let z = 0.6;
    let mut points = Vec::new();
    for i in 0..5 {
        for j in 0..3 {
            points.push([0.6 + 0.45 * i as f64, 0.6 + 0.4 * j as f64, z]);
        }
    }
    let interior_points = points.len();
    points.extend([
        [0.2, 0.15, z],
        [2.6, 1.65, z],
        [0.2, 1.65, z],
        [2.6, 0.15, z],
    ]);
    let mut app_values = Vec::new();
    let mut app_exact: f64 = 0.0;
    for &pt in &points {
        let cell = post_processing::cut_plane::nearest_cell(pt, &mesh.cell_centers).unwrap();
        let ps =
            post_processing::derived_fields::reconstruct_scalar_at(pt, cell, mesh, resolved, &p)
                .unwrap();
        let us =
            post_processing::derived_fields::reconstruct_vector_at(pt, cell, mesh, resolved, &u)
                .unwrap();
        app_exact = app_exact.max(percent(ps, exact_p(pt)));
        let eu = support::u(pt);
        for a in 0..3 {
            app_exact = app_exact.max(100.0 * (us[a] - eu[a]).abs() / eu[a].abs().max(1.0));
        }
        app_values.push((ps, us));
    }

    let dir = case.parent().unwrap().to_path_buf();
    let script = dir.join("pst03.py");
    let pts: Vec<String> = points
        .iter()
        .map(|p| format!("({:?}, {:?}, {:?})", p[0], p[1], p[2]))
        .collect();
    std::fs::write(
        &script,
        format!(
            r#"import sys
from paraview.simple import *
from paraview import servermanager as sm
from vtkmodules.numpy_interface import dataset_adapter as dsa
r = OpenFOAMReader(FileName={foam})
r.MeshRegions = ["internalMesh"]
r.CellArrays = ["p", "U"]
r.Createcelltopointfiltereddata = 1
r.UpdatePipelineInformation()
t = max(r.TimestepValues)
merged = MergeBlocks(Input=r)
merged.UpdatePipeline(t)
print("CELLS", merged.GetDataInformation().GetNumberOfCells())
sl = Slice(Input=merged)
sl.SliceType = "Plane"
sl.SliceType.Origin = [1.0, 1.0, {z}]
sl.SliceType.Normal = [0.0, 0.0, 1.0]
sl.UpdatePipeline(t)
print("SLICE_CELLS", sl.GetDataInformation().GetNumberOfCells())
for pt in [{pts}]:
    probe = ProbeLocation(Input=sl, ProbeType="Fixed Radius Point Source")
    probe.ProbeType.Center = list(pt)
    probe.ProbeType.NumberOfPoints = 1
    probe.ProbeType.Radius = 0.0
    probe.UpdatePipeline(t)
    d = dsa.WrapDataObject(sm.Fetch(probe))
    pv = d.PointData["p"][0]
    uv = d.PointData["U"][0]
    print("PROBE", pt[0], pt[1], pt[2], pv, uv[0], uv[1], uv[2])
calc = Calculator(Input=merged, AttributeType="Cell Data", ResultArrayName="pt", Function="p+0.5*mag(U)^2")
calc.UpdatePipeline(t)
d = dsa.WrapDataObject(sm.Fetch(calc))
for i, v in enumerate(d.CellData["pt"]):
    print("TOTALP", i, v)
grad = Gradient(Input=merged)
grad.ScalarArray = ["CELLS", "U"]
grad.ComputeVorticity = 1
grad.UpdatePipeline(t)
d = dsa.WrapDataObject(sm.Fetch(grad))
import numpy
for i, w in enumerate(d.CellData["Vorticity"]):
    print("VORT", i, float(numpy.linalg.norm(w)))
"#,
            foam = python::py_str(&s(&marker)),
            z = z,
            pts = pts.join(", ")
        ),
    )
    .unwrap();
    let out = pvpython(&script, &[]);

    assert_eq!(values(&out, "CELLS")[0][0] as usize, n, "cell count");
    let probes = values(&out, "PROBE");
    assert_eq!(probes.len(), points.len(), "{out}");
    let mag = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let mut worst = [0.0_f64; 4]; // interior p, interior U, edge p, edge U
    for (k, (probe, (ap, au))) in probes.iter().zip(&app_values).enumerate() {
        let pv_u = [probe[4], probe[5], probe[6]];
        let diff = [au[0] - pv_u[0], au[1] - pv_u[1], au[2] - pv_u[2]];
        let dp = percent(*ap, probe[3]);
        let du = 100.0 * mag(diff) / mag(pv_u).max(1e-12);
        let slot = if k < interior_points { 0 } else { 2 };
        worst[slot] = worst[slot].max(dp);
        worst[slot + 1] = worst[slot + 1].max(du);
    }

    // Cells whose every face neighbour exists (ParaView's full gradient stencil).
    let (dx, dy, dz) = (
        support::LX / support::NX as f64,
        support::LY / support::NY as f64,
        support::LZ / support::NZ as f64,
    );
    let interior = |c: usize| {
        let x = mesh.cell_centers[c];
        x[0] > dx
            && x[0] < support::LX - dx
            && x[1] > dy
            && x[1] < support::LY - dy
            && x[2] > dz
            && x[2] < support::LZ - dz
    };
    let app_total = loaded.derived.total_pressure.as_ref().unwrap();
    let pv_total = values(&out, "TOTALP");
    assert_eq!(pv_total.len(), n);
    let worst_total = pv_total
        .iter()
        .map(|v| percent(app_total[v[0] as usize], v[1]))
        .fold(0.0, f64::max);
    let app_vort = loaded.derived.vorticity.as_ref().unwrap();
    let pv_vort = values(&out, "VORT");
    assert_eq!(pv_vort.len(), n);
    let (mut worst_vort, mut worst_vort_boundary, mut interior_cells) = (0.0_f64, 0.0_f64, 0);
    for v in &pv_vort {
        let c = v[0] as usize;
        let d = percent(app_vort[c], v[1]);
        app_exact = app_exact.max(percent(app_vort[c], 14f64.sqrt()));
        if interior(c) {
            interior_cells += 1;
            worst_vort = worst_vort.max(d);
        } else {
            worst_vort_boundary = worst_vort_boundary.max(d);
        }
    }
    println!(
        "PST-03.1 RESULT: {interior_points} cut-plane points: worst Δp {:.2e} %, worst ΔU {:.2e} \
         %; {n} cells: worst Δ total pressure {worst_total:.2e} %; {interior_cells} interior \
         cells: worst Δ vorticity {worst_vort:.2e} % (limit 0.1 %). Reported only — domain \
         corners: Δp {:.2e} %, ΔU {:.2e} %; boundary cells: Δ vorticity {worst_vort_boundary:.2e} \
         %. App vs exact field everywhere: {app_exact:.2e} %",
        worst[0], worst[1], worst[2], worst[3]
    );
    assert!(interior_cells > 0);
    assert!(worst[0] < 0.1 && worst[1] < 0.1, "cut-plane values");
    assert!(worst_total < 0.1, "total pressure");
    assert!(worst_vort < 0.1, "vorticity");
    assert!(
        app_exact < 1e-6,
        "the app's values are exact for affine fields"
    );
}

/// MSH-35.1 / PST-13.1: the VTK foamToVTK writes (XML and legacy, mesh-only and with results)
/// opens in ParaView with exactly the case's cell count.
#[test]
#[ignore = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists"]
fn msh_35_1_pst_13_1_vtk_exports_keep_the_cell_count() {
    let (case, marker) = case("msh35");
    let app_cells = post_processing::poly_mesh::load_poly_mesh(&case)
        .unwrap()
        .cell_centers
        .len();
    let dir = case.parent().unwrap().to_path_buf();

    // The reader itself.
    let script = dir.join("count.py");
    std::fs::write(
        &script,
        r#"import sys
from paraview.simple import *
src = OpenDataFile(sys.argv[1]) if not sys.argv[1].endswith(".foam") else OpenFOAMReader(FileName=sys.argv[1])
if sys.argv[1].endswith(".foam"):
    src.MeshRegions = ["internalMesh"]
src.UpdatePipelineInformation()
times = getattr(src, "TimestepValues", None)
t = max(times) if hasattr(times, "__len__") and len(times) else (times or 0.0)
merged = MergeBlocks(Input=src)
merged.UpdatePipeline(t)
print("COUNT", merged.GetDataInformation().GetNumberOfCells())
print("ARRAYS", *sorted(merged.CellData.keys()))
"#,
    )
    .unwrap();
    let count = |file: &Path| values(&pvpython(&script, &[&s(file)]), "COUNT")[0][0] as usize;
    let arrays = |file: &Path| -> String {
        pvpython(&script, &[&s(file)])
            .lines()
            .find_map(|l| l.strip_prefix("ARRAYS").map(|r| r.trim().to_string()))
            .unwrap_or_default()
    };
    let reader_cells = count(&marker);
    println!(
        "MSH-35.1 RESULT: app {app_cells} cells, ParaView OpenFOAM reader {reader_cells} cells"
    );
    assert_eq!(reader_cells, app_cells);

    // foamToVTK with the very argument lists the app builds (ESI dialect).
    if Command::new("foamToVTK").arg("-help").output().is_err() {
        println!("MSH-35.1/PST-13.1 foamToVTK: skipped (foamToVTK not on PATH)");
        return;
    }
    let mut env_dir = None;
    if std::env::var_os("WM_PROJECT_DIR").is_none() && Path::new("/usr/share/openfoam").exists() {
        env_dir = Some("/usr/share/openfoam");
    }
    for (label, opts) in [
        (
            "mesh, XML",
            VtkExportOptions {
                times: TimeSelection::MeshOnly,
                ..VtkExportOptions::default()
            },
        ),
        (
            "results, legacy",
            VtkExportOptions {
                times: TimeSelection::Latest,
                fields: vec!["p".into(), "U".into()],
                legacy: true,
                ..VtkExportOptions::default()
            },
        ),
    ] {
        let _ = std::fs::remove_dir_all(case.join("VTK"));
        let args = export::foam_to_vtk_args(wsl2_bridge::OpenFoamVersion::V2406, &s(&case), &opts)
            .unwrap();
        let mut c = Command::new("foamToVTK");
        c.args(&args);
        if let Some(d) = env_dir {
            c.env("WM_PROJECT_DIR", d);
        }
        let out = c.output().unwrap();
        let log = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success(),
            "{log}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        // The internal-mesh file foamToVTK wrote.
        let file = std::fs::read_dir(case.join("VTK"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .flat_map(|p| {
                if p.is_dir() {
                    std::fs::read_dir(&p)
                        .unwrap()
                        .filter_map(Result::ok)
                        .map(|e| e.path())
                        .collect::<Vec<_>>()
                } else {
                    vec![p]
                }
            })
            .find(|p| {
                let n = p.file_name().unwrap().to_string_lossy().to_string();
                n == "internal.vtu" || (n.ends_with(".vtk") && n.starts_with("block_"))
            })
            .unwrap_or_else(|| panic!("no internal-mesh file: {log}"));
        let vtk_cells = count(&file);
        let fields = arrays(&file);
        println!(
            "PST-13.1 RESULT ({label}): {} -> {vtk_cells} cells (app {app_cells}), cell arrays \
             [{fields}]",
            file.file_name().unwrap().to_string_lossy()
        );
        assert_eq!(vtk_cells, app_cells);
        if !opts.fields.is_empty() {
            assert!(fields.contains('p') && fields.contains('U'), "{fields}");
        }
    }
}

/// INT-10.1: the CGNS export (ParaView's CGNSWriter, driven by the generated script) reads back
/// with the case's cell count.
#[test]
#[ignore = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists"]
fn int_10_1_cgns_export_keeps_the_cell_count() {
    let (case, marker) = case("int10");
    let dir = case.parent().unwrap().to_path_buf();
    let out_dir = case.join("CGNS");
    let script = export::cgns_script(&export::CgnsExportOptions {
        foam_file: s(&marker),
        case_type: paraview_bridge::view::CaseType::Reconstructed,
        times: vec![1.0, 2.0],
        fields: vec!["p".into(), "U".into()],
        output_dir: s(&out_dir),
        stem: "block".into(),
    })
    .unwrap();
    let path = dir.join("cgns.py");
    std::fs::write(&path, script).unwrap();
    let out = pvpython(&path, &[]);
    let written = values(&out, "STOKESFOAM_CELLS");
    assert_eq!(written.len(), 2, "{out}");
    let back = dir.join("back.py");
    std::fs::write(
        &back,
        r#"import sys
from paraview.simple import *
r = CGNSSeriesReader(FileNames=[sys.argv[1]])
r.UpdatePipelineInformation()
try:
    r.Bases = r.GetProperty("BaseInfo")[::2] if False else r.Bases
except Exception:
    pass
m = MergeBlocks(Input=r)
m.UpdatePipeline()
print("COUNT", m.GetDataInformation().GetNumberOfCells())
"#,
    )
    .unwrap();
    for t in ["1", "2"] {
        let file = out_dir.join(format!("block_{t}.cgns"));
        assert!(file.exists(), "{out}");
        let cells = values(&pvpython(&back, &[&s(&file)]), "COUNT")[0][0] as usize;
        println!(
            "INT-10.1 RESULT: block_{t}.cgns -> {cells} cells (case {})",
            support::cell_count()
        );
        assert_eq!(cells, support::cell_count());
    }
}

fn full_view(marker: &Path, highlight: Option<HighlightSpec>) -> ViewSpec {
    let mut v = ViewSpec::new(s(marker), "block.foam");
    v.field = Some(FieldSpec {
        name: "U".into(),
        association: Association::Cells,
        component: Component::Magnitude,
        range: Some((0.0, 8.0)),
        is_vector: true,
    });
    v.colour_map = ColourMap::BrandBlue;
    v.times = vec![1.0, 2.0];
    v.time = Some(1.0);
    v.regions.patches = vec!["inlet".into()];
    v.camera = Some(CameraSpec::from_orbit(0.6, 0.5, 6.0, [1.5, 1.0, 0.75]));
    v.filters = vec![
        FilterSpec::Slice {
            origin: [1.5, 1.0, 0.6],
            normal: [0.0, 0.0, 1.0],
        },
        FilterSpec::Contour {
            field: "p".into(),
            values: vec![14.0, 16.0],
        },
        FilterSpec::Streamlines {
            field: "U".into(),
            seed_start: [0.1, 0.1, 0.75],
            seed_end: [0.1, 1.9, 0.75],
            seeds: 10,
            max_length: 5.0,
        },
        FilterSpec::Glyphs {
            field: "U".into(),
            scale: 0.05,
            max_glyphs: 50,
        },
        FilterSpec::Clip {
            origin: [1.5, 1.0, 0.75],
            normal: [1.0, 0.0, 0.0],
            invert: true,
        },
    ];
    v.highlight = highlight;
    v
}

fn failed_cells_vtk(case: &Path, cells: &[usize]) -> (PathBuf, usize) {
    let m = support::mesh();
    let faces = vtk_legacy::faces_of_cells(&m.faces, &m.owner, &m.neighbour, cells);
    let text = vtk_legacy::write_faces("Failed cells", &m.points, &faces).unwrap();
    let dir = case.join("StokesFOAM");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("failed-cells.vtk");
    std::fs::write(&file, text).unwrap();
    (file, faces.len())
}

/// The generated `.pvsm` loads in ParaView and reproduces the view: every source, the time,
/// camera, colour map, scalar bar and the failed-cell highlight.
#[test]
#[ignore = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists"]
fn generated_state_loads_and_reproduces_the_view() {
    let (case, marker) = case("state");
    let (vtk, faces) = failed_cells_vtk(&case, &[0, 7, 30]);
    let view = full_view(
        &marker,
        Some(HighlightSpec {
            file: s(&vtk),
            label: "Failed cells: Max skewness".into(),
        }),
    );
    let state = pvsm::write_state(&view, version::STATE_FORMAT).unwrap();
    let dir = case.parent().unwrap().to_path_buf();
    let state_path = dir.join("view.pvsm");
    std::fs::write(&state_path, state).unwrap();
    let png = dir.join("state.png");
    let script = dir.join("load.py");
    std::fs::write(
        &script,
        r#"import sys
from paraview.simple import *
LoadState(sys.argv[1])
v = GetActiveViewOrCreate("RenderView")
for (name, _id), src in sorted(GetSources().items()):
    src.UpdatePipeline(GetAnimationScene().AnimationTime)
    info = src.GetDataInformation()
    print("SOURCE", name.replace(" ", "_"), info.GetNumberOfCells(), info.GetNumberOfPoints())
print("TIME", GetAnimationScene().AnimationTime, GetTimeKeeper().Time)
print("TIMES", *GetTimeKeeper().TimestepValues)
print("CAMERA", *v.CameraPosition, *v.CameraFocalPoint)
lut = GetColorTransferFunction("U")
print("LUT", lut.RGBPoints[0], lut.RGBPoints[-4], 1 if lut.VectorMode == "Magnitude" else 0)
reader = FindSource("block.foam")
print("REGIONS", len(reader.MeshRegions))
print("BAR", 1 if GetScalarBar(lut, v).Visibility else 0)
SaveScreenshot(sys.argv[2], v, ImageResolution=[800, 600])
print("DONE")
"#,
    )
    .unwrap();
    let out = pvpython(&script, &[&s(&state_path), &s(&png)]);
    let src = |name: &str| -> Vec<f64> {
        out.lines()
            .find_map(|l| l.strip_prefix(&format!("SOURCE {name} ")))
            .map(|r| r.split_whitespace().map(|v| v.parse().unwrap()).collect())
            .unwrap_or_else(|| panic!("no source {name}:\n{out}"))
    };
    // The reader: the cells plus the inlet patch's faces.
    let reader = src("block.foam");
    assert_eq!(
        reader[0] as usize,
        support::cell_count() + support::NY * support::NZ
    );
    assert!(src("Cut_plane_1")[0] > 0.0, "slice");
    assert!(src("Contour_2")[0] > 0.0, "contour");
    assert!(src("Streamlines_3")[1] > 0.0, "streamlines");
    assert!(src("Vectors_4")[0] > 0.0, "glyphs");
    assert!(src("Clip_5")[0] > 0.0, "clip");
    assert_eq!(
        src("Failed_cells:_Max_skewness")[0] as usize,
        faces,
        "highlight"
    );
    assert_eq!(values(&out, "TIME")[0], vec![1.0, 1.0]);
    assert_eq!(values(&out, "TIMES")[0], vec![1.0, 2.0]);
    let cam = CameraSpec::from_orbit(0.6, 0.5, 6.0, [1.5, 1.0, 0.75]);
    let got = &values(&out, "CAMERA")[0];
    for a in 0..3 {
        assert!((got[a] - cam.position[a]).abs() < 1e-9);
        assert!((got[3 + a] - cam.focal_point[a]).abs() < 1e-9);
    }
    assert_eq!(values(&out, "LUT")[0], vec![0.0, 8.0, 1.0]);
    // paraview.simple lists the selected regions: internalMesh and patch/inlet.
    assert_eq!(
        values(&out, "REGIONS")[0],
        vec![2.0],
        "internal mesh + one patch"
    );
    assert_eq!(values(&out, "BAR")[0], vec![1.0]);
    let size = std::fs::metadata(&png).map(|m| m.len()).unwrap_or(0);
    assert!(size > 1000, "screenshot");
    println!(
        "STATE RESULT: loaded {} sources; reader {} cells, highlight {faces} faces, screenshot \
         {size} bytes at {}",
        out.matches("SOURCE ").count(),
        reader[0],
        png.display()
    );
}

/// The exported Python script and the live-reload starter run in ParaView; the live check
/// reloads the reader when the solver writes a new time.
#[test]
#[ignore = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists"]
fn python_script_and_live_reload_run_in_paraview() {
    let (case, marker) = case("python");
    let dir = case.parent().unwrap().to_path_buf();
    let view = full_view(&marker, None);
    let script = python::write_script(&view).unwrap();
    let path = dir.join("view.py");
    std::fs::write(
        &path,
        format!("{script}\nprint(\"SCRIPT_SOURCES\", len(GetSources()))\n"),
    )
    .unwrap();
    let out = pvpython(&path, &[]);
    assert_eq!(values(&out, "SCRIPT_SOURCES")[0], vec![6.0], "{out}");

    let log = dir.join("live.log");
    let live = python::write_live_script(&view, &s(&case), Some(&s(&log))).unwrap();
    let path = dir.join("live.py");
    // Run the live check as ParaView's Live Source manager does (twice: before and after the
    // solver writes time 3).
    std::fs::write(
        &path,
        format!(
            r#"{live}
import shutil, os
class _Self:
    def SetNeedsUpdate(self, v):
        print("NEEDS_UPDATE", 1 if v else 0)
me = _Self()
exec(live.ScriptCheckNeedsUpdate, {{"self": me}})
shutil.copytree(os.path.join({case}, "2"), os.path.join({case}, "3"))
exec(live.ScriptCheckNeedsUpdate, {{"self": me}})
print("TIMES_AFTER", *FindSource("block.foam").TimestepValues)
print("SCENE_TIME", GetAnimationScene().AnimationTime)
"#,
            case = python::py_str(&s(&case))
        ),
    )
    .unwrap();
    let out = pvpython(&path, &[]);
    assert_eq!(values(&out, "TIMES_AFTER")[0], vec![1.0, 2.0, 3.0], "{out}");
    assert_eq!(values(&out, "SCENE_TIME")[0], vec![3.0]);
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.contains("reloaded 3"), "{logged}");
    println!("LIVE RESULT: the check reloaded the reader and moved to time 3 ({logged:?})");
}

/// The pvbatch render job writes the view and one image per filter.
#[test]
#[ignore = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists"]
fn pvbatch_render_writes_every_image() {
    let (case, marker) = case("render");
    let dir = case.parent().unwrap().to_path_buf();
    let view = full_view(&marker, None);
    let out_dir = case.join("StokesFOAM/images");
    let script = render::render_script(
        &view,
        &render::RenderOptions {
            output_dir: s(&out_dir),
            stem: "block".into(),
            width: 640,
            height: 360,
            transparent: true,
            each_filter: true,
        },
    )
    .unwrap();
    let path = dir.join("render.py");
    std::fs::write(&path, script).unwrap();
    let (ok, out) = run_pv(&program("STOKESFOAM_PVBATCH", "pvbatch"), &path, &[]);
    assert!(ok, "{out}");
    let lines: Vec<String> = out.lines().map(String::from).collect();
    let images = render::images_in(&lines);
    assert_eq!(images.len(), 6, "{out}");
    for i in &images {
        assert!(std::fs::metadata(i).unwrap().len() > 1000, "{i}");
    }
    println!("RENDER RESULT: {} images, e.g. {}", images.len(), images[0]);
}

/// The Catalyst pipeline script is valid for ParaView's Catalyst Python module.
#[test]
#[ignore = "needs ParaView (pvpython/pvbatch 5.10+); run with --ignored where it exists"]
fn catalyst_pipeline_script_is_valid() {
    let dir = support::scratch("catalyst");
    let path = dir.join("pipeline.py");
    let check = dir.join("check.py");
    std::fs::write(
        &path,
        paraview_bridge::catalyst::pipeline_script(
            paraview_bridge::catalyst::LiveHost::WindowsHost,
            22222,
        ),
    )
    .unwrap();
    std::fs::write(
        &check,
        r#"import sys, runpy
ns = runpy.run_path(sys.argv[1])
o = ns["options"]
print("LIVE", o.EnableCatalystLive, o.CatalystLiveURL)
print("EXECUTE", 1 if callable(ns.get("catalyst_execute")) else 0)
"#,
    )
    .unwrap();
    let out = pvpython(&check, &[&s(&path)]);
    assert!(out.contains("LIVE 1 "), "{out}");
    assert!(out.contains(":22222"), "{out}");
    assert_eq!(values(&out, "EXECUTE")[0], vec![1.0]);
    println!("CATALYST RESULT: pipeline loads in ParaView's catalyst module");
}
