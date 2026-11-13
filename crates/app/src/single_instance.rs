//! Detects whether another copy of StokesFOAM is already running, so a second launch can
//! focus the first window instead of starting a second instance (TOR-01-mT5p854).

use single_instance::SingleInstance;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

pub struct InstanceGuard {
    _lock: SingleInstance,
    pub is_first: bool,
    /// Bound only when `is_first` — the port a second launch signals to ask this instance to
    /// focus and restore its window.
    listener: Option<TcpListener>,
}

/// Named per-app (not per-test) so a real second launch of the installed app is detected;
/// tests pass an explicit name so they don't collide with a developer's own running instance.
pub const DEFAULT_LOCK_NAME: &str = "stokesfoam-single-instance";

/// A fixed loopback port derived from the lock name — each lock name gets its own port so
/// concurrent tests (and the real app) never collide.
fn signal_port(lock_name: &str) -> u16 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    lock_name.hash(&mut hasher);
    49200 + (hasher.finish() % 15000) as u16
}

pub fn acquire(lock_name: &str) -> InstanceGuard {
    let lock = SingleInstance::new(lock_name).expect("failed to create single-instance lock");
    let is_first = lock.is_single();
    let listener = if is_first {
        TcpListener::bind(("127.0.0.1", signal_port(lock_name))).ok()
    } else {
        None
    };
    InstanceGuard {
        _lock: lock,
        is_first,
        listener,
    }
}

/// TOR-01-mT5p854: called by a second launch (`is_first == false`) before it does anything
/// else — sends a one-byte "focus" signal to the already-running first instance's listener.
pub fn signal_focus(lock_name: &str) {
    if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", signal_port(lock_name))) {
        let _ = stream.write_all(&[1u8]);
    }
}

/// TOR-01-mT5p854: spawns a background thread that blocks on the first instance's listener and
/// calls `on_signal` for every connection a second launch makes. A no-op if this instance is
/// not the first (no listener was bound).
pub fn spawn_focus_listener(guard: &mut InstanceGuard, on_signal: impl Fn() + Send + 'static) {
    if let Some(listener) = guard.listener.take() {
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 1];
                let _ = stream.read(&mut buf);
                on_signal();
            }
        });
    }
}

/// TOR-01-mT5p854 (full behavior, exit-before-GUI half): whether a launch should show a
/// window at all. A second launch (`is_first == false`) must exit without ever creating one.
pub fn should_show_window(is_first: bool) -> bool {
    is_first
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-mT5p854 (mechanism half): a second attempt to acquire the same named lock while
    /// the first guard is still alive observes that it is not the first instance.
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

    /// TOR-01-mT5p854 (full behavior): a second instance's focus signal is actually received
    /// by the first instance's listener thread — proves the real IPC mechanism `gui.rs` wires
    /// up, not just the lock-acquisition half.
    #[test]
    fn test_second_instance_signal_focuses_first() {
        let lock_name = format!("stokesfoam-test-signal-{}", std::process::id());
        let mut first = acquire(&lock_name);
        assert!(first.is_first);

        let (tx, rx) = std::sync::mpsc::channel();
        spawn_focus_listener(&mut first, move || {
            let _ = tx.send(());
        });

        // Give the listener thread a moment to start accepting.
        std::thread::sleep(std::time::Duration::from_millis(50));

        let second = acquire(&lock_name);
        assert!(!second.is_first);
        signal_focus(&lock_name);

        rx.recv_timeout(std::time::Duration::from_secs(2))
            .expect("the first instance should receive the second instance's focus signal");
    }

    #[test]
    fn test_should_show_window() {
        assert!(should_show_window(true));
        assert!(!should_show_window(false));
    }
}
