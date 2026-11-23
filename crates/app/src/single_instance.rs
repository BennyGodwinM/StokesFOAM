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
        lock_name: lock_name.to_string(),
        is_first,
        listener,
    }
}

/// TOR-01-mT5p854: called by a second launch (`is_first == false`) before it does anything
/// else — sends a one-line focus request (this lock's name; the listener answers with this
/// lock's acknowledgement line, issue #155) to the already-running first instance's listener, at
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
    let _ = stream.set_write_timeout(Some(ACK_WAIT));
    if stream.write_all(&focus_request(lock_name)).is_err() {
        return false;
    }
    read_line_limited(&stream).is_some_and(|line| line == focus_ack(lock_name))
}

/// How many connections the listener reads at once (a genuine launch needs one).
const MAX_CONNECTIONS: usize = 8;

/// How long either side waits, in total, for the other's line of the focus exchange.
const ACK_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// Issue #155: what a second launch sends: this lock's name, on one line.
fn focus_request(lock_name: &str) -> Vec<u8> {
    format!("stokesfoam focus {lock_name}\n").into_bytes()
}

/// Issue #155: what only this lock's listener answers a valid request with.
fn focus_ack(lock_name: &str) -> Vec<u8> {
    format!("stokesfoam focused {lock_name}\n").into_bytes()
}

/// The longest line of the focus exchange: a lock name's request or acknowledgement fits in it.
const MAX_LINE: usize = 256;

/// One line (with its newline) from `stream`, or `None` if all of it does not arrive within
/// `ACK_WAIT` of this call (one total deadline — issue #163: a per-read timeout let a client
/// that sent a byte every few hundred ms hold the reader for minutes), is longer than
/// `MAX_LINE`, or the connection ends first.
fn read_line_limited(stream: &TcpStream) -> Option<Vec<u8>> {
    let deadline = std::time::Instant::now() + ACK_WAIT;
    let mut line = Vec::new();
    let mut reader = stream;
    let mut byte = [0u8; 1];
    while line.len() < MAX_LINE {
        let remaining = deadline.checked_duration_since(std::time::Instant::now())?;
        stream.set_read_timeout(Some(remaining)).ok()?;
        match reader.read(&mut byte) {
            Ok(1) => {
                line.push(byte[0]);
                if byte[0] == b'\n' {
                    return Some(line);
                }
            }
            _ => return None,
        }
    }
    None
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
        let on_signal = std::sync::Arc::new(std::sync::Mutex::new(on_signal));
        let in_flight = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                // Issue #163: each connection is read on its own thread, so a slow or silent
                // local client cannot delay a genuine launch's request; at most
                // `MAX_CONNECTIONS` are read at once and the rest are closed unanswered.
                use std::sync::atomic::Ordering;
                if in_flight.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    in_flight.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let lock_name = lock_name.clone();
                let on_signal = std::sync::Arc::clone(&on_signal);
                let in_flight = std::sync::Arc::clone(&in_flight);
                std::thread::spawn(move || {
                    // Issue #155: only a request for this lock is answered and acted on —
                    // another program that connects to the port gets neither an
                    // acknowledgement nor a focused window. Every wait has a deadline.
                    let _ = stream.set_write_timeout(Some(ACK_WAIT));
                    let valid = read_line_limited(&stream)
                        .is_some_and(|line| line == focus_request(&lock_name));
                    if valid && stream.write_all(&focus_ack(&lock_name)).is_ok() {
                        if let Ok(on_signal) = on_signal.lock() {
                            on_signal();
                        }
                    }
                    in_flight.fetch_sub(1, Ordering::SeqCst);
                });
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

    /// A running instance with a real listener, and the channel its focus requests arrive on.
    fn running_instance(
        label: &str,
    ) -> (String, InstanceGuard, std::sync::mpsc::Receiver<()>, u16) {
        let lock_name = format!("stokesfoam-test-{label}-{}", std::process::id());
        let mut first = acquire(&lock_name);
        assert!(first.is_first);
        let port = first
            .listener
            .as_ref()
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_focus_listener(&mut first, move || {
            let _ = tx.send(());
        });
        (lock_name, first, rx, port)
    }

    /// Issue #163 — Given a local client that connected and then went silent, When a genuine
    /// second launch asks for focus, Then it is acknowledged within 400 ms (the silent client
    /// does not hold the listener), and the silent client is dropped at the line deadline.
    #[test]
    fn test_issue_163_a_silent_client_does_not_delay_a_focus_request() {
        let (lock_name, _first, rx, port) = running_instance("silent");
        let mut silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let started = std::time::Instant::now();
        assert!(signal_focus(&lock_name), "the genuine launch is focused");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(400),
            "focus took {:?} behind a silent client",
            started.elapsed()
        );
        rx.recv_timeout(std::time::Duration::from_secs(1))
            .expect("the window was asked to focus");
        // The silent connection is closed once the line deadline passes.
        silent
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let mut buf = [0u8; 8];
        assert!(
            matches!(silent.read(&mut buf), Ok(0) | Err(_)),
            "closed without an acknowledgement"
        );
        assert!(started.elapsed() < std::time::Duration::from_millis(1500));
    }

    /// Issue #163 — Given a client that sends one byte every 100 ms (each read arrives in time,
    /// the line never ends), Then the listener gives up at one total deadline (not per read:
    /// that was ~25 s), and a genuine launch meanwhile is focused within 400 ms.
    #[test]
    fn test_issue_163_a_dripping_client_is_cut_off_at_one_total_deadline() {
        let (lock_name, _first, rx, port) = running_instance("drip");
        let mut drip = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let started = std::time::Instant::now();
        let dripper = std::thread::spawn(move || {
            for _ in 0..40 {
                if drip.write_all(b"s").is_err() {
                    return started.elapsed();
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            started.elapsed()
        });
        std::thread::sleep(std::time::Duration::from_millis(150));
        let before = std::time::Instant::now();
        assert!(signal_focus(&lock_name));
        assert!(
            before.elapsed() < std::time::Duration::from_millis(400),
            "focus took {:?} behind a dripping client",
            before.elapsed()
        );
        rx.recv_timeout(std::time::Duration::from_secs(1))
            .expect("the window was asked to focus");
        // The dripper's writes start failing soon after the deadline (the listener closed it),
        // far before its 4 s plan finishes.
        let ended = dripper.join().unwrap();
        assert!(
            ended < std::time::Duration::from_millis(2500),
            "the dripping client was held for {ended:?}"
        );
    }

    /// Issue #163 — a line longer than the 256-byte limit is refused (no acknowledgement, no
    /// focus), and the listener still serves a genuine launch right after.
    #[test]
    fn test_issue_163_an_overlong_line_is_refused_and_the_listener_carries_on() {
        let (lock_name, _first, rx, port) = running_instance("long");
        let mut long = TcpStream::connect(("127.0.0.1", port)).unwrap();
        long.set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let mut line = vec![b'a'; 300];
        line.push(b'\n');
        long.write_all(&line).unwrap();
        let mut answer = Vec::new();
        let _ = long.read_to_end(&mut answer);
        assert!(answer.is_empty(), "no acknowledgement for a long line");
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(200))
                .is_err(),
            "a long line does not focus the window"
        );
        assert!(signal_focus(&lock_name));
        rx.recv_timeout(std::time::Duration::from_secs(1))
            .expect("a genuine launch still focuses");
    }

    #[test]
    fn test_should_show_window() {
        assert!(should_show_window(true));
        assert!(!should_show_window(false));
    }
}
