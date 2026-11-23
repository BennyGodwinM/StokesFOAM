//! Issue #151: no user-facing error in the meshing and post-processing crates embeds an absolute
//! path. A path that reaches a message is turned into a case-relative name by
//! `post_processing::foam_files::case_relative` (`constant/polyMesh/points`, `1000/p`) first, so
//! non-test code never formats `Path::display()` into text. This scans the shipped (non-test)
//! source of both crates for `.display()`.

use std::path::Path;

fn shipped_source(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    // Everything from the first `#[cfg(test)]` line on is test code.
    match text.find("\n#[cfg(test)]") {
        Some(i) => text[..i].to_string(),
        None => text,
    }
}

#[test]
fn test_issue_151_no_shipped_error_embeds_an_absolute_path() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut offenders = Vec::new();
    for krate in ["meshing", "post-processing"] {
        let dir = root.join(krate).join("src");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            for (n, line) in shipped_source(&path).lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                if line.contains(".display()") {
                    offenders.push(format!(
                        "{}:{}: {}",
                        path.file_name().unwrap().to_string_lossy(),
                        n + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "user-facing errors must name files relative to the case (foam_files::case_relative), \
         never with Path::display():\n{}",
        offenders.join("\n")
    );
}
