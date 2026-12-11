//! Contextual help, expert mode and the dictionary preview (BAS-13, UIX-04, UIX-22, UIX-37).
//!
//! - **Info icons** (`info`, `label_with_info`): a focusable ⓘ next to a field, metric or
//!   setting. Hover or keyboard focus shows a short explanation (what it is, unit, typical
//!   values, effect); click or Enter opens the help panel at that topic.
//! - **Help panel** (`panel::HelpPanel`): a right side panel F1 toggles, opening on the current
//!   screen's topic: what it does, how to choose (with a typical-values table), theory, the
//!   OpenFOAM entry, related topics, and a link to the user-guide section (opened only when
//!   clicked; the bundled guide first, else the published site).
//! - **Expert mode** (`expert`): a persisted toggle that shows advanced options with their
//!   OpenFOAM dictionary names and each screen's dictionary preview; per-section "Show
//!   advanced" does the same for one section. Hidden by default (UIX-37).
//!
//! Every help id in code is written `hid!(<id literal>)`, so a test can check each one exists.

pub mod catalog;
pub mod components;
pub mod expert;
pub mod hooks;
pub mod panel;
pub mod preview;
pub mod strings;
pub mod widgets;

pub use catalog::{catalog, HelpTopic};
pub use expert::{advanced_section, expert_on, set_expert};
pub use strings::{ui_fmt, ui_text};
pub use widgets::{dict_rows, field_help, info, label_with_info};

/// Marks a help topic id in code: expands to the string literal. The tests read every
/// `hid!(<id literal>)` in `crates/app/src` and check the topic exists.
#[macro_export]
macro_rules! hid {
    ($id:literal) => {
        $id
    };
}

/// The memory key an info icon writes its topic to when clicked; the help panel reads and
/// clears it each frame.
fn requested_topic_id() -> egui::Id {
    egui::Id::new("stokesfoam.help.requested_topic")
}

/// Asks the help panel to open at `topic` (from an info icon, a link, a screen).
pub fn request_topic(ctx: &egui::Context, topic: &str) {
    ctx.data_mut(|d| d.insert_temp(requested_topic_id(), topic.to_string()));
}

/// The topic requested since the panel last looked, if any (taken).
pub fn take_requested_topic(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(requested_topic_id()))
}

/// The help topic for a Mesh Check row, by the row name the quality parser gives it.
pub fn quality_topic(check: &str) -> &'static str {
    let name = check.trim().to_ascii_lowercase();
    match () {
        _ if name.starts_with("non-orthogonality") => hid!("quality.non_orthogonality"),
        _ if name.starts_with("skewness") => hid!("quality.skewness"),
        _ if name.starts_with("aspect ratio") => hid!("quality.aspect_ratio"),
        _ if name.starts_with("min volume") => hid!("quality.min_volume"),
        _ if name.starts_with("volume ratio") => hid!("quality.volume_ratio"),
        _ if name.starts_with("face tets") => hid!("quality.face_tets"),
        _ if name.starts_with("cell determinant") => hid!("quality.cell_determinant"),
        _ if name.starts_with("concave cells") => hid!("quality.concave_cells"),
        _ if name.starts_with("interpolation weight") => hid!("quality.interpolation_weight"),
        _ if name.starts_with("named patches") => hid!("quality.named_patches"),
        _ => hid!("quality.other_checks"),
    }
}

/// The screen topic F1 opens on each workflow tab (0 Geometry … 5 History & Trust).
pub fn screen_topic(tab: usize) -> &'static str {
    match tab {
        0 => hid!("screen.geometry"),
        1 => hid!("screen.mesh"),
        2 => hid!("screen.case_setup"),
        3 => hid!("screen.run"),
        4 => hid!("screen.post"),
        _ => hid!("screen.history"),
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use std::path::{Path, PathBuf};

    /// Every `.rs` file under `dir`.
    pub fn rust_files(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every help id the code references (`hid!(<id literal>)`) has a topic.
    #[test]
    fn test_every_help_id_referenced_in_code_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let catalog = catalog::HelpCatalog::parse(catalog::SOURCES).unwrap();
        let mut missing = Vec::new();
        let mut used = std::collections::BTreeSet::new();
        for file in tests_support::rust_files(&root) {
            let text = std::fs::read_to_string(&file).unwrap();
            for (i, _) in text.match_indices("hid!(\"") {
                let rest = &text[i + 6..];
                let id = &rest[..rest.find('"').unwrap()];
                used.insert(id.to_string());
                if catalog.get(id).is_none() {
                    missing.push(format!("{}: {id}", file.display()));
                }
            }
        }
        assert!(
            used.len() >= 40,
            "only {} help ids used in code",
            used.len()
        );
        assert!(missing.is_empty(), "help ids with no topic: {missing:?}");
    }

    #[test]
    fn test_every_tab_has_a_screen_topic() {
        for tab in 0..6 {
            assert!(catalog().get(screen_topic(tab)).is_some(), "tab {tab}");
        }
    }
}
