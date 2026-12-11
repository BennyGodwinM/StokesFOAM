//! App-level tests of contextual help, Expert mode and presets: `StokesFoamApp::ui_frame`
//! driven with synthetic egui input, keyboard only where the behaviour is a keyboard one.

use super::*;
use case_writer::wizard_state::SolverFamily;

const SCREEN: egui::Vec2 = egui::vec2(1280.0, 2400.0);

fn app() -> StokesFoamApp {
    let mut app = StokesFoamApp::from_persisted(PersistedState::default(), Mode::Dark, false, None);
    app.openfoam.start_detection();
    let deadline = Instant::now() + std::time::Duration::from_secs(60);
    while app.openfoam.is_busy() && Instant::now() < deadline {
        let _ = app.openfoam.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app
}

fn frame(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    };
    eframe::App::raw_input_hook(app, ctx, &mut input);
    ctx.run(input, |ctx| app.ui_frame(ctx, None))
}

fn texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    output.shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    out
}

fn shown(output: &egui::FullOutput, text: &str) -> bool {
    texts(output).iter().any(|(t, _)| t == text)
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn click(
    ctx: &egui::Context,
    app: &mut StokesFoamApp,
    last: &egui::FullOutput,
    text: &str,
) -> egui::FullOutput {
    let pos = texts(last)
        .into_iter()
        .find(|(t, _)| t == text)
        .unwrap_or_else(|| panic!("{text:?} is not on screen"))
        .1
        .center();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(ctx, app, vec![egui::Event::PointerMoved(pos)]);
    frame(ctx, app, vec![button(true)]);
    frame(ctx, app, vec![button(false)]);
    frame(ctx, app, vec![])
}

/// F1 opens the help panel at the current screen's topic with focus in its search field;
/// Escape closes it and returns focus to the control that had it.
#[test]
fn test_f1_opens_the_screen_topic_and_escape_closes() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.active_tab = 1;
    let before = frame(&ctx, &mut app, vec![]);
    let what = crate::help::components::tag_text(crate::help::ui_text("help.what"));
    assert!(!shown(&before, &what));

    frame(&ctx, &mut app, vec![key(egui::Key::F1)]);
    let open = frame(&ctx, &mut app, vec![]);
    assert!(app.help.open);
    assert_eq!(app.help.topic, "screen.mesh");
    assert!(
        shown(&open, "Mesh Workspace (S-02)"),
        "the topic title is shown"
    );
    for section in ["help.what", "help.how", "help.theory"] {
        let tag = crate::help::components::tag_text(crate::help::ui_text(section));
        assert!(shown(&open, &tag), "{section}");
    }
    assert!(shown(&open, crate::help::ui_text("help.learn_more")));
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(crate::help::panel::search_field_id()),
        "keyboard focus moves into the panel"
    );

    frame(&ctx, &mut app, vec![key(egui::Key::Escape)]);
    let closed = frame(&ctx, &mut app, vec![]);
    assert!(!app.help.open);
    assert!(!shown(&closed, &what));

    // F1 on another screen opens that screen's topic.
    app.active_tab = 4;
    frame(&ctx, &mut app, vec![key(egui::Key::F1)]);
    assert_eq!(app.help.topic, "screen.post");
}

/// Expert mode reveals the advanced entries with their OpenFOAM names, and hides them again;
/// "Show advanced" does the same for one section with Expert off (UIX-37: hidden by default).
#[test]
fn test_expert_toggle_reveals_and_hides_advanced() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.active_tab = 1;
    let entry = "castellatedMeshControls.maxGlobalCells";
    let output = frame(&ctx, &mut app, vec![]);
    assert!(
        !shown(&output, entry),
        "advanced options are hidden by default"
    );
    assert!(shown(&output, crate::help::ui_text("expert.show_advanced")));

    click(
        &ctx,
        &mut app,
        &output,
        crate::help::ui_text("expert.toggle"),
    );
    let output = frame(&ctx, &mut app, vec![]);
    assert!(app.help.prefs.prefs.expert);
    assert!(shown(&output, entry), "Expert shows the dictionary names");
    assert!(shown(
        &output,
        &crate::help::components::tag_text(crate::help::ui_text("preview.heading"))
    ));
    assert!(!shown(
        &output,
        crate::help::ui_text("expert.show_advanced")
    ));

    click(
        &ctx,
        &mut app,
        &output,
        crate::help::ui_text("expert.toggle"),
    );
    let output = frame(&ctx, &mut app, vec![]);
    assert!(!app.help.prefs.prefs.expert);
    assert!(!shown(&output, entry));

    // One section, Expert off.
    let output = click(
        &ctx,
        &mut app,
        &output,
        crate::help::ui_text("expert.show_advanced"),
    );
    assert!(shown(&output, entry), "Show advanced opens the section");
    let output = click(
        &ctx,
        &mut app,
        &output,
        crate::help::ui_text("expert.hide_advanced"),
    );
    assert!(!shown(&output, entry));
}

