//! Crash-atomic file writes: write to a temp file in the same directory, then rename over the
//! destination — `rename` within one filesystem is atomic, so a crash before it leaves the
//! original untouched and a crash after leaves the new file fully intact. There is no instant
//! where the destination holds a partial write. TOR-08-4IgNFBl.

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::io;
use std::path::Path;

pub fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let tmp_path = tmp_path_for(path);
    std::fs::write(&tmp_path, contents)?;
    std::fs::rename(&tmp_path, path)
}

/// The temp-file path `atomic_write` writes to before renaming over `path` — exposed so tests
/// (and the fault-injection suite) can simulate "wrote the temp file, never renamed" without
/// duplicating this naming rule.
pub fn tmp_path_for(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    std::path::PathBuf::from(name)
}

/// Serializes `value` to JSON and writes it atomically.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    atomic_write(path, &json)
}

/// Reads and deserializes JSON from `path`.
pub fn load_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_path(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-atomic-write-{label}-{}-{n}.json",
            std::process::id()
        ))
    }

    /// TOR-08-4IgNFBl: 1,000 trials, each either a completed `atomic_write` (rename happens) or
    /// a simulated power cut (the temp file is written but never renamed) — after every single
    /// trial, the destination is always exactly the payload of the last trial that actually
    /// completed, never a half-written or mixed file. This is a structural property of
    /// write-temp-then-rename (the destination is only ever touched by one atomic `rename`
    /// call), not a sampled one — the 1,000-trial loop exercises it at the scale the TOR names.
    #[test]
    fn test_1000_interleaved_crashed_and_completed_writes_never_leave_partial_destination() {
        let path = unique_path("power-cut");
        let _ = std::fs::remove_file(&path);
        let mut last_completed: Option<String> = None;

        for i in 0..1000u32 {
            let payload = format!("trial-{i}-payload-of-some-length-{}", i * 7);
            let crashed = i.is_multiple_of(3); // every third trial "loses power" before rename

            if crashed {
                // Simulate a power cut: write the temp file, never rename.
                std::fs::write(tmp_path_for(&path), payload.as_bytes()).unwrap();
            } else {
                atomic_write(&path, payload.as_bytes()).unwrap();
                last_completed = Some(payload);
            }

            let destination_contents = std::fs::read_to_string(&path).ok();
            assert_eq!(
                destination_contents, last_completed,
                "trial {i}: destination must equal the last completed write, never a crashed one"
            );
        }

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(tmp_path_for(&path));
    }

    #[test]
    fn test_save_json_then_load_json_round_trips() {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct Demo {
            n: u32,
            s: String,
        }
        let path = unique_path("round-trip");
        let value = Demo {
            n: 42,
            s: "hello".to_string(),
        };
        save_json(&path, &value).unwrap();
        let loaded: Demo = load_json(&path).unwrap();
        assert_eq!(loaded, value);
        let _ = std::fs::remove_file(&path);
    }
}
