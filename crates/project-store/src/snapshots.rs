//! The snapshot store (Epic czhzI0d, TOR-06-xNpQNiR / TOR-06-rQSTdKm / TOR-06-0qWIpUu /
//! TOR-06-qWNiC3n / TOR-06-1nZkFiD): a plain-text snapshot of the case after every recorded
//! change, kept inside the project folder, with large files (the imported geometry) stored once
//! by content hash and only *referenced* from the snapshots.
//!
//! Layout, all under `<project_dir>/<project_name>.snapshots/` (a relative, portable folder —
//! nothing in it names an absolute path):
//!
//! ```text
//! snapshots/<id>.json     one plain-text snapshot per recorded change
//! blobs/<sha256>.bin      one copy of each distinct large file, named by its content hash
//! journal.json            present only while a roll-back is mid-way (see `write_journal`)
//! ```
//!
//! Every file is written with [`crate::atomic_write::atomic_write`], so a force-stop never
//! leaves a half-written snapshot, blob or journal. The crate is generic: a snapshot is the
//! caller's text, a blob is the caller's bytes.

use crate::atomic_write::atomic_write;
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};

/// The folder name of the store of project `project_name`, inside the project folder.
pub fn store_dir_name(project_name: &str) -> String {
    format!("{project_name}.snapshots")
}

/// How big the store is: what the History & Trust screen shows (TOR-06-qWNiC3n).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoreStats {
    pub snapshot_count: usize,
    pub blob_count: usize,
    /// The size of every file under the store folder, in bytes — the folder's size on disk.
    pub total_bytes: u64,
}

impl StoreStats {
    /// The size in megabytes (10^6 bytes), as the screen shows it.
    pub fn megabytes(&self) -> f64 {
        self.total_bytes as f64 / 1_000_000.0
    }
}

#[derive(Clone, Debug)]
pub struct SnapshotStore {
    root: PathBuf,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// A snapshot id is a file name: letters, digits, `-` and `_` only, so an id can never name a
/// path outside the store.
fn check_id(id: &str) -> io::Result<()> {
    if !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Ok(())
    } else {
        Err(invalid(
            "a snapshot id holds only letters, digits, '-' and '_'",
        ))
    }
}

fn check_hash(hash: &str) -> io::Result<()> {
    if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(invalid("a blob hash is 64 hexadecimal digits"))
    }
}

/// The SHA-256 of `bytes`, as 64 lowercase hexadecimal digits.
pub fn content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

