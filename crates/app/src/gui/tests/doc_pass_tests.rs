//! Fixes from the user-guide documentation pass, each checked through the whole app: the Redo
//! shortcut the palette shows, Help > Help Topics (F1), the UI zoom indicator, Open in ParaView
//! on a tab with nothing to open, and S-05's fields and volume mesh in the viewer with its
//! image export options.

use super::*;

/// The palette shows Redo's shortcut as Ctrl+Y, as the Edit menu does.
#[test]
fn test_palette_redo_shows_ctrl_y_like_the_edit_menu() {
    let app = test_app();
    let redo = app
        .palette_entries()
        .into_iter()
        .find(|e| e.label == "Redo")
        .expect("Redo is in the palette");
    assert_eq!(redo.shortcut, "Ctrl+Y");
}

/// Help > Help Topics (F1) and the palette's "Help Topics" open the help panel at the topic of
/// the screen on show; neither closes a panel already open.
#[test]
fn test_help_topics_menu_item_and_palette_open_the_screen_topic() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.active_tab = 1;
    frame(&ctx, &mut app, vec![]);
    assert!(!app.help.open);

    let id = app.native_menu.help_topics_id.clone();
    app.handle_menu_event(&id, false);
    frame(&ctx, &mut app, vec![]);
    assert!(app.help.open, "Help > Help Topics opens the panel");
    assert_eq!(app.help.topic, crate::help::screen_topic(1));
    app.handle_menu_event(&id, false);
    frame(&ctx, &mut app, vec![]);
    assert!(app.help.open, "a second Help Topics keeps it open");

    app.help.close(&ctx);
    app.active_tab = 0;
    app.run_palette_command(chrome::Command::HelpTopics);
    frame(&ctx, &mut app, vec![]);
    assert!(app.help.open, "the palette's Help Topics opens the panel");
    assert_eq!(app.help.topic, crate::help::screen_topic(0));

    let entry = app
        .palette_entries()
        .into_iter()
        .find(|e| e.label == "Help Topics")
        .expect("Help Topics is in the palette");
    assert_eq!(entry.shortcut, "F1");

    // While a modal dialog is open the menu item does nothing.
    app.help.close(&ctx);
    app.handle_menu_event(&id, true);
    frame(&ctx, &mut app, vec![]);
    assert!(!app.help.open);
}

/// A UI zoom change shows the new percentage at once, and the status bar shows it while it
/// is not 100%.
#[test]
fn test_zoom_change_shows_the_percentage_and_the_status_bar_keeps_it() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    settle_frames(&ctx, &mut app, 2);
    let ctrl = egui::Modifiers::COMMAND;
    let output = frame(&ctx, &mut app, vec![]);
    assert!(!text_list(&output).iter().any(|t| t.starts_with("Zoom ")));

    frame(&ctx, &mut app, vec![key(egui::Key::Equals, ctrl)]);
    let output = frame(&ctx, &mut app, vec![]);
    assert_eq!(app.workspace.ui_zoom, 1.1);
    assert_eq!(
        crate::workspace::zoom_indicator::shown_text(&ctx).as_deref(),
        Some("Zoom 110%")
    );
    let shown = text_list(&output)
        .into_iter()
        .filter(|t| t == "Zoom 110%")
        .count();
    assert_eq!(shown, 2, "the indicator and the status bar");

    frame(&ctx, &mut app, vec![key(egui::Key::Num0, ctrl)]);
    let output = frame(&ctx, &mut app, vec![]);
    assert_eq!(app.workspace.ui_zoom, 1.0);
    let shown = text_list(&output)
        .into_iter()
        .filter(|t| t == "Zoom 100%")
        .count();
    assert_eq!(shown, 1, "the indicator only: the status bar hides 100%");
}

