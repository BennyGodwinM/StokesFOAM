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

/// Where the first instance records the loopback port its listener got. The port is assigned by
/// the OS (any fixed or hashed port can already be taken — e.g. by another program's ephemeral
/// connection — and then the second launch's signal would never arrive), so a second launch
/// reads it from here. One file per lock name, so tests and the real app never collide.
fn port_file(lock_name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("{lock_name}.port"))
}

/// Binds the first instance's listener on an OS-assigned loopback port and records the port.
fn bind_listener(lock_name: &str) -> std::io::Result<TcpListener> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    std::fs::write(port_file(lock_name), port.to_string())?;
    Ok(listener)
}

pub fn acquire(lock_name: &str) -> InstanceGuard {
    let lock = SingleInstance::new(lock_name).expect("failed to create single-instance lock");
    let is_first = lock.is_single();
    let listener = if is_first {
        match bind_listener(lock_name) {
            Ok(listener) => Some(listener),
            Err(e) => {
                tracing::warn!(
                    "A second launch will not be able to focus this window: the focus listener \
                     could not start ({e})."
                );
                None
            }
        }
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
/// else — sends a one-byte "focus" signal to the already-running first instance's listener, at
/// the port that instance recorded. Returns whether the signal was delivered: `false` when no
/// running instance is listening (it is still starting, or it was killed and its lock has not
/// been released yet).
pub fn signal_focus(lock_name: &str) -> bool {
    let port = std::fs::read_to_string(port_file(lock_name))
        .ok()
        .and_then(|text| text.trim().parse::<u16>().ok());
    let Some(port) = port else {
        return false;
    };
    // A refused loopback connection takes about 2 s to fail on Windows (it retries), which
    // would use up the whole wait of `acquire_or_focus` in one try: a running instance answers
    // well within this.
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    match TcpStream::connect_timeout(&address, std::time::Duration::from_millis(250)) {
        Ok(mut stream) => stream.write_all(&[1u8]).is_ok(),
        Err(_) => false,
    }
}

/// What a launch should do, decided by `acquire_or_focus`.
pub enum Launch {
    /// No other instance holds the lock: this launch shows the window.
    First(InstanceGuard),
    /// A running instance took the focus signal: this launch exits.
    Focused,
    /// Another instance holds the lock but never answered within the wait.
    Unresponsive,
}

/// How long a second launch waits for a running instance to answer (or for a killed one to
/// release its lock) before it reports it — within TOR-01-mT5p854's 2 seconds.
pub const FOCUS_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// TOR-01-mT5p854 / issue #53: takes the lock, or signals the instance that holds it. A holder
/// that does not answer is usually one that was just killed (Windows releases its lock a moment
/// after the process dies) or one still starting, so the lock and the signal are both retried
/// until `wait` runs out — never a silent exit while the lock is only briefly held.
pub fn acquire_or_focus(lock_name: &str, wait: std::time::Duration) -> Launch {
    let deadline = std::time::Instant::now() + wait;
    loop {
        let guard = acquire(lock_name);
        if guard.is_first {
            return Launch::First(guard);
        }
        // This handle on the lock must go before the next try, or it keeps the lock alive.
        drop(guard);
        if signal_focus(lock_name) {
            return Launch::Focused;
        }
        if std::time::Instant::now() >= deadline {
            return Launch::Unresponsive;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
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
        // The listener must really be up (it was silently missing when a hashed fixed port
        // happened to be taken — CI flake and a real focus failure).
        assert!(first.listener.is_some(), "the focus listener must start");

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

    /// Issue #53 — Given an instance that holds the lock but no longer answers (killed: its
    /// listener is gone and Windows has not released its lock yet), When the app is launched
    /// again and the lock is released 300 ms later, Then the launch becomes the first instance
    /// instead of exiting silently.
    #[test]
    fn test_launch_waits_out_a_killed_instance_and_starts() {
        let lock_name = format!("stokesfoam-test-killed-{}", std::process::id());
        let mut dead = acquire(&lock_name);
        assert!(dead.is_first);
        drop(dead.listener.take()); // it no longer answers
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(dead);
        });
        let started = std::time::Instant::now();
        let launch = acquire_or_focus(&lock_name, FOCUS_WAIT);
        releaser.join().unwrap();
        assert!(
            matches!(launch, Launch::First(ref g) if g.is_first),
            "the launch starts once the lock is free: {}",
            match launch {
                Launch::First(_) => "first",
                Launch::Focused => "focused",
                Launch::Unresponsive => "unresponsive",
            }
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    /// Issue #53 — a holder that never answers and never lets go is reported as unresponsive
    /// once the wait runs out (the launch then names the problem and the fix).
    #[test]
    fn test_launch_reports_a_holder_that_never_answers() {
        let lock_name = format!("stokesfoam-test-stuck-{}", std::process::id());
        let mut stuck = acquire(&lock_name);
        drop(stuck.listener.take());
        let launch = acquire_or_focus(&lock_name, std::time::Duration::from_millis(300));
        assert!(matches!(launch, Launch::Unresponsive));
        drop(stuck);
    }

    /// TOR-01-mT5p854 — a running instance that answers is focused, and the launch exits.
    #[test]
    fn test_launch_focuses_a_running_instance() {
        let lock_name = format!("stokesfoam-test-running-{}", std::process::id());
        let mut first = acquire(&lock_name);
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_focus_listener(&mut first, move || {
            let _ = tx.send(());
        });
        let launch = acquire_or_focus(&lock_name, FOCUS_WAIT);
        assert!(matches!(launch, Launch::Focused));
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .expect("the running instance got the focus signal");
    }

    #[test]
    fn test_should_show_window() {
        assert!(should_show_window(true));
        assert!(!should_show_window(false));
    }
}
