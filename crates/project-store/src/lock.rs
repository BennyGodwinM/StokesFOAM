//! Unclean-shutdown detection via a lock file: present at launch (before this run's own
//! `acquire_lock`) means the previous run never reached a clean exit. TOR-08-9pSr1Ek.

use std::io;
use std::path::{Path, PathBuf};

pub fn lock_path(project_path: &Path) -> PathBuf {
    let mut name = project_path.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// `true` when the previous session's lock file is still present — it should have been removed
/// by `release_lock` on a clean exit, so its presence means the process never reached that
/// point (a force-kill, a crash, or a power cut).
pub fn was_unclean_shutdown(project_path: &Path) -> bool {
    lock_path(project_path).exists()
}

pub fn acquire_lock(project_path: &Path) -> io::Result<()> {
    std::fs::write(lock_path(project_path), b"")
}

pub fn release_lock(project_path: &Path) {
    let _ = std::fs::remove_file(lock_path(project_path));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_path() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-lock-test-{}-{n}.stokesfoam.json",
            std::process::id()
        ))
    }

    /// TOR-08-9pSr1Ek: a lock acquired and never released (simulating a force-stop) is detected
    /// as an unclean shutdown; releasing it clears the signal.
    #[test]
    fn test_lock_present_at_launch_means_unclean_shutdown() {
        let path = unique_path();
        assert!(!was_unclean_shutdown(&path));

        acquire_lock(&path).unwrap();
        assert!(was_unclean_shutdown(&path));

        release_lock(&path);
        assert!(!was_unclean_shutdown(&path));
    }
}
