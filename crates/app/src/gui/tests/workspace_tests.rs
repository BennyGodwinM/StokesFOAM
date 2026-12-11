//! The workspace through the whole app (BAS-14, BAS-15, UIX-26, UIX-29): the default layout's
//! regions and sizes, the layout floor, detached tool windows (their egui stand-in here: egui's
//! test context has no native windows), named layouts, the UI zoom and full screen — every one
//! driven through `ui_frame` and the real state file, as a launch does.

use super::*;
use crate::workspace::{self, tools, WindowPlacementPx};

/// The body (below its tab bar) of the leaf `tool` is drawn in.
fn leaf_body(app: &StokesFoamApp, tool: &str) -> egui::Rect {
    let (surface, node, _) = app
        .dock_state
        .find_tab(&tool.to_string())
        .unwrap_or_else(|| panic!("{tool} is not docked"));
    match &app.dock_state[surface][node] {
        egui_dock::Node::Leaf { viewport, .. } => *viewport,
        _ => unreachable!(),
    }
}

/// Runs `test` with the window laid out at `size` points, then puts the default size back.
fn at_window_size(size: egui::Vec2, test: impl FnOnce()) {
    WINDOW_SIZE.with(|s| s.set(size));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test));
    WINDOW_SIZE.with(|s| s.set(SCREEN));
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

fn geometry_app() -> (StokesFoamApp, egui::Context) {
    let mut app = test_app();
    app.active_tab = 0;
    let ctx = egui::Context::default();
    settle_frames(&ctx, &mut app, 4);
    (app, ctx)
}

/// UIX-29 — the default layout has its 4 regions (model tree left, 3D view centre, properties
/// right, log below the 3D view), and at 1920 x 1080 the 3D view's body takes at least half of
/// the window's area.
#[test]
fn test_uix_29_default_layout_has_four_regions_and_a_3d_view_of_half_the_window() {
    at_window_size(egui::vec2(1920.0, 1080.0), || {
        let (app, _ctx) = geometry_app();
        let viewport = leaf_body(&app, tools::VIEWPORT);
        let tree = dock_panel(&app, tools::MODEL_TREE);
        let properties = dock_panel(&app, tools::PROPERTIES);
        let log = dock_panel(&app, tools::LOG);
        assert!(
            tree.max.x <= viewport.min.x + 1.0,
            "tree left of the 3D view"
        );
        assert!(
            properties.min.x >= viewport.max.x - 1.0,
            "properties right of it"
        );
        assert!(log.min.y >= viewport.max.y - 1.0, "log below it");
        let share = viewport.area() / (1920.0 * 1080.0);
        assert!(
            share >= 0.5,
            "the 3D view is {:.1} % of the window",
            share * 100.0
        );
    });
}

/// UX Baseline "Layout floor" / BAS-15 — at the 1024 x 768 minimum, at 100 % and at 200 %
/// (a 2048 x 1536 pixel window), every panel of the default layout lies inside the window, no
/// side panel is squeezed into a rail, and the 3D view keeps its minimum size.
#[test]
fn test_layout_floor_nothing_clips_at_1024_by_768_at_100_and_200_percent() {
    at_window_size(egui::vec2(1024.0, 768.0), || {
        for ppp in [1.0_f32, 2.0] {
            let mut app = test_app();
            app.active_tab = 0;
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(ppp);
            settle_frames(&ctx, &mut app, 4);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));
            for tool in tools::CORE {
                let rect = dock_panel(&app, tool);
                assert!(
                    screen.expand(0.5).contains_rect(rect),
                    "{ppp}: {tool} at {rect:?} leaves the window"
                );
                assert!(
                    !workspace::responsive::shows_as_rail(tool, rect.size()),
                    "{ppp}: {tool} is squeezed into a rail at {rect:?}"
                );
            }
            let viewport = leaf_body(&app, tools::VIEWPORT);
            let min = tools::spec_of(tools::VIEWPORT).unwrap().min;
            assert!(viewport.width() + 0.5 >= min.x, "{ppp}: {viewport:?}");
        }
    });
}

