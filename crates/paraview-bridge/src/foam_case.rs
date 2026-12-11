//! The case as ParaView sees it: the `<case>.foam` marker file its OpenFOAM reader opens, the
//! time directories the run wrote, whether results are reconstructed or only decomposed, and
//! the boundary patch names.

use std::io;
use std::path::{Path, PathBuf};

/// The marker file name for `case_dir`: `<folder name>.foam`, with any character outside
/// `[A-Za-z0-9._-]` replaced by `_` (the marker's name is only a label; a plain name keeps
/// every ParaView version and shell happy). `case.foam` if the folder has no usable name.
pub fn marker_name(case_dir: &Path) -> String {
    let stem: String = case_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned()) // path-ok: only the folder's own name
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = stem.trim_matches('.');
    if stem.is_empty() {
        "case.foam".to_string()
    } else {
        format!("{stem}.foam")
    }
}

/// Makes sure `<case>/<name>.foam` exists (an empty file — ParaView's reader only needs its
/// folder) and returns its path. An existing marker of any name ending in `.foam` is reused,
/// so a user's own `paraFoam -touch` marker is not duplicated. Never overwrites a file.
pub fn ensure_marker(case_dir: &Path) -> io::Result<PathBuf> {
    if let Some(existing) = existing_marker(case_dir) {
        return Ok(existing);
    }
    let path = case_dir.join(marker_name(case_dir));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(_) => Ok(path),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(path),
        Err(e) => Err(e),
    }
}

/// A `.foam` marker already in the case folder (the alphabetically first), if any.
pub fn existing_marker(case_dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(case_dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "foam"))
        .collect();
    found.sort();
    found.into_iter().next()
}

/// A time directory name as a number (`0`, `0.5`, `1e-05`, `100`); `None` for anything else.
pub fn time_value(name: &str) -> Option<f64> {
    if name.is_empty() || !name.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        return None;
    }
    name.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The time directories in `dir` (a case root or one `processor*` folder), sorted by value,
/// as `(name, value)`. Only folders that hold at least one file count, so an empty folder a
/// solver is about to fill is not listed yet.
pub fn time_dirs(dir: &Path) -> Vec<(String, f64)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut times: Vec<(String, f64)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned(); // path-ok: a folder name
            let value = time_value(&name)?;
            let has_files = std::fs::read_dir(e.path())
                .map(|mut d| d.next().is_some())
                .unwrap_or(false);
            has_files.then_some((name, value))
        })
        .collect();
    times.sort_by(|a, b| a.1.total_cmp(&b.1));
    times
}

/// How a case's results are laid out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaseLayout {
    /// Result times at the case root (excluding `0`).
    pub reconstructed_times: Vec<f64>,
    /// Result times in `processor0` (excluding `0`); empty when not decomposed.
    pub decomposed_times: Vec<f64>,
    /// How many `processor*` folders there are.
    pub processors: usize,
    /// Whether `0/` exists with files (initial conditions).
    pub has_zero: bool,
}

impl CaseLayout {
    pub fn read(case_dir: &Path) -> Self {
        let root = time_dirs(case_dir);
        let has_zero = root.iter().any(|t| t.1 == 0.0);
        let processors = std::fs::read_dir(case_dir)
            .map(|d| {
                d.filter_map(Result::ok)
                    .filter(|e| {
                        e.path().is_dir()
                            && e.file_name()
                                .to_string_lossy()
                                .strip_prefix("processor")
                                .is_some_and(|n| {
                                    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
                                })
                    })
                    .count()
            })
            .unwrap_or(0);
        let results = |t: Vec<(String, f64)>| -> Vec<f64> {
            t.into_iter().map(|t| t.1).filter(|v| *v != 0.0).collect()
        };
        Self {
            reconstructed_times: results(root),
            decomposed_times: if processors > 0 {
                results(time_dirs(&case_dir.join("processor0")))
            } else {
                Vec::new()
            },
            processors,
            has_zero,
        }
    }

    pub fn is_decomposed(&self) -> bool {
        self.processors > 0
    }

    /// The case type ParaView should read by default: reconstructed when the root has
    /// results at least as new as the processors', else decomposed.
    pub fn default_case_type(&self) -> crate::view::CaseType {
        let latest = |v: &[f64]| v.iter().copied().reduce(f64::max);
        match (
            latest(&self.reconstructed_times),
            latest(&self.decomposed_times),
        ) {
            (_, None) => crate::view::CaseType::Reconstructed,
            (None, Some(_)) => crate::view::CaseType::Decomposed,
            (Some(r), Some(d)) if d > r => crate::view::CaseType::Decomposed,
            _ => crate::view::CaseType::Reconstructed,
        }
    }

