//! Reads the OpenFOAM mesh list files (`points`, `faces`, `owner`, `neighbour`, and the
//! `sets/*` StokesFOAM highlights failed cells from) in either `format ascii;` or
//! `format binary;` (issue #112). The format-aware readers live in
//! `post_processing::foam_files`, because the meshing crate depends on the post-processing crate
//! and both read the same mesh files (issue #153: Post-Processing reads binary cases too);
//! they are re-exported here so `meshing::foam_files` keeps its API.
//!
//! The `sets/*` files are the exception: real OpenFOAM v2406 and OpenFOAM 11 write them as ascii
//! lists even under `writeFormat binary`, so `read_set` reads them as text whatever the header
//! says, and a file that is not text, or has no header, is named.

use crate::quality_parser;
use std::path::Path;

pub use post_processing::foam_files::{named, read_faces, read_labels, read_points};

/// A `cellSet` / `faceSet` under `constant/polyMesh/sets/`.
pub fn read_set(path: &Path) -> Result<Vec<usize>, String> {
    let text = post_processing::foam_files::read_checked_text(path)?;
    quality_parser::parse_label_list(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("stokesfoam-meshing-sets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn header(arch: Option<&str>) -> Vec<u8> {
        let arch = arch.map_or(String::new(), |a| format!("    arch        \"{a}\";\n"));
        format!(
            "FoamFile\n{{\n    version     2.0;\n    format      binary;\n{arch}    class       \
             faceSet;\n    object      x;\n}}\n// * * * * * //\n\n"
        )
        .into_bytes()
    }

    /// Issue #112: a set file under a binary case is an ascii list (as real v2406 and OpenFOAM
    /// 11 write it) whatever its header says, in both layouts, and a set that is not text, or
    /// has no header, is named.
    #[test]
    fn test_issue_112_sets_are_ascii_lists_under_a_binary_header() {
        let mut bytes = header(Some("LSB;label=32;scalar=64"));
        bytes.extend(b"3\n(\n4\n5\n6\n)\n");
        assert_eq!(read_set(&file("set", &bytes)).unwrap(), vec![4, 5, 6]);
        let mut bytes = header(None);
        bytes.extend(b"2\n(\n10 \n11 \n)\n");
        assert_eq!(read_set(&file("set-of11", &bytes)).unwrap(), vec![10, 11]);

        let mut bytes = header(None);
        bytes.extend([0xff, 0xfe, 0x00]);
        let err = read_set(&file("set-garbled", &bytes)).unwrap_err();
        assert!(err.contains("not readable text"), "{err}");

        let err = read_set(&file("set-headerless", b"1\n(\n4\n)\n")).unwrap_err();
        assert!(err.contains("has no FoamFile header"), "{err}");
    }
}
