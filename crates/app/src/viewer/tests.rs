//! Viewer tests: picking in every mode on a unit cube and a sphere (UIX-36 counts), box and
//! lasso selection, synthetic egui input, and off-screen GPU renders (the #121 regression:
//! a lit sphere must show a real luminance gradient, depth must resolve overlap, and models at
//! millimetre scale must not be clipped). The GPU tests need an adapter; a software one
//! (Mesa lavapipe: `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`) is enough. With no
//! adapter at all they print why and return.

use super::scene::tests::{cube, sphere};
use super::*;

fn rect() -> Rect {
    Rect::from_min_size(Pos2::new(20.0, 40.0), Vec2::new(640.0, 480.0))
}

/// A viewer showing `input`, as if drawn once in `rect()`.
fn viewer_with(input: MeshInput, view: StandardView, projection: Projection) -> Viewer {
    let mut v = Viewer::new();
    v.two_d_offered = true;
    v.set_mesh(input, true);
    v.last_rect = Some(rect());
    v.camera.projection = projection;
    let pose = v.camera.standard_pose(view, v.aspect());
    v.camera.set_pose(pose);
    v.needs_fit = false;
    v
}

type Check = Box<dyn Fn(&Viewer) -> bool>;

fn cube_with_cells() -> MeshInput {
    let mut c = cube();
    // Two "cells": the -x half's faces and the rest.
    c.triangle_cell = (0..12).map(|t| if t / 2 == 4 { 7 } else { 3 }).collect();
    c
}

/// UIX-36.1 (face, patch, cell, point, edge): 20 scripted clicks per mode on the unit cube from
/// the four views that see its faces, each landing on a known entity.
#[test]
fn twenty_clicks_per_pick_mode_select_the_right_entity_on_a_unit_cube() {
    let views = [
        StandardView::Iso,
        StandardView::PosZ,
        StandardView::PosX,
        StandardView::NegY,
    ];
    for mode in [
        PickMode::Face,
        PickMode::Patch,
        PickMode::Cell,
        PickMode::Point,
        PickMode::Edge,
    ] {
        let mut clicks = 0;
        let mut wrong = 0;
        'outer: for (k, view) in views.iter().cycle().enumerate() {
            let mut v = viewer_with(cube_with_cells(), *view, Projection::Perspective);
            v.settings.pick_mode = mode;
            let mesh = v.mesh.clone().unwrap();
            let input = cube_with_cells();
            let eye = v.camera.eye();
            // Visible (front-facing) source triangles from this view.
            let visible: Vec<u32> = (0..12u32)
                .filter(|&t| {
                    let b = mesh.bvh_triangle(t).unwrap();
                    let n = mesh.face_normal(b);
                    n.dot(eye - mesh.centroid(b)) > 1e-3
                })
                .collect();
            for (j, &t) in visible.iter().enumerate() {
                if (j + k) % 2 == 1 {
                    continue;
                }
                let tri = input.triangles[t as usize];
                let p = |i: u32| Vec3::from(input.positions[i as usize]);
                let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
                let r = rect();
                let s = |w: Vec3| v.camera.world_to_screen(w, r).unwrap();
                let (target, expect_ok): (Pos2, Check) = match mode {
                    PickMode::Point => {
                        // Slightly inside the triangle, next to corner a.
                        let at = s(a * 0.9 + (b + c) * 0.05);
                        (
                            at,
                            Box::new(move |v: &Viewer| {
                                v.selected_point.map(|x| x.0) == Some(tri[0])
                            }),
                        )
                    }
                    PickMode::Edge => {
                        // Just inside the midpoint of edge a-b (never the shared diagonal).
                        let at = s((a + b) * 0.5 * 0.96 + c * 0.04);
                        let (ea, eb) = (a, b);
                        (
                            at,
                            Box::new(move |v: &Viewer| {
                                v.selected_edge.is_some_and(|[x, y]| {
                                    (x == ea && y == eb) || (x == eb && y == ea)
                                })
                            }),
                        )
                    }
                    _ => {
                        let at = s((a + b + c) / 3.0);
                        let expected: Vec<u32> = match mode {
                            PickMode::Face => vec![t],
                            PickMode::Patch => {
                                let p = input.triangle_patch[t as usize];
                                (0..12)
                                    .filter(|&u| input.triangle_patch[u as usize] == p)
                                    .collect()
                            }
                            _ => {
                                let c = input.triangle_cell[t as usize];
                                (0..12)
                                    .filter(|&u| input.triangle_cell[u as usize] == c)
                                    .collect()
                            }
                        };
                        (at, Box::new(move |v: &Viewer| v.selection() == expected))
                    }
                };
                v.click(target, rect(), false, 0.0, 0.0);
                clicks += 1;
                if !expect_ok(&v) {
                    wrong += 1;
                }
                if clicks == 20 {
                    break 'outer;
                }
            }
        }
        assert_eq!(clicks, 20, "{mode:?}");
        assert_eq!(wrong, 0, "{mode:?}: wrong picks out of 20");
    }
}

