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

    /// Converts a length entered in these units to meters.
    pub fn to_meters(self, value: f64) -> f64 {
        match self {
            Units::Millimeters => value * 1e-3,
            Units::Meters => value,
            Units::Inches => value * 0.0254,
        }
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

/// Writes `<dir>/<name>.stokesfoam.json` and returns its path.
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
}