/// BAS-15 — the 3D view keeps its minimum width at 1024 x 768 however wide the side panels were
/// dragged, and the layout the user chose is not rewritten by it (no drift: the fractions come
/// back exactly).
#[test]
fn test_minimum_sizes_hold_without_rewriting_the_layout() {
    at_window_size(egui::vec2(1024.0, 768.0), || {
        let (mut app, ctx) = geometry_app();
        let wide_sides = [0.55_f32, 0.62, 0.8];
        set_dock_fractions(&mut app, &ctx, &wide_sides);
        let viewport = leaf_body(&app, tools::VIEWPORT);
        let min = tools::spec_of(tools::VIEWPORT).unwrap().min;
        assert!(viewport.width() + 0.5 >= min.x, "{viewport:?}");
        assert_eq!(dock_fractions(&app), wide_sides.to_vec());
    });
}

/// A side panel dragged narrower than it is useful shows as a rail; its Expand gives it its
/// preferred width back.
#[test]
fn test_a_squeezed_side_panel_is_a_rail_that_expands() {
    let (mut app, ctx) = geometry_app();
    // The Model Tree split (second in tree order) at 5 %.
    let mut fractions = dock_fractions(&app);
    fractions[1] = 0.05;
    set_dock_fractions(&mut app, &ctx, &fractions);
    let tree = dock_panel(&app, tools::MODEL_TREE);
    assert!(tree.width() < tools::COLLAPSE_BELOW, "{tree:?}");
    app.workspace.actions.push(workspace::Action::Expand {
        stage: 0,
        tool: tools::MODEL_TREE.to_string(),
    });
    settle_frames(&ctx, &mut app, 3);
    let tree = dock_panel(&app, tools::MODEL_TREE);
    let preferred = tools::spec_of(tools::MODEL_TREE).unwrap().preferred.x;
    assert!(
        (tree.width() - preferred).abs() < 8.0,
        "expanded to {} (preferred {preferred})",
        tree.width()
    );
}

/// Detach → the tool's window shows it → Dock Back: the tool is back in its dock, at home, and
/// the layout is usable; never lost on the way.
#[test]
fn test_detach_then_dock_back_keeps_the_tool() {
    let (mut app, ctx) = geometry_app();
    app.workspace.actions.push(workspace::Action::Detach {
        stage: 0,
        tool: tools::LOG.to_string(),
        at: None,
    });
    settle_frames(&ctx, &mut app, 1);
    assert!(app.workspace.is_detached(tools::LOG));
    assert!(app.dock_state.find_tab(&tools::LOG.to_string()).is_none());
    let output = frames_until_visible(&ctx, &mut app, &["StokesFOAM — Log", "Dock Back"]);
    click(&ctx, &mut app, &output, "Dock Back");
    settle_frames(&ctx, &mut app, 2);
    assert!(!app.workspace.is_detached(tools::LOG));
    assert!(app.dock_state.find_tab(&tools::LOG.to_string()).is_some());
    assert!(layout_has_each_panel_once(&app.dock_state));
}