/// UIX-36.2: a box over the left half of the cube's top view selects exactly the faces whose
/// centroids lie there (through-selection, all depths).
#[test]
fn box_select_returns_the_reference_count() {
    let mut v = viewer_with(cube(), StandardView::PosZ, Projection::Orthographic);
    let r = rect();
    let a = v
        .camera
        .world_to_screen(Vec3::new(-0.1, -0.1, 1.0), r)
        .unwrap();
    let b = v
        .camera
        .world_to_screen(Vec3::new(0.5, 1.1, 1.0), r)
        .unwrap();
    let region = Rect::from_two_pos(a, b);
    v.select_in_screen_region(r, RegionOp::Replace, |p| region.contains(p));
    let input = cube();
    let expected: Vec<u32> = (0..12u32)
        .filter(|&t| {
            let tri = input.triangles[t as usize];
            let cx: f32 = tri
                .iter()
                .map(|&i| input.positions[i as usize][0])
                .sum::<f32>()
                / 3.0;
            cx < 0.5
        })
        .collect();
    assert_eq!(v.selection(), expected);
    // Lasso around the same region gives the same set.
    let poly = vec![
        region.left_top(),
        region.right_top(),
        region.right_bottom(),
        region.left_bottom(),
    ];
    v.select_in_screen_region(r, RegionOp::Replace, |p| overlay::lasso_contains(p, &poly));
    assert_eq!(v.selection(), expected);
}

/// Picks on a sphere land on its surface, on the near side, and the picked triangle contains
/// the hit point.
#[test]
fn sphere_picks_hit_the_near_surface() {
    let v = viewer_with(
        sphere(1.0, 32, 64),
        StandardView::Iso,
        Projection::Perspective,
    );
    let r = rect();
    let mut hits = 0;
    for i in 0..20 {
        let a = i as f32 * 0.31;
        let pos = r.center() + Vec2::new(a.cos(), a.sin()) * (12.0 + 4.5 * i as f32);
        let info = v.pick(pos, r).expect("inside the silhouette");
        let p = Vec3::from(info.position);
        assert!((p.length() - 1.0).abs() < 0.01, "on the sphere: {p:?}");
        assert!(p.dot(v.camera.eye() - p) > 0.0, "near side");
        let back = v.camera.world_to_screen(p, r).unwrap();
        assert!((back - pos).length() < 0.05);
        hits += 1;
    }
    assert_eq!(hits, 20);
    // Outside the silhouette: nothing.
    assert!(v.pick(r.left_top() + Vec2::splat(2.0), r).is_none());
}

/// Hidden patches and clipped regions cannot be picked.
#[test]
fn hidden_and_clipped_geometry_is_not_picked() {
    let mut v = viewer_with(cube(), StandardView::PosZ, Projection::Orthographic);
    let r = rect();
    let centre = v
        .camera
        .world_to_screen(Vec3::new(0.5, 0.5, 1.0), r)
        .unwrap();
    let top = v.pick(centre, r).unwrap();
    assert_eq!(top.patch, Some(1), "+z face first");
    v.hidden_patches.push(1);
    let below = v.pick(centre, r).unwrap();
    assert_eq!(below.patch, Some(0), "through the hidden +z face to -z");
    v.hidden_patches.clear();
    v.clip.plane = true;
    v.clip.axis = ClipAxis::Z;
    v.clip.offset = 0.5;
    assert_eq!(
        v.pick(centre, r).unwrap().patch,
        Some(0),
        "upper half clipped away"
    );
}

/// Synthetic egui input: a drag orbits, a click picks a face and reports it, and the canvas
/// takes keyboard focus; F fits and X switches to the +X view (animated, then exact).
#[test]
fn egui_input_drives_orbit_pick_and_keyboard_views() {
    let ctx = egui::Context::default();
    let mut v = Viewer::new();
    v.set_mesh(cube(), true);
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
    let mut time = 0.0;
    let frame = |v: &mut Viewer, events: Vec<egui::Event>, time: &mut f64| {
        *time += 0.05;
        ctx.begin_frame(egui::RawInput {
            screen_rect: Some(screen),
            events,
            time: Some(*time),
            ..Default::default()
        });
        let mut out = None;
        egui::CentralPanel::default().show(&ctx, |ui| {
            out = Some(v.show(ui, None, Vec2::new(800.0, 600.0), &mut |_, _| {}));
        });
        let _ = ctx.end_frame();
        out.unwrap()
    };
    let out = frame(&mut v, vec![], &mut time);
    let canvas = out.response.rect;
    let before = v.camera.rotation;
    let c = canvas.center();
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut v,
        vec![egui::Event::PointerMoved(c + Vec2::new(150.0, 0.0))],
        &mut time,
    );
    frame(
        &mut v,
        vec![press(c + Vec2::new(150.0, 0.0), true)],
        &mut time,
    );
    frame(
        &mut v,
        vec![egui::Event::PointerMoved(c + Vec2::new(200.0, 30.0))],
        &mut time,
    );
    frame(
        &mut v,
        vec![egui::Event::PointerMoved(c + Vec2::new(260.0, 60.0))],
        &mut time,
    );
    frame(
        &mut v,
        vec![press(c + Vec2::new(260.0, 60.0), false)],
        &mut time,
    );
    assert_ne!(v.camera.rotation, before, "drag orbits");

    // Click the cube's centre: one face selected, events reported.
    frame(&mut v, vec![egui::Event::PointerMoved(c)], &mut time);
    frame(&mut v, vec![press(c, true)], &mut time);
    let out = frame(&mut v, vec![press(c, false)], &mut time);
    assert_eq!(v.selection().len(), 1);
    assert!(out
        .events
        .iter()
        .any(|e| matches!(e, ViewerEvent::Picked(_))));
    assert!(out.response.has_focus() || ctx.memory(|m| m.focused()).is_some());

    // Keyboard: X goes to the +X view.
    let key = |k| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut v, vec![key(Key::X)], &mut time);
    for _ in 0..10 {
        frame(&mut v, vec![], &mut time);
    }
    assert!((-v.camera.forward() - Vec3::X).length() < 1e-4);
    // Esc clears the selection.
    frame(&mut v, vec![key(Key::Escape)], &mut time);
    assert!(v.selection().is_empty());
}