impl SnapshotStore {
    pub fn new(project_dir: &Path, project_name: &str) -> Self {
        Self {
            root: project_dir.join(store_dir_name(project_name)),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn snapshot_path(&self, id: &str) -> PathBuf {
        self.root.join("snapshots").join(format!("{id}.json"))
    }

    fn blob_path(&self, hash: &str) -> PathBuf {
        self.root.join("blobs").join(format!("{hash}.bin"))
    }

    fn journal_path(&self) -> PathBuf {
        self.root.join("journal.json")
    }

    /// Stores `bytes` under its content hash and returns the hash. A file already stored under
    /// that hash is left alone, so a geometry that is part of ten snapshots is on disk once
    /// (TOR-06-rQSTdKm). A stored file that no longer matches its hash (a damaged copy) is written again.
    pub fn put_blob(&self, bytes: &[u8]) -> io::Result<String> {
        let hash = content_hash(bytes);
        let path = self.blob_path(&hash);
        if let Ok(meta) = std::fs::metadata(&path) {
            // The stored copy is trusted only if it still hashes to its name.
            if meta.len() == bytes.len() as u64
                && std::fs::read(&path).is_ok_and(|stored| content_hash(&stored) == hash)
            {
                return Ok(hash);
            }
        }
        std::fs::create_dir_all(self.root.join("blobs"))?;
        atomic_write(&path, bytes)?;
        Ok(hash)
    }

    /// The bytes stored under `hash`. They are hashed again: a blob that no longer matches its
    /// name is `InvalidData` (never silently used).
    pub fn get_blob(&self, hash: &str) -> io::Result<Vec<u8>> {
        check_hash(hash)?;
        let bytes = std::fs::read(self.blob_path(hash))?;
        if content_hash(&bytes) != hash.to_ascii_lowercase() {
            return Err(invalid(
                "a stored geometry file no longer matches its content hash",
            ));
        }
        Ok(bytes)
    }

    pub fn has_blob(&self, hash: &str) -> bool {
        check_hash(hash).is_ok() && self.blob_path(hash).is_file()
    }

    /// Writes snapshot `id` (replacing one of that id, atomically).
    pub fn put_snapshot(&self, id: &str, text: &str) -> io::Result<()> {
        check_id(id)?;
        std::fs::create_dir_all(self.root.join("snapshots"))?;
        atomic_write(&self.snapshot_path(id), text.as_bytes())
    }

    /// Snapshot `id`; `None` when there is none of that id.
    pub fn get_snapshot(&self, id: &str) -> io::Result<Option<String>> {
        check_id(id)?;
        match std::fs::read_to_string(self.snapshot_path(id)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn has_snapshot(&self, id: &str) -> bool {
        check_id(id).is_ok() && self.snapshot_path(id).is_file()
    }

    /// The id of every snapshot, sorted.
    pub fn snapshot_ids(&self) -> io::Result<Vec<String>> {
        let mut ids = Vec::new();
        match std::fs::read_dir(self.root.join("snapshots")) {
            Ok(entries) => {
                for entry in entries {
                    let name = entry?.file_name().to_string_lossy().into_owned();
                    if let Some(id) = name.strip_suffix(".json") {
                        ids.push(id.to_string());
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        ids.sort();
        Ok(ids)
    }

    /// The number of snapshots and the size of the whole store folder (TOR-06-qWNiC3n): the sum
    /// of the sizes of every file under it, which is what the folder holds on disk.
    pub fn stats(&self) -> io::Result<StoreStats> {
        fn walk(dir: &Path, stats: &mut StoreStats, depth: usize) -> io::Result<()> {
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e),
            };
            for entry in entries {
                let entry = entry?;
                let meta = entry.metadata()?;
                if meta.is_dir() {
                    walk(&entry.path(), stats, depth + 1)?;
                } else {
                    stats.total_bytes += meta.len();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let parent = dir.file_name().map(|n| n.to_string_lossy().into_owned());
                    match parent.as_deref() {
                        Some("snapshots") if name.ends_with(".json") => stats.snapshot_count += 1,
                        Some("blobs") if name.ends_with(".bin") => stats.blob_count += 1,
                        _ => {}
                    }
                }
            }
            Ok(())
        }
        let mut stats = StoreStats::default();
        walk(&self.root, &mut stats, 0)?;
        Ok(stats)
    }

    /// Records that a roll-back (or suppression) is about to change the case, holding `text` —
    /// whatever the caller needs to put the case back as it was (TOR-06-1nZkFiD). Written
    /// atomically *before* the case is touched; [`clear_journal`](Self::clear_journal) removes it
    /// once the change is complete. A journal still present when the project is next opened
    /// means the change was cut short.
    pub fn write_journal(&self, text: &str) -> io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        atomic_write(&self.journal_path(), text.as_bytes())
    }

    /// The text of the journal of an unfinished change; `None` when no change is unfinished.
    pub fn read_journal(&self) -> io::Result<Option<String>> {
        match std::fs::read_to_string(self.journal_path()) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn clear_journal(&self) -> io::Result<()> {
        match std::fs::remove_file(self.journal_path()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(label: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "stokesfoam-snapshots-{label}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_tor_06_rqstdkm_a_large_file_in_ten_snapshots_is_stored_once() {
        let project = dir("blob-once");
        let store = SnapshotStore::new(&project, "wing");
        let big = vec![7u8; 4_000_000];
        let mut sizes = Vec::new();
        for n in 1..=10 {
            let hash = store.put_blob(&big).unwrap();
            store
                .put_snapshot(
                    &format!("{n:06}"),
                    &format!("{{\"geometry\":\"{hash}\",\"n\":{n}}}"),
                )
                .unwrap();
            sizes.push(store.stats().unwrap().total_bytes);
        }
        let stats = store.stats().unwrap();
        assert_eq!(
            stats.blob_count, 1,
            "one copy of the file, named by its hash"
        );
        assert_eq!(stats.snapshot_count, 10);
        assert!(store.has_blob(&content_hash(&big)));
        for pair in sizes.windows(2) {
            assert!(
                pair[1] - pair[0] < 1_000_000,
                "each further snapshot grows the store by less than 1 MB"
            );
        }
    }

    #[test]
    fn test_tor_06_qwnic3n_the_size_equals_the_folder_on_disk() {
        let project = dir("size");
        let store = SnapshotStore::new(&project, "wing");
        for n in 1..=10 {
            store.put_snapshot(&format!("{n:06}"), "{\"a\":1}").unwrap();
        }
        store.put_blob(&[1, 2, 3, 4, 5]).unwrap();
        let mut on_disk = 0;
        fn sum(dir: &Path, total: &mut u64) {
            for e in std::fs::read_dir(dir).unwrap() {
                let e = e.unwrap();
                if e.path().is_dir() {
                    sum(&e.path(), total);
                } else {
                    *total += e.metadata().unwrap().len();
                }
            }
        }
        sum(store.root(), &mut on_disk);
        let stats = store.stats().unwrap();
        assert_eq!(stats.snapshot_count, 10);
        assert_eq!(stats.total_bytes, on_disk);
        assert!((stats.megabytes() - on_disk as f64 / 1e6).abs() < 1e-12);
    }

    #[test]
    fn test_snapshots_survive_a_reopen_and_ids_are_sorted() {
        let project = dir("reopen");
        let store = SnapshotStore::new(&project, "wing");
        store.put_snapshot("000002", "two").unwrap();
        store.put_snapshot("000001", "one").unwrap();
        drop(store);
        let reopened = SnapshotStore::new(&project, "wing");
        assert_eq!(reopened.snapshot_ids().unwrap(), vec!["000001", "000002"]);
        assert_eq!(
            reopened.get_snapshot("000002").unwrap().as_deref(),
            Some("two")
        );
        assert_eq!(reopened.get_snapshot("000003").unwrap(), None);
    }

    #[test]
    fn test_a_blob_that_no_longer_matches_its_hash_is_refused() {
        let project = dir("tamper");
        let store = SnapshotStore::new(&project, "wing");
        let hash = store.put_blob(b"geometry").unwrap();
        assert_eq!(store.get_blob(&hash).unwrap(), b"geometry");
        std::fs::write(store.blob_path(&hash), b"tampered").unwrap();
        let err = store.get_blob(&hash).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        // A torn copy is replaced on the next put.
        store.put_blob(b"geometry").unwrap();
        assert_eq!(store.get_blob(&hash).unwrap(), b"geometry");
    }

    #[test]
    fn test_an_id_or_hash_that_could_name_another_path_is_refused() {
        let project = dir("ids");
        let store = SnapshotStore::new(&project, "wing");
        for bad in ["", "../x", "a/b", "a\\b", "a.b", "C:x"] {
            assert!(store.put_snapshot(bad, "x").is_err(), "{bad:?}");
            assert!(store.get_snapshot(bad).is_err(), "{bad:?}");
        }
        assert!(store.get_blob("../../etc/passwd").is_err());
        assert!(store.get_blob("abc").is_err());
    }

    #[test]
    fn test_tor_06_1nzkfid_the_journal_is_present_until_cleared() {
        let project = dir("journal");
        let store = SnapshotStore::new(&project, "wing");
        assert_eq!(store.read_journal().unwrap(), None);
        store.write_journal("before").unwrap();
        // A new process sees it.
        let reopened = SnapshotStore::new(&project, "wing");
        assert_eq!(reopened.read_journal().unwrap().as_deref(), Some("before"));
        reopened.clear_journal().unwrap();
        assert_eq!(reopened.read_journal().unwrap(), None);
        reopened.clear_journal().unwrap();
    }

    #[test]
    fn test_a_missing_store_is_empty_not_an_error() {
        let project = dir("missing");
        let store = SnapshotStore::new(&project, "wing");
        assert_eq!(store.stats().unwrap(), StoreStats::default());
        assert!(store.snapshot_ids().unwrap().is_empty());
    }
}