/// UI polish — "Detach to New Window" (no drag) opens the tool's window over the middle of the
/// main window, each further one cascaded down-right, never at the display's top-left corner;
/// a torn-off tool keeps the place it was dropped. The embedded stand-in window opens centred
/// the same way.
#[test]
fn test_a_detached_window_opens_over_the_main_window_cascaded() {
    let (mut app, ctx) = geometry_app();
    let screen = ctx.screen_rect();
    let centre_px = |p: WindowPlacementPx| {
        egui::pos2(
            p.outer_pos[0] as f32 + p.inner_size[0] as f32 / 2.0,
            p.outer_pos[1] as f32 + p.inner_size[1] as f32 / 2.0,
        )
    };
    for tool in [tools::LOG, tools::MODEL_TREE] {
        app.workspace.actions.push(workspace::Action::Detach {
            stage: 0,
            tool: tool.to_string(),
            at: None,
        });
        settle_frames(&ctx, &mut app, 1);
    }
    let placed = |app: &StokesFoamApp, tool: &str| {
        app.workspace
            .detached
            .iter()
            .find(|d| d.tool() == tool)
            .and_then(|d| d.window.placement)
            .unwrap_or_else(|| panic!("{tool} has a placement"))
    };
    let log = centre_px(placed(&app, tools::LOG));
    assert!(
        (log - screen.center()).length() <= 1.0,
        "the first opens centred: {log:?} vs {:?}",
        screen.center()
    );
    let tree = centre_px(placed(&app, tools::MODEL_TREE));
    let step = tree - log;
    assert!(
        step.x >= 16.0 && (step.x - step.y).abs() <= 1.0,
        "the next is cascaded down-right: {step:?}"
    );
    // The stand-in window (no native windows here) opens at the same place, in points.
    frames_until_visible(&ctx, &mut app, &["StokesFOAM — Log"]);
    settle_frames(&ctx, &mut app, 2);
    let embedded = ctx
        .memory(|m| m.area_rect(egui::Id::new(("stokesfoam-detached-embedded", tools::LOG))))
        .expect("the Log window");
    assert!(
        (embedded.center() - screen.center()).length() <= 1.0,
        "{embedded:?} is centred in {screen:?}"
    );
    assert!(
        embedded.min.y > screen.height() * 0.15,
        "clear of the heading"
    );

    // A torn-off tool opens where it was dropped.
    let at = WindowPlacementPx {
        outer_pos: [1530, 96],
        inner_size: [640, 420],
        scale: 1.0,
        maximized: false,
    };
    app.workspace.actions.push(workspace::Action::Detach {
        stage: 0,
        tool: tools::PROPERTIES.to_string(),
        at: Some(at),
    });
    settle_frames(&ctx, &mut app, 1);
    assert_eq!(placed(&app, tools::PROPERTIES), at);
}

/// Closing a detached window (its title bar's close button; here, the stand-in window's) docks
/// the tool back rather than losing it.
#[test]
fn test_closing_a_detached_window_docks_the_tool_back() {
    let (mut app, ctx) = geometry_app();
    app.workspace.actions.push(workspace::Action::Detach {
        stage: 0,
        tool: tools::MODEL_TREE.to_string(),
        at: None,
    });
    settle_frames(&ctx, &mut app, 1);
    let output = frames_until_visible(&ctx, &mut app, &["StokesFOAM — Model Tree"]);
    // egui's window close button: right end of the title bar, inside the window margin (the
    // theme's, not egui's default), as wide as the title bar is tall.
    let title = rect_of(&output, "StokesFOAM — Model Tree");
    let inset = ctx.style().spacing.window_margin.right + title.height() / 2.0;
    let window = ctx
        .memory(|m| {
            m.area_rect(egui::Id::new((
                "stokesfoam-detached-embedded",
                tools::MODEL_TREE,
            )))
        })
        .expect("the window is laid out");
    let close = egui::pos2(window.max.x - inset, title.center().y);
    press_and_release_at(&ctx, &mut app, close);
    settle_frames(&ctx, &mut app, 2);
    assert!(!app.workspace.is_detached(tools::MODEL_TREE));
    assert!(app
        .dock_state
        .find_tab(&tools::MODEL_TREE.to_string())
        .is_some());
}

/// A tab dropped outside the main window (egui_dock made it a floating window there) becomes a
/// native window of its own, where it was dropped; one dropped inside stays a floating panel.
#[test]
fn test_a_tab_dropped_outside_the_main_window_is_torn_off() {
    let (mut app, ctx) = geometry_app();
    let float = |app: &mut StokesFoamApp| {
        let at = app.dock_state.find_tab(&tools::LOG.to_string()).unwrap();
        app.dock_state.detach_tab(
            at,
            egui::Rect::from_min_size(egui::pos2(200.0, 200.0), egui::vec2(300.0, 200.0)),
        );
    };
    let run_with_pointer = |app: &mut StokesFoamApp, pos: egui::Pos2| {
        let mut dock = std::mem::replace(&mut app.dock_state, DockState::new(vec![]));
        let before = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
                events: vec![egui::Event::PointerMoved(pos)],
                ..Default::default()
            },
            |ctx| app.tear_off_dropped_windows(ctx, &mut dock, 0, &before),
        );
        app.dock_state = dock;
    };
    // Dropped inside: still a floating panel in the main window.
    float(&mut app);
    run_with_pointer(&mut app, egui::pos2(400.0, 300.0));
    assert!(app.workspace.actions.is_empty());
    assert_eq!(workspace::dock::window_surfaces(&app.dock_state).len(), 1);
    // Back, then dropped outside the window (right of it).
    let (s, n, t) = app.dock_state.find_tab(&tools::LOG.to_string()).unwrap();
    workspace::dock::remove_at(&mut app.dock_state, (s, n, t));
    workspace::dock::dock_at_home(&mut app.dock_state, tools::LOG, 0);
    float(&mut app);
    run_with_pointer(&mut app, egui::pos2(SCREEN.x + 150.0, 300.0));
    assert!(workspace::dock::window_surfaces(&app.dock_state).is_empty());
    frame(&ctx, &mut app, vec![]);
    assert!(app.workspace.is_detached(tools::LOG));
    let placement = app.workspace.detached[0].window.placement.expect("placed");
    assert!(placement.outer_pos[0] > SCREEN.x as i32, "{placement:?}");
}

