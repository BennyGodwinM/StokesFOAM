//! Detects whether another copy of StokesFOAM is already running, so a second launch can
//! focus the first window instead of starting a second instance (TOR-01-mT5p854).

use single_instance::SingleInstance;

pub struct InstanceGuard {
    _lock: SingleInstance,
    pub is_first: bool,
}

/// Named per-app (not per-test) so a real second launch of the installed app is detected;
/// tests pass an explicit name so they don't collide with a developer's own running instance.
pub const DEFAULT_LOCK_NAME: &str = "stokesfoam-single-instance";

pub fn acquire(lock_name: &str) -> InstanceGuard {
    let lock = SingleInstance::new(lock_name).expect("failed to create single-instance lock");
    let is_first = lock.is_single();
    InstanceGuard {
        _lock: lock,
        is_first,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-mT5p854 (mechanism half): a second attempt to acquire the same named lock while
    /// the first guard is still alive observes that it is not the first instance. The actual
    /// "focus and restore the running window" behavior is wired in `gui.rs` on top of this.
    #[test]
    fn test_second_acquire_is_not_first() {
        let lock_name = format!("stokesfoam-test-{}", std::process::id());
        let first = acquire(&lock_name);
        assert!(
            first.is_first,
            "first acquire should report is_first = true"
        );

        let second = acquire(&lock_name);
        assert!(
            !second.is_first,
            "second acquire should report is_first = false"
        );
    }
}
