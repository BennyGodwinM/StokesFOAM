//! A 30-second-interval autosave writing the full project state to one of two rotating
//! recovery-segment files, and the recovery read that picks the newer valid one, falling back
//! to the older one (and naming the failure) if the newest is corrupted.
//! TOR-08-EV9wIAO / TOR-08-jXiRL4l / TOR-08-LkkHBWw.

use crate::atomic_write::{load_json, save_json};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

/// `true` once `AUTOSAVE_INTERVAL` has elapsed since `last`. A pure function (no I/O, no
/// `cfg(debug_assertions)` test-only switch needed) so it's trivially unit-testable and cheap to
/// call every frame — mirrors `GeometryWorkspace::progress_visibility`'s style.
pub fn should_autosave(last: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last) >= AUTOSAVE_INTERVAL
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generation {
    A,
    B,
}

impl Generation {
    pub fn next(self) -> Generation {
        match self {
            Generation::A => Generation::B,
            Generation::B => Generation::A,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Generation::A => "recovery-a",
            Generation::B => "recovery-b",
        }
    }
}

fn segment_path(dir: &Path, name: &str, generation: Generation) -> PathBuf {
    dir.join(format!("{name}.{}.json", generation.suffix()))
}

/// Writes `state` to the given generation's recovery-segment file, atomically. The caller
/// alternates `generation` each tick (`Generation::next`) so the *other* generation's file
/// always still holds the previous tick's state — the fallback TOR-08-LkkHBWw needs.
pub fn write_recovery_segment<T: Serialize>(
    dir: &Path,
    name: &str,
    state: &T,
    generation: Generation,
) -> std::io::Result<()> {
    save_json(&segment_path(dir, name, generation), state)
}

#[derive(Debug, PartialEq)]
pub struct RecoveryOutcome<T> {
    pub state: Option<T>,
    /// Set when the newer segment existed but could not be read — names which one, so the UI
    /// can show it on a banner (TOR-08-LkkHBWw). `None` when recovery is clean or nothing at
    /// all could be read.
    pub unrecoverable: Option<String>,
}

/// Reads both rotating segments and returns the newer-by-mtime one if it parses; if it exists
/// but doesn't parse, falls back to the older one and names the failure. If neither segment
/// exists or parses, `state` is `None`.
pub fn recover<T: DeserializeOwned>(dir: &Path, name: &str) -> RecoveryOutcome<T> {
    let a_path = segment_path(dir, name, Generation::A);
    let b_path = segment_path(dir, name, Generation::B);
    let a_mtime = std::fs::metadata(&a_path).and_then(|m| m.modified()).ok();
    let b_mtime = std::fs::metadata(&b_path).and_then(|m| m.modified()).ok();

    let (newer_path, newer_label, older_path, older_label) = match (a_mtime, b_mtime) {
        (Some(a), Some(b)) if a >= b => (a_path, "the A segment", b_path, "the B segment"),
        (Some(_), Some(_)) => (b_path, "the B segment", a_path, "the A segment"),
        (Some(_), None) => (a_path, "the A segment", b_path, "the B segment"),
        (None, Some(_)) => (b_path, "the B segment", a_path, "the A segment"),
        (None, None) => {
            return RecoveryOutcome {
                state: None,
                unrecoverable: Some("no autosave segment was found to recover from".to_string()),
            }
        }
    };

    match load_json::<T>(&newer_path) {
        Ok(state) => RecoveryOutcome {
            state: Some(state),
            unrecoverable: None,
        },
        Err(_) => match load_json::<T>(&older_path) {
            Ok(state) => RecoveryOutcome {
                state: Some(state),
                unrecoverable: Some(format!(
                    "the most recent autosave ({newer_label}) could not be read; recovered from {older_label} instead"
                )),
            },
            Err(_) => RecoveryOutcome {
                state: None,
                unrecoverable: Some(
                    "neither autosave segment could be read; nothing was recovered".to_string(),
                ),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
    struct DemoState {
        edit_count: u32,
    }

    fn unique_dir(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-autosave-test-{label}-{}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// TOR-08-EV9wIAO: exactly at (and past) the 30-second mark, not before.
    #[test]
    fn test_should_autosave_fires_at_30_seconds_not_before() {
        let last = Instant::now();
        assert!(!should_autosave(last, last + Duration::from_secs(29)));
        assert!(should_autosave(last, last + Duration::from_secs(30)));
        assert!(should_autosave(last, last + Duration::from_secs(31)));
    }

    /// TOR-08-jXiRL4l: simulate 100 edits ticking an autosave every 30 simulated seconds, then
    /// "crash" between ticks — recovery returns the state as of the last completed segment,
    /// never the in-progress (lost) edit, and the gap between them is at most one autosave
    /// interval (30s), comfortably under the 60s bound the TOR names.
    #[test]
    fn test_recover_after_100_edits_loses_at_most_one_autosave_interval() {
        let dir = unique_dir("hundred-edits");
        let start = Instant::now();
        let mut last_autosave = start;
        let mut simulated_now = start;
        let mut generation = Generation::A;
        let mut last_segmented_count = 0u32;

        for edit_count in 1..=100u32 {
            simulated_now += Duration::from_millis(300); // ~0.3s per edit, accumulating
            if should_autosave(last_autosave, simulated_now) {
                write_recovery_segment(&dir, "demo", &DemoState { edit_count }, generation)
                    .unwrap();
                generation = generation.next();
                last_autosave = simulated_now;
                last_segmented_count = edit_count;
            }
        }
        assert!(
            last_segmented_count > 0,
            "100 edits over 30s should have triggered at least one autosave tick"
        );
        // The process is "force-stopped" here — the last few edits since `last_segmented_count`
        // are lost, never written anywhere.

        let outcome = recover::<DemoState>(&dir, "demo");
        assert_eq!(outcome.unrecoverable, None);
        assert_eq!(outcome.state.unwrap().edit_count, last_segmented_count);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-08-LkkHBWw: when the newer segment is corrupted, recovery falls back to the older
    /// one and names the corrupted segment on the outcome.
    #[test]
    fn test_corrupted_latest_segment_falls_back_and_names_it() {
        let dir = unique_dir("corrupted");

        write_recovery_segment(&dir, "demo", &DemoState { edit_count: 7 }, Generation::A).unwrap();
        // Make B the newer-by-mtime segment, but corrupt its contents.
        std::thread::sleep(Duration::from_millis(10));
        std::fs::write(dir.join("demo.recovery-b.json"), b"{ not valid json").unwrap();

        let outcome = recover::<DemoState>(&dir, "demo");
        assert_eq!(outcome.state, Some(DemoState { edit_count: 7 }));
        let message = outcome
            .unrecoverable
            .expect("should name the corrupted segment");
        assert!(message.contains("could not be read"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recover_with_no_segments_reports_nothing_recovered() {
        let dir = unique_dir("empty");
        let outcome = recover::<DemoState>(&dir, "demo");
        assert_eq!(outcome.state, None);
        assert!(outcome.unrecoverable.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
