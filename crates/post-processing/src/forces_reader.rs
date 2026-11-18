//! Reads the per-patch `forces` function object output `case-writer` configures (one per wall
//! patch — see `case_writer::forces_function_object`) and assembles the Force Breakdown table
//! (TOR-05-2qbyXRx): pressure and viscous force and moment totals for each named patch and for
//! the whole model.
//!
//! **File format (Key Decision):** OpenFOAM's real `forces` function object writes
//! `<time> ((px py pz) (vx vy vz) (porx pory porz)) ((mpx mpy mpz) (mvx mvy mvz) (…))` to
//! `postProcessing/<name>/<time>/forces.dat` — the nested-parens layout this parser reads
//! (porous is always present as a third group and is read but not surfaced, since this MVP has
//! no porous-zone support). Matching this against a real solver run is the nightly/weekly
//! validation gate's job (`docs/implementation-plan.md` §7.1); this parser is exercised here
//! against a hand-written fixture in that same layout, mirroring `field_reader`'s convention.

use crate::field_reader::find_latest_time_dir;
use crate::PostProcessingError;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForceMomentComponents {
    pub pressure: [f64; 3],
    pub viscous: [f64; 3],
}

impl ForceMomentComponents {
    pub fn total(&self) -> [f64; 3] {
        [
            self.pressure[0] + self.viscous[0],
            self.pressure[1] + self.viscous[1],
            self.pressure[2] + self.viscous[2],
        ]
    }

