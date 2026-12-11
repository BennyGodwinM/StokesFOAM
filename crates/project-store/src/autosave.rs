//! A 30-second-interval autosave writing the full project state to one of two rotating
//! recovery-segment files on a background writer thread, and the recovery read that picks the
//! newest readable candidate (either segment, or the project file itself), naming what could
//! not be recovered when a newer candidate was damaged.
//! TOR-08-EV9wIAO / TOR-08-jXiRL4l / TOR-08-LkkHBWw.
//!
//! Every file this module writes is a [`Stamped`] document: the state plus the instant it was
//! written (`saved_at_unix_ns`, strictly increasing per writer). Recovery orders candidates by
//! that stamp rather than by file modification time, whose resolution is too coarse to order
//! writes made in quick succession.

use crate::atomic_write::{atomic_write, load_json};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

/// `true` once `AUTOSAVE_INTERVAL` has elapsed since `last`. A pure function so it is cheap to
/// call every frame.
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

pub fn segment_path(dir: &Path, name: &str, generation: Generation) -> PathBuf {
    dir.join(format!("{name}.{}.json", generation.suffix()))
}

/// A saved state plus when it was written.
#[derive(Debug, Serialize, Deserialize)]
pub struct Stamped<T> {
    pub saved_at_unix_ns: u64,
    pub state: T,
}

/// Writes `state` atomically as a [`Stamped`] document.
pub fn save_stamped<T: Serialize>(path: &Path, state: &T, saved_at_unix_ns: u64) -> io::Result<()> {
    let doc = Stamped {
        saved_at_unix_ns,
        state,
    };
    let json =
        serde_json::to_vec(&doc).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    atomic_write(path, &json)
}

/// Reads a project/segment file: a [`Stamped`] document, or (for files written before stamps
/// existed) a bare state, whose time is then its file modification time.
pub fn load_stamped<T: DeserializeOwned>(path: &Path) -> io::Result<(T, u64)> {
    let bytes = std::fs::read(path)?;
    if let Ok(doc) = serde_json::from_slice::<Stamped<T>>(&bytes) {
        return Ok((doc.state, doc.saved_at_unix_ns));
    }
    let state: T = load_json(path)?;
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(unix_ns)
        .unwrap_or(0);
    Ok((state, mtime))
}

fn unix_ns(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// `HH:MM:SS UTC` for a stamp — what the recovery banner names.
pub fn format_time_of_day_utc(unix_ns: u64) -> String {
    let secs = unix_ns / 1_000_000_000;
    let t = secs % 86_400;
    format!("{:02}:{:02}:{:02} UTC", t / 3600, (t / 60) % 60, t % 60)
}

/// What a background write was for — so the UI can say which save failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteTarget {
    ProjectFile,
    RecoverySegment,
    /// A change-history flush queued with [`BackgroundWriter::sync_before_saves`]. While the last
    /// one failed, project-file writes are held back (not written); the failure's report is
    /// the only report they get.
    History,
}

/// The outcome of one background write. `error` never contains a file path (only the OS's
/// own description of what went wrong), so it is safe to log and to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteReport {
    pub target: WriteTarget,
    pub error: Option<String>,
}

enum Job {
    Write {
        target: WriteTarget,
        write: Box<dyn FnOnce(u64) -> io::Result<()> + Send>,
    },
    /// A check the project-file writes queued after it wait for (`sync_before_saves`).
    Gate(Box<dyn FnOnce() -> io::Result<()> + Send>),
    /// Lets project-file writes through again whatever the last gate gave (`release_saves`).
    Release,
    Flush(mpsc::Sender<()>),
    Hold(mpsc::Receiver<()>),
    OnFailure(Box<dyn Fn() + Send>),
}