/// Thin (one-cell-thick) meshes open in the 2D view: orthographic, looking along the thin
/// axis, with cell edges.
#[test]
fn one_cell_thick_mesh_opens_in_2d() {
    let mut input = cube();
    for p in &mut input.positions {
        p[2] *= 0.001;
    }
    let mut v = Viewer::new();
    v.set_mesh(input, true);
    assert_eq!(v.mode_2d, Some(2));
    v.last_rect = Some(rect());
    v.apply_2d_view();
    assert_eq!(v.camera.projection, Projection::Orthographic);
    assert!((v.camera.forward() + Vec3::Z).length() < 1e-5);
    assert_eq!(v.settings.display, DisplayMode::SurfaceEdges);
}

/// A large mesh is prepared off the UI thread; the viewer reports it and installs it later.
#[test]
fn large_meshes_prepare_in_the_background() {
    let mut v = Viewer::new();
    let big = sphere(1.0, 300, 300);
    assert!(big.triangles.len() > INLINE_PREPARE_TRIANGLES);
    v.set_mesh(big, true);
    assert!(v.is_preparing());
    let ctx = egui::Context::default();
    let deadline = Instant::now() + std::time::Duration::from_secs(60);
    while v.is_preparing() && Instant::now() < deadline {
        v.poll_pending(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(v.has_mesh());
}

// ---- GPU ---------------------------------------------------------------------------------

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(v) = future.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

pub(crate) fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    let rs = render_state()?;
    let (device, queue) = (rs.device.clone(), rs.queue.clone());
    drop(rs);
    Some((
        std::sync::Arc::into_inner(device)?,
        std::sync::Arc::into_inner(queue)?,
    ))
}

/// An `egui_wgpu::RenderState` on the first adapter (lavapipe on CI), rendering to
/// `Rgba8Unorm` like the off-screen captures expect; `None` (with a SKIPPED note) without one.
pub(crate) fn render_state() -> Option<egui_wgpu::RenderState> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
    }));
    let Some(adapter) = adapter else {
        eprintln!("SKIPPED: no GPU adapter (install mesa-vulkan-drivers for lavapipe)");
        return None;
    };
    let limits = adapter.limits();
    let (device, queue) = block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("viewer_test"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
        },
        None,
    ))
    .ok()?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let renderer = egui_wgpu::Renderer::new(&device, format, None, 1);
    Some(egui_wgpu::RenderState {
        adapter: std::sync::Arc::new(adapter),
        available_adapters: std::sync::Arc::from(Vec::new()),
        device: std::sync::Arc::new(device),
        queue: std::sync::Arc::new(queue),
        target_format: format,
        renderer: std::sync::Arc::new(egui::mutex::RwLock::new(renderer)),
    })
}

const W: u32 = 256;
const H: u32 = 192;

struct Image {
    px: Vec<u8>,
}

impl Image {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * W + x) * 4) as usize;
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }
    fn luma(p: [u8; 4]) -> f32 {
        0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
    }
}

fn render(v: &mut Viewer, device: &wgpu::Device, queue: &wgpu::Queue, transparent: bool) -> Image {
    let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(W as f32, H as f32));
    v.last_rect = Some(r);
    let draw = v.build_draw(r, 1.0, transparent).expect("mesh");
    let mut renderer = render::ViewerRenderer::new(device);
    let img = Image {
        px: renderer.render_offscreen(device, queue, [W, H], &draw),
    };
    // STOKESFOAM_VIEWER_DUMP=<dir> keeps every test render as a PNG to look at.
    if let Ok(dir) = std::env::var("STOKESFOAM_VIEWER_DUMP") {
        let n = DUMPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut px = img.px.clone();
        export::unpremultiply(&mut px);
        let _ = export::write_png(
            &std::path::Path::new(&dir).join(format!("render-{n:02}.png")),
            &px,
            W,
            H,
        );
    }
    img
}

