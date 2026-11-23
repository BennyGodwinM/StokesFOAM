//! Issue #177: a disabled control must not be a Tab stop.
//!
//! egui 0.28 gives Tab focus to a disabled widget and then drops it, which ends the Tab walk
//! (see `widgets/skippable.rs`). Every place the app disables a control goes through that module,
//! so this fails if a raw `add_enabled`, `add_enabled_ui`, `begin_disabled` or `set_enabled`
//! appears anywhere else in the shipped code of the app crate.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The shipped part of a file: everything before its inline `#[cfg(test)] mod`.
fn shipped(text: &str) -> &str {
    match text.find("\n#[cfg(test)]\nmod ") {
        Some(i) => &text[..i],
        None => text,
    }
}

const RAW: [&str; 5] = [
    ".add_enabled(",
    ".add_enabled_ui(",
    ".begin_disabled(",
    ".set_enabled(",
    "add_enabled_ui(ui",
];

#[test]
fn test_issue_177_no_raw_add_enabled_outside_the_skippable_helpers() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 20, "the scan found the app's sources");
    let mut offenders = Vec::new();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        // The helpers themselves, and test-only files.
        if name == "skippable.rs" || name == "tests.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        for (n, line) in shipped(&text).lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if RAW.iter().any(|raw| line.contains(raw)) {
                offenders.push(format!("{name}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a disabled control must go through widgets::skippable (add_enabled_skippable, \
         add_disabled_label, add_enabled_ui_behind_modal) so it is not a Tab stop:\n{}",
        offenders.join("\n")
    );
}