    /// The result times of `case_type`.
    pub fn times(&self, case_type: crate::view::CaseType) -> &[f64] {
        match case_type {
            crate::view::CaseType::Reconstructed => &self.reconstructed_times,
            crate::view::CaseType::Decomposed => &self.decomposed_times,
        }
    }
}

/// The boundary patch names in `constant/polyMesh/boundary` (empty when unreadable).
pub fn patch_names(case_dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(case_dir.join("constant/polyMesh/boundary")) else {
        return Vec::new();
    };
    parse_boundary_names(&text)
}

/// The patch names of a `boundary` file's list: each word followed by `{` at the list's top
/// level.
pub fn parse_boundary_names(text: &str) -> Vec<String> {
    // Drop comments, then the FoamFile header block.
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '/' && chars.peek() == Some(&'/') {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            clean.push('\n');
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut prev = ' ';
            for c in chars.by_ref() {
                if prev == '*' && c == '/' {
                    break;
                }
                prev = c;
            }
        } else {
            clean.push(c);
        }
    }
    let body = match clean.find("FoamFile") {
        Some(at) => match clean[at..].find('}') {
            Some(end) => &clean[at + end + 1..],
            None => return Vec::new(),
        },
        None => clean.as_str(),
    };
    let Some(open) = body.find('(') else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut depth = 0usize;
    let mut word = String::new();
    let mut last_word = String::new();
    for c in body[open + 1..].chars() {
        match c {
            '{' => {
                if depth == 0 {
                    let name = if word.is_empty() { &last_word } else { &word };
                    if !name.is_empty() {
                        names.push(name.clone());
                    }
                    word.clear();
                    last_word.clear();
                }
                depth += 1;
            }
            '}' => depth = depth.saturating_sub(1),
            ')' if depth == 0 => break,
            c if depth == 0 && c.is_whitespace() => {
                if !word.is_empty() {
                    last_word = std::mem::take(&mut word);
                }
            }
            c if depth == 0 => word.push(c),
            _ => {}
        }
    }
    names.retain(|n| crate::view::is_safe_name(n));
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sf-pv-case-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_marker_name_is_plain() {
        assert_eq!(marker_name(Path::new("/x/pitzDaily")), "pitzDaily.foam");
        assert_eq!(marker_name(Path::new("/x/my case (2)")), "my_case__2_.foam");
        assert_eq!(marker_name(Path::new("/")), "case.foam");
    }

    #[test]
    fn test_ensure_marker_creates_once_and_reuses_existing() {
        let dir = temp("marker");
        let case = dir.join("wing");
        std::fs::create_dir_all(&case).unwrap();
        let m = ensure_marker(&case).unwrap();
        assert_eq!(m, case.join("wing.foam"));
        assert!(m.exists());
        assert_eq!(ensure_marker(&case).unwrap(), m);
        // A user's own marker wins.
        std::fs::remove_file(&m).unwrap();
        std::fs::write(case.join("a.foam"), b"").unwrap();
        assert_eq!(ensure_marker(&case).unwrap(), case.join("a.foam"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_time_values_and_layout() {
        assert_eq!(time_value("0.5"), Some(0.5));
        assert_eq!(time_value("1e-05"), Some(1e-05));
        assert_eq!(time_value("constant"), None);
        assert_eq!(time_value("inf"), None);
        assert_eq!(time_value("processor0"), None);

        let case = temp("layout");
        for t in [
            "0",
            "100",
            "50",
            "processor0/0",
            "processor0/200",
            "processor1/200",
        ] {
            std::fs::create_dir_all(case.join(t)).unwrap();
            std::fs::write(case.join(t).join("p"), b"x").unwrap();
        }
        std::fs::create_dir_all(case.join("300")).unwrap(); // empty: not yet written
        let layout = CaseLayout::read(&case);
        assert_eq!(layout.reconstructed_times, vec![50.0, 100.0]);
        assert_eq!(layout.decomposed_times, vec![200.0]);
        assert_eq!(layout.processors, 2);
        assert!(layout.has_zero && layout.is_decomposed());
        assert_eq!(
            layout.default_case_type(),
            crate::view::CaseType::Decomposed,
            "processors are newer"
        );
        let _ = std::fs::remove_dir_all(&case);
    }

    #[test]
    fn test_boundary_names() {
        let text = r#"
FoamFile { version 2.0; format ascii; class polyBoundaryMesh; object boundary; }
// comment ( with ) { braces }
3
(
    inlet
    {
        type            patch;
        nFaces          8;
    }
    /* block
       comment */
    outlet { type patch; nFaces 8; }
    lowerWall
    {
        type wall;
        inGroups 1(wall);
    }
)
"#;
        assert_eq!(
            parse_boundary_names(text),
            vec!["inlet", "outlet", "lowerWall"]
        );
    }
}