static DUMPED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn gpu_viewer(input: MeshInput, view: StandardView) -> Viewer {
    let mut v = Viewer::new();
    v.two_d_offered = true;
    v.set_mesh(input, true);
    v.last_rect = Some(Rect::from_min_size(
        Pos2::ZERO,
        Vec2::new(W as f32, H as f32),
    ));
    let pose = v.camera.standard_pose(view, W as f32 / H as f32);
    v.camera.set_pose(pose);
    v.needs_fit = false;
    v.settings.show_view_cube = false;
    v
}

/// Pixels that differ from the background (transparent render: alpha > 0).
fn covered(img: &Image) -> Vec<(u32, u32, f32)> {
    let mut out = Vec::new();
    for y in 0..H {
        for x in 0..W {
            let p = img.at(x, y);
            if p[3] == 255 {
                out.push((x, y, Image::luma(p)));
            }
        }
    }
    out
}

/// Issue #121 regression: a lit sphere is shaded, not a flat silhouette — its luminance
/// varies widely across the disc, brighter towards the key light (upper left) than away from
/// it, and the same whichever way its triangles are wound.
#[test]
fn lit_sphere_has_a_luminance_gradient_issue_121() {
    let Some((device, queue)) = gpu() else { return };
    for inward in [false, true] {
        let mut input = sphere(1.0, 48, 96);
        if inward {
            for t in &mut input.triangles {
                t.swap(1, 2);
            }
        }
        let mut v = gpu_viewer(input, StandardView::Iso);
        v.settings.feature_edges = false;
        let img = render(&mut v, &device, &queue, true);
        let px = covered(&img);
        let fraction = px.len() as f32 / (W * H) as f32;
        assert!(
            fraction > 0.1 && fraction < 0.9,
            "sphere covers the view: {fraction}"
        );
        let mean = px.iter().map(|p| p.2).sum::<f32>() / px.len() as f32;
        let sd = (px.iter().map(|p| (p.2 - mean).powi(2)).sum::<f32>() / px.len() as f32).sqrt();
        let lo = px.iter().map(|p| p.2).fold(f32::MAX, f32::min);
        let hi = px.iter().map(|p| p.2).fold(f32::MIN, f32::max);
        assert!(sd > 12.0, "luminance varies across the sphere (sd {sd})");
        assert!(hi - lo > 70.0, "highlight to shadow range {lo}..{hi}");
        let (cx, cy) = (W as f32 / 2.0, H as f32 / 2.0);
        let quadrant = |sx: f32, sy: f32| {
            let q: Vec<f32> = px
                .iter()
                .filter(|p| (p.0 as f32 - cx) * sx > 10.0 && (p.1 as f32 - cy) * sy > 10.0)
                .map(|p| p.2)
                .collect();
            q.iter().sum::<f32>() / q.len().max(1) as f32
        };
        let upper_left = quadrant(-1.0, -1.0);
        let lower_right = quadrant(1.0, 1.0);
        assert!(
            upper_left > lower_right + 15.0,
            "lit from the upper left: {upper_left} vs {lower_right} (inward {inward})"
        );
    }
}

/// Depth: a small red sphere in front of a large blue plate shows red in the middle,
/// whichever is submitted first.
#[test]
fn depth_buffer_resolves_overlap() {
    let Some((device, queue)) = gpu() else { return };
    let mut input = sphere(0.3, 16, 32);
    let n_sphere = input.triangles.len();
    let base = input.positions.len() as u32;
    // Plate at z = -1 (behind the sphere when seen from +Z).
    input.positions.extend([
        [-2.0, -2.0, -1.0],
        [2.0, -2.0, -1.0],
        [2.0, 2.0, -1.0],
        [-2.0, 2.0, -1.0],
    ]);
    input
        .triangles
        .extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
    let mut colors = vec![[0xE0, 0x30, 0x30]; n_sphere];
    colors.extend([[0x30, 0x50, 0xE0]; 2]);
    for reverse in [false, true] {
        let mut inp = input.clone();
        let mut cols = colors.clone();
        if reverse {
            inp.triangles.reverse();
            cols.reverse();
        }
        let mut v = gpu_viewer(inp, StandardView::PosZ);
        v.set_triangle_colors(cols);
        v.settings.feature_edges = false;
        let img = render(&mut v, &device, &queue, false);
        let c = img.at(W / 2, H / 2);
        assert!(c[0] > c[2] + 40, "sphere in front at the centre: {c:?}");
        let edge = img.at(W / 2 + 70, H / 2);
        assert!(edge[2] > edge[0], "plate beside it: {edge:?}");
    }
}

/// Near/far fit the bounds: a 1 mm part and a 10 km domain both render fully.
#[test]
fn millimetre_and_kilometre_models_are_not_clipped() {
    let Some((device, queue)) = gpu() else { return };
    let mut reference = None;
    for radius in [0.001_f32, 10_000.0] {
        let mut input = sphere(radius, 24, 48);
        for p in &mut input.positions {
            p[0] += radius * 3.0;
        }
        let mut v = gpu_viewer(input, StandardView::Iso);
        let img = render(&mut v, &device, &queue, true);
        let n = covered(&img).len();
        match reference {
            None => reference = Some(n),
            Some(r) => assert!((n as i64 - r as i64).abs() < (r as i64) / 50, "{n} vs {r}"),
        }
        assert!(n as f32 > 0.1 * (W * H) as f32);
    }
}

