//! Summary statistics of a per-cell field (minimum, maximum, mean), computed on the worker
//! threads: the field summary, the colour legend and the surface colouring each scan every
//! cell of the loaded field, which for 10 million cells is the difference between a frame that
//! stalls and one that does not.
//!
//! **Tolerance.** Minimum and maximum are exact (the same in any grouping; a NaN value is
//! ignored, as with `f64::min`/`max` folds). The mean is a sum, and floating-point addition is
//! not associative, so it is taken in fixed runs of `RUN` values whose subtotals are added in
//! order: the same number on every machine and for every thread count, and equal to the plain
//! left-to-right sum for a field of at most `RUN` cells. For a larger field it differs from
//! that sum only by rounding (relative error below `n * 2^-53`), and is the more accurate of
//! the two. The summary shows six significant figures.

use parallel::prelude::*;

/// Values per fixed run of the mean's sum.
pub const RUN: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldStats {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
}

fn fold_run(values: &[f64]) -> (f64, f64, f64) {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0;
    for &v in values {
        min = min.min(v);
        max = max.max(v);
        sum += v;
    }
    (min, max, sum)
}

/// Minimum, maximum and mean of `values`; `None` for an empty slice.
pub fn stats(values: &[f64]) -> Option<FieldStats> {
    if values.is_empty() {
        return None;
    }
    let runs: Vec<(f64, f64, f64)> = if parallel::worth_parallel(values.len()) {
        parallel::install(|| values.par_chunks(RUN).map(fold_run).collect())
    } else {
        values.chunks(RUN).map(fold_run).collect()
    };
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0;
    for (run_min, run_max, run_sum) in runs {
        min = min.min(run_min);
        max = max.max(run_max);
        sum += run_sum;
    }
    Some(FieldStats {
        min,
        max,
        mean: sum / values.len() as f64,
    })
}

/// The minimum and maximum of `values` (`INFINITY` / `NEG_INFINITY` for an empty slice), as the
/// `fold(f64::min)` / `fold(f64::max)` pair they replace.
pub fn min_max(values: &[f64]) -> (f64, f64) {
    if values.is_empty() {
        return (f64::INFINITY, f64::NEG_INFINITY);
    }
    let s = stats(values).expect("not empty");
    (s.min, s.max)
}

/// `|v|` of every vector, on the worker threads for a large field.
pub fn magnitudes(vectors: &[[f64; 3]]) -> Vec<f64> {
    let magnitude = |v: &[f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if parallel::worth_parallel(vectors.len()) {
        parallel::install(|| vectors.par_iter().map(magnitude).collect())
    } else {
        vectors.iter().map(magnitude).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deterministic field with a wide dynamic range, so summation order matters.
    fn field(n: usize) -> Vec<f64> {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        (0..n)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                ((state >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 10f64.powi((state % 9) as i32)
            })
            .collect()
    }

    #[test]
    fn test_min_max_are_exact_and_the_mean_is_within_rounding_of_the_plain_sum() {
        for n in [1, 7, RUN, RUN + 1, 3 * RUN + 5, 200_000] {
            let values = field(n);
            let s = stats(&values).unwrap();
            let plain_min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let plain_max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let plain_mean = values.iter().sum::<f64>() / n as f64;
            assert_eq!(s.min, plain_min, "n = {n}");
            assert_eq!(s.max, plain_max, "n = {n}");
            let scale = values.iter().map(|v| v.abs()).sum::<f64>() / n as f64;
            assert!(
                (s.mean - plain_mean).abs() <= scale * n as f64 * f64::EPSILON,
                "n = {n}: {} vs {plain_mean}",
                s.mean
            );
        }
    }

    /// Up to one run the mean is bit-identical to the plain left-to-right sum.
    #[test]
    fn test_small_fields_are_bit_identical_to_the_plain_sum() {
        let values = field(RUN);
        let plain = values.iter().sum::<f64>() / values.len() as f64;
        assert_eq!(stats(&values).unwrap().mean.to_bits(), plain.to_bits());
    }

    /// The result does not depend on how many threads ran it: a serial recomputation with the
    /// same fixed runs gives the same bits.
    #[test]
    fn test_the_mean_is_independent_of_the_thread_count() {
        let values = field(500_000);
        let serial: f64 = values
            .chunks(RUN)
            .map(|run| run.iter().sum::<f64>())
            .sum::<f64>()
            / values.len() as f64;
        assert_eq!(stats(&values).unwrap().mean.to_bits(), serial.to_bits());
    }

    #[test]
    fn test_empty_and_nan_inputs() {
        assert!(stats(&[]).is_none());
        assert_eq!(min_max(&[]), (f64::INFINITY, f64::NEG_INFINITY));
        let s = stats(&[1.0, f64::NAN, 3.0]).unwrap();
        assert_eq!((s.min, s.max), (1.0, 3.0));
    }

    #[test]
    fn test_magnitudes_match_the_serial_formula() {
        let vectors: Vec<[f64; 3]> = (0..100_000)
            .map(|i| [i as f64, (i % 7) as f64, -(i as f64) / 3.0])
            .collect();
        let expected: Vec<f64> = vectors
            .iter()
            .map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
            .collect();
        assert_eq!(magnitudes(&vectors), expected);
    }
}
