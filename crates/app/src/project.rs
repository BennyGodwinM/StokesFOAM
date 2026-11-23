//! Project-file creation. TOR-01-SSU1p1F.
//!
//! The file is written crash-atomically (`project_store::atomic_write`, TOR-08-4IgNFBl); every
//! later save of the full `ProjectState` goes through the same write path.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Units {
    Millimeters,
    Meters,
    Inches,
}

impl Units {
    pub const ALL: [Units; 3] = [Units::Millimeters, Units::Meters, Units::Inches];

    /// Converts a length entered in these units to meters. Issue #38 review: the single source
    /// of truth is `meshing::case_writer::LengthUnit::to_metres` — the conversion the meshing
    /// case is written with — so the reference length (seeded from the chord) and the written
    /// geometry can never differ, not even by one ulp.
    pub fn to_meters(self, value: f64) -> f64 {
        meshing::case_writer::LengthUnit::from(self).to_metres(value)
    }
}

/// Issue #38: the meshing case writer's name for the project unit, so the case it writes
/// converts every length to metres.
impl From<Units> for meshing::case_writer::LengthUnit {
    fn from(units: Units) -> Self {
        match units {
            Units::Millimeters => Self::Millimetre,
            Units::Meters => Self::Metre,
            Units::Inches => Self::Inch,
        }
    }
}

const FORBIDDEN_NAME_CHARS: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// Why `name` cannot be used as a project file name (naming the fix), or `None` if it can.
/// The name becomes a file name, so path separators and reserved characters are rejected
/// rather than allowed to steer the write outside the chosen folder.
pub fn name_problem(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Some("Enter a project name.".to_string());
    }
    if trimmed
        .chars()
        .any(|c| FORBIDDEN_NAME_CHARS.contains(&c) || c.is_control())
        || trimmed.ends_with('.')
    {
        return Some(
            "Project names cannot contain \\ / : * ? \" < > | or end with a period. Remove those characters."
                .to_string(),
        );
    }
    None
}

impl std::fmt::Display for Units {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Units::Millimeters => "mm",
            Units::Meters => "m",
            Units::Inches => "in",
        };
        write!(f, "{s}")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub name: String,
    pub units: Units,
}

/// Writes `<dir>/<name>.stokesfoam.json` and returns its path. Never replaces an existing
/// project file (issue #138): a name already used in `dir` — compared as the file system does,
/// so `alpha` and `Alpha` collide on Windows — is an `AlreadyExists` error, and the existing
/// file is left exactly as it is.
pub fn create(dir: &Path, name: &str, units: Units) -> std::io::Result<PathBuf> {
    if let Some(problem) = name_problem(name) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            problem,
        ));
    }
    let name = name.trim();
    let project = Project {
        name: name.to_string(),
        units,
    };
    let path = dir.join(format!("{name}.stokesfoam.json"));
    if path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("a project named '{name}' already exists in this folder"),
        ));
    }
    let json = serde_json::to_string_pretty(&project)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    project_store::atomic_write::atomic_write(&path, json.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-SSU1p1F: creating a project writes a file with the chosen name, whose contents
    /// round-trip the name and unit system.
    #[test]
    fn test_create_writes_project_file_with_name_and_units() {
        let dir = std::env::temp_dir().join(format!("stokesfoam-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let path = create(&dir, "External Aero Study", Units::Millimeters).unwrap();
        assert!(path.exists());
        assert_eq!(
            path.file_name().unwrap(),
            "External Aero Study.stokesfoam.json"
        );

        let contents = std::fs::read_to_string(&path).unwrap();
        let project: Project = serde_json::from_str(&contents).unwrap();
        assert_eq!(project.name, "External Aero Study");
        assert_eq!(project.units, Units::Millimeters);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #138: creating a project whose name is already a project file in the folder is an
    /// `AlreadyExists` error that leaves the existing file byte-for-byte as it was — including
    /// a name that differs only in case, which is the same file on Windows.
    #[test]
    fn test_issue_138_create_never_overwrites_an_existing_project() {
        let dir = std::env::temp_dir().join(format!("stokesfoam-test-138-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = create(&dir, "Keep Me", Units::Meters).unwrap();
        // The saved project grows past the bare name/units file, as a real one does.
        std::fs::write(&path, "{\"saved\": \"edits that must survive\"}").unwrap();
        let before = std::fs::read(&path).unwrap();

        for (name, units) in [
            ("Keep Me", Units::Meters),
            ("  Keep Me  ", Units::Millimeters),
        ] {
            let err = create(&dir, name, units).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists, "{name:?}");
            assert!(
                err.to_string().contains("'Keep Me' already exists"),
                "{err}"
            );
            assert_eq!(std::fs::read(&path).unwrap(), before, "{name:?}");
        }
        #[cfg(windows)]
        {
            let err = create(&dir, "keep me", Units::Meters).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        // A different name is still created.
        assert!(create(&dir, "Keep Me Too", Units::Meters).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_create_rejects_path_traversal_names() {
        let dir = std::env::temp_dir().join(format!("stokesfoam-test-trav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for bad in ["..\\escape", "../escape", "a:b", ".."] {
            assert!(
                create(&dir, bad, Units::Meters).is_err(),
                "{bad} must be rejected"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_units_to_meters() {
        assert!((Units::Millimeters.to_meters(10.0) - 0.010).abs() < 1e-12);
        assert!((Units::Inches.to_meters(1.0) - 0.0254).abs() < 1e-12);
        assert_eq!(Units::Meters.to_meters(3.0), 3.0);
    }

    /// Issue #38 review: the project's conversion and the meshing case writer's are one table —
    /// bit-for-bit equal for every unit, including values where `* 1e-3` and `/ 1000` differ.
    #[test]
    fn test_issue_38_units_and_length_unit_agree_exactly() {
        use meshing::case_writer::LengthUnit;
        // 0.9 * 1e-3 != 0.9 / 1000 in f64: exactly the value a second table would get wrong.
        assert_ne!(0.9_f64 * 1e-3, 0.9_f64 / 1000.0);
        for units in Units::ALL {
            let unit = LengthUnit::from(units);
            for v in [0.9, 1.3, 1.8, 1.0, 7.0, 100.0, 1234.567, -2000.0, 39.37] {
                assert_eq!(
                    units.to_meters(v).to_bits(),
                    unit.to_metres(v).to_bits(),
                    "{units:?} {v}"
                );
            }
        }
        assert_eq!(Units::Millimeters.to_meters(0.9), 0.9 / 1000.0);
    }
}
