//! Presets (UIX-37 "tinker with the presets"): named value sets for mesh resolution and
//! layers, discretisation schemes, inflow turbulence and the convergence rule.
//!
//! - `model`: the preset TOML form and its validation (named errors, never a crash).
//! - `library`: built-in presets (read-only resources) and the user's own (config folder).
//! - `apply`: what a preset changes on a screen (the diff), applying it, capturing values.
//! - `ui`: the picker, its diff dialog and the Presets… menu.

pub mod apply;
pub mod library;
pub mod model;
pub mod ui;

pub use library::PresetLibrary;
pub use model::{Preset, PresetError, PresetKind, PresetValues};
pub use ui::{picker, PickerOutcome};

use std::sync::{Arc, Mutex};

/// What the picker shows when the values on screen match no preset; no preset may use it.
pub const CUSTOM_NAME: &str = "Custom";

/// The library every picker reads, shared through the egui context.
pub type SharedLibrary = Arc<Mutex<PresetLibrary>>;

fn library_id() -> egui::Id {
    egui::Id::new("stokesfoam.presets.library")
}

/// Makes `library` the one the pickers use (the app does this once at start).
pub fn install(ctx: &egui::Context, library: SharedLibrary) {
    ctx.data_mut(|d| d.insert_temp(library_id(), library));
}

/// The installed library; a built-in-only one (nothing written) if none was installed.
pub fn library(ctx: &egui::Context) -> SharedLibrary {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(library_id(), || {
            Arc::new(Mutex::new(PresetLibrary::builtin_only()))
        })
        .clone()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_custom_name_matches_the_picker_label() {
        assert_eq!(super::CUSTOM_NAME, crate::help::ui_text("presets.custom"));
    }
}
