//! Incrementally maintained plot series for the Run Monitoring screen.
//!
//! The residual and force-coefficient plots used to be rebuilt from the full sample history on
//! every frame (a name set over every sample, then a map lookup per sample per field: 20
//! variables x 10 000 iterations is 200 000 lookups and allocations per frame). The solver only
//! ever appends, so these caches ingest just the new samples and hand the plot ready-made
//! point lists.
//!
//! MON-10: a series with more than [`MAX_POINTS_PER_SERIES`] points is drawn decimated with
//! [`decimate_min_max`], which keeps the first point, the last point and every bucket's minimum
//! and maximum, so peaks and troughs survive. Series at or below the threshold (every run up
//! to 20 000 iterations) are drawn exactly as before.

use crate::force_coeffs::ForceCoeffSample;
use crate::residual::ResidualSample;
use std::collections::BTreeMap;

/// A series longer than this is decimated for drawing.
pub const MAX_POINTS_PER_SERIES: usize = 20_000;

/// Reduces `points` (ordered by x) to about `max_points` by keeping, per equal-sized bucket, the
/// minimum-y and maximum-y points (in their original order), plus the very first and last
/// point. Returns the input unchanged when it is already short enough.
pub fn decimate_min_max(points: &[[f64; 2]], max_points: usize) -> Vec<[f64; 2]> {
    if points.len() <= max_points || max_points < 4 {
        return points.to_vec();
    }
    let interior = &points[1..points.len() - 1];
    let buckets = (max_points - 2) / 2;
    let bucket_len = interior.len().div_ceil(buckets).max(1);
    let mut out = Vec::with_capacity(max_points);
    out.push(points[0]);
    for bucket in interior.chunks(bucket_len) {
        let mut min_at = 0;
        let mut max_at = 0;
        for (i, p) in bucket.iter().enumerate() {
            if p[1] < bucket[min_at][1] {
                min_at = i;
            }
            if p[1] > bucket[max_at][1] {
                max_at = i;
            }
        }
        match min_at.cmp(&max_at) {
            std::cmp::Ordering::Less => {
                out.push(bucket[min_at]);
                out.push(bucket[max_at]);
            }
            std::cmp::Ordering::Greater => {
                out.push(bucket[max_at]);
                out.push(bucket[min_at]);
            }
            std::cmp::Ordering::Equal => out.push(bucket[min_at]),
        }
    }
    out.push(points[points.len() - 1]);
    out
}

/// One `[iteration, residual]` point list per field, alphabetical by field name (the order the
/// plot has always listed them in), grown only by the samples that arrived since the last call.
#[derive(Debug, Default)]
pub struct ResidualSeries {
    consumed: usize,
    last_iteration: Option<u32>,
    series: BTreeMap<String, Vec<[f64; 2]>>,
}

impl ResidualSeries {
    /// Forgets everything (a new run has started).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Brings the series up to date with `samples`, an append-only history. If it no longer
    /// looks like a continuation of what was ingested (shorter, or a different last-ingested
    /// iteration) the cache is rebuilt from scratch.
    pub fn update(&mut self, samples: &[ResidualSample]) {
        let continues = self.consumed <= samples.len()
            && (self.consumed == 0
                || Some(samples[self.consumed - 1].iteration) == self.last_iteration);
        if !continues {
            self.clear();
        }
        for sample in &samples[self.consumed..] {
            for (field, residual) in &sample.fields {
                self.series
                    .entry(field.clone())
                    .or_default()
                    .push([f64::from(sample.iteration), *residual]);
            }
        }
        self.consumed = samples.len();
        self.last_iteration = samples.last().map(|s| s.iteration);
    }

    /// The fields and their full point lists.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &[[f64; 2]])> {
        self.series.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }

    /// The fields with the points to draw (decimated above [`MAX_POINTS_PER_SERIES`]).
    pub fn drawn(&self) -> Vec<(&str, Vec<[f64; 2]>)> {
        self.fields()
            .map(|(name, points)| (name, decimate_min_max(points, MAX_POINTS_PER_SERIES)))
            .collect()
    }
}

/// Cl, Cd and Cm point lists, grown incrementally like [`ResidualSeries`].
#[derive(Debug, Default)]
pub struct ForceCoeffSeries {
    consumed: usize,
    last_iteration: Option<u32>,
    pub cl: Vec<[f64; 2]>,
    pub cd: Vec<[f64; 2]>,
    pub cm: Vec<[f64; 2]>,
}

