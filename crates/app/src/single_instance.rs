//! Detects whether another copy of StokesFOAM is already running, so a second launch can
//! focus the first window instead of starting a second instance (TOR-01-mT5p854).

use single_instance::SingleInstance;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

pub struct InstanceGuard {
    _lock: SingleInstance,
    /// The lock name this guard was taken under — what its listener acknowledges (`focus_ack`).
    lock_name: String,
    pub is_first: bool,
    /// Bound only when `is_first` — the port a second launch signals to ask this instance to
    /// focus and restore its window.
    listener: Option<TcpListener>,
}

/// Named per-app (not per-test) so a real second launch of the installed app is detected;
/// tests pass an explicit name so they don't collide with a developer's own running instance.
pub const DEFAULT_LOCK_NAME: &str = "stokesfoam-single-instance";

/// Issue #146: the lock name for a launch with its own app-data folder (`--app-data`): one per
/// folder, so a system check's launches never collide with the user's copy or with each other.
pub fn lock_name_for(app_data: &std::path::Path) -> Result<String, String> {
    // However the folder is spelled (relative, `.\x`, other letter case, a link), it is the same
    // folder and so the same lock: two live copies must never share one `app-state.json`. The
    // folder was made before this is called, so failing to resolve it is a real problem and is
    // reported, never hashed as given (a second spelling would then get a second lock).
    let resolved = std::fs::canonicalize(app_data).map_err(|e| {
        let name = app_data.file_name().map_or_else(
            || "the folder".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        format!(
            "Error: the --app-data folder '{name}' could not be resolved ({e}). Check that it \
             still exists and that you can read it, then run again."
        )
    })?;
    let app_data = resolved.as_path();
    // FNV-1a over the folder's text: stable, and the name only has to differ between folders.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    // path-ok: hashed to a lock name, never shown
    for byte in app_data.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    Ok(format!("{DEFAULT_LOCK_NAME}-{hash:016x}"))
}

/// Where the first instance records the loopback port its listener got. The port is assigned by
/// the OS (any fixed or hashed port can already be taken — e.g. by another program's ephemeral
/// connection — and then the second launch's signal would never arrive), so a second launch
/// reads it from here. One file per lock name, so tests and the real app never collide.
pub fn port_file(lock_name: &str) -> std::path::PathBuf {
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
        lock_name: lock_name.to_string(),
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
    let Ok(mut stream) =
        TcpStream::connect_timeout(&address, std::time::Duration::from_millis(250))
    else {
        return false;
    };
    // Issue #155: the recorded port may by now belong to someone else (a killed instance's port
    // is free for the OS to hand out again), so connecting proves nothing. Only this lock's
    // listener sends this lock's acknowledgement; anything else — silence, another answer,
    // another StokesFOAM instance's — is "no running instance", and the launch carries on with
    // the stale-lock path of issue #53.
    let _ = stream.set_read_timeout(Some(ACK_WAIT));
    let _ = stream.set_write_timeout(Some(ACK_WAIT));
    if stream.write_all(&focus_request(lock_name)).is_err() {
        return false;
    }
    read_line_limited(&stream).is_some_and(|line| line == focus_ack(lock_name))
}

/// How long either side waits for the other's line of the focus exchange.
const ACK_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// Issue #155: what a second launch sends: this lock's name, on one line.
fn focus_request(lock_name: &str) -> Vec<u8> {
    format!("stokesfoam focus {lock_name}\n").into_bytes()
}

/// Issue #155: what only this lock's listener answers a valid request with.
fn focus_ack(lock_name: &str) -> Vec<u8> {
    format!("stokesfoam focused {lock_name}\n").into_bytes()
}

/// One line (with its newline) from `stream`, or `None` if it does not arrive in time, is
/// longer than a lock name could make it, or the connection ends first.
fn read_line_limited(stream: &TcpStream) -> Option<Vec<u8>> {
    use std::io::BufRead;
    let mut line = Vec::new();
    let mut reader = std::io::BufReader::new(stream.take(256));
    reader.read_until(b'\n', &mut line).ok()?;
    line.ends_with(b"\n").then_some(line)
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
        let lock_name = guard.lock_name.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                // Issue #155: only a request for this lock is answered and acted on — another
                // program that connects to the port gets neither an acknowledgement nor a
                // focused window, and cannot hold the listener (every wait has a timeout).
                let _ = stream.set_read_timeout(Some(ACK_WAIT));
                let _ = stream.set_write_timeout(Some(ACK_WAIT));
                let valid = read_line_limited(&stream)
                    .is_some_and(|line| line == focus_request(&lock_name));
                if valid && stream.write_all(&focus_ack(&lock_name)).is_ok() {
                    on_signal();
                }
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

    /// Issue #146 review: a folder that cannot be resolved is reported (its name and the cause),
    /// never hashed as given. Here the folder does not exist; the real launch makes it first, so
    /// this is what a folder removed in between would give.
    #[test]
    fn test_issue_146_an_unresolvable_folder_is_an_error_naming_it() {
        let missing = std::env::temp_dir()
            .join(format!("stokesfoam-no-such-folder-{}", std::process::id()))
            .join("missing-data");
        let message = lock_name_for(&missing).unwrap_err();
        assert!(
            message
                .starts_with("Error: the --app-data folder 'missing-data' could not be resolved ("),
            "{message}"
        );
        assert!(message.contains("then run again."), "{message}");
        assert!(
            !message.contains("stokesfoam-no-such-folder"),
            "the folder's name only, never its path: {message}"
        );
    }

    /// Issue #146 review: two spellings of one folder (a `..` detour, another letter case, a
    /// trailing separator) are one lock, so two live copies never share an `app-state.json`; a
    /// different folder is a different lock.
    #[test]
    fn test_issue_146_lock_name_is_the_same_for_every_spelling_of_a_folder() {
        let root =
            std::env::temp_dir().join(format!("stokesfoam-lock-name-{}", std::process::id()));
        let folder = root.join("Data");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(root.join("detour")).unwrap();
        let plain = lock_name_for(&folder).unwrap();
        let detour = lock_name_for(&root.join("detour").join("..").join("Data")).unwrap();
        assert_eq!(plain, detour, "a `..` detour is the same folder");
        let trailing = lock_name_for(&folder.join("")).unwrap();
        assert_eq!(plain, trailing, "a trailing separator is the same folder");
        if cfg!(windows) {
            let upper = std::path::PathBuf::from(folder.to_string_lossy().to_uppercase());
            assert_eq!(
                plain,
                lock_name_for(&upper).unwrap(),
                "letter case is the same folder"
            );
        }
        let other = root.join("Other");
        std::fs::create_dir_all(&other).unwrap();
        assert_ne!(
            plain,
            lock_name_for(&other).unwrap(),
            "another folder is another lock"
        );
        let _ = std::fs::remove_dir_all(root);
    }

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

    /// A listener that is not this app's: it accepts every connection and reads what it is
    /// sent, but never sends the acknowledgement. Returns its port and a flag set once anything
    /// has connected.
    fn decoy_listener() -> (u16, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let connected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = std::sync::Arc::clone(&connected);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                seen.store(true, std::sync::atomic::Ordering::SeqCst);
                let mut buf = [0u8; 256];
                let _ = stream.read(&mut buf);
            }
        });
        (port, connected)
    }

    /// Issue #155 — Given the port a killed instance recorded now belongs to some other
    /// listener (the OS hands freed ports out again), When a second launch signals focus, Then
    /// the stranger's silence is not "focused": `signal_focus` is false. The same for a stranger
    /// that answers with something other than this lock's acknowledgement, and for another
    /// StokesFOAM instance (a different lock name) — whose window is not focused either.
    #[test]
    fn test_issue_155_a_stranger_on_the_recorded_port_is_not_the_instance() {
        let lock_name = format!("stokesfoam-test-stranger-{}", std::process::id());

        // 1. A listener that never answers.
        let (port, connected) = decoy_listener();
        std::fs::write(port_file(&lock_name), port.to_string()).unwrap();
        assert!(
            !signal_focus(&lock_name),
            "silence is not an acknowledgement"
        );
        assert!(connected.load(std::sync::atomic::Ordering::SeqCst));

        // 2. A listener that answers with the wrong acknowledgement.
        let wrong = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        std::fs::write(
            port_file(&lock_name),
            wrong.local_addr().unwrap().port().to_string(),
        )
        .unwrap();
        std::thread::spawn(move || {
            for mut stream in wrong.incoming().flatten() {
                let mut buf = [0u8; 256];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"1");
            }
        });
        assert!(!signal_focus(&lock_name), "an old-style one-byte answer");

        // 3. Another StokesFOAM instance, under another lock name: it must not be focused.
        let other_name = format!("stokesfoam-test-other-{}", std::process::id());
        let mut other = acquire(&other_name);
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_focus_listener(&mut other, move || {
            let _ = tx.send(());
        });
        std::fs::copy(port_file(&other_name), port_file(&lock_name)).unwrap();
        assert!(!signal_focus(&lock_name), "not this lock's instance");
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(300))
                .is_err(),
            "the other instance's window was not asked to focus"
        );
        // Its own launch still focuses it.
        assert!(signal_focus(&other_name));
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .expect("the right instance is focused");
    }

    /// Issue #155 — the flake this fixes, deterministically: the killed instance's recorded
    /// port is now a stranger's, and its lock is released 300 ms later. The launch waits it out
    /// and starts (the issue #53 path); it never reports "focused" and exits.
    #[test]
    fn test_issue_155_launch_does_not_exit_on_a_stale_port_file() {
        let lock_name = format!("stokesfoam-test-stale-port-{}", std::process::id());
        let mut dead = acquire(&lock_name);
        assert!(dead.is_first);
        drop(dead.listener.take());
        let (port, connected) = decoy_listener();
        std::fs::write(port_file(&lock_name), port.to_string()).unwrap();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(dead);
        });
        let launch = acquire_or_focus(&lock_name, FOCUS_WAIT);
        releaser.join().unwrap();
        assert!(
            matches!(launch, Launch::First(ref guard) if guard.is_first),
            "the launch starts once the lock is free"
        );
        assert!(
            connected.load(std::sync::atomic::Ordering::SeqCst),
            "the stranger was tried"
        );
    }

    #[test]
    fn test_should_show_window() {
        assert!(should_show_window(true));
        assert!(!should_show_window(false));
    }
}
