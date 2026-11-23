//! Issues #84 / #134: the marker a parallel run's `reconstructPar` leaves in the case folder
//! while it is writing the final time at the case root, and the check that tells a complete root
//! time from a half-written one.
//!
//! `reconstructPar -latestTime -newTimes` skips a time that already exists at the root, so a
//! reconstruct that was stopped or crashed part-way must never leave its half-written time to be
//! read as a result (Post-Processing) or skipped (the next reconstruct). The marker names that
//! time while it is incomplete; `run-control` writes and clears it.

use std::path::{Path, PathBuf};

/// The file in the case folder that names the final time a running reconstruct is writing at
/// the case root. It exists only between the start of `reconstructPar` and its successful end.
pub const MARKER: &str = ".stokesfoam-reconstructing";

/// The time the marker names: a plain number, nothing else (the marker's text is never used as a
/// path unless it parses as a finite number).
pub fn marked_time(case_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(case_dir.join(MARKER)).ok()?;
    let time = text.trim();
    time.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|_| time.to_string())
}

/// Every file under `dir`, as `/`-separated paths relative to it.
fn files_under(dir: &Path) -> Vec<(String, PathBuf)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if let Ok(rel) = path.strip_prefix(root) {
                let name = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((name, path));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out
}

/// Whether the file ends with OpenFOAM's closing comment line (`// ***…`), which a file that
/// was cut off while being written does not have.
fn has_footer(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    let start = len.saturating_sub(256);
    let mut tail = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_err() || file.read_to_end(&mut tail).is_err() {
        return false;
    }
    String::from_utf8_lossy(&tail).contains("// ****")
}

/// Whether `case_dir/<time>` is a whole reconstruction of `processor0/<time>`: every file of the
/// processor copy (subfolders such as `uniform/` included) exists in it, and every field file
/// that ends with OpenFOAM's footer in the processor copy does so here too. A folder with a
/// missing file or a cut-off file is not complete. `false` when either folder is absent.
pub fn time_folder_is_complete(case_dir: &Path, time: &str) -> bool {
    let root = case_dir.join(time);
    let processor = case_dir.join("processor0").join(time);
    if !root.is_dir() || !processor.is_dir() {
        return false;
    }
    let wanted = files_under(&processor);
    if wanted.is_empty() {
        return false;
    }
    wanted.iter().all(|(name, processor_file)| {
        let at_root = root.join(name);
        at_root.is_file() && (!has_footer(processor_file) || has_footer(&at_root))
    })
}

/// The time the marker names when that root time is not (or not verifiably) complete — what
/// Post-Processing must not show as a result. `None` when there is no marker, or the marked
/// time is a whole reconstruction (a stale marker, e.g. after a crash and a by-hand
/// `reconstructPar`).
pub fn incomplete_marked_time(case_dir: &Path) -> Option<String> {
    let time = marked_time(case_dir)?;
    if time_folder_is_complete(case_dir, &time) {
        None
    } else {
        Some(time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "stokesfoam-marker-test-{label}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    const WHOLE: &str = "FoamFile {}\n\n// ************************************************ //\n";

    #[test]
    fn test_marked_time_is_only_ever_a_number() {
        let d = dir("number");
        assert_eq!(marked_time(&d), None);
        write(&d.join(MARKER), "../system");
        assert_eq!(marked_time(&d), None);
        write(&d.join(MARKER), "0.75\n");
        assert_eq!(marked_time(&d).as_deref(), Some("0.75"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Issue #134: a time cut off part-way (a file missing, or a file without its footer) is
    /// incomplete; the same time whole — a by-hand reconstruct after a crash — is not, so a
    /// stale marker neither blocks Post-Processing nor causes a whole time to be discarded.
    #[test]
    fn test_issue_134_complete_and_incomplete_root_times() {
        let d = dir("complete");
        write(&d.join(MARKER), "60");
        for f in ["U", "p", "uniform/time"] {
            write(&d.join("processor0/60").join(f), WHOLE);
            write(&d.join("processor1/60").join(f), WHOLE);
        }
        assert!(!time_folder_is_complete(&d, "60"), "no root time yet");
        write(&d.join("60/U"), WHOLE);
        assert_eq!(
            incomplete_marked_time(&d).as_deref(),
            Some("60"),
            "files missing"
        );
        write(&d.join("60/p"), "FoamFile {}\n(1 2 3");
        write(&d.join("60/uniform/time"), WHOLE);
        assert_eq!(
            incomplete_marked_time(&d).as_deref(),
            Some("60"),
            "p cut off"
        );
        write(&d.join("60/p"), WHOLE);
        assert!(time_folder_is_complete(&d, "60"));
        assert_eq!(
            incomplete_marked_time(&d),
            None,
            "whole: the marker is stale"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
