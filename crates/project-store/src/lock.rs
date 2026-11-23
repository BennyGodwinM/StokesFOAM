//! A project's lock file: it marks the project as open, and tells a crash from a clean exit.
//! TOR-08-9pSr1Ek.
//!
//! The file `<project>.lock` is held with an exclusive **operating-system file lock** for as long
//! as the process has the project open (issue #149):
//! - the OS releases the lock when the process ends *however* it ends, so a lock file that no
//!   live process holds is stale — the previous run never reached a clean exit
//!   (`was_unclean_shutdown`: a force-kill, a crash, a power cut);
//! - a lock file another live process holds is a project open in another window
//!   (`is_held`, and `acquire_lock` refusing with `LockError::HeldElsewhere`);
//! - a clean exit calls `ProjectLock::release`, which removes the file.
//!
//! Dropping a `ProjectLock` without `release` leaves the file behind with its lock gone — exactly
//! what the end of a killed process looks like.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// The lock file of the project file at `project_path`.
pub fn lock_path(project_path: &Path) -> PathBuf {
    let mut name = project_path.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// Why a project's lock could not be taken.
#[derive(Debug)]
pub enum LockError {
    /// Another live process holds it: the project is open in another window. `holder` is that
    /// process's id when it could be read.
    HeldElsewhere { holder: Option<u32> },
    /// The lock file could not be created or locked (a read-only folder, a file system without
    /// file locking).
    Io(io::Error),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LockError::HeldElsewhere {
                holder: Some(pid), ..
            } => write!(f, "it is open in another StokesFOAM window (process {pid})"),
            LockError::HeldElsewhere { holder: None } => {
                write!(f, "it is open in another StokesFOAM window")
            }
            LockError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// A project's lock, held until `release` (or until the process ends).
#[derive(Debug)]
pub struct ProjectLock {
    file: File,
    path: PathBuf,
}

impl ProjectLock {
    /// The project file this lock is for.
    pub fn project_path(&self) -> PathBuf {
        let mut text = self
            .path
            .as_os_str()
            .to_owned()
            .into_string()
            .unwrap_or_default();
        text.truncate(text.len().saturating_sub(".lock".len()));
        PathBuf::from(text)
    }

    /// A clean exit or a switch to another project: unlocks and removes the lock file.
    pub fn release(self) {
        let _ = self.file.unlock();
        drop(self.file);
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The process id a lock file's holder wrote into it, if it can be read (a lock another process
/// holds may not allow reading on every platform).
fn read_holder(file: &mut File) -> Option<u32> {
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    text.trim().parse().ok()
}

/// Takes the project's lock: creates the lock file if there is none, or takes over one no live
/// process holds (a crashed run's), and locks it exclusively. `HeldElsewhere` when another live
/// process holds it.
pub fn acquire_lock(project_path: &Path) -> Result<ProjectLock, LockError> {
    let path = lock_path(project_path);
    // Opened without truncating: a live holder's id must not be wiped before we know we hold it.
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(LockError::Io)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(LockError::HeldElsewhere {
                holder: read_holder(&mut file),
            })
        }
        Err(TryLockError::Error(e)) => return Err(LockError::Io(e)),
    }
    // Held now: record who holds it, for the message a second window gets.
    file.set_len(0).map_err(LockError::Io)?;
    write!(file, "{}", std::process::id()).map_err(LockError::Io)?;
    let _ = file.flush();
    Ok(ProjectLock { file, path })
}

/// Whether a lock file exists that no live process holds — the previous run never reached a
/// clean exit (a force-kill, a crash, or a power cut). A lock this or another live process holds
/// is not stale.
pub fn was_unclean_shutdown(project_path: &Path) -> bool {
    let Ok(file) = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path(project_path))
    else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            true
        }
        Err(_) => false,
    }
}

/// Whether a live process holds the project's lock — this one or another. A caller that holds
/// the lock itself knows which.
pub fn is_held(project_path: &Path) -> bool {
    let Ok(file) = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path(project_path))
    else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    }
}