/// A tab dragged out of the dock and released outside the main window — where egui_dock has no
/// drop target — opens in a native window of its own where it was released; a click on a tab
/// (no drag) tears nothing off.
#[test]
fn test_a_tab_dragged_and_released_outside_the_window_is_torn_off() {
    let (mut app, ctx) = geometry_app();
    let output = frame(&ctx, &mut app, vec![]);
    let tab = rect_of(&output, tools::LOG).center();
    click(&ctx, &mut app, &output, tools::LOG);
    settle_frames(&ctx, &mut app, 2);
    assert!(
        app.workspace.detached.is_empty(),
        "a click is not a tear-off"
    );

    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(tab)]);
    frame(&ctx, &mut app, vec![pointer(tab, true)]);
    let outside = egui::pos2(SCREEN.x + 200.0, 300.0);
    for i in 1..=10 {
        let at = tab + (outside - tab) * (i as f32 / 10.0);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at)]);
    }
    frame(&ctx, &mut app, vec![pointer(outside, false)]);
    settle_frames(&ctx, &mut app, 2);
    assert!(app.workspace.is_detached(tools::LOG));
    assert!(app.dock_state.find_tab(&tools::LOG.to_string()).is_none());
    let placement = app.workspace.detached[0].window.placement.expect("placed");
    assert!(
        (placement.outer_pos[0] - (outside.x - 24.0) as i32).abs() <= 1,
        "{placement:?}"
    );
}

/// UIX-26 / BAS-14 — after scripted moves, a detached window and a relaunch, every docked panel
/// is within 1 pixel of where it was, the detached window has the same placement, and a hidden
/// panel stays hidden; all from the real state file.
#[test]
fn test_layout_with_detached_windows_is_restored_within_a_pixel() {
    let (dir, file) = temp_state_file("workspace-roundtrip");
    let mut app = launch_with(&file);
    app.active_tab = 0;
    let ctx = egui::Context::default();
    settle_frames(&ctx, &mut app, 3);
    set_separator(&mut app, 0, 0.71);
    set_separator(&mut app, 1, 0.24);
    let at = WindowPlacementPx {
        outer_pos: [1530, 96],
        inner_size: [640, 420],
        scale: 1.25,
        maximized: false,
    };
    app.workspace.actions.push(workspace::Action::Detach {
        stage: 0,
        tool: tools::PROPERTIES.to_string(),
        at: Some(at),
    });
    app.workspace
        .actions
        .push(workspace::Action::OpenTool(tools::RESIDUALS.to_string()));
    settle_frames(&ctx, &mut app, 4);
    let rects = dock_rects(&app);
    assert!(rects.contains_key(tools::RESIDUALS));
    assert!(!rects.contains_key(tools::PROPERTIES));
    force_stop_launch(app);

    let mut app = launch_with(&file);
    app.active_tab = 0;
    let ctx = egui::Context::default();
    settle_frames(&ctx, &mut app, 4);
    assert_eq!(
        app.workspace.detached_tools(),
        vec![tools::PROPERTIES.to_string()]
    );
    assert_eq!(app.workspace.detached[0].window.placement, Some(at));
    let restored = dock_rects(&app);
    assert_eq!(
        restored.keys().collect::<Vec<_>>(),
        rects.keys().collect::<Vec<_>>()
    );
    for (panel, rect) in &rects {
        let back = restored[panel];
        for (a, b) in [
            (rect.min.x, back.min.x),
            (rect.min.y, back.min.y),
            (rect.max.x, back.max.x),
            (rect.max.y, back.max.y),
        ] {
            assert!(
                (a - b).abs() <= 1.0,
                "{panel}: {rect:?} before, {back:?} after"
            );
        }
    }
    force_stop_launch(app);
    let _ = std::fs::remove_dir_all(dir);
}

