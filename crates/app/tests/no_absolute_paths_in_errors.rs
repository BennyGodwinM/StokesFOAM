//! Issue #151: no user-facing message in any crate embeds an absolute path. A path that reaches
//! a message is turned into a case-relative name (`post_processing::foam_files::case_relative`:
//! `constant/polyMesh/points`, `1000/p`) or a plain file name first, so shipped code never
//! formats a whole path into text. This scans the shipped (non-test) source of every crate for
//! the ways a path becomes text: `.display()`, `to_string_lossy`, and a `{:?}` / `{x:?}` of
//! something named like a path.
//!
//! A line that turns a path into text for a reason other than a message (a name used as a key, a
//! check on the raw text, a command argument) says so with a `// path-ok: <reason>` comment on
//! that line or the one above it. A `to_string_lossy` on a file *name* (`file_name()`,
//! `Component`) is a name, not a path, and needs no comment.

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

/// The shipped part of a source file: every line outside an item gated by `#[cfg(test)]` — a
/// `mod tests { .. }`, or a single test-only `fn`, `use` or `impl` anywhere in the file. A
/// `#[cfg(test)]` early in a file therefore hides only its own item, not the code after it.
/// The item ends at the first `}` line indented like the attribute (the source is rustfmt-ed),
/// or at its own `;` — braces inside strings and raw strings cannot end it early.
fn shipped_source(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut kept = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() != "#[cfg(test)]" {
            kept.push(lines[i]);
            i += 1;
            continue;
        }
        let attribute_indent = indent(lines[i]);
        i += 1;
        // Further attributes, then the item's first line.
        while i < lines.len() && lines[i].trim_start().starts_with("#[") {
            i += 1;
        }
        let Some(first) = lines.get(i) else { break };
        let first = first.trim_end();
        i += 1;
        let is_module =
            first.trim_start().starts_with("mod ") || first.trim_start().starts_with("pub mod ");
        if is_module && first.ends_with('{') {
            // An inline test module runs to the end of the file: a `}` at column 0 can sit inside
            // a multi-line string, so the module's own closing brace cannot be found by looking.
            break;
        }
        if first.ends_with(';') || first.ends_with('}') {
            continue; // `mod tests;`, `use ...;`, `fn f() {}`
        }
        while i < lines.len() {
            let line = lines[i];
            i += 1;
            if indent(line) == attribute_indent && line.trim_start().starts_with('}') {
                break;
            }
        }
    }
    kept.join("\n")
}

/// Whether a `{:?}` on line `n` formats something named like a path: the format string and the
/// arguments on the next two lines (a multi-line `format!` puts them there).
fn debug_formats_a_path(lines: &[&str], n: usize) -> bool {
    let line = lines[n];
    if !(line.contains("{:?}") || line.contains(":?}")) {
        return false;
    }
    if line.contains(":?}") && !line.contains("{:?}") {
        // `{name:?}` names its own argument.
        return names_a_path(line);
    }
    let window = lines[n..lines.len().min(n + 3)].join(" ");
    names_a_path(&window)
}

fn names_a_path(line: &str) -> bool {
    let lower = line.to_lowercase();
    ["path", "dir", "folder", "file"]
        .iter()
        .any(|w| lower.contains(w))
}

#[test]
fn test_issue_151_no_shipped_message_embeds_an_absolute_path() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files.len() > 50, "the scan found the crates' sources");
    let mut offenders = Vec::new();
    for path in files {
        // Test-only files (a `tests.rs` module, a `tests/` folder) are not shipped.
        if path.file_name().is_some_and(|n| n == "tests.rs")
            || path.components().any(|c| c.as_os_str() == "tests")
        {
            continue;
        }
        let source = shipped_source(&path);
        let lines: Vec<&str> = source.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            let previous = if n > 0 { lines[n - 1] } else { "" };
            let context = format!("{} {}", lines[n.saturating_sub(2)], previous);
            if line.contains("path-ok:") || previous.contains("path-ok:") {
                continue;
            }
            let as_text = line.contains(".display()")
                || (line.contains("to_string_lossy")
                    && !line.contains("file_name")
                    && !context.contains("file_name")
                    && !line.contains("Component::")
                    && !line.contains("as_os_str"))
                || debug_formats_a_path(&lines, n);
            if as_text {
                offenders.push(format!(
                    "{}:{}: {}",
                    path.strip_prefix(&crates).unwrap().display(),
                    n + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a user-facing message must name a file relative to the case or project (or just its \
         name), never a whole path. Name it with foam_files::case_relative or file_name(), or \
         mark a non-message use with `// path-ok: <reason>`:\n{}",
        offenders.join("\n")
    );
}