    fn add(&self, other: &ForceMomentComponents) -> ForceMomentComponents {
        ForceMomentComponents {
            pressure: [
                self.pressure[0] + other.pressure[0],
                self.pressure[1] + other.pressure[1],
                self.pressure[2] + other.pressure[2],
            ],
            viscous: [
                self.viscous[0] + other.viscous[0],
                self.viscous[1] + other.viscous[1],
                self.viscous[2] + other.viscous[2],
            ],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PatchForces {
    pub patch: String,
    pub force: ForceMomentComponents,
    pub moment: ForceMomentComponents,
}

/// Parses one data line: `<time> ((px py pz)(vx vy vz)(porx pory porz)) ((mpx mpy mpz)(mvx mvy mvz)(…))`.
fn parse_forces_line(line: &str) -> Option<(ForceMomentComponents, ForceMomentComponents)> {
    let floats: Vec<f64> = line
        .split(['(', ')'])
        .flat_map(|s| s.split_whitespace())
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    // time + 9 force floats (pressure/viscous/porous x3) + 9 moment floats.
    if floats.len() != 19 {
        return None;
    }
    let force = ForceMomentComponents {
        pressure: [floats[1], floats[2], floats[3]],
        viscous: [floats[4], floats[5], floats[6]],
    };
    let moment = ForceMomentComponents {
        pressure: [floats[10], floats[11], floats[12]],
        viscous: [floats[13], floats[14], floats[15]],
    };
    Some((force, moment))
}

fn last_data_line(text: &str) -> Option<&str> {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
}

/// Reads one patch's latest-time forces/moments from
/// `<case_dir>/postProcessing/<patch>_forces/<time>/forces.dat`.
pub fn read_patch_forces(case_dir: &Path, patch: &str) -> Result<PatchForces, PostProcessingError> {
    let post_dir = case_dir
        .join("postProcessing")
        .join(format!("{patch}_forces"));
    let time_dir = find_latest_time_dir(&post_dir).ok_or(PostProcessingError::Incomplete)?;
    let text = std::fs::read_to_string(time_dir.join("forces.dat"))
        .map_err(|_| PostProcessingError::Incomplete)?;
    let line = last_data_line(&text).ok_or(PostProcessingError::Incomplete)?;
    let (force, moment) = parse_forces_line(line).ok_or(PostProcessingError::Incomplete)?;
    Ok(PatchForces {
        patch: patch.to_string(),
        force,
        moment,
    })
}

fn total_row(rows: &[PatchForces]) -> PatchForces {
    let mut total = PatchForces {
        patch: "Total".to_string(),
        force: ForceMomentComponents::default(),
        moment: ForceMomentComponents::default(),
    };
    for row in rows {
        total.force = total.force.add(&row.force);
        total.moment = total.moment.add(&row.moment);
    }
    total
}

/// TOR-05-2qbyXRx: every named wall patch's row, plus a "Total" row summing them all.
pub fn read_all_patch_forces(
    case_dir: &Path,
    wall_patches: &[String],
) -> Result<Vec<PatchForces>, PostProcessingError> {
    let mut rows = Vec::new();
    for patch in wall_patches {
        rows.push(read_patch_forces(case_dir, patch)?);
    }
    let total = total_row(&rows);
    rows.push(total);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_dir(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-forces-reader-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    fn write_forces_file(case_dir: &Path, patch: &str, line: &str) {
        let dir = case_dir
            .join("postProcessing")
            .join(format!("{patch}_forces"))
            .join("1000");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("forces.dat"),
            format!("# Forces\n# Time forces(pressure,viscous,porous) moment(pressure,viscous,porous)\n{line}\n"),
        )
        .unwrap();
    }

    /// TOR-05-2qbyXRx: a hand-written fixture in OpenFOAM's real nested-parens forces-output
    /// layout parses into the exact pressure/viscous components (±0.01 percent — exact here).
    #[test]
    fn test_read_patch_forces_parses_nested_parens_layout() {
        let case_dir = unique_dir("wing");
        write_forces_file(
            &case_dir,
            "wing",
            "1000 ((1.5 0.2 0.0) (0.05 0.01 0.0) (0 0 0)) ((0.3 0.1 0.02) (0.01 0.002 0.0) (0 0 0))",
        );

        let forces = read_patch_forces(&case_dir, "wing").unwrap();
        assert_eq!(forces.patch, "wing");
        assert_eq!(forces.force.pressure, [1.5, 0.2, 0.0]);
        assert_eq!(forces.force.viscous, [0.05, 0.01, 0.0]);
        assert_eq!(forces.moment.pressure, [0.3, 0.1, 0.02]);
        assert_eq!(forces.moment.viscous, [0.01, 0.002, 0.0]);
        let total = forces.force.total();
        assert!((total[0] - 1.55).abs() < 1e-9);
        assert!((total[1] - 0.21).abs() < 1e-9);
        assert_eq!(total[2], 0.0);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-2qbyXRx: "wing", "fuselage", and "Total" — Total sums every patch's row.
    #[test]
    fn test_read_all_patch_forces_includes_a_total_row_summing_every_patch() {
        let case_dir = unique_dir("multi");
        write_forces_file(
            &case_dir,
            "wing",
            "1000 ((1.0 0.0 0.0) (0.1 0.0 0.0) (0 0 0)) ((0.0 0.0 0.0) (0.0 0.0 0.0) (0 0 0))",
        );
        write_forces_file(
            &case_dir,
            "fuselage",
            "1000 ((2.0 0.0 0.0) (0.2 0.0 0.0) (0 0 0)) ((0.0 0.0 0.0) (0.0 0.0 0.0) (0 0 0))",
        );

        let rows = read_all_patch_forces(&case_dir, &["wing".to_string(), "fuselage".to_string()])
            .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].patch, "wing");
        assert_eq!(rows[1].patch, "fuselage");
        assert_eq!(rows[2].patch, "Total");
        assert_eq!(rows[2].force.pressure, [3.0, 0.0, 0.0]);
        assert!((rows[2].force.viscous[0] - 0.3).abs() < 1e-9);
        assert_eq!(rows[2].force.viscous[1], 0.0);
        assert_eq!(rows[2].force.viscous[2], 0.0);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    #[test]
    fn test_read_patch_forces_is_incomplete_not_a_crash_when_file_is_missing() {
        let case_dir = unique_dir("missing");
        let result = read_patch_forces(&case_dir, "wing");
        assert_eq!(result, Err(PostProcessingError::Incomplete));
    }
}
