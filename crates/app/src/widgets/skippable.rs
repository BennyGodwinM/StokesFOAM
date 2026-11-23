//! Issue #177: disabled controls that do not trap the Tab key.
//!
//! egui 0.28 hands Tab focus to a disabled widget and then drops it (`Context::create_widget`
//! calls `interested_in_focus` before it looks at `enabled`, and then `surrender_focus`es a
//! disabled widget), so the Tab that lands on a disabled button leaves nothing focused and the
//! walk starts again from the menu bar: every control after it, in the Geometry Workspace the Log
//! panel and the panel gutters, is out of reach going forward (WCAG 2.1.2, 2.4.3). Every place the
//! app disables something goes through this module, and `tests/no_raw_add_enabled.rs` fails if a
//! raw `add_enabled` / `add_enabled_ui` appears anywhere else. A disabled control is still drawn
//! disabled and still announced as disabled (its accessibility node says so); it is only not a
//! Tab stop. When egui is upgraded, re-check whether the behaviour is fixed upstream (the issue
//! recording it is linked from the PR) and, if it is, these can go back to plain `add_enabled`.

/// `ui.add_enabled(enabled, button)`, except that a disabled button is not a Tab stop: it gets a
/// sense that cannot take focus (`Sense::hover`), so Tab steps over it as it would over a label.
pub fn add_enabled_skippable(
    ui: &mut egui::Ui,
    enabled: bool,
    button: egui::Button<'_>,
) -> egui::Response {
    if enabled {
        ui.add(button)
    } else {
        ui.add_enabled(false, button.sense(egui::Sense::hover()))
    }
}

/// A disabled label (the workflow bar's tabs that cannot be opened yet). A label has no focusable
/// sense, so this is plain `add_enabled(false, ..)`; it lives here so the one place the app calls
/// `add_enabled` is this module.
pub fn add_disabled_label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add_enabled(false, egui::Label::new(text))
}

/// Draws `add_contents` disabled while a modal dialog is open (`modal_open`), and normally
/// otherwise. This is the only use of a disabled group in the app, and it cannot trap Tab: while
/// a modal is open the app routes Tab inside the dialog (`filter_modal_input`), so egui's own Tab
/// walk never runs over the disabled group behind it.
pub fn add_enabled_ui_behind_modal<R>(
    ui: &mut egui::Ui,
    modal_open: bool,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.add_enabled_ui(!modal_open, add_contents)
}
