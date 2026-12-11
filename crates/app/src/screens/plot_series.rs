//! MON-09: the monitoring plots' cached, decimated series.
//!
//! Before this, every frame rebuilt every residual line from every sample the run had produced
//! (and walked every sample twice more to list the fields), so the work per frame grew with the
//! run's length: a long run plotting 20 variables spent most of a core redrawing points that do
//! not fit on screen. Now each new sample is appended once to a per-field series, and the plot
//! draws a decimated copy of each series — at most `MAX_PLOTTED_POINTS` points per line, keeping
//! each bucket's minimum and maximum so spikes stay visible — rebuilt only when samples arrive.

use std::collections::{BTreeMap, BTreeSet};

/// The most points one plotted line holds (two per bucket: its minimum and maximum).
pub const MAX_PLOTTED_POINTS: usize = 2000;

/// Reduces `points` (sorted by x) to at most `max` points: the points are cut into `max / 2`
/// equal-count buckets and each bucket keeps its lowest and highest point, in x order. The
/// first and last points are always kept.
pub fn decimate(points: &[[f64; 2]], max: usize) -> Vec<[f64; 2]> {
    let max = max.max(4);
    if points.len() <= max {
        return points.to_vec();
    }
    let buckets = (max - 2) / 2;
    let inner = &points[1..points.len() - 1];
    let mut out = Vec::with_capacity(max);
    out.push(points[0]);
    for b in 0..buckets {
        let start = b * inner.len() / buckets;
        let end = ((b + 1) * inner.len() / buckets).max(start + 1);
        let chunk = &inner[start..end.min(inner.len())];
        let (mut lo, mut hi) = (0, 0);
        for (i, p) in chunk.iter().enumerate() {
            if p[1] < chunk[lo][1] {
                lo = i;
            }
            if p[1] > chunk[hi][1] {
                hi = i;
            }
        }
        let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        out.push(chunk[a]);
        if b != a {
            out.push(chunk[b]);
        }
    }
    out.push(points[points.len() - 1]);
    out
}

/// One run's residual series, appended to as samples arrive.
#[derive(Clone, Debug, Default)]
pub struct ResidualSeries {
    /// How many samples have been appended.
    seen: usize,
    /// The first sample's iteration, to notice a different run's samples.
    first_iteration: Option<u32>,
    /// Every field's full series (iteration, residual).
    full: BTreeMap<String, Vec<[f64; 2]>>,
    /// Every field's decimated series, as last drawn.
    plotted: BTreeMap<String, Vec<[f64; 2]>>,
    /// Whether `plotted` is behind `full`.
    stale: bool,
}

impl ResidualSeries {
    /// Brings the series up to date with `samples` — the run's samples so far. Only samples not
    /// seen yet are read; a different (or restarted) run's samples start the series again.
    pub fn sync(&mut self, samples: &[run_control::residual::ResidualSample]) {
        let first = samples.first().map(|s| s.iteration);
        if samples.len() < self.seen || first != self.first_iteration {
            *self = Self::default();
            self.first_iteration = first;
        }
        for sample in &samples[self.seen..] {
            for (field, residual) in &sample.fields {
                self.full
                    .entry(field.clone())
                    .or_default()
                    .push([sample.iteration as f64, *residual]);
            }
            self.stale = true;
        }
        self.seen = samples.len();
        if self.stale {
            self.plotted = self
                .full
                .iter()
                .map(|(field, points)| (field.clone(), decimate(points, MAX_PLOTTED_POINTS)))
                .collect();
            self.stale = false;
        }
    }

    /// Every field any sample had.
    pub fn fields(&self) -> BTreeSet<String> {
        self.full.keys().cloned().collect()
    }

    /// The decimated points drawn for `field`.
    pub fn plotted(&self, field: &str) -> &[[f64; 2]] {
        self.plotted.get(field).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Every point kept for `field` (not decimated).
    pub fn full(&self, field: &str) -> &[[f64; 2]] {
        self.full.get(field).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The bytes the series hold (for the MON-09 memory budget).
    pub fn memory_bytes(&self) -> usize {
        let points: usize = self
            .full
            .values()
            .chain(self.plotted.values())
            .map(|v| v.capacity() * std::mem::size_of::<[f64; 2]>())
            .sum();
        points + (self.full.len() + self.plotted.len()) * 64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use run_control::residual::ResidualSample;

    fn sample(iteration: u32, fields: usize) -> ResidualSample {
        ResidualSample {
            iteration,
            fields: (0..fields)
                .map(|f| (format!("f{f}"), 1.0 / (iteration as f64 + f as f64 + 1.0)))
                .collect(),
        }
    }

    #[test]
    fn test_decimate_keeps_ends_spikes_and_bound() {
        let mut points: Vec<[f64; 2]> = (0..100_000).map(|i| [i as f64, 1.0]).collect();
        points[54_321][1] = 50.0;
        points[77_777][1] = -3.0;
        let out = decimate(&points, MAX_PLOTTED_POINTS);
        assert!(out.len() <= MAX_PLOTTED_POINTS);
        assert_eq!(out[0], points[0]);
        assert_eq!(*out.last().unwrap(), points[99_999]);
        assert!(out.contains(&[54_321.0, 50.0]));
        assert!(out.contains(&[77_777.0, -3.0]));
        assert!(out.windows(2).all(|w| w[0][0] < w[1][0]), "x order kept");
        // Short series are drawn as they are.
        assert_eq!(
            decimate(&points[..10], MAX_PLOTTED_POINTS),
            points[..10].to_vec()
        );
    }

    #[test]
    fn test_sync_appends_only_new_samples_and_resets_for_a_new_run() {
        let mut series = ResidualSeries::default();
        let mut samples: Vec<ResidualSample> = (1..=3).map(|i| sample(i, 2)).collect();
        series.sync(&samples);
        assert_eq!(series.full("f0").len(), 3);
        samples.push(sample(4, 3));
        series.sync(&samples);
        assert_eq!(series.full("f0").len(), 4);
        assert_eq!(series.full("f2"), &[[4.0, 1.0 / 7.0]]);
        assert_eq!(series.fields().len(), 3);
        // Another run (resumed from iteration 100): the old points are dropped.
        let other: Vec<ResidualSample> = (100..=101).map(|i| sample(i, 1)).collect();
        series.sync(&other);
        assert_eq!(series.full("f0").len(), 2);
        assert!(series.full("f2").is_empty());
    }

    /// MON-09: 20 variables over a long run (100,000 iterations — more than a 1-hour run
    /// produces) stay within the plot's bounds: at most 2,000 points per drawn line, and the
    /// cached series well under the 200 MB budget.
    #[test]
    fn test_mon09_twenty_variables_long_run_stays_bounded() {
        let mut series = ResidualSeries::default();
        let mut samples = Vec::new();
        for chunk in 0..10 {
            for i in 0..10_000 {
                samples.push(sample(chunk * 10_000 + i + 1, 20));
            }
            series.sync(&samples);
        }
        for field in series.fields() {
            assert!(series.plotted(&field).len() <= MAX_PLOTTED_POINTS);
            assert_eq!(series.full(&field).len(), 100_000);
        }
        assert!(
            series.memory_bytes() < 50 * 1024 * 1024,
            "{}",
            series.memory_bytes()
        );
    }
}