/// Transparency: at half opacity the background shows through the middle of the sphere.
#[test]
fn transparency_shows_what_is_behind() {
    let Some((device, queue)) = gpu() else { return };
    let mut v = gpu_viewer(sphere(1.0, 24, 48), StandardView::PosZ);
    let opaque = render(&mut v, &device, &queue, true);
    v.settings.opacity = 0.4;
    let glass = render(&mut v, &device, &queue, true);
    let (o, g) = (opaque.at(W / 2, H / 2), glass.at(W / 2, H / 2));
    assert_eq!(o[3], 255);
    assert!(g[3] < 230 && g[3] > 60, "partly transparent: {g:?}");
}

/// Edges overlay: "surface with edges" draws dark mesh edges across the cube's faces.
#[test]
fn surface_with_edges_draws_edges() {
    let Some((device, queue)) = gpu() else { return };
    let mut v = gpu_viewer(cube(), StandardView::Iso);
    v.settings.feature_edges = false;
    let plain = render(&mut v, &device, &queue, true);
    v.settings.display = DisplayMode::SurfaceEdges;
    let edged = render(&mut v, &device, &queue, true);
    let dark = |img: &Image| covered(img).iter().filter(|p| p.2 < 90.0).count();
    assert!(
        dark(&edged) > dark(&plain) + 50,
        "{} vs {}",
        dark(&edged),
        dark(&plain)
    );
}

/// A highlighted overlay (failed cells, MSH-33) draws in the highlight colour with a glow.
#[test]
fn highlight_overlay_is_red_and_glows() {
    let Some((device, queue)) = gpu() else { return };
    let mut v = gpu_viewer(cube(), StandardView::Iso);
    let mut overlay = sphere(0.2, 12, 24);
    for p in &mut overlay.positions {
        p[0] += 0.5;
        p[1] += 0.5;
        p[2] += 0.5;
    }
    v.set_highlight(Some(overlay));
    let img = render(&mut v, &device, &queue, true);
    let red = covered(&img)
        .iter()
        .filter(|p| {
            let c = img.at(p.0, p.1);
            c[0] as i32 > c[1] as i32 + 60 && c[0] as i32 > c[2] as i32 + 60
        })
        .count();
    assert!(
        red > 300,
        "x-rayed highlighted cells visible inside the cube: {red}"
    );
}

/// Two viewers drawn in the same frame each keep their own camera (each has its own uniform
/// buffer and targets).
#[test]
fn two_viewers_in_one_frame_keep_their_own_cameras() {
    let Some((device, queue)) = gpu() else { return };
    let mut input = cube();
    // Stretch along x so +X and +Z views differ in coverage.
    for p in &mut input.positions {
        p[0] *= 4.0;
    }
    let mut a = gpu_viewer(input.clone(), StandardView::PosX);
    let mut b = gpu_viewer(input, StandardView::PosZ);
    let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(W as f32, H as f32));
    let da = a.build_draw(r, 1.0, true).unwrap();
    let db = b.build_draw(r, 1.0, true).unwrap();
    let mut renderer = render::ViewerRenderer::new(&device);
    let mut encoder = device.create_command_encoder(&Default::default());
    let format = wgpu::TextureFormat::Rgba8Unorm;
    renderer.prepare(
        &device,
        &queue,
        &mut encoder,
        a.id,
        &a.token,
        [W, H],
        format,
        &da,
    );
    renderer.prepare(
        &device,
        &queue,
        &mut encoder,
        b.id,
        &b.token,
        [W, H],
        format,
        &db,
    );
    let mut images = Vec::new();
    let mut encoder = Some(encoder);
    for id in [a.id, b.id] {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut enc = encoder
            .take()
            .unwrap_or_else(|| device.create_command_encoder(&Default::default()));
        {
            let view = tex.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            renderer.paint(&mut pass, id, format);
        }
        images.push(Image {
            px: render::read_texture(&device, &queue, enc, &tex, [W, H]),
        });
    }
    let ca = covered(&images[0]).len();
    let cb = covered(&images[1]).len();
    assert!(ca > 0 && cb > 0);
    assert!(
        (ca as f32 - cb as f32).abs() > 0.1 * ca.max(cb) as f32,
        "{ca} vs {cb}: different views"
    );
}

