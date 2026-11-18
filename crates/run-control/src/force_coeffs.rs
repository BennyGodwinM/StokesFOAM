//! Tails the `forceCoeffs` function object's output file for live Cl/Cd/Cm plotting.
//! TOR-04-PAzJ5Rl.
//!
//! The two OpenFOAM distributions this project targets name and lay out this file differently:
//! OpenFOAM 11 writes `forceCoeffs.dat` with columns `Time Cm Cd Cl Cl(f) Cl(r)`; ESI OpenFOAM
//! v2406 writes `coefficient.dat` with columns `Time Cd Cs Cl CmRoll CmPitch CmYaw ...` (no
//! single `Cm` column — the aircraft pitching moment is `CmPitch`). Both layouts are documented
//! here from OpenFOAM's published function-object documentation, not confirmed against a real
//! run of either distribution in this session — that confirmation is the project's own
//! nightly/weekly validation gate (mirrors `residual.rs`'s own disclaimer for the same
//! convention). `ForceCoeffsFileFormat::detect` picks the layout from the file's name.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForceCoeffSample {
    pub iteration: u32,
    pub cl: f64,
    pub cd: f64,
    pub cm: f64,
}

/// Which OpenFOAM distribution's forceCoeffs output layout a file uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForceCoeffsFileFormat {
    /// OpenFOAM 11's `forceCoeffs.dat`: `Time Cm Cd Cl Cl(f) Cl(r)`.
    OpenFoam11,
    /// ESI OpenFOAM v2406's `coefficient.dat`: `Time Cd Cs Cl CmRoll CmPitch CmYaw ...` — read
    /// here as if `Cm` were `CmPitch`, the aerodynamic pitching moment OpenFOAM 11's plain `Cm`
    /// column also means.
    Esi,
}

impl ForceCoeffsFileFormat {
    /// Detected from the file's name. Any name other than `forceCoeffs.dat` (including the
    /// expected `coefficient.dat`) is treated as the ESI layout.
    pub fn detect(path: &Path) -> Self {
        match path.file_name().and_then(|n| n.to_str()) {
            Some("forceCoeffs.dat") => ForceCoeffsFileFormat::OpenFoam11,
            _ => ForceCoeffsFileFormat::Esi,
        }
    }
}

/// Parses every data row in a `forceCoeffs`/`coefficient` output file's text, using `format`'s
/// column layout.
pub fn parse_force_coeffs_text(text: &str, format: ForceCoeffsFileFormat) -> Vec<ForceCoeffSample> {
    let min_cols = match format {
        ForceCoeffsFileFormat::OpenFoam11 => 4,
        ForceCoeffsFileFormat::Esi => 6,
    };
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < min_cols {
                return None;
            }
            let time: f64 = cols[0].parse().ok()?;
            let (cm, cd, cl) = match format {
                // Time Cm Cd Cl ...
                ForceCoeffsFileFormat::OpenFoam11 => (
                    cols[1].parse().ok()?,
                    cols[2].parse().ok()?,
                    cols[3].parse().ok()?,
                ),
                // Time Cd Cs Cl CmRoll CmPitch CmYaw ...
                ForceCoeffsFileFormat::Esi => (
                    cols[5].parse().ok()?,
                    cols[1].parse().ok()?,
                    cols[3].parse().ok()?,
                ),
            };
            Some(ForceCoeffSample {
                iteration: time as u32,
                cl,
                cd,
                cm,
            })
        })
        .collect()
}

/// Reads and parses whichever forceCoeffs output file is at `path`, auto-detecting its column
/// layout from the file name (see the module doc).
pub fn read_force_coeffs_samples(path: &Path) -> Option<Vec<ForceCoeffSample>> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(parse_force_coeffs_text(
        &text,
        ForceCoeffsFileFormat::detect(path),
    ))
}