/// Applying a preset is one undoable step and one change-history entry. The diff dialog opens
/// with Cancel focused (Enter on it changes nothing) and Escape cancels.
#[test]
fn test_preset_apply_is_one_undo_step_recorded_in_history() {
    let dir = std::env::temp_dir().join(format!("stokesfoam-help-preset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let name = "Preset Study";
    let ctx = egui::Context::default();
    let mut app = app();
    app.open_project(dir.clone(), name.to_string());
    app.with_undo_snapshot(|app| {
        app.geometry.project = Some(crate::project::Project {
            name: name.to_string(),
            units: crate::project::Units::Meters,
        });
    });
    app.with_undo_snapshot(|app| {
        app.case_setup.start(
            SolverFamily::SteadyIncompressibleRans,
            &[case_writer::wizard_state::MeshPatch {
                name: "domain".to_string(),
                patch_type: Some("patch".to_string()),
            }],
        );
        app.case_setup.step_index = 1;
    });
    app.active_tab = 2;
    let before = app.case_setup.wizard.turbulence_intensity_text.clone();
    let entries_before = change_history::ChangeLog::load(&dir, name)
        .unwrap()
        .entries()
        .len();

    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    // Keyboard: the dialog's safe option is focused; Enter on it applies nothing.
    let dialog = click(&ctx, &mut app, &output, "High (10%)");
    let title = crate::help::ui_fmt("presets.diff_title", &[("name", "High (10%)")]);
    assert!(shown(&dialog, &title), "the diff dialog opens");
    assert!(
        shown(&dialog, "Turbulence intensity (%)"),
        "it lists the field"
    );
    assert!(shown(&dialog, "→ 10"), "with the preset's value");
    frame(&ctx, &mut app, vec![key(egui::Key::Enter)]);
    let output = frame(&ctx, &mut app, vec![]);
    assert!(!shown(&output, &title), "Enter on Cancel closes it");
    assert_eq!(app.case_setup.wizard.turbulence_intensity_text, before);

    let dialog = click(&ctx, &mut app, &output, "High (10%)");
    frame(&ctx, &mut app, vec![key(egui::Key::Escape)]);
    let output = frame(&ctx, &mut app, vec![]);
    assert!(!shown(&output, &title), "Escape cancels");
    assert_eq!(app.case_setup.wizard.turbulence_intensity_text, before);
    let _ = dialog;

    let dialog = click(&ctx, &mut app, &output, "High (10%)");
    let output = click(
        &ctx,
        &mut app,
        &dialog,
        crate::help::ui_text("presets.apply"),
    );
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.case_setup.wizard.turbulence_intensity_text, "10");
    assert!(shown(
        &output,
        &crate::help::ui_fmt("presets.applied", &[("name", "High (10%)")])
    ));
    let log = change_history::ChangeLog::load(&dir, name).unwrap();
    assert_eq!(log.entries().len(), entries_before + 1, "one history entry");
    assert_eq!(
        log.entries().last().unwrap().new_value.as_deref(),
        Some("10"),
        "{:?}",
        log.entries().last()
    );

    app.do_undo();
    assert_eq!(
        app.case_setup.wizard.turbulence_intensity_text, before,
        "one Undo reverts the whole preset"
    );
    assert_eq!(
        app.case_setup.step_index, 1,
        "the undo did not reach the earlier edit"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Software rendering of whole-window frames to PPM files, for reviewing the help, Expert and
/// preset additions by eye (no GPU needed). Run with
/// `STOKESFOAM_SHOT_DIR=<dir> cargo test -p app --lib render_help_screens -- --ignored`.
mod shots {
    use super::*;
    use std::collections::HashMap;

    const SIZE: egui::Vec2 = egui::vec2(1280.0, 860.0);

    #[derive(Default)]
    pub struct Raster {
        textures: HashMap<egui::TextureId, egui::ColorImage>,
    }

    impl Raster {
        fn apply(&mut self, delta: &egui::TexturesDelta) {
            for (id, image_delta) in &delta.set {
                let image = match &image_delta.image {
                    egui::ImageData::Color(c) => (**c).clone(),
                    egui::ImageData::Font(f) => egui::ColorImage {
                        size: f.size,
                        pixels: f.srgba_pixels(None).collect(),
                    },
                };
                match image_delta.pos {
                    None => {
                        self.textures.insert(*id, image);
                    }
                    Some([x0, y0]) => {
                        if let Some(target) = self.textures.get_mut(id) {
                            for y in 0..image.size[1] {
                                for x in 0..image.size[0] {
                                    target.pixels[(y0 + y) * target.size[0] + x0 + x] =
                                        image.pixels[y * image.size[0] + x];
                                }
                            }
                        }
                    }
                }
            }
        }

        fn sample(&self, id: egui::TextureId, uv: egui::Pos2) -> [f32; 4] {
            let Some(t) = self.textures.get(&id) else {
                return [1.0; 4];
            };
            let x = ((uv.x * t.size[0] as f32) as usize).min(t.size[0] - 1);
            let y = ((uv.y * t.size[1] as f32) as usize).min(t.size[1] - 1);
            let c = t.pixels[y * t.size[0] + x];
            [c.r(), c.g(), c.b(), c.a()].map(|v| v as f32 / 255.0)
        }

        /// Rasterizes `output` (premultiplied-alpha blending in sRGB space) to a PPM.
        pub fn render(&mut self, ctx: &egui::Context, output: egui::FullOutput, path: &Path) {
            self.apply(&output.textures_delta);
            let ppp = output.pixels_per_point;
            let (w, h) = ((SIZE.x * ppp) as usize, (SIZE.y * ppp) as usize);
            let mut px = vec![[0.0f32; 3]; w * h];
            for clipped in ctx.tessellate(output.shapes, ppp) {
                let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive else {
                    continue;
                };
                let clip = clipped.clip_rect;
                let (cx0, cy0) = ((clip.min.x * ppp).max(0.0), (clip.min.y * ppp).max(0.0));
                let (cx1, cy1) = (
                    (clip.max.x * ppp).min(w as f32),
                    (clip.max.y * ppp).min(h as f32),
                );
                for tri in mesh.indices.chunks(3) {
                    let v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
                    let p = v.map(|v| v.pos * ppp);
                    let area = (p[1].x - p[0].x) * (p[2].y - p[0].y)
                        - (p[2].x - p[0].x) * (p[1].y - p[0].y);
                    if area.abs() < 1e-6 {
                        continue;
                    }
                    let minx = p
                        .iter()
                        .map(|q| q.x)
                        .fold(f32::MAX, f32::min)
                        .max(cx0)
                        .floor() as i32;
                    let maxx = p
                        .iter()
                        .map(|q| q.x)
                        .fold(f32::MIN, f32::max)
                        .min(cx1)
                        .ceil() as i32;
                    let miny = p
                        .iter()
                        .map(|q| q.y)
                        .fold(f32::MAX, f32::min)
                        .max(cy0)
                        .floor() as i32;
                    let maxy = p
                        .iter()
                        .map(|q| q.y)
                        .fold(f32::MIN, f32::max)
                        .min(cy1)
                        .ceil() as i32;
                    for y in miny.max(0)..maxy.min(h as i32) {
                        for x in minx.max(0)..maxx.min(w as i32) {
                            let (sx, sy) = (x as f32 + 0.5, y as f32 + 0.5);
                            if sx < cx0 || sx >= cx1 || sy < cy0 || sy >= cy1 {
                                continue;
                            }
                            let e = |a: egui::Pos2, b: egui::Pos2| {
                                (b.x - a.x) * (sy - a.y) - (b.y - a.y) * (sx - a.x)
                            };
                            let w0 = e(p[1], p[2]) / area;
                            let w1 = e(p[2], p[0]) / area;
                            let w2 = e(p[0], p[1]) / area;
                            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                                continue;
                            }
                            let lerp = |f: &dyn Fn(&egui::epaint::Vertex) -> f32| {
                                w0 * f(&v[0]) + w1 * f(&v[1]) + w2 * f(&v[2])
                            };
                            let uv = egui::pos2(lerp(&|v| v.uv.x), lerp(&|v| v.uv.y));
                            let tex = self.sample(mesh.texture_id, uv);
                            let col = [
                                lerp(&|v| v.color.r() as f32),
                                lerp(&|v| v.color.g() as f32),
                                lerp(&|v| v.color.b() as f32),
                                lerp(&|v| v.color.a() as f32),
                            ]
                            .map(|c| c / 255.0);
                            let src = [0, 1, 2, 3].map(|i| col[i] * tex[i]);
                            let d = &mut px[y as usize * w + x as usize];
                            for i in 0..3 {
                                d[i] = src[i] + d[i] * (1.0 - src[3]);
                            }
                        }
                    }
                }
            }
            let mut bytes = format!("P6 {w} {h} 255\n").into_bytes();
            for p in px {
                bytes.extend(p.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
            }
            std::fs::write(path, bytes).unwrap();
        }
    }

    fn run(
        ctx: &egui::Context,
        app: &mut StokesFoamApp,
        raster: &mut Raster,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            events,
            ..Default::default()
        };
        eframe::App::raw_input_hook(app, ctx, &mut input);
        let output = ctx.run(input, |ctx| app.ui_frame(ctx, None));
        raster.apply(&output.textures_delta);
        output
    }

    fn settle(
        ctx: &egui::Context,
        app: &mut StokesFoamApp,
        raster: &mut Raster,
    ) -> egui::FullOutput {
        for _ in 0..4 {
            run(ctx, app, raster, vec![]);
        }
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            ..Default::default()
        };
        eframe::App::raw_input_hook(app, ctx, &mut input);
        ctx.run(input, |ctx| app.ui_frame(ctx, None))
    }

    fn with_geometry(app: &mut StokesFoamApp) {
        let (mesh, patches, domain) = crate::screens::mesh_resolution::tests::wing_box();
        app.geometry.project = Some(crate::project::Project {
            name: "Wing".into(),
            units: crate::project::Units::Millimeters,
        });
        app.geometry.imported_mesh = Some(std::sync::Arc::new(mesh));
        app.geometry.patches = patches;
        app.geometry.domain = domain;
        app.geometry.mesh_revision += 1;
    }

    #[test]
    #[ignore]
    fn render_help_screens() {
        let Some(dir) = std::env::var_os("STOKESFOAM_SHOT_DIR").map(PathBuf::from) else {
            return;
        };
        std::fs::create_dir_all(&dir).unwrap();
        let shot = |name: &str, setup: &dyn Fn(&mut StokesFoamApp, &egui::Context, &mut Raster)| {
            let ctx = egui::Context::default();
            let mut raster = Raster::default();
            let mut app = app();
            setup(&mut app, &ctx, &mut raster);
            let output = settle(&ctx, &mut app, &mut raster);
            raster.render(&ctx, output, &dir.join(format!("{name}.ppm")));
        };

        shot("mesh-presets", &|app, _, _| {
            with_geometry(app);
            app.active_tab = 1;
        });
        shot("mesh-help-expert", &|app, ctx, raster| {
            with_geometry(app);
            app.active_tab = 1;
            app.help.prefs.prefs.expert = true;
            run(ctx, app, raster, vec![]);
            crate::help::request_topic(ctx, "mesh.expansion_ratio");
        });
        shot("mesh-preset-diff", &|app, ctx, raster| {
            with_geometry(app);
            app.active_tab = 1;
            let output = run(ctx, app, raster, vec![]);
            let output = {
                let _ = output;
                run(ctx, app, raster, vec![])
            };
            let pos = texts(&output)
                .into_iter()
                .find(|(t, _)| t == "Fine")
                .expect("Fine chip")
                .1
                .center();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            run(ctx, app, raster, vec![egui::Event::PointerMoved(pos)]);
            run(ctx, app, raster, vec![button(true)]);
            run(
                ctx,
                app,
                raster,
                vec![button(false), egui::Event::PointerGone],
            );
        });
        shot("case-numerics-help", &|app, ctx, raster| {
            app.with_undo_snapshot(|app| {
                app.case_setup.start(
                    SolverFamily::SteadyIncompressibleRans,
                    &[case_writer::wizard_state::MeshPatch {
                        name: "wing".to_string(),
                        patch_type: Some("wall".to_string()),
                    }],
                );
                app.case_setup.step_index = 2;
            });
            app.active_tab = 2;
            run(ctx, app, raster, vec![]);
            crate::help::request_topic(ctx, "case.div_scheme");
        });
        shot("run-settings", &|app, _, _| {
            app.active_tab = 3;
        });
        shot("info-tooltip-focus", &|app, ctx, raster| {
            with_geometry(app);
            app.active_tab = 1;
            run(ctx, app, raster, vec![]);
            // Keyboard focus on the base cell size ⓘ.
            let id = ctx.memory(|m| m.focused());
            let _ = id;
            for _ in 0..40 {
                run(ctx, app, raster, vec![key(egui::Key::Tab)]);
                let focused = ctx
                    .memory(|m| m.focused())
                    .and_then(|f| ctx.read_response(f));
                if focused.is_some_and(|r| r.rect.width() < 20.0 && r.rect.height() < 20.0) {
                    break;
                }
            }
        });
    }
}