/// Removes a stale lock file (one no live process holds), e.g. after a recovery decision. A
/// lock a live process holds is left alone.
pub fn clear_stale_lock(project_path: &Path) {
    if was_unclean_shutdown(project_path) {
        let _ = std::fs::remove_file(lock_path(project_path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn unique_path() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-lock-test-{}-{n}.stokesfoam.json",
            std::process::id()
        ))
    }

    /// TOR-08-9pSr1Ek: a lock that is taken and then lost without being released (a force-stop:
    /// its holder is gone, its file remains) is detected as an unclean shutdown; a held lock is
    /// not; releasing it clears the signal.
    #[test]
    fn test_lock_present_at_launch_means_unclean_shutdown() {
        let path = unique_path();
        assert!(!was_unclean_shutdown(&path));

        let lock = acquire_lock(&path).unwrap();
        assert!(
            !was_unclean_shutdown(&path),
            "held by a live process: not stale"
        );
        assert!(is_held(&path));
        drop(lock); // what the end of a killed process looks like
        assert!(lock_path(&path).exists());
        assert!(
            was_unclean_shutdown(&path),
            "the holder is gone, the file remains"
        );
        assert!(!is_held(&path));

        // The next run takes the stale lock over, and releases it cleanly.
        let lock = acquire_lock(&path).unwrap();
        assert!(!was_unclean_shutdown(&path));
        lock.release();
        assert!(!lock_path(&path).exists());
        assert!(!was_unclean_shutdown(&path));
    }

    /// Issue #149: the lock is exclusive — while one holder has it, taking it again fails with
    /// `HeldElsewhere` (naming the holder's process), nothing is overwritten, and once it is
    /// released it can be taken. A stale lock is cleared without touching a live one.
    #[test]
    fn test_issue_149_the_lock_is_exclusive() {
        let path = unique_path();
        let first = acquire_lock(&path).unwrap();
        for _ in 0..3 {
            match acquire_lock(&path) {
                Err(LockError::HeldElsewhere { .. }) => {}
                other => panic!("a held lock must refuse: {other:?}"),
            }
        }
        clear_stale_lock(&path);
        assert!(lock_path(&path).exists(), "a live lock is left alone");
        assert!(is_held(&path));
        first.release();
        let second = acquire_lock(&path).unwrap();
        second.release();

        // A stale lock is removable.
        drop(acquire_lock(&path).unwrap());
        assert!(was_unclean_shutdown(&path));
        clear_stale_lock(&path);
        assert!(!lock_path(&path).exists());
    }

    /// Issue #149, across real processes: a second process refuses a lock this one holds, and a
    /// holder that is force-killed leaves a stale lock that is detected and taken over. The
    /// holder is this test binary run again on `lock_holder_process` (below).
    #[test]
    fn test_issue_149_another_process_holds_the_lock_until_it_is_killed() {
        let path = unique_path();
        let mut holder = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "lock::tests::lock_holder_process",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("STOKESFOAM_LOCK_HOLDER", &path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // Wait for it to say it holds the lock.
        let mut out = std::io::BufReader::new(holder.stdout.take().unwrap());
        let mut line = String::new();
        loop {
            line.clear();
            use std::io::BufRead;
            assert!(
                out.read_line(&mut line).unwrap() > 0,
                "the holder exited early"
            );
            if line.contains("HOLDING") {
                break;
            }
        }
        assert!(is_held(&path));
        assert!(!was_unclean_shutdown(&path));
        match acquire_lock(&path) {
            Err(LockError::HeldElsewhere { .. }) => {}
            other => panic!("another process holds it: {other:?}"),
        }

        // It is force-killed: the lock file stays, nobody holds it, and it is taken over.
        holder.kill().unwrap();
        holder.wait().unwrap();
        assert!(lock_path(&path).exists());
        assert!(
            was_unclean_shutdown(&path),
            "the killed holder's lock is stale"
        );
        acquire_lock(&path).unwrap().release();
    }

    /// The holder half of the test above: takes the lock named by `STOKESFOAM_LOCK_HOLDER`,
    /// says so, and holds it until it is killed. Not a test of its own (ignored).
    #[test]
    #[ignore = "run only as the lock-holding child of another test"]
    fn lock_holder_process() {
        let Some(path) = std::env::var_os("STOKESFOAM_LOCK_HOLDER") else {
            return;
        };
        let _lock = acquire_lock(Path::new(&path)).expect("the child takes the lock");
        println!("HOLDING");
        let _ = io::stdout().flush();
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}