/// UIX-26 — 10 named layouts saved from 10 arrangements each recall with every panel within 1
/// pixel of where it was when saved.
#[test]
fn test_uix_26_ten_named_layouts_recall_within_a_pixel() {
    let (mut app, ctx) = geometry_app();
    let mut saved = Vec::new();
    for i in 0..10 {
        let f = 0.02 * i as f32;
        set_dock_fractions(&mut app, &ctx, &[0.7 + f, 0.15 + f, 0.6 + f]);
        if i % 2 == 1 {
            let at = app.dock_state.find_tab(&tools::LOG.to_string()).unwrap();
            let (surface, node, _) = app
                .dock_state
                .find_tab(&tools::PROPERTIES.to_string())
                .unwrap();
            app.dock_state
                .move_tab(at, (surface, node, egui_dock::TabInsert::Append));
            settle_frames(&ctx, &mut app, 2);
        }
        let snapshot = app.workspace.snapshot(&app.dock_state);
        workspace::layouts::save_as(
            &mut app.workspace.named_layouts,
            &format!("Layout {i}"),
            snapshot,
        )
        .unwrap();
        saved.push(dock_rects(&app));
        app.workspace.reset(&mut app.dock_state, 0.0);
        settle_frames(&ctx, &mut app, 3);
    }
    assert_eq!(app.workspace.named_layouts.len(), 10);
    for (i, rects) in saved.iter().enumerate().rev() {
        let layout = app.workspace.named_layouts[i].layout.clone();
        app.workspace.apply_snapshot(
            &mut app.dock_state,
            &layout,
            None,
            ctx.input(|inp| inp.time),
        );
        // The switch animates; let it finish.
        settle_frames(&ctx, &mut app, 30);
        let now = dock_rects(&app);
        for (panel, rect) in rects {
            let back = now[panel];
            assert!(
                (rect.min - back.min).length() <= 1.0 && (rect.max - back.max).length() <= 1.0,
                "layout {i}, {panel}: {rect:?} saved, {back:?} recalled"
            );
        }
    }
}

/// BAS-15 — Ctrl+= zooms the UI in a step, Ctrl+- out, Ctrl+0 back to 100 %; the zoom is kept
/// in the state file and comes back on the next launch.
#[test]
fn test_ui_zoom_steps_and_persists() {
    let (dir, file) = temp_state_file("workspace-zoom");
    let mut app = launch_with(&file);
    let ctx = egui::Context::default();
    settle_frames(&ctx, &mut app, 2);
    let ctrl = egui::Modifiers::COMMAND;
    frame(&ctx, &mut app, vec![key(egui::Key::Equals, ctrl)]);
    settle_frames(&ctx, &mut app, 2);
    assert_eq!(app.workspace.ui_zoom, 1.1);
    assert!((ctx.zoom_factor() - 1.1).abs() < 1e-6);
    frame(&ctx, &mut app, vec![key(egui::Key::Equals, ctrl)]);
    frame(&ctx, &mut app, vec![key(egui::Key::Minus, ctrl)]);
    frame(&ctx, &mut app, vec![key(egui::Key::Equals, ctrl)]);
    settle_frames(&ctx, &mut app, 2);
    assert_eq!(app.workspace.ui_zoom, 1.25);
    force_stop_launch(app);
    let saved: PersistedState = file.load().expect("saved");
    assert_eq!(saved.workspace.ui_zoom, 1.25);

    let mut app = launch_with(&file);
    let ctx = egui::Context::default();
    settle_frames(&ctx, &mut app, 2);
    assert!((ctx.zoom_factor() - 1.25).abs() < 1e-6, "restored");
    frame(&ctx, &mut app, vec![key(egui::Key::Num0, ctrl)]);
    settle_frames(&ctx, &mut app, 2);
    assert_eq!(ctx.zoom_factor(), 1.0);
    force_stop_launch(app);
    let _ = std::fs::remove_dir_all(dir);
}