/// Ctrl+Shift+O on a tab with nothing to open in ParaView stays on that tab and shows the
/// banner above it.
#[test]
fn test_open_in_paraview_with_nothing_to_open_stays_on_the_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.active_tab = 0;
    settle_frames(&ctx, &mut app, 2);
    press_keys(
        &ctx,
        &mut app,
        egui::Key::O,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    assert_eq!(app.active_tab, 0, "the tab does not change");
    let output = frame(&ctx, &mut app, vec![]);
    assert!(
        painted(&output, paraview::NOTHING_TO_OPEN_PROBLEM),
        "{:?}",
        text_list(&output)
    );
    // Dismiss clears it.
    let output = click(&ctx, &mut app, &output, "Dismiss");
    assert!(app.project_banner.is_none());
    assert!(!painted(&output, paraview::NOTHING_TO_OPEN_PROBLEM));
}

/// S-05 hands the case's fields and its volume mesh to the viewer: the viewer's field list,
/// colour map and range are the ones the legend under the view reports; the image export
/// popover offers 1x/2x/4x and a transparent background.
#[test]
fn test_s05_fields_and_volume_mesh_reach_the_viewer() {
    let (dir, case_dir, mut app, ctx) = s05_app("s05-viewer-fields");
    write_reference_case(&case_dir);
    let output = open_s05(&ctx, &mut app, &[REFERENCE_P_SUMMARY]);
    let names: Vec<String> = app
        .post_viewport
        .viewer
        .fields()
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(names, ["p", "|U|"]);
    assert_eq!(
        app.post_viewport.viewer.settings.color_by,
        crate::viewer::ColorBy::Field(0)
    );
    let mut has_volume = app.post_viewport.viewer.has_volume_mesh();
    for _ in 0..200 {
        if has_volume {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
        has_volume = app.post_viewport.viewer.has_volume_mesh();
    }
    assert!(has_volume, "the volume mesh reaches the viewer");
    assert!(painted(
        &output,
        "Colour: p from 100.25 (low) to 101.35 (high) Pa"
    ));

    // Choosing |U| in the viewer moves the S-05 legend with it.
    app.post_viewport.viewer.select_field(1);
    let output = settled_with(&ctx, &mut app, TALL_WINDOW, &[]);
    assert_eq!(app.post_processing.color_field, "U");
    assert!(
        text_list(&output)
            .iter()
            .any(|t| t.starts_with("Colour: |U| from")),
        "{:?}",
        text_list(&output)
    );

    // A range set in the view is the range the legend reports.
    app.post_viewport.viewer.settings.auto_range = false;
    app.post_viewport.viewer.settings.mapping.min = 1.0;
    app.post_viewport.viewer.settings.mapping.max = 2.0;
    let output = settled_with(&ctx, &mut app, TALL_WINDOW, &[]);
    assert!(
        text_list(&output)
            .iter()
            .any(|t| t.starts_with("Colour: |U| from 1 (low) to 2 (high)")
                && t.ends_with("(range set in the view)")),
        "{:?}",
        text_list(&output)
    );

    // Image export options.
    let output = click_text_at(&ctx, &mut app, TALL_WINDOW, &output, "Image\u{2026}");
    for text in [
        "1\u{00D7}",
        "2\u{00D7}",
        "4\u{00D7}",
        "Transparent background",
    ] {
        assert!(
            painted(&output, text),
            "{text:?} in {:?}",
            text_list(&output)
        );
    }
    assert_eq!(app.post_viewport.viewer.export_options(), (2, false));
    let output = click_text_at(&ctx, &mut app, TALL_WINDOW, &output, "4\u{00D7}");
    let output = click_text_at(
        &ctx,
        &mut app,
        TALL_WINDOW,
        &output,
        "Transparent background",
    );
    assert_eq!(app.post_viewport.viewer.export_options(), (4, true));
    // No GPU in the test context: Save PNG… says so instead of opening the save dialog.
    click_text_at(&ctx, &mut app, TALL_WINDOW, &output, "Save PNG\u{2026}");
    let output = frame_at(&ctx, &mut app, TALL_WINDOW, vec![]);
    assert!(
        painted(&output, "Image export needs the GPU renderer."),
        "{:?}",
        text_list(&output)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
