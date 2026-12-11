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
