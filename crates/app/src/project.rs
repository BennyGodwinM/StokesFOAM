//! Minimal project-file creation. TOR-01-SSU1p1F.
//!
//! This is a plain write, not yet atomic or autosaved — that machinery
//! (`crates/project-store/`) is Epic l44GpCB's (Reliability). This epic's anchor only needs a
//! project file to exist after "Create"; l44GpCB wraps this with atomicity and autosave later.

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
    let project = Project {
        name: name.to_string(),
        units,
    };
    let path = dir.join(format!("{name}.stokesfoam.json"));
    let json = serde_json::to_string_pretty(&project)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(&path, json)?;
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
}