/// The PNG writer round-trips size and pixels.
#[test]
fn png_export_writes_the_pixels() {
    let dir = std::env::temp_dir().join(format!("stokesfoam_viewer_png_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.png");
    let mut px = vec![0u8; 4 * 3 * 2];
    px[0] = 255;
    px[3] = 255;
    export::write_png(&path, &px, 3, 2).unwrap();
    let decoder = png::Decoder::new(std::fs::File::open(&path).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (3, 2));
    assert_eq!(&buf[..4], &[255, 0, 0, 255]);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Benchmark ---------------------------------------------------------------------------

/// Renders `draw` `frames` times into one persistent 1920x1080 target and returns the mean
/// milliseconds per frame (GPU work waited for, so this is end-to-end frame time).
fn time_frames(
    renderer: &mut render::ViewerRenderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    draw: &render::SceneDraw,
    size: [u32; 2],
    frames: u32,
) -> f64 {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let token = std::sync::Arc::new(());
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench_target"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let frame = |renderer: &mut render::ViewerRenderer| {
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.prepare(device, queue, &mut encoder, 7, &token, size, format, draw);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bench_composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            renderer.paint(&mut pass, 7, format);
        }
        queue.submit(Some(encoder.finish()));
        device.poll(wgpu::Maintain::Wait);
    };
    frame(renderer); // first frame: upload and target creation
    let t = Instant::now();
    for _ in 0..frames {
        frame(renderer);
    }
    t.elapsed().as_secs_f64() * 1000.0 / frames as f64
}

/// Performance benchmark (implementation-plan §2.1: 5M triangles at >= 30 FPS at 1920x1080).
/// Run with `cargo test -p app --release --lib viewer::tests::bench -- --ignored --nocapture`.
/// On a machine without a GPU this measures lavapipe (CPU rasteriser); on a real GPU set
/// `WGPU_BACKEND=dx12` or `vulkan` and run the same command.
#[test]
#[ignore = "benchmark; run explicitly"]
fn bench_build_upload_and_frame_time() {
    for (rings, segments) in [(500u32, 1000u32), (1250, 2000)] {
        let input = sphere(1.0, rings, segments);
        let tris = input.triangles.len();
        // Before: the old viewport rebuilt a non-indexed vertex array every frame.
        let old_mesh = geometry::mesh::TriangleMesh {
            vertices: input.positions.clone(),
            triangles: input.triangles.clone(),
        };
        let t = Instant::now();
        let old = crate::viewport::build_vertex_data_with_overlay(&old_mesh, None);
        let old_ms = t.elapsed().as_secs_f64() * 1000.0;
        let old_bytes = std::mem::size_of_val(old.as_slice());
        drop(old);

        let prepared = PreparedMesh::build(input, 30.0);
        let b = &prepared.timings;
        eprintln!(
            "{tris} tris: before per-frame vertex build {old_ms:.0} ms ({:.0} MB per frame); \
             after one-off build {:.0} ms (bvh {:.0}, normals {:.0}, edges {:.0}, lod {:.0})",
            old_bytes as f64 / 1e6,
            b.total_ms,
            b.bvh_ms,
            b.normals_ms,
            b.edges_ms,
            b.lod_ms
        );
        let Some((device, queue)) = gpu() else {
            continue;
        };
        let mut v = Viewer::new();
        v.install(prepared);
        let size = [1920u32, 1080];
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(size[0] as f32, size[1] as f32));
        v.last_rect = Some(r);
        v.settings.show_view_cube = false;
        let draw = v.build_draw(r, 1.0, false).expect("mesh");
        let mut renderer = render::ViewerRenderer::new(&device);
        let t = Instant::now();
        let still = time_frames(&mut renderer, &device, &queue, &draw, size, 5);
        let total = t.elapsed().as_secs_f64() * 1000.0;
        v.gesture = Gesture::Orbit;
        let draw = v.build_draw(r, 1.0, false).expect("mesh");
        let moving = time_frames(&mut renderer, &device, &queue, &draw, size, 5);
        eprintln!(
            "{tris} tris @1920x1080: first frame incl. upload ~{:.0} ms; still {still:.1} ms \
             ({:.1} fps); orbiting (LOD) {moving:.1} ms ({:.1} fps)",
            total - still * 5.0,
            1000.0 / still,
            1000.0 / moving
        );
    }
}

// ---- Gallery -----------------------------------------------------------------------------

