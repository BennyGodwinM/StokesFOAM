//! Performance audit (`docs/verification/performance-audit.md`): the UI thread's per-frame work
//! on a large project. The normal tests assert counts (no fingerprint, no viewport rebuild on an
//! idle frame); the wall-clock figures are in the `#[ignore]` benches, run in release:
//! `cargo test --release -p app --lib perf_tests -- --ignored --nocapture`.

use super::*;
use meshing::quality_parser::QualityCheck;
use meshing::runner::MeshRunOutcome;

/// A closed grid "sphere" of about `2 * n * n` triangles.
fn big_mesh(n: u32) -> geometry::mesh::TriangleMesh {
    let mut vertices = Vec::with_capacity(((n + 1) * (n + 1)) as usize);
    for i in 0..=n {
        for j in 0..=n {
            let (t, p) = (
                std::f32::consts::PI * i as f32 / n as f32,
                2.0 * std::f32::consts::PI * j as f32 / n as f32,
            );
            vertices.push([t.sin() * p.cos(), t.sin() * p.sin(), t.cos()]);
        }
    }
    let mut triangles = Vec::with_capacity((2 * n * n) as usize);
    let at = |i: u32, j: u32| i * (n + 1) + j;
    for i in 0..n {
        for j in 0..n {
            triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    geometry::mesh::TriangleMesh {
        vertices,
        triangles,
    }
}

/// A project the size the requirements talk about: a mesh of `2 * n * n` triangles split into
/// four named patches, and a finished mesh run with a multi-megabyte log and one failed check
/// listing 200 000 cells.
fn big_project_app(n: u32) -> StokesFoamApp {
    let mut app = test_app();
    let mesh = big_mesh(n);
    let faces = mesh.triangles.len() as u32;
    app.with_undo_snapshot(|app| {
        app.geometry
            .set_shared_mesh(Some(std::sync::Arc::new(mesh)));
        let quarter = faces / 4;
        for (k, name) in ["wing", "fuselage", "tail", "nacelle"].iter().enumerate() {
            let from = k as u32 * quarter;
            let to = if k == 3 { faces } else { from + quarter };
            let selection: Vec<u32> = (from..to).collect();
            app.geometry.patches.name_patch(&selection, name);
        }
        app.mesh.last_outcome = Some(MeshRunOutcome {
            log_text: "snappyHexMesh: refining cells, 1234567 cells, 0.5 s\n".repeat(80_000),
            checks: vec![QualityCheck {
                name: "Max skewness".to_string(),
                value: 5.2,
                value_text: "5.2".to_string(),
                limit: "max 4".to_string(),
                passed: false,
                failed_cells: (0..200_000).collect(),
                ..Default::default()
            }],
            ..Default::default()
        });
    });
    app.undo = project_store::undo::UndoStack::new();
    app
}

/// Item 1 (issue: per-frame JSON fingerprint): a frame with no input and no change computes no
/// fingerprint at all — however large the project — and pushes no undo entry.
#[test]
fn test_idle_frames_compute_no_fingerprint() {
    let mut app = big_project_app(40);
    let ctx = egui::Context::default();
    // The first frames settle what a launch does once (fonts, layout, detection results).
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    let before = crate::project_state::fingerprints_computed();
    for _ in 0..5 {
        frame(&ctx, &mut app, vec![]);
    }
    assert_eq!(
        crate::project_state::fingerprints_computed() - before,
        0,
        "an idle frame must not fingerprint (serialise) the project"
    );
    assert!(!app.undo.can_undo(), "no edit, so no undo entry");
}

/// Item 1: input on a frame (here a pointer move) makes that frame check for an edit; an edit
/// made outside a frame's own input (a background job finishing) is still caught, by the
/// revision counter the job bumps.
#[test]
fn test_input_and_revision_changes_are_still_checked() {
    let mut app = big_project_app(10);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    let before = crate::project_state::fingerprints_computed();
    frame(
        &ctx,
        &mut app,
        vec![egui::Event::PointerMoved(egui::pos2(300.0, 300.0))],
    );
    assert!(crate::project_state::fingerprints_computed() > before);

    // A finished mesh run (what `MeshWorkspace::finish_mesh` does) on a frame with no input.
    let mut outcome = app.mesh.last_outcome.clone().unwrap();
    outcome.log_text.push_str("End\n");
    app.mesh.set_last_outcome(Some(outcome));
    frame(&ctx, &mut app, vec![]);
    assert!(app.undo.can_undo(), "the finished run is an undoable edit");
}

/// Item 2: the Mesh Workspace's viewport is handed the mesh and highlight only when one of
/// them changed, not on every frame.
#[test]
fn test_mesh_viewport_is_synced_only_on_change() {
    let mut app = big_project_app(10);
    app.active_tab = 1;
    app.mesh.state = MeshScreenState::Populated;
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    let synced = app.mesh_viewport_syncs;
    for _ in 0..5 {
        frame(&ctx, &mut app, vec![]);
    }
    assert_eq!(
        app.mesh_viewport_syncs, synced,
        "idle frames hand nothing over"
    );
    app.with_undo_snapshot(|app| {
        let mesh = big_mesh(12);
        app.geometry
            .set_shared_mesh(Some(std::sync::Arc::new(mesh)));
    });
    frame(&ctx, &mut app, vec![]);
    assert_eq!(
        app.mesh_viewport_syncs,
        synced + 1,
        "a new mesh is handed over once"
    );
    assert_eq!(
        app.viewport.triangle_count(),
        app.geometry.imported_mesh.as_ref().unwrap().triangles.len()
    );
}

/// S-02 preset row: the chips are compared with the screen every frame, but the surface their
/// defaults come from is read once per surface revision and patch set — not per chip per frame.
#[test]
fn test_preset_row_reads_the_surface_once_per_revision() {
    let mut app = big_project_app(10);
    app.active_tab = 1;
    app.mesh.state = MeshScreenState::Populated;
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    let reads = app.mesh.preset_defaults_reads;
    assert!(reads >= 1, "the preset row was drawn and read the surface");
    for _ in 0..5 {
        frame(&ctx, &mut app, vec![]);
    }
    assert_eq!(
        app.mesh.preset_defaults_reads, reads,
        "idle frames read nothing"
    );

    // A renamed region (same surface revision) and a new surface are each read once.
    let faces: Vec<u32> = (0..10).collect();
    app.geometry.patches.name_patch(&faces, "slat");
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    assert_eq!(app.mesh.preset_defaults_reads, reads + 1);
    app.with_undo_snapshot(|app| {
        app.geometry
            .set_shared_mesh(Some(std::sync::Arc::new(big_mesh(12))));
    });
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    assert_eq!(app.mesh.preset_defaults_reads, reads + 2);
}

/// Item 3: clicking Mesh returns before the case is written — the run shows as started on
/// the click's own frame — and the run's thread then writes the case and reports it. (The
/// "Checking the geometry…" text itself is asserted in the Mesh Workspace's own tests.)
#[test]
fn test_mesh_click_returns_before_the_case_is_written() {
    let (dir, case_dir, mut app, ctx, _) = s02_app("perf-mesh-ack", 1);
    app.start_mesh_run();
    assert_eq!(app.mesh.state, MeshState::Loading);
    assert!(
        app.mesh.is_preparing(),
        "the case is written off the UI thread"
    );
    app.mesh.wait_for_preparation();
    assert!(case_dir.join("system/snappyHexMeshDict").exists());
    frames_until(&ctx, &mut app, "the mesh run finishing", |app| {
        app.mesh.state != MeshState::Loading
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// Item 5: a mesh a worker thread produced (here a repair) arrives with its shared snapshot
/// already made, so the next undo snapshot or autosave copies nothing on the UI thread.
#[test]
fn test_repaired_mesh_arrives_with_its_shared_snapshot() {
    let mut app = big_project_app(10);
    app.geometry.begin_repair();
    while !app.geometry.poll_repair() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let on_screen = app
        .geometry
        .imported_mesh
        .clone()
        .expect("the repaired surface");
    let snapshot = app.geometry.shared_mesh().unwrap();
    assert!(std::sync::Arc::ptr_eq(&snapshot, &on_screen), "no new copy");
    assert!(std::sync::Arc::ptr_eq(
        &app.geometry.shared_mesh().unwrap(),
        &snapshot
    ));
}

/// Undo and redo put a snapshot's surface back by sharing it: the surface on screen is the very
/// `Arc` the undo entry held, so a 1 M triangle surface is not copied on the UI thread.
#[test]
fn test_undo_and_redo_share_the_surface_instead_of_copying_it() {
    let mut app = big_project_app(10);
    let original = app.geometry.shared_mesh().unwrap();
    let replacement = std::sync::Arc::new(big_mesh(12));
    app.with_undo_snapshot(|app| app.geometry.set_shared_mesh(Some(replacement.clone())));
    app.do_undo();
    let on_screen = app.geometry.imported_mesh.clone().unwrap();
    assert!(std::sync::Arc::ptr_eq(&on_screen, &original), "undo shares");
    app.do_redo();
    let on_screen = app.geometry.imported_mesh.clone().unwrap();
    assert!(
        std::sync::Arc::ptr_eq(&on_screen, &replacement),
        "redo shares"
    );
    // An edit elsewhere keeps the same surface through undo and redo.
    app.with_undo_snapshot(|app| app.geometry.domain.downstream_chords = 33.0);
    app.do_undo();
    assert!(std::sync::Arc::ptr_eq(
        app.geometry.imported_mesh.as_ref().unwrap(),
        &replacement
    ));
}

fn median_ms(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[samples.len() / 2]
}

/// Wall clock: the edit-detection cost on an idle frame of a large project (about 1 M
/// triangles), and the whole idle frame. Release build:
/// `cargo test --release -p app --lib perf_tests -- --ignored --nocapture`.
#[test]
#[ignore]
fn bench_idle_frame_on_a_large_project() {
    let mut app = big_project_app(708);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    let fingerprint: Vec<f64> = (0..20)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(app.fingerprint());
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    let frames: Vec<f64> = (0..20)
        .map(|_| {
            let t = Instant::now();
            frame(&ctx, &mut app, vec![]);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    let mesh_tab: Vec<f64> = {
        app.active_tab = 1;
        app.mesh.state = MeshScreenState::Populated;
        frame(&ctx, &mut app, vec![]);
        (0..20)
            .map(|_| {
                let t = Instant::now();
                frame(&ctx, &mut app, vec![]);
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect()
    };
    println!(
        "triangles {}, full fingerprint {:.3} ms, idle frame (S-01) {:.2} ms, idle frame (S-02, \
         viewport) {:.2} ms",
        app.geometry.imported_mesh.as_ref().unwrap().triangles.len(),
        median_ms(fingerprint),
        median_ms(frames),
        median_ms(mesh_tab)
    );
}

/// The S-02 test project with its cube replaced by a sphere of about `2 * n * n` triangles in
/// the cube's place, all named "wing".
fn big_s02_app(label: &str, n: u32) -> (PathBuf, StokesFoamApp) {
    let (dir, _case_dir, mut app, _ctx, _) = s02_app(label, 1);
    let mut mesh = big_mesh(n);
    for v in &mut mesh.vertices {
        *v = [0.5 + 0.5 * v[0], 0.5 + 0.5 * v[1], 0.5 + 0.5 * v[2]];
    }
    let faces: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
    app.geometry
        .set_shared_mesh(Some(std::sync::Arc::new(mesh)));
    app.geometry.patches = geometry::patch::PatchSet::default();
    app.geometry.patches.name_patch(&faces, "wing");
    // The snapshot a frame takes before the click (the mesh's shared copy is made then).
    app.with_undo_snapshot(|_| {});
    (dir, app)
}

/// Wall clock: clicking Mesh on a large project. Before the audit fix the click ran the
/// material-point check and wrote the case (snappyHexMeshDict, the STL) on the UI thread;
/// now it returns at once and that work is timed separately, on the run's thread.
#[test]
#[ignore]
fn bench_mesh_click_on_a_large_project() {
    let (dir, mut app) = big_s02_app("perf-mesh-click", 708);
    // S-02 on screen before the click, as in the app (its frames fill the per-revision caches).
    let ctx = egui::Context::default();
    for _ in 0..2 {
        frame(&ctx, &mut app, vec![]);
    }
    let t = Instant::now();
    app.start_mesh_run();
    let click = t.elapsed().as_secs_f64() * 1e3;
    app.mesh.wait_for_preparation();
    let prepared = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "triangles {}, Mesh click on the UI thread {click:.2} ms, checks and case writing done \
         {prepared:.2} ms after the click (state {:?}: {:?})",
        app.geometry.imported_mesh.as_ref().unwrap().triangles.len(),
        app.mesh.state,
        app.mesh.error.as_ref().map(|e| e.display_text())
    );
    app.mesh.cancel_mesh();
    let _ = std::fs::remove_dir_all(dir);
}

/// Wall clock: the first undo snapshot after a repair of a large mesh finishes. Before the
/// fix it copied the whole mesh on the UI thread (`shared_mesh`); the repair thread now
/// makes that copy.
#[test]
#[ignore]
fn bench_first_snapshot_after_a_large_repair() {
    let mut app = big_project_app(708);
    app.geometry.begin_repair();
    while !app.geometry.poll_repair() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let t = Instant::now();
    app.with_undo_snapshot(|_| {});
    println!(
        "first snapshot after repairing {} triangles: {:.2} ms",
        app.geometry.imported_mesh.as_ref().unwrap().triangles.len(),
        t.elapsed().as_secs_f64() * 1e3
    );
}

/// Wall clock: the first click on a failed-check row of a reopened project whose mesh has
/// 200 000 cells. Before the fix the click read `constant/polyMesh` on the UI thread; now it
/// returns at once and the read is timed separately.
#[test]
#[ignore]
fn bench_first_highlight_click_on_a_large_mesh() {
    let dir = unique_dir("perf-highlight");
    for (path, text) in stub_backend::fixtures::block_row_polymesh_files(200_000) {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut app = test_app();
    app.mesh.case_dir = dir.clone();
    app.mesh.length_unit = Some(meshing::case_writer::LengthUnit::Metre);
    app.mesh.last_outcome = Some(MeshRunOutcome {
        checks: vec![QualityCheck {
            name: "Max skewness".to_string(),
            value: 5.2,
            value_text: "5.2".to_string(),
            limit: "max 4".to_string(),
            passed: false,
            failed_cells: (0..200_000).step_by(7).collect(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let t = Instant::now();
    app.mesh.toggle_highlighted_check(0);
    let click = t.elapsed().as_secs_f64() * 1e3;
    app.mesh.wait_for_topology();
    let read = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "first highlight click (200 000 cells): {click:.2} ms on the UI thread, highlight shown \
         {read:.2} ms after the click ({} cells)",
        app.mesh.highlight.as_ref().map_or(0, |h| h.cells.len())
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Wall clock: what an autosave tick does on the UI thread on a large project — capture the
/// state (`current_project_state`) and hand it to the background writer.
#[test]
#[ignore]
fn bench_autosave_tick_on_a_large_project() {
    let app = big_project_app(708);
    let samples: Vec<f64> = (0..10)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(app.current_project_state());
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    println!("autosave state capture: {:.2} ms", median_ms(samples));
}

/// Wall clock: one settled edit on a project whose change history already holds `entries`
/// lines — the history append (and its snapshot numbering) and the project save hand-over the
/// UI thread does for it (`detect_edit` → `append_pending_state_history`).
#[test]
#[ignore]
fn bench_history_append_on_a_long_history() {
    let dir = unique_dir("perf-history");
    let name = "Long History";
    let mut app = test_app();
    open_test_project(&mut app, &dir, name);
    app.with_undo_snapshot(|app| app.geometry.domain.downstream_chords = 21.0);
    app.writer.flush();
    let log = change_history::history_path(&dir, name);
    let line = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .to_string();
    let entries = 20_000;
    let mut text = String::with_capacity((line.len() + 1) * entries);
    for _ in 0..entries {
        text.push_str(&line);
        text.push('\n');
    }
    std::fs::write(&log, text).unwrap();
    let samples: Vec<f64> = (0..20)
        .map(|k| {
            let t = Instant::now();
            app.with_undo_snapshot(|app| app.geometry.domain.downstream_chords = 30.0 + k as f64);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    app.writer.flush();
    let lines = std::fs::read_to_string(&log).unwrap().lines().count();
    println!(
        "history of {entries} entries ({} kB): one edit's history append and save hand-over on \
         the UI thread {:.2} ms (median of 20; {lines} lines after)",
        std::fs::metadata(&log).unwrap().len() / 1024,
        median_ms(samples)
    );
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

/// Wall clock: undo and redo of an edit on a project with a 1 M triangle surface — the restore
/// puts the snapshot's surface back on screen (`GeometryWorkspace::set_shared_mesh`).
#[test]
#[ignore]
fn bench_undo_redo_on_a_large_surface() {
    let mut app = big_project_app(708);
    app.with_undo_snapshot(|app| app.geometry.domain.downstream_chords = 30.0);
    let mut undo = Vec::new();
    let mut redo = Vec::new();
    for _ in 0..10 {
        let t = Instant::now();
        app.do_undo();
        undo.push(t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(app.geometry.domain.downstream_chords, 20.0);
        let t = Instant::now();
        app.do_redo();
        redo.push(t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(app.geometry.domain.downstream_chords, 30.0);
    }
    println!(
        "triangles {}: undo {:.2} ms, redo {:.2} ms (medians of 10)",
        app.geometry.imported_mesh.as_ref().unwrap().triangles.len(),
        median_ms(undo),
        median_ms(redo)
    );
}
