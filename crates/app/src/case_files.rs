//! Issue #57: stamps of the case files a project state depends on, so Undo/Redo can tell
//! whether the files on disk still match the state being restored.
//!
//! Undo and Redo restore in-memory project state (`ProjectState`), but meshing and Case Setup
//! also write files into the case directory. A state records the stamp of those files as they
//! were when it was made (`MeshState::disk_stamp`, `CaseSetupState::written_stamp`). Before a
//! state is restored, `gui.rs` compares those stamps with the disk. The Case Setup files are
//! written again from the restored values when they differ. A mesh that differs is refused
//! with a named reason, because undo cannot bring back an earlier mesh.
//!
//! The stamp is FNV-1a 64 (stable across Rust releases, unlike `DefaultHasher`), because it is
//! saved in the project file with the rest of the state.

use std::path::Path;

/// The `constant/polyMesh` files that define a mesh.
const MESH_FILES: [&str; 5] = ["boundary", "points", "faces", "owner", "neighbour"];

/// How much of `owner` to hash: its header, whose `note` names the point, cell, and face counts.
const OWNER_HEADER_BYTES: usize = 2048;

/// Every file Case Setup's Solve writes (`case_writer::dict_writer::write_case`), including the
/// `controlDict` it completes.
const SETUP_FILES: [&str; 13] = [
    "system/controlDict",
    "system/fvSchemes",
    "system/fvSolution",
    "constant/transportProperties",
    "constant/physicalProperties",
    "constant/turbulenceProperties",
    "constant/momentumTransport",
    "0/U",
    "0/p",
    "0/k",
    "0/nut",
    "0/epsilon",
    "0/omega",
];

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    /// A name, then a length, so two different file lists never hash alike by concatenation.
    fn field(&mut self, name: &str, bytes: &[u8]) {
        self.write(name.as_bytes());
        self.write(&(bytes.len() as u64).to_le_bytes());
        self.write(bytes);
    }
}

/// The stamp of the mesh at the case root: the boundary file in full, the size of every other
/// mesh file, and the `owner` header (point, cell, and face counts). A different mesh changes
/// at least one of these; reading `points` in full would cost seconds on a large mesh.
pub fn mesh_stamp(case_dir: &Path) -> u64 {
    let mut h = Fnv::new();
    let dir = case_dir.join("constant").join("polyMesh");
    for name in MESH_FILES {
        let path = dir.join(name);
        match std::fs::metadata(&path) {
            Ok(meta) if meta.is_file() => {
                h.field(name, &meta.len().to_le_bytes());
                if name == "boundary" {
                    h.field("boundary-text", &std::fs::read(&path).unwrap_or_default());
                } else if name == "owner" {
                    let bytes = std::fs::read(&path).unwrap_or_default();
                    h.field(
                        "owner-header",
                        &bytes[..bytes.len().min(OWNER_HEADER_BYTES)],
                    );
                }
            }
            _ => h.field(name, b"absent"),
        }
    }
    h.0
}

/// The stamp of the files Case Setup writes, by content.
pub fn setup_stamp(case_dir: &Path) -> u64 {
    let mut h = Fnv::new();
    for relative in SETUP_FILES {
        match std::fs::read(case_dir.join(relative)) {
            Ok(bytes) => h.field(relative, &bytes),
            Err(_) => h.field(relative, b"absent"),
        }
    }
    h.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_case(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-files-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("constant/polyMesh")).unwrap();
        std::fs::create_dir_all(dir.join("system")).unwrap();
        dir
    }

    #[test]
    fn test_mesh_stamp_follows_the_mesh_and_ignores_other_files() {
        let dir = temp_case("mesh");
        let empty = mesh_stamp(&dir);
        std::fs::write(dir.join("constant/polyMesh/boundary"), "2\n(wing\ndomain)").unwrap();
        std::fs::write(dir.join("constant/polyMesh/owner"), "note \"nCells:8\"").unwrap();
        std::fs::write(dir.join("constant/polyMesh/points"), "8 points").unwrap();
        let first = mesh_stamp(&dir);
        assert_ne!(first, empty);
        assert_eq!(mesh_stamp(&dir), first, "stable");
        std::fs::write(dir.join("system/fvSchemes"), "anything").unwrap();
        assert_eq!(mesh_stamp(&dir), first, "Case Setup files are not the mesh");
        std::fs::write(dir.join("constant/polyMesh/owner"), "note \"nCells:64\"").unwrap();
        assert_ne!(mesh_stamp(&dir), first, "a different cell count");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_setup_stamp_follows_the_solver_dictionaries() {
        let dir = temp_case("setup");
        std::fs::write(dir.join("system/fvSchemes"), "divSchemes { default none; }").unwrap();
        let meshing = setup_stamp(&dir);
        std::fs::write(
            dir.join("system/fvSchemes"),
            "divSchemes { div(phi,U) bounded; }",
        )
        .unwrap();
        let solving = setup_stamp(&dir);
        assert_ne!(meshing, solving);
        std::fs::write(dir.join("constant/polyMesh/points"), "a new mesh").unwrap();
        assert_eq!(
            setup_stamp(&dir),
            solving,
            "the mesh is not a Case Setup file"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