/// TOR-08-EV9wIAO: the one background thread every project save and autosave goes through.
/// The UI thread only hands over an already-captured snapshot; serializing and writing happen
/// here, one job at a time and in submission order, so two writes never race and a frame never
/// waits on the disk. Dropping the writer finishes every queued write first.
pub struct BackgroundWriter {
    tx: Option<mpsc::Sender<Job>>,
    reports: mpsc::Receiver<WriteReport>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl BackgroundWriter {
    pub fn new() -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Job>();
        let (report_tx, reports) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("stokesfoam-autosave".to_string())
            .spawn(move || {
                let mut last_stamp = 0u64;
                let mut on_failure: Option<Box<dyn Fn() + Send>> = None;
                // Whether the last gate failed: project-file writes are held back until one
                // passes (or `Release`).
                let mut held = false;
                for job in rx {
                    match job {
                        Job::Write {
                            target: WriteTarget::ProjectFile,
                            ..
                        } if held => {
                            // Never written ahead of the history it follows. The UI keeps the
                            // state and saves it again once the history is on disk.
                        }
                        Job::Gate(check) => {
                            let error = check().err().map(|e| e.to_string());
                            held = error.is_some();
                            let _ = report_tx.send(WriteReport {
                                target: WriteTarget::History,
                                error,
                            });
                            if held {
                                if let Some(wake) = &on_failure {
                                    wake();
                                }
                            }
                        }
                        Job::Release => held = false,
                        Job::Write { target, write } => {
                            // Strictly increasing, so recovery can always order two writes.
                            let stamp = unix_ns(SystemTime::now()).max(last_stamp + 1);
                            last_stamp = stamp;
                            let error = write(stamp).err().map(|e| e.to_string());
                            let failed = error.is_some();
                            let _ = report_tx.send(WriteReport { target, error });
                            if failed {
                                if let Some(wake) = &on_failure {
                                    wake();
                                }
                            }
                        }
                        Job::OnFailure(wake) => on_failure = Some(wake),
                        Job::Flush(done) => {
                            let _ = done.send(());
                        }
                        Job::Hold(release) => {
                            let _ = release.recv();
                        }
                    }
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            reports,
            handle: Some(handle),
        })
    }

    fn submit(&self, job: Job) {
        if let Some(tx) = &self.tx {
            // The worker only exits once `tx` is dropped (in `Drop`), so this cannot fail while
            // `self` is alive.
            let _ = tx.send(job);
        }
    }

    /// Queues a stamped atomic write of `state` to `path`.
    pub fn save<T: Serialize + Send + 'static>(
        &self,
        target: WriteTarget,
        path: PathBuf,
        state: T,
    ) {
        self.submit(Job::Write {
            target,
            write: Box::new(move |stamp| save_stamped(&path, &state, stamp)),
        });
    }

    /// Queues a write of `state` to `generation`'s recovery segment.
    pub fn write_recovery_segment<T: Serialize + Send + 'static>(
        &self,
        dir: &Path,
        name: &str,
        state: T,
        generation: Generation,
    ) {
        self.save(
            WriteTarget::RecoverySegment,
            segment_path(dir, name, generation),
            state,
        );
    }

    /// Queues `check` (the app passes a flush of the change history to disk) ahead of the
    /// writes queued after it: if it fails, project-file writes are held back — not written —
    /// until a later check passes or `release_saves` is queued, so a project is never saved
    /// ahead of the history its edits were recorded in (issue #149). Recovery segments are still
    /// written. The check's outcome is reported (`WriteTarget::History`), and a failure runs the
    /// `on_failure` callback.
    pub fn sync_before_saves(&self, check: impl FnOnce() -> io::Result<()> + Send + 'static) {
        self.submit(Job::Gate(Box::new(check)));
    }

    /// Lets the project-file writes queued after this through, whatever the last
    /// `sync_before_saves` check gave (the user chose to save ahead of the history).
    pub fn release_saves(&self) {
        self.submit(Job::Release);
    }

    /// Blocks until every write queued so far has finished.
    pub fn flush(&self) {
        let (done_tx, done_rx) = mpsc::channel();
        self.submit(Job::Flush(done_tx));
        let _ = done_rx.recv();
    }

    /// Test hook: stalls the worker until the returned sender is dropped (or sends), so a test
    /// can prove a save returned to the caller before the disk write happened.
    pub fn hold(&self) -> mpsc::Sender<()> {
        let (release_tx, release_rx) = mpsc::channel();
        self.submit(Job::Hold(release_rx));
        release_tx
    }

    /// Runs `wake` on the writer thread each time a write fails, right after its report is
    /// queued — so a UI that only redraws on demand learns of the failure at once instead of at
    /// its next unrelated redraw. Applies to writes queued after this call; replaces any earlier
    /// callback.
    pub fn on_failure(&self, wake: impl Fn() + Send + 'static) {
        self.submit(Job::OnFailure(Box::new(wake)));
    }

    /// Every write that has finished since the last call.
    pub fn drain_reports(&self) -> Vec<WriteReport> {
        self.reports.try_iter().collect()
    }
}