/// The root viewport's commands in `output`.
fn root_commands(output: &egui::FullOutput) -> Vec<egui::ViewportCommand> {
    output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|v| v.commands.clone())
        .unwrap_or_default()
}

/// BAS-15 — F11 puts the main window in (borderless) full screen and back; full screen is kept
/// and restored on the next launch.
#[test]
fn test_f11_toggles_full_screen_and_a_relaunch_restores_it() {
    let (dir, file) = temp_state_file("workspace-fullscreen");
    let mut app = launch_with(&file);
    let ctx = egui::Context::default();
    settle_frames(&ctx, &mut app, 2);
    let output = frame(
        &ctx,
        &mut app,
        vec![key(egui::Key::F11, egui::Modifiers::NONE)],
    );
    assert!(root_commands(&output).contains(&egui::ViewportCommand::Fullscreen(true)));
    assert!(app.workspace.fullscreen);
    settle_frames(&ctx, &mut app, 2);
    force_stop_launch(app);
    assert!(
        file.load::<PersistedState>()
            .expect("saved")
            .workspace
            .fullscreen
    );

    let mut app = launch_with(&file);
    let ctx = egui::Context::default();
    let output = frame(&ctx, &mut app, vec![]);
    assert!(
        root_commands(&output).contains(&egui::ViewportCommand::Fullscreen(true)),
        "restored on the first frame"
    );
    let output = frame(
        &ctx,
        &mut app,
        vec![key(egui::Key::F11, egui::Modifiers::NONE)],
    );
    assert!(root_commands(&output).contains(&egui::ViewportCommand::Fullscreen(false)));
    assert!(!app.workspace.fullscreen);
    force_stop_launch(app);
    let _ = std::fs::remove_dir_all(dir);
}

/// UIX-26 — the Run workspace preset puts the Residuals and the Log beside the Run & Monitor
/// screen; the screen is still drawn, with its heading, and the tools show their empty states.
#[test]
fn test_the_run_preset_docks_tools_beside_the_screen() {
    let (mut app, ctx) = geometry_app();
    let run = workspace::layouts::PRESETS
        .iter()
        .position(|p| p.name == "Run")
        .unwrap();
    app.workspace
        .actions
        .push(workspace::Action::ApplyPreset(run));
    settle_frames(&ctx, &mut app, 1);
    app.active_tab = 3;
    let output = frames_until_visible(
        &ctx,
        &mut app,
        &[
            "Run & Monitor",
            tools::RESIDUALS,
            tools::LOG,
            "No residuals yet. Start a run on the Run & Monitor screen (F5) to plot them here.",
        ],
    );
    let headings = text_list(&output)
        .into_iter()
        .filter(|t| t == "Run & Monitor")
        .count();
    assert!(headings >= 2, "the heading and the screen's tab");
}

/// Reset Layout docks every detached tool back and shows every hidden panel.
#[test]
fn test_reset_layout_docks_everything_back() {
    let (mut app, ctx) = geometry_app();
    app.workspace.actions.push(workspace::Action::Detach {
        stage: 0,
        tool: tools::LOG.to_string(),
        at: None,
    });
    settle_frames(&ctx, &mut app, 1);
    let at = app
        .dock_state
        .find_tab(&tools::MODEL_TREE.to_string())
        .unwrap();
    workspace::dock::remove_at(&mut app.dock_state, at);
    app.workspace
        .actions
        .push(workspace::Action::Hidden(tools::MODEL_TREE.to_string()));
    settle_frames(&ctx, &mut app, 1);
    assert_eq!(app.workspace.hidden, vec![tools::MODEL_TREE.to_string()]);
    let id = app.native_menu.reset_layout_id.clone();
    app.menu_event_sender.send(muda::MenuEvent { id }).unwrap();
    settle_frames(&ctx, &mut app, 30);
    assert!(app.workspace.detached.is_empty() && app.workspace.hidden.is_empty());
    assert_eq!(
        layout_to_json(&app.dock_state),
        None,
        "the default layout, settled"
    );
}