/// Finds the forceCoeffs function object's output file under `case_dir/postProcessing`. Real
/// OpenFOAM nests it under `postProcessing/<functionObjectName>/<startTime>/<file>`; this walks
/// for a file named either `coefficient.dat` (ESI OpenFOAM v2406) or `forceCoeffs.dat`
/// (OpenFOAM 11).
pub fn find_force_coeffs_file(case_dir: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path) -> Option<PathBuf> {
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path) {
                    return Some(found);
                }
            } else if matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("coefficient.dat") | Some("forceCoeffs.dat")
            ) {
                return Some(path);
            }
        }
        None
    }
    walk(&case_dir.join("postProcessing"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitoredQuantity {
    Cl,
    Cd,
    Cm,
}

impl MonitoredQuantity {
    pub fn label(&self) -> &'static str {
        match self {
            MonitoredQuantity::Cl => "Cl",
            MonitoredQuantity::Cd => "Cd",
            MonitoredQuantity::Cm => "Cm",
        }
    }

    pub fn value(&self, sample: &ForceCoeffSample) -> f64 {
        match self {
            MonitoredQuantity::Cl => sample.cl,
            MonitoredQuantity::Cd => sample.cd,
            MonitoredQuantity::Cm => sample.cm,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-04-PAzJ5Rl: OpenFOAM 11's `forceCoeffs.dat` layout (`Time Cm Cd Cl Cl(f) Cl(r)`)
    /// parses into exactly matching samples, with the extra trailing columns simply ignored.
    #[test]
    fn test_parse_openfoam11_layout() {
        let text = "\
# Time Cm Cd Cl Cl(f) Cl(r)
1 0.01 0.023 0.045 0.02 0.025
2 0.012 0.021 0.047 0.021 0.026
";
        let samples = parse_force_coeffs_text(text, ForceCoeffsFileFormat::OpenFoam11);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].iteration, 1);
        assert_eq!(samples[0].cm, 0.01);
        assert_eq!(samples[0].cd, 0.023);
        assert_eq!(samples[0].cl, 0.045);
        assert_eq!(samples[1].iteration, 2);
        assert_eq!(samples[1].cl, 0.047);
    }

    /// TOR-04-PAzJ5Rl: ESI OpenFOAM v2406's `coefficient.dat` layout
    /// (`Time Cd Cs Cl CmRoll CmPitch CmYaw`) is parsed with `Cm` read from `CmPitch`, not from
    /// the OpenFOAM 11 column position.
    #[test]
    fn test_parse_esi_layout() {
        let text = "\
# Time Cd Cs Cl CmRoll CmPitch CmYaw
1 0.023 0.0 0.045 0.0 0.01 0.0
2 0.021 0.0 0.047 0.0 0.012 0.0
";
        let samples = parse_force_coeffs_text(text, ForceCoeffsFileFormat::Esi);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].iteration, 1);
        assert_eq!(samples[0].cd, 0.023);
        assert_eq!(samples[0].cl, 0.045);
        assert_eq!(samples[0].cm, 0.01, "Cm must come from CmPitch, not CmRoll");
        assert_eq!(samples[1].cm, 0.012);
    }

    /// `detect` picks OpenFOAM 11's layout only for the exact `forceCoeffs.dat` name; any other
    /// name (including the expected `coefficient.dat`) is treated as the ESI layout.
    #[test]
    fn test_detect_format_from_file_name() {
        assert_eq!(
            ForceCoeffsFileFormat::detect(Path::new("case/postProcessing/f/0/forceCoeffs.dat")),
            ForceCoeffsFileFormat::OpenFoam11
        );
        assert_eq!(
            ForceCoeffsFileFormat::detect(Path::new("case/postProcessing/f/0/coefficient.dat")),
            ForceCoeffsFileFormat::Esi
        );
    }

    /// `read_force_coeffs_samples` auto-detects the format from the real file name on disk.
    #[test]
    fn test_read_force_coeffs_samples_detects_format_from_real_file() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-force-coeffs-detect-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("forceCoeffs.dat");
        std::fs::write(&path, "# Time Cm Cd Cl\n1 0.01 0.02 0.03\n").unwrap();

        let samples = read_force_coeffs_samples(&path).expect("should read");
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].cm, 0.01);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `find_force_coeffs_file` walks nested postProcessing directories to find either the ESI
    /// or the OpenFOAM 11 output file name, mirroring the real nested
    /// `<functionObjectName>/<startTime>/<file>` layout.
    #[test]
    fn test_find_force_coeffs_file_walks_nested_directories() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-force-coeffs-find-test-{}",
            std::process::id()
        ));
        let nested = dir.join("postProcessing/forceCoeffs1/0");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("coefficient.dat"), "# header\n1 0.0 0.0 0.0\n").unwrap();

        let found = find_force_coeffs_file(&dir).expect("should find the file");
        assert_eq!(found, nested.join("coefficient.dat"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_find_force_coeffs_file_also_finds_openfoam11_name() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-force-coeffs-find-of11-test-{}",
            std::process::id()
        ));
        let nested = dir.join("postProcessing/forceCoeffs1/0");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("forceCoeffs.dat"), "# header\n1 0.0 0.0 0.0\n").unwrap();

        let found = find_force_coeffs_file(&dir).expect("should find the file");
        assert_eq!(found, nested.join("forceCoeffs.dat"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_find_force_coeffs_file_returns_none_when_absent() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-force-coeffs-missing-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(find_force_coeffs_file(&dir), None);
    }

    #[test]
    fn test_monitored_quantity_value_selects_the_right_field() {
        let sample = ForceCoeffSample {
            iteration: 1,
            cl: 1.0,
            cd: 2.0,
            cm: 3.0,
        };
        assert_eq!(MonitoredQuantity::Cl.value(&sample), 1.0);
        assert_eq!(MonitoredQuantity::Cd.value(&sample), 2.0);
        assert_eq!(MonitoredQuantity::Cm.value(&sample), 3.0);
    }
}
