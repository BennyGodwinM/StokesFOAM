//! Appends a `forces` function object per wall patch to `system/controlDict` — so the Force
//! Breakdown table (`post_processing::forces_reader`, TOR-05-2qbyXRx) has a per-patch
//! pressure/viscous force and moment output to read. Kept to this one new file and one new,
//! additive call in `dict_writer::write_case` (never rewriting `controlDict`'s existing
//! content) so this stays easy to merge alongside Epic cWg5k62's own controlDict function
//! objects (`forceCoeffs`, `decomposeParDict`), which also append to it.

use std::io::Write;
use std::path::Path;

/// One `<patch>_forces` function-object block per wall patch, moments about `moment_centre`
/// (the project's moment centre — a fixed `(0 0 0)` default today; no TOR or control yet makes
/// it user-configurable, see this epic's Key Decisions).
pub fn forces_function_object_text(wall_patches: &[String], moment_centre: [f64; 3]) -> String {
    let mut text = String::from("\nfunctions\n{\n");
    for patch in wall_patches {
        text.push_str(&format!(
            concat!(
                "    {patch}_forces\n",
                "    {{\n",
                "        type            forces;\n",
                "        libs            (\"libforces.so\");\n",
                "        patches         ({patch});\n",
                "        rho             rhoInf;\n",
                "        rhoInf          1;\n",
                "        CofR            ({cx} {cy} {cz});\n",
                "        writeControl    writeTime;\n",
                "        writeInterval   1;\n",
                "    }}\n",
            ),
            patch = patch,
            cx = moment_centre[0],
            cy = moment_centre[1],
            cz = moment_centre[2],
        ));
    }
    text.push_str("}\n");
    text
}

/// Appends the function objects to the case's existing `system/controlDict` (written earlier by
/// `meshing::case_writer`). Does nothing if there are no wall patches.
pub fn append_forces_function_objects(
    case_dir: &Path,
    wall_patches: &[String],
    moment_centre: [f64; 3],
) -> std::io::Result<()> {
    if wall_patches.is_empty() {
        return Ok(());
    }
    let path = case_dir.join("system").join("controlDict");
    // `.create(true)`: in the real app flow, `meshing::case_writer` has already written a real
    // `controlDict` by the time this runs, and this only appends to it. If it hasn't (this
    // crate exercised standalone, e.g. in its own tests), create a minimal file rather than
    // failing — the real flow's ordering means that never happens outside a test.
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(forces_function_object_text(wall_patches, moment_centre).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_dir(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-forces-fo-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    #[test]
    fn test_forces_function_object_text_has_one_block_per_wall_patch() {
        let text = forces_function_object_text(
            &["wing".to_string(), "fuselage".to_string()],
            [0.0, 0.0, 0.0],
        );
        assert!(text.contains("wing_forces"));
        assert!(text.contains("fuselage_forces"));
        assert!(text.contains("patches         (wing);"));
        assert!(text.contains("patches         (fuselage);"));
        assert!(text.contains("CofR            (0 0 0);"));
    }

    #[test]
    fn test_append_forces_function_objects_appends_to_existing_controldict() {
        let dir = unique_dir("append");
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/controlDict"), "application simpleFoam;\n").unwrap();

        append_forces_function_objects(&dir, &["wing".to_string()], [0.0, 0.0, 0.0]).unwrap();

        let text = std::fs::read_to_string(dir.join("system/controlDict")).unwrap();
        assert!(text.starts_with("application simpleFoam;\n"));
        assert!(text.contains("wing_forces"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_append_forces_function_objects_does_nothing_with_no_wall_patches() {
        let dir = unique_dir("empty");
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/controlDict"), "application simpleFoam;\n").unwrap();

        append_forces_function_objects(&dir, &[], [0.0, 0.0, 0.0]).unwrap();

        let text = std::fs::read_to_string(dir.join("system/controlDict")).unwrap();
        assert_eq!(text, "application simpleFoam;\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
