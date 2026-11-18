//! Tails the `forceCoeffs` function object's output file for live Cl/Cd/Cm plotting.
//! TOR-04-PAzJ5Rl.
//!
//! Documented file format (not confirmed against a real `simpleFoam` run in this session — see
//! `residual.rs`'s own disclaimer for the same convention): a `#`-prefixed header line, then one
//! data row per write interval, whitespace-separated, `<time> <Cm> <Cd> <Cl>`. Real OpenFOAM's
//! own `forceCoeffs` function object writes more columns (including `Cl(f)`/`Cl(r)`); only the
//! first four are read here, so a real file's extra columns are simply ignored rather than
//! misparsed.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForceCoeffSample {
    pub iteration: u32,
    pub cl: f64,
    pub cd: f64,
    pub cm: f64,
}

/// Parses every data row in a `forceCoeffs` output file's text.
pub fn parse_force_coeffs_file(text: &str) -> Vec<ForceCoeffSample> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 4 {
                return None;
            }
            let time: f64 = cols[0].parse().ok()?;
            let cm: f64 = cols[1].parse().ok()?;
            let cd: f64 = cols[2].parse().ok()?;
            let cl: f64 = cols[3].parse().ok()?;
            Some(ForceCoeffSample {
                iteration: time as u32,
                cl,
                cd,
                cm,
            })
        })
        .collect()
}

/// Finds the `forceCoeffs` function object's output file under `case_dir/postProcessing`. Real
/// OpenFOAM nests it under `postProcessing/<functionObjectName>/<startTime>/coefficient.dat`;
/// this walks for any file named `coefficient.dat` (documented simplification — confirmed
/// against the real solver by the project's own nightly/weekly validation gate per
/// `docs/implementation-plan.md` §7.1).
pub fn find_force_coeffs_file(case_dir: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path) -> Option<PathBuf> {
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path) {
                    return Some(found);
                }
            } else if path.file_name().and_then(|n| n.to_str()) == Some("coefficient.dat") {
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

    /// TOR-04-PAzJ5Rl: a forceCoeffs output file's rows parse into exactly matching samples,
    /// with any extra real-OpenFOAM columns beyond the first four simply ignored.
    #[test]
    fn test_parse_force_coeffs_file_extracts_rows() {
        let text = "\
# Time Cm Cd Cl Cl(f) Cl(r)
1 0.01 0.023 0.045 0.02 0.025
2 0.012 0.021 0.047 0.021 0.026
";
        let samples = parse_force_coeffs_file(text);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].iteration, 1);
        assert_eq!(samples[0].cm, 0.01);
        assert_eq!(samples[0].cd, 0.023);
        assert_eq!(samples[0].cl, 0.045);
        assert_eq!(samples[1].iteration, 2);
        assert_eq!(samples[1].cl, 0.047);
    }

    /// `find_force_coeffs_file` walks nested postProcessing directories to find the file,
    /// mirroring the real nested `<functionObjectName>/<startTime>/coefficient.dat` layout.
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
