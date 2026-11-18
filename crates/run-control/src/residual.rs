//! Parses `simpleFoam`'s per-iteration residual lines into samples, and checks convergence
//! against the fixed criteria `case_writer::dict_writer` already writes into `fvSolution`
//! (`p` 1e-3, `U` 1e-4). The line format recognized here — `Time = N` and
//! `<solver>:  Solving for <field>, ... Final residual = <value>, ...` — is OpenFOAM's
//! documented output shape, not validated against a real solver run in this session; that
//! confirmation is the project's own nightly/weekly validation gate (mirrors
//! `meshing::quality_parser`'s own disclaimer for `checkMesh` output).

use std::collections::BTreeMap;

/// `p`'s residualControl criterion (`fvSolution`'s `residualControl { p 1e-3; }`).
pub const PRESSURE_CRITERION: f64 = 1e-3;
/// Every `U{x,y,z}` field's residualControl criterion (`fvSolution`'s `residualControl { U 1e-4; }`).
pub const VELOCITY_CRITERION: f64 = 1e-4;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResidualSample {
    pub iteration: u32,
    /// Field name (`Ux`, `Uy`, `Uz`, `p`, `k`, `epsilon`, ...) to its Final residual this
    /// iteration.
    pub fields: BTreeMap<String, f64>,
}

/// Accumulates output lines across calls (a real run streams them a few at a time), finalizing
/// one `ResidualSample` each time a new `Time = N` line starts the next iteration.
#[derive(Clone, Debug, Default)]
pub struct ResidualAccumulator {
    current_iteration: Option<u32>,
    current_fields: BTreeMap<String, f64>,
}

impl ResidualAccumulator {
    /// Feeds newly-arrived lines, returning every `ResidualSample` that became complete (i.e.
    /// every `Time = N` line after the first one encountered, finalizing the iteration before
    /// it). The still-open final iteration is not returned until finalized — see
    /// `finish`.
    pub fn feed(&mut self, lines: &[String]) -> Vec<ResidualSample> {
        let mut finished = Vec::new();
        for line in lines {
            if let Some(iteration) = parse_time_line(line) {
                if let Some(sample) = self.finalize() {
                    finished.push(sample);
                }
                self.current_iteration = Some(iteration);
            } else if let Some((field, residual)) = parse_residual_line(line) {
                self.current_fields.insert(field, residual);
            }
        }
        finished
    }

    /// Finalizes the in-progress iteration (if any) into a `ResidualSample`, e.g. once the
    /// process has exited and no further `Time =` line will ever arrive to close it.
    pub fn finish(&mut self) -> Option<ResidualSample> {
        self.finalize()
    }

    fn finalize(&mut self) -> Option<ResidualSample> {
        let iteration = self.current_iteration?;
        let fields = std::mem::take(&mut self.current_fields);
        Some(ResidualSample { iteration, fields })
    }
}

fn parse_time_line(line: &str) -> Option<u32> {
    let rest = line.trim().strip_prefix("Time = ")?;
    rest.trim().parse().ok()
}

/// Matches `"<solver>:  Solving for <field>, Initial residual = X, Final residual = Y, ..."`.
fn parse_residual_line(line: &str) -> Option<(String, f64)> {
    let after_for = line.split_once("Solving for ")?.1;
    let (field, rest) = after_for.split_once(',')?;
    let field = field.trim().to_string();
    let after_final = rest.split_once("Final residual = ")?.1;
    let value_text = after_final.split(',').next()?;
    let value: f64 = value_text.trim().parse().ok()?;
    Some((field, value))
}

/// TOR-04-TOXhzlQ: converged once velocity (`Ux`/`Uy`/`Uz`) and pressure are all present in the
/// sample and all under their own criterion — a sample before velocity has even been solved
/// (e.g. only `p` seen so far) can never register as converged.
pub fn is_converged(sample: &ResidualSample) -> bool {
    let velocity_fields = ["Ux", "Uy", "Uz"];
    let velocity_ok = velocity_fields.iter().all(|f| {
        sample
            .fields
            .get(*f)
            .is_some_and(|r| *r < VELOCITY_CRITERION)
    });
    let pressure_ok = sample
        .fields
        .get("p")
        .is_some_and(|r| *r < PRESSURE_CRITERION);
    velocity_ok && pressure_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(|l| l.to_string()).collect()
    }

    /// Groups residual lines by iteration (a `Time = N` line starts the next one) and extracts
    /// each field's Final residual.
    #[test]
    fn test_parse_output_lines_groups_by_iteration_and_extracts_final_residuals() {
        let mut acc = ResidualAccumulator::default();
        let finished = acc.feed(&lines(
            "Time = 1
smoothSolver:  Solving for Ux, Initial residual = 0.5, Final residual = 0.01, No Iterations 3
smoothSolver:  Solving for Uy, Initial residual = 0.5, Final residual = 0.02, No Iterations 3
Time = 2
smoothSolver:  Solving for Ux, Initial residual = 0.01, Final residual = 0.0001, No Iterations 2",
        ));

        assert_eq!(finished.len(), 1, "the Time=2 line finalizes iteration 1");
        assert_eq!(finished[0].iteration, 1);
        assert_eq!(finished[0].fields.get("Ux"), Some(&0.01));
        assert_eq!(finished[0].fields.get("Uy"), Some(&0.02));

        let last = acc.finish().expect("iteration 2 is still open");
        assert_eq!(last.iteration, 2);
        assert_eq!(last.fields.get("Ux"), Some(&0.0001));
    }

    /// TOR-04-TOXhzlQ: convergence requires every velocity component and pressure to be present
    /// and under criterion — a partial sample (pressure only) is never converged.
    #[test]
    fn test_is_converged_requires_velocity_and_pressure_under_criteria() {
        let mut sample = ResidualSample {
            iteration: 10,
            fields: BTreeMap::new(),
        };
        sample.fields.insert("p".to_string(), 0.0001);
        assert!(
            !is_converged(&sample),
            "pressure alone, with no velocity yet, must not register as converged"
        );

        sample.fields.insert("Ux".to_string(), 0.00005);
        sample.fields.insert("Uy".to_string(), 0.00005);
        sample.fields.insert("Uz".to_string(), 0.00005);
        assert!(is_converged(&sample));

        sample.fields.insert("Ux".to_string(), 0.01); // above 1e-4
        assert!(!is_converged(&sample));
    }
}
