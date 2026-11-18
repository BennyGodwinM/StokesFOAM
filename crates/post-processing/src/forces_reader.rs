//! Reads the per-patch `forces` function object output `case-writer` configures (one per wall
//! patch — see `case_writer::forces_function_object`) and assembles the Force Breakdown table
//! (TOR-05-2qbyXRx): pressure and viscous force and moment totals for each named patch and for
//! the whole model.
//!
//! **File format (Key Decision):** two on-disk layouts are supported, since the OpenFOAM
//! version this MVP drives (`CLAUDE.md`: v2406 and OpenFOAM 11) write different ones for the
//! same `forces` function object:
//! - **OpenFOAM 11:** one combined `postProcessing/<name>/<time>/forces.dat`, nested-parens:
//!   `<time> ((px py pz) (vx vy vz) (porx pory porz)) ((mpx mpy mpz) (mvx mvy mvz) (…))`.
//! - **OpenFOAM v2406 (ESI):** separate `force.dat` and `moment.dat`, each flat columns:
//!   `<time> <total xyz> <pressure xyz> <viscous xyz> <porous xyz>`.
//!
//! Both are read but porous is not surfaced (no porous-zone support in this MVP). Matching
//! either against a real solver run of the matching version is the nightly/weekly validation
//! gate's job (`docs/implementation-plan.md` §7.1); both are exercised here against
//! hand-written fixtures in their respective layouts, mirroring `field_reader`'s convention.
//! If neither layout is found, `read_patch_forces` reports `PostProcessingError::Incomplete`;
//! `read_all_patch_forces` turns that into a named message identifying which patch and layout
//! was expected, for the Force Breakdown table to show instead of silently disappearing.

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