impl Drop for BackgroundWriter {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct RecoveryOutcome<T> {
    pub state: Option<T>,
    /// When the recovered state was saved.
    pub recovered_at_unix_ns: Option<u64>,
    /// Set when something could not be recovered: a sentence naming what was lost, for the
    /// recovery banner (TOR-08-LkkHBWw). `None` when recovery is complete.
    pub unrecoverable: Option<String>,
}

/// Recovers the newest readable state among both recovery segments and `project_file` (saved
/// after every edit), ordered by their save stamps. Any candidate that exists but cannot be read
/// — unless it is clearly older than what was recovered — means edits after the recovered
/// state's time may be lost, and the outcome says so.
pub fn recover<T: DeserializeOwned>(
    dir: &Path,
    name: &str,
    project_file: &Path,
) -> RecoveryOutcome<T> {
    let candidates = [
        segment_path(dir, name, Generation::A),
        segment_path(dir, name, Generation::B),
        project_file.to_path_buf(),
    ];
    let mut readable: Vec<(T, u64)> = Vec::new();
    let mut damaged_mtimes: Vec<Option<u64>> = Vec::new();
    for path in candidates.iter().filter(|p| p.exists()) {
        match load_stamped::<T>(path) {
            Ok(found) => readable.push(found),
            Err(_) => damaged_mtimes.push(
                std::fs::metadata(path)
                    .and_then(|m| m.modified())
                    .ok()
                    .map(unix_ns),
            ),
        }
    }
    readable.sort_by_key(|(_, stamp)| *stamp);

    match readable.pop() {
        Some((state, stamp)) => {
            // A damaged file whose modification time is more than a second before the
            // recovered state's stamp held only older edits; anything else may have held newer.
            let lost_newer = damaged_mtimes.iter().any(|mtime| match mtime {
                Some(m) => m.saturating_add(1_000_000_000) >= stamp,
                None => true,
            });
            RecoveryOutcome {
                state: Some(state),
                recovered_at_unix_ns: Some(stamp),
                unrecoverable: lost_newer.then(|| {
                    format!(
                        "Changes after {} could not be recovered: the last autosave was damaged.",
                        format_time_of_day_utc(stamp)
                    )
                }),
            }
        }
        None if !damaged_mtimes.is_empty() => RecoveryOutcome {
            state: None,
            recovered_at_unix_ns: None,
            unrecoverable: Some(
                "Nothing could be recovered: every autosave and the project file were damaged."
                    .to_string(),
            ),
        },
        None => RecoveryOutcome {
            state: None,
            recovered_at_unix_ns: None,
            unrecoverable: Some(
                "Nothing could be recovered: no autosave or project file was found.".to_string(),
            ),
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

    /// TOR-08-EV9wIAO (interval half): exactly at (and past) the 30-second mark, not before.
    #[test]
    fn test_should_autosave_fires_at_30_seconds_not_before() {
        let last = Instant::now();
        assert!(!should_autosave(last, last + Duration::from_secs(29)));
        assert!(should_autosave(last, last + Duration::from_secs(30)));
        assert!(should_autosave(last, last + Duration::from_secs(31)));
    }

    /// Issue #149 on the writer: a project save queued after a failed history flush is not
    /// written (recovery segments still are) until a later flush passes or the saves are
    /// released; the check runs before the save, in queue order, and its outcome is reported.
    #[test]
    fn test_project_saves_wait_for_the_history_check_before_them() {
        let dir = unique_dir("gate");
        let project = dir.join("demo.stokesfoam.json");
        let saved = || {
            load_stamped::<DemoState>(&project)
                .map(|(s, _)| s.edit_count)
                .ok()
        };
        let writer = BackgroundWriter::new().unwrap();
        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = order.clone();
        writer.sync_before_saves(move || {
            log.lock().unwrap().push("check");
            Ok(())
        });
        writer.save(
            WriteTarget::ProjectFile,
            project.clone(),
            DemoState { edit_count: 1 },
        );
        writer.flush();
        assert_eq!(saved(), Some(1));
        assert_eq!(*order.lock().unwrap(), ["check"]);
        let reports = writer.drain_reports();
        assert_eq!(
            reports,
            [
                WriteReport {
                    target: WriteTarget::History,
                    error: None
                },
                WriteReport {
                    target: WriteTarget::ProjectFile,
                    error: None
                },
            ]
        );

        writer.sync_before_saves(|| Err(io::Error::other("disk gone")));
        writer.save(
            WriteTarget::ProjectFile,
            project.clone(),
            DemoState { edit_count: 2 },
        );
        writer.write_recovery_segment(&dir, "demo", DemoState { edit_count: 2 }, Generation::A);
        writer.flush();
        assert_eq!(saved(), Some(1), "held behind the failed history flush");
        assert!(segment_path(&dir, "demo", Generation::A).exists());
        let reports = writer.drain_reports();
        assert_eq!(
            reports,
            [
                WriteReport {
                    target: WriteTarget::History,
                    error: Some("disk gone".to_string())
                },
                WriteReport {
                    target: WriteTarget::RecoverySegment,
                    error: None
                },
            ],
            "the held save gets no report of its own"
        );

        writer.sync_before_saves(|| Ok(()));
        writer.save(
            WriteTarget::ProjectFile,
            project.clone(),
            DemoState { edit_count: 3 },
        );
        writer.flush();
        assert_eq!(saved(), Some(3), "a passing flush lets saves through again");

        writer.sync_before_saves(|| Err(io::Error::other("disk gone")));
        writer.release_saves();
        writer.save(
            WriteTarget::ProjectFile,
            project.clone(),
            DemoState { edit_count: 4 },
        );
        writer.flush();
        assert_eq!(saved(), Some(4), "released: saved ahead of the history");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The writer returns before the disk write happens (a held worker has written nothing),
    /// then completes it in order.
    #[test]
    fn test_background_writer_does_not_block_caller_and_writes_in_order() {
        let dir = unique_dir("writer");
        let writer = BackgroundWriter::new().unwrap();
        let release = writer.hold();
        writer.write_recovery_segment(&dir, "demo", DemoState { edit_count: 1 }, Generation::A);
        writer.write_recovery_segment(&dir, "demo", DemoState { edit_count: 2 }, Generation::B);
        assert!(!segment_path(&dir, "demo", Generation::A).exists());
        drop(release);
        writer.flush();
        let (a, stamp_a) =
            load_stamped::<DemoState>(&segment_path(&dir, "demo", Generation::A)).unwrap();
        let (b, stamp_b) =
            load_stamped::<DemoState>(&segment_path(&dir, "demo", Generation::B)).unwrap();
        assert_eq!((a.edit_count, b.edit_count), (1, 2));
        assert!(stamp_b > stamp_a, "stamps must be strictly increasing");
        assert_eq!(writer.drain_reports().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `on_failure` runs on the writer thread for each failed write — after its report is
    /// queued — and never for a successful one.
    #[test]
    fn test_on_failure_runs_for_each_failed_write_only() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;
        let dir = unique_dir("on-failure");
        let writer = BackgroundWriter::new().unwrap();
        let calls = Arc::new(AtomicU32::new(0));
        let counted = calls.clone();
        writer.on_failure(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        writer.write_recovery_segment(&dir, "ok", DemoState { edit_count: 1 }, Generation::A);
        let missing = dir.join("no-such-folder");
        writer.write_recovery_segment(&missing, "bad", DemoState { edit_count: 2 }, Generation::A);
        writer.write_recovery_segment(&missing, "bad", DemoState { edit_count: 3 }, Generation::B);
        writer.flush();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let reports = writer.drain_reports();
        assert_eq!(reports.iter().filter(|r| r.error.is_some()).count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The newest readable candidate wins, ordered by stamp — a project file saved after the
    /// last segment is newer than it.
    #[test]
    fn test_recover_picks_newest_stamp_across_segments_and_project_file() {
        let dir = unique_dir("newest");
        let project = dir.join("demo.stokesfoam.json");
        save_stamped(
            &segment_path(&dir, "demo", Generation::A),
            &DemoState { edit_count: 1 },
            10,
        )
        .unwrap();
        save_stamped(
            &segment_path(&dir, "demo", Generation::B),
            &DemoState { edit_count: 2 },
            20,
        )
        .unwrap();
        save_stamped(&project, &DemoState { edit_count: 3 }, 30).unwrap();
        let outcome = recover::<DemoState>(&dir, "demo", &project);
        assert_eq!(outcome.state, Some(DemoState { edit_count: 3 }));
        assert_eq!(outcome.unrecoverable, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With no segments at all, the project file alone is recovered.
    #[test]
    fn test_recover_falls_back_to_project_file_without_segments() {
        let dir = unique_dir("project-only");
        let project = dir.join("demo.stokesfoam.json");
        save_stamped(&project, &DemoState { edit_count: 9 }, 5).unwrap();
        let outcome = recover::<DemoState>(&dir, "demo", &project);
        assert_eq!(outcome.state, Some(DemoState { edit_count: 9 }));
        assert_eq!(outcome.unrecoverable, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A damaged newest segment falls back to the next readable candidate and names the loss.
    #[test]
    fn test_damaged_newest_segment_falls_back_and_names_the_loss() {
        let dir = unique_dir("damaged");
        let project = dir.join("demo.stokesfoam.json");
        let stamp = unix_ns(SystemTime::now());
        save_stamped(
            &segment_path(&dir, "demo", Generation::A),
            &DemoState { edit_count: 7 },
            stamp,
        )
        .unwrap();
        std::fs::write(
            segment_path(&dir, "demo", Generation::B),
            b"{ not valid json",
        )
        .unwrap();
        let outcome = recover::<DemoState>(&dir, "demo", &project);
        assert_eq!(outcome.state, Some(DemoState { edit_count: 7 }));
        assert_eq!(
            outcome.unrecoverable,
            Some(format!(
                "Changes after {} could not be recovered: the last autosave was damaged.",
                format_time_of_day_utc(stamp)
            ))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recover_with_nothing_on_disk_reports_nothing_recovered() {
        let dir = unique_dir("empty");
        let outcome = recover::<DemoState>(&dir, "demo", &dir.join("demo.stokesfoam.json"));
        assert_eq!(outcome.state, None);
        assert!(outcome.unrecoverable.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_format_time_of_day_utc() {
        // 1970-01-02T01:02:03Z
        let ns = (86_400 + 3600 + 120 + 3) * 1_000_000_000u64;
        assert_eq!(format_time_of_day_utc(ns), "01:02:03 UTC");
    }
}