/// A structured hex block `[0,2]x[0,1]x[0,1]` as a volume mesh plus its boundary surface, with
/// a smooth per-cell field, for slice and field-colouring screenshots.
fn hex_block(n: [usize; 3]) -> (MeshInput, VolumeMesh, Vec<f32>, Vec<f32>) {
    let size = [2.0f64, 1.0, 1.0];
    let pid = |i: usize, j: usize, k: usize| i + (n[0] + 1) * (j + (n[1] + 1) * k);
    let cid = |i: usize, j: usize, k: usize| i + n[0] * (j + n[1] * k);
    let mut points = Vec::new();
    for k in 0..=n[2] {
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                points.push([
                    size[0] * i as f64 / n[0] as f64,
                    size[1] * j as f64 / n[1] as f64,
                    size[2] * k as f64 / n[2] as f64,
                ]);
            }
        }
    }
    let cells = n[0] * n[1] * n[2];
    let field: Vec<f32> = (0..cells)
        .map(|c| {
            let (i, j, k) = (c % n[0], (c / n[0]) % n[1], c / (n[0] * n[1]));
            let x = (i as f32 + 0.5) / n[0] as f32 * 2.0;
            let y = (j as f32 + 0.5) / n[1] as f32;
            let z = (k as f32 + 0.5) / n[2] as f32;
            101_325.0 + 900.0 * ((2.2 * x).sin() * (3.0 * y).cos() + 0.6 * z)
        })
        .collect();
    let (mut internal, mut boundary) = (Vec::new(), Vec::new());
    for k in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                let c = cid(i, j, k);
                // The three faces at the cell's low sides, shared with the previous cell.
                let lo = [
                    (
                        vec![
                            pid(i, j, k),
                            pid(i, j + 1, k),
                            pid(i, j + 1, k + 1),
                            pid(i, j, k + 1),
                        ],
                        i > 0,
                        0,
                    ),
                    (
                        vec![
                            pid(i, j, k),
                            pid(i, j, k + 1),
                            pid(i + 1, j, k + 1),
                            pid(i + 1, j, k),
                        ],
                        j > 0,
                        1,
                    ),
                    (
                        vec![
                            pid(i, j, k),
                            pid(i + 1, j, k),
                            pid(i + 1, j + 1, k),
                            pid(i, j + 1, k),
                        ],
                        k > 0,
                        2,
                    ),
                ];
                for (face, shared, axis) in lo {
                    if shared {
                        let other = match axis {
                            0 => cid(i - 1, j, k),
                            1 => cid(i, j - 1, k),
                            _ => cid(i, j, k - 1),
                        };
                        internal.push((face, other, c));
                    } else {
                        boundary.push((face, c));
                    }
                }
                // High sides on the domain boundary.
                if i + 1 == n[0] {
                    boundary.push((
                        vec![
                            pid(i + 1, j, k),
                            pid(i + 1, j, k + 1),
                            pid(i + 1, j + 1, k + 1),
                            pid(i + 1, j + 1, k),
                        ],
                        c,
                    ));
                }
                if j + 1 == n[1] {
                    boundary.push((
                        vec![
                            pid(i, j + 1, k),
                            pid(i + 1, j + 1, k),
                            pid(i + 1, j + 1, k + 1),
                            pid(i, j + 1, k + 1),
                        ],
                        c,
                    ));
                }
                if k + 1 == n[2] {
                    boundary.push((
                        vec![
                            pid(i, j, k + 1),
                            pid(i, j + 1, k + 1),
                            pid(i + 1, j + 1, k + 1),
                            pid(i + 1, j, k + 1),
                        ],
                        c,
                    ));
                }
            }
        }
    }
    let mut vol = VolumeMesh {
        points: points.clone(),
        ..Default::default()
    };
    for (f, o, nb) in internal {
        vol.faces.push(f);
        vol.owner.push(o);
        vol.neighbour.push(nb);
    }
    let mut surface = MeshInput {
        positions: points.iter().map(|p| p.map(|v| v as f32)).collect(),
        ..Default::default()
    };
    let mut tri_values = Vec::new();
    for (f, o) in boundary {
        let face = vol.faces.len() as u32;
        surface
            .triangles
            .push([f[0] as u32, f[1] as u32, f[2] as u32]);
        surface
            .triangles
            .push([f[0] as u32, f[2] as u32, f[3] as u32]);
        surface.triangle_cell.extend([o as u32; 2]);
        surface.triangle_face.extend([face; 2]);
        tri_values.extend([field[o]; 2]);
        vol.faces.push(f);
        vol.owner.push(o);
    }
    (surface, vol, tri_values, field)
}

/// Viewer widget gallery: a field-coloured block with a slice and its 2D side view, legend
/// in the monospace font, in the dark and light themes. Writes PNGs to `STOKESFOAM_GALLERY`
/// (default `docs/verification/viewer`). Run with
/// `cargo test -p app --lib viewer::tests::widget_gallery -- --ignored --nocapture`.
#[test]
#[ignore = "writes screenshots; run explicitly"]
fn widget_gallery() {
    let Some(rs) = render_state() else {
        return;
    };
    let out_dir = std::env::var("STOKESFOAM_GALLERY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/verification/viewer")
        });
    std::fs::create_dir_all(&out_dir).unwrap();
    let (surface, vol, tri_values, cell_values) = hex_block([40, 20, 20]);
    let shots = [
        (
            "viewer-field-slice-dark",
            true,
            DisplayMode::Surface,
            ColorMap::BrandSequential,
        ),
        (
            "viewer-field-edges-light",
            false,
            DisplayMode::SurfaceEdges,
            ColorMap::Viridis,
        ),
    ];
    for (name, dark, display, colormap) in shots {
        let mut v = Viewer::new();
        v.set_units("m", 1.0);
        v.set_mesh(surface.clone(), true);
        v.set_volume_mesh(Some(vol.clone()));
        v.set_fields(
            vec![Field {
                name: "p".into(),
                unit: "Pa".into(),
                values: tri_values.clone(),
                cell_values: cell_values.clone(),
            }],
            true,
        );
        v.settings.display = display;
        v.settings.colormap = colormap;
        if dark {
            v.slice.on = true;
            v.slice.axis = ClipAxis::Y;
            v.slice.offset = 0.5;
        }
        let ctx = egui::Context::default();
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let size = Vec2::new(1280.0, 800.0);
        let mut textures = egui::TexturesDelta::default();
        let mut output = None;
        for _ in 0..30 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading("Results");
                    let avail = ui.available_size();
                    v.show(ui, Some(&rs), avail, &mut |_, _| {});
                });
            });
            textures.append(std::mem::take(&mut out.textures_delta));
            output = Some(out);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut output = output.unwrap();
        output.textures_delta = textures;
        let (px, w, h) = export::render_full_output(&ctx, &rs, output);
        let path = out_dir.join(format!("{name}.png"));
        export::write_png(&path, &px, w, h).unwrap();
        eprintln!("wrote {}", path.display());
    }
}