/// OpenFOAM 11's layout: `<time> ((px py pz)(vx vy vz)(porx pory porz)) ((mpx mpy mpz)(mvx mvy mvz)(…))`.
fn parse_nested_forces_line(line: &str) -> Option<(ForceMomentComponents, ForceMomentComponents)> {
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

/// ESI OpenFOAM v2406's layout (one component group, `force.dat` or `moment.dat`): flat
/// `<time> <total xyz> <pressure xyz> <viscous xyz> <porous xyz>`.
fn parse_flat_components_line(line: &str) -> Option<ForceMomentComponents> {
    let floats: Vec<f64> = line
        .split_whitespace()
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    // time + total(3) + pressure(3) + viscous(3) + porous(3).
    if floats.len() != 13 {
        return None;
    }
    Some(ForceMomentComponents {
        pressure: [floats[4], floats[5], floats[6]],
        viscous: [floats[7], floats[8], floats[9]],
    })
}

fn last_data_line(text: &str) -> Option<&str> {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
}

fn read_nested_forces(time_dir: &Path) -> Option<(ForceMomentComponents, ForceMomentComponents)> {
    let text = std::fs::read_to_string(time_dir.join("forces.dat")).ok()?;
    let line = last_data_line(&text)?;
    parse_nested_forces_line(line)
}

fn read_flat_forces(time_dir: &Path) -> Option<(ForceMomentComponents, ForceMomentComponents)> {
    let force_text = std::fs::read_to_string(time_dir.join("force.dat")).ok()?;
    let moment_text = std::fs::read_to_string(time_dir.join("moment.dat")).ok()?;
    let force = parse_flat_components_line(last_data_line(&force_text)?)?;
    let moment = parse_flat_components_line(last_data_line(&moment_text)?)?;
    Some((force, moment))
}

/// Reads one patch's latest-time forces/moments from
/// `<case_dir>/postProcessing/<patch>_forces/<time>/`, trying OpenFOAM 11's combined
/// `forces.dat` first, then ESI v2406's separate `force.dat`/`moment.dat`.
pub fn read_patch_forces(case_dir: &Path, patch: &str) -> Result<PatchForces, PostProcessingError> {
    let post_dir = case_dir
        .join("postProcessing")
        .join(format!("{patch}_forces"));
    let time_dir = find_latest_time_dir(&post_dir).ok_or(PostProcessingError::Incomplete)?;

    let (force, moment) = read_nested_forces(&time_dir)
        .or_else(|| read_flat_forces(&time_dir))
        .ok_or(PostProcessingError::Incomplete)?;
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

/// TOR-05-2qbyXRx: every named wall patch's row, plus a "Total" row summing them all. Reports a
/// named message (not a silent gap) naming the patch and the layouts it looked for, when
/// neither forces-output layout exists for a patch.
pub fn read_all_patch_forces(
    case_dir: &Path,
    wall_patches: &[String],
) -> Result<Vec<PatchForces>, String> {
    let mut rows = Vec::new();
    for patch in wall_patches {
        let forces = read_patch_forces(case_dir, patch).map_err(|_| {
            format!(
                "No forces output found for patch '{patch}'. Expected \
                 postProcessing/{patch}_forces/<time>/forces.dat (OpenFOAM 11) or \
                 force.dat + moment.dat (OpenFOAM v2406)."
            )
        })?;
        rows.push(forces);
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

    fn write_flat_force_and_moment_files(
        case_dir: &Path,
        patch: &str,
        force_line: &str,
        moment_line: &str,
    ) {
        let dir = case_dir
            .join("postProcessing")
            .join(format!("{patch}_forces"))
            .join("1000");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("force.dat"),
            format!("# Force\n# Time total_x total_y total_z pressure_x pressure_y pressure_z viscous_x viscous_y viscous_z porous_x porous_y porous_z\n{force_line}\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join("moment.dat"),
            format!("# Moment\n# Time total_x total_y total_z pressure_x pressure_y pressure_z viscous_x viscous_y viscous_z porous_x porous_y porous_z\n{moment_line}\n"),
        )
        .unwrap();
    }

    /// TOR-05-2qbyXRx: ESI OpenFOAM v2406's separate `force.dat`/`moment.dat` flat layout
    /// parses into the exact pressure/viscous components, same as the nested-parens layout.
    #[test]
    fn test_read_patch_forces_parses_esi_v2406_flat_force_and_moment_files() {
        let case_dir = unique_dir("esi-flat");
        // total(3) pressure(3) viscous(3) porous(3) — total/porous are present but ignored.
        write_flat_force_and_moment_files(
            &case_dir,
            "wing",
            "1000 1.55 0.21 0.0 1.5 0.2 0.0 0.05 0.01 0.0 0 0 0",
            "1000 0.31 0.102 0.02 0.3 0.1 0.02 0.01 0.002 0.0 0 0 0",
        );

        let forces = read_patch_forces(&case_dir, "wing").unwrap();
        assert_eq!(forces.patch, "wing");
        assert_eq!(forces.force.pressure, [1.5, 0.2, 0.0]);
        assert_eq!(forces.force.viscous, [0.05, 0.01, 0.0]);
        assert_eq!(forces.moment.pressure, [0.3, 0.1, 0.02]);
        assert_eq!(forces.moment.viscous, [0.01, 0.002, 0.0]);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// TOR-05-2qbyXRx: the OpenFOAM 11 nested-parens layout is still tried first and still
    /// works when only it is present (no `force.dat`/`moment.dat` alongside it).
    #[test]
    fn test_read_patch_forces_still_parses_nested_layout_when_flat_files_are_absent() {
        let case_dir = unique_dir("of11-only");
        write_forces_file(
            &case_dir,
            "wing",
            "1000 ((1.5 0.2 0.0) (0.05 0.01 0.0) (0 0 0)) ((0.3 0.1 0.02) (0.01 0.002 0.0) (0 0 0))",
        );
        assert!(!case_dir
            .join("postProcessing/wing_forces/1000/force.dat")
            .exists());

        let forces = read_patch_forces(&case_dir, "wing").unwrap();
        assert_eq!(forces.force.pressure, [1.5, 0.2, 0.0]);

        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// Reviewer follow-up: when neither layout's output exists for a patch, the caller gets a
    /// named message identifying the patch — not a silently empty table.
    #[test]
    fn test_read_all_patch_forces_names_the_patch_when_no_output_exists_for_it() {
        let case_dir = unique_dir("named-error");
        write_forces_file(
            &case_dir,
            "wing",
            "1000 ((1.0 0.0 0.0) (0.0 0.0 0.0) (0 0 0)) ((0.0 0.0 0.0) (0.0 0.0 0.0) (0 0 0))",
        );
        // "fuselage" has no forces output at all — neither forces.dat nor force.dat/moment.dat.

        let result =
            read_all_patch_forces(&case_dir, &["wing".to_string(), "fuselage".to_string()]);
        let message = result.expect_err("fuselage has no forces output");
        assert!(message.contains("fuselage"));

        let _ = std::fs::remove_dir_all(&case_dir);
    }
}