impl ForceCoeffSeries {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, samples: &[ForceCoeffSample]) {
        let continues = self.consumed <= samples.len()
            && (self.consumed == 0
                || Some(samples[self.consumed - 1].iteration) == self.last_iteration);
        if !continues {
            self.clear();
        }
        for s in &samples[self.consumed..] {
            let x = f64::from(s.iteration);
            self.cl.push([x, s.cl]);
            self.cd.push([x, s.cd]);
            self.cm.push([x, s.cm]);
        }
        self.consumed = samples.len();
        self.last_iteration = samples.last().map(|s| s.iteration);
    }

    /// `("Cl" | "Cd" | "Cm", points to draw)` in the plot's fixed order.
    pub fn drawn(&self) -> [(&'static str, Vec<[f64; 2]>); 3] {
        [
            ("Cl", decimate_min_max(&self.cl, MAX_POINTS_PER_SERIES)),
            ("Cd", decimate_min_max(&self.cd, MAX_POINTS_PER_SERIES)),
            ("Cm", decimate_min_max(&self.cm, MAX_POINTS_PER_SERIES)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(iteration: u32, fields: &[(&str, f64)]) -> ResidualSample {
        ResidualSample {
            iteration,
            fields: fields.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        }
    }

    /// The reference construction the screen used on every frame.
    fn rebuilt(samples: &[ResidualSample]) -> Vec<(String, Vec<[f64; 2]>)> {
        let names: std::collections::BTreeSet<&String> =
            samples.iter().flat_map(|s| s.fields.keys()).collect();
        names
            .into_iter()
            .map(|field| {
                (
                    field.clone(),
                    samples
                        .iter()
                        .filter_map(|s| s.fields.get(field).map(|r| [s.iteration as f64, *r]))
                        .collect(),
                )
            })
            .collect()
    }

    fn collected(series: &ResidualSeries) -> Vec<(String, Vec<[f64; 2]>)> {
        series
            .fields()
            .map(|(n, p)| (n.to_string(), p.to_vec()))
            .collect()
    }

    #[test]
    fn test_incremental_series_equal_the_full_rebuild_at_every_step() {
        let mut history = Vec::new();
        let mut series = ResidualSeries::default();
        for i in 1..=60u32 {
            let mut fields = vec![("p", 1.0 / f64::from(i)), ("Ux", 0.5 / f64::from(i))];
            if i % 7 == 0 {
                fields.push(("k", 0.1)); // appears late and sparsely
            }
            history.push(sample(i, &fields));
            series.update(&history);
            assert_eq!(collected(&series), rebuilt(&history));
        }
        // Repeated calls with no new data change nothing.
        series.update(&history);
        assert_eq!(collected(&series), rebuilt(&history));
    }

    #[test]
    fn test_a_replaced_or_shorter_history_is_rebuilt() {
        let first: Vec<_> = (1..=10).map(|i| sample(i, &[("p", 1.0)])).collect();
        let second: Vec<_> = (1..=4).map(|i| sample(i, &[("p", 2.0)])).collect();
        let mut series = ResidualSeries::default();
        series.update(&first);
        series.update(&second);
        assert_eq!(collected(&series), rebuilt(&second));
        // Same length prefix but a different last iteration also rebuilds.
        let shifted: Vec<_> = (11..=20).map(|i| sample(i, &[("p", 3.0)])).collect();
        series.update(&shifted);
        assert_eq!(collected(&series), rebuilt(&shifted));
    }

    #[test]
    fn test_force_coeff_series_matches_the_samples() {
        let samples: Vec<_> = (1..=5)
            .map(|i| ForceCoeffSample {
                iteration: i,
                cl: f64::from(i),
                cd: f64::from(i) * 2.0,
                cm: -f64::from(i),
            })
            .collect();
        let mut series = ForceCoeffSeries::default();
        series.update(&samples[..2]);
        series.update(&samples);
        assert_eq!(series.cl.len(), 5);
        assert_eq!(series.cd[4], [5.0, 10.0]);
        assert_eq!(series.cm[0], [1.0, -1.0]);
    }

    #[test]
    fn test_short_series_are_not_decimated() {
        let points: Vec<[f64; 2]> = (0..100).map(|i| [i as f64, (i % 7) as f64]).collect();
        assert_eq!(decimate_min_max(&points, 20_000), points);
    }

    /// MON-10: first point, last point and every peak/trough survive decimation.
    #[test]
    fn test_decimation_keeps_first_last_and_extremes() {
        let n = 1_000_000usize;
        let mut points: Vec<[f64; 2]> = (0..n)
            .map(|i| [i as f64, ((i as f64) * 0.001).sin()])
            .collect();
        points[123_456][1] = 50.0; // a single-sample spike
        points[777_777][1] = -50.0; // and a dip
        let out = decimate_min_max(&points, 5_000);
        assert!(out.len() <= 5_000 + 2, "len {}", out.len());
        assert_eq!(out[0], points[0]);
        assert_eq!(*out.last().unwrap(), points[n - 1]);
        assert!(out.iter().any(|p| p[1] == 50.0));
        assert!(out.iter().any(|p| p[1] == -50.0));
        assert!(out.windows(2).all(|w| w[0][0] < w[1][0]), "x stays ordered");
    }

    /// Release-mode timing: 20 variables x 10 000 iterations ingests in well under a frame.
    #[test]
    fn test_ingesting_a_large_history_is_fast() {
        let names: Vec<String> = (0..20).map(|i| format!("var{i}")).collect();
        let history: Vec<ResidualSample> = (1..=10_000u32)
            .map(|i| ResidualSample {
                iteration: i,
                fields: names
                    .iter()
                    .map(|n| (n.clone(), 1.0 / f64::from(i)))
                    .collect(),
            })
            .collect();
        let mut series = ResidualSeries::default();
        let start = std::time::Instant::now();
        series.update(&history);
        let elapsed = start.elapsed();
        assert_eq!(series.fields().count(), 20);
        assert!(elapsed.as_millis() < 2_000, "ingest took {elapsed:?}");
        // One more iteration: only that sample is processed.
        let mut longer = history.clone();
        longer.push(sample(10_001, &[("var0", 1.0)]));
        let start = std::time::Instant::now();
        series.update(&longer);
        assert!(start.elapsed().as_millis() < 100);
    }
}