/// Where a drag selects a box (Geometry turns "Drag selects a box" on): a plain drag replaces
/// the selection, Ctrl+drag adds to it, Shift+drag removes from it, and a right drag rotates the
/// view without touching the selection. Before, Shift- and Ctrl-drag panned and zoomed instead.
#[test]
fn box_select_modifiers_add_and_remove_and_right_drag_rotates() {
    let ctx = egui::Context::default();
    let mut v = Viewer::new();
    v.set_mesh(cube(), true);
    v.settings.drag_selects = true;
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
    let mut time = 0.0;
    let mut frame = |v: &mut Viewer, events: Vec<egui::Event>, modifiers: egui::Modifiers| {
        time += 0.05;
        ctx.begin_frame(egui::RawInput {
            screen_rect: Some(screen),
            events,
            modifiers,
            time: Some(time),
            ..Default::default()
        });
        let mut out = None;
        egui::CentralPanel::default().show(&ctx, |ui| {
            out = Some(v.show(ui, None, Vec2::new(800.0, 600.0), &mut |_, _| {}));
        });
        let _ = ctx.end_frame();
        out.unwrap()
    };
    let canvas = frame(&mut v, vec![], egui::Modifiers::NONE).response.rect;
    v.camera.projection = Projection::Orthographic;
    let pose = v.camera.standard_pose(StandardView::PosZ, v.aspect());
    v.camera.set_pose(pose);
    frame(&mut v, vec![], egui::Modifiers::NONE);
    let at = |v: &Viewer, x: f32, y: f32| v.camera.world_to_screen(Vec3::new(x, y, 1.0), canvas);
    let drag =
        |v: &mut Viewer,
         frame: &mut dyn FnMut(&mut Viewer, Vec<egui::Event>, egui::Modifiers) -> ViewerOutput,
         button: PointerButton,
         from: Pos2,
         to: Pos2,
         modifiers: egui::Modifiers| {
            let press = |pos, pressed| egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            };
            frame(v, vec![egui::Event::PointerMoved(from)], modifiers);
            frame(v, vec![press(from, true)], modifiers);
            frame(
                v,
                vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
                modifiers,
            );
            frame(v, vec![egui::Event::PointerMoved(to)], modifiers);
            frame(v, vec![press(to, false)], modifiers);
        };
    // The faces whose centroids are left (x < 0.5) or right of the middle, seen from +Z.
    let input = cube();
    let centroid_x = |t: u32| {
        input.triangles[t as usize]
            .iter()
            .map(|&i| input.positions[i as usize][0])
            .sum::<f32>()
            / 3.0
    };
    let left: Vec<u32> = (0..12u32).filter(|&t| centroid_x(t) < 0.5).collect();
    let right: Vec<u32> = (0..12u32).filter(|&t| centroid_x(t) > 0.5).collect();
    let all: Vec<u32> = (0..12u32).filter(|&t| centroid_x(t) != 0.5).collect();
    let (l0, l1) = (at(&v, -0.1, -0.1).unwrap(), at(&v, 0.45, 1.1).unwrap());
    let (r0, r1) = (at(&v, 0.55, -0.1).unwrap(), at(&v, 1.1, 1.1).unwrap());

    drag(
        &mut v,
        &mut frame,
        PointerButton::Primary,
        l0,
        l1,
        egui::Modifiers::NONE,
    );
    assert_eq!(v.selection(), left, "a plain drag box-selects");
    drag(
        &mut v,
        &mut frame,
        PointerButton::Primary,
        r0,
        r1,
        egui::Modifiers::COMMAND,
    );
    assert_eq!(v.selection(), all, "Ctrl+drag adds");
    drag(
        &mut v,
        &mut frame,
        PointerButton::Primary,
        l0,
        l1,
        egui::Modifiers::SHIFT,
    );
    assert_eq!(v.selection(), right, "Shift+drag removes");

    let before = v.camera.rotation;
    let c = canvas.center();
    drag(
        &mut v,
        &mut frame,
        PointerButton::Secondary,
        c,
        c + Vec2::new(80.0, 40.0),
        egui::Modifiers::NONE,
    );
    assert_ne!(v.camera.rotation, before, "a right drag rotates");
    assert_eq!(v.selection(), right, "and leaves the selection alone");
}
