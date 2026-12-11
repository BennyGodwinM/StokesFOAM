//! The user-visible text of the help panel, the expert controls and the preset picker, read
//! from `crates/app/resources/help/ui.toml` (CLAUDE.md: user-visible text lives in resource
//! files).

use std::collections::BTreeMap;
use std::sync::OnceLock;

const SOURCE: &str = include_str!("../../resources/help/ui.toml");

#[derive(serde::Deserialize)]
struct UiFile {
    text: BTreeMap<String, String>,
}

fn table() -> &'static BTreeMap<String, String> {
    static TABLE: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    TABLE.get_or_init(|| match toml::from_str::<UiFile>(SOURCE) {
        Ok(file) => file.text,
        Err(e) => {
            tracing::error!("help text file ui.toml is unreadable ({e}); showing keys");
            BTreeMap::new()
        }
    })
}

/// The text for `key`. A missing key shows the key itself (a build defect the tests catch,
/// never a crash).
pub fn ui_text(key: &str) -> &str {
    match table().get(key) {
        Some(text) => text.as_str(),
        None => {
            tracing::warn!("no help text for key '{key}'");
            // Leaked once per missing key at most in practice; keys are compile-time literals.
            Box::leak(key.to_string().into_boxed_str())
        }
    }
}

/// `ui_text(key)` with each `{name}` replaced by its value.
pub fn ui_fmt(key: &str, args: &[(&str, &str)]) -> String {
    let mut text = ui_text(key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key passed to ui_text / ui_fmt in the help and preset modules exists.
    #[test]
    fn test_every_ui_text_key_used_in_code_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        let mut used = 0;
        for file in crate::help::tests_support::rust_files(&root) {
            let text = std::fs::read_to_string(&file).unwrap();
            for marker in ["ui_text(\"", "ui_fmt(\""] {
                for (i, _) in text.match_indices(marker) {
                    let rest = &text[i + marker.len()..];
                    let key = &rest[..rest.find('"').unwrap()];
                    used += 1;
                    if !table().contains_key(key) {
                        missing.push(format!("{}: {key}", file.display()));
                    }
                }
            }
        }
        assert!(used > 20, "found only {used} keys in use");
        assert!(missing.is_empty(), "missing ui.toml keys: {missing:?}");
    }

    #[test]
    fn test_ui_fmt_fills_placeholders() {
        assert_eq!(
            ui_fmt("presets.applied", &[("name", "Fine")]),
            "Applied 'Fine'. Undo (Ctrl+Z) reverts it."
        );
    }
}
