//! Appends a `forces` function object per wall patch to `system/controlDict` — so the Force
//! Breakdown table (`post_processing::forces_reader`, TOR-05-2qbyXRx) has a per-patch
//! pressure/viscous force and moment output to read. Kept to this one new file and one new,
//! additive call in `dict_writer::write_case` (never rewriting `controlDict`'s existing
//! content) so this stays easy to merge alongside Epic cWg5k62's own controlDict function
//! objects (`forceCoeffs`, `decomposeParDict`), which also append to it.

use std::path::Path;

/// The `<patch>_forces` function-object block bodies, one per wall patch, moments about
/// `moment_centre` (the project's moment centre — a fixed `(0 0 0)` default today; no TOR or
/// control yet makes it user-configurable, see this epic's Key Decisions). No surrounding
/// `functions { }` of its own — the caller inserts this into the shared block via
/// `functions_block::insert_or_append_functions_entry`.
pub fn forces_function_object_text(wall_patches: &[String], moment_centre: [f64; 3]) -> String {
    let mut text = String::new();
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
    text
}

/// Appends the function objects to the case's existing `system/controlDict` (written earlier by
/// `meshing::case_writer`). Does nothing if there are no wall patches. Order-independent of
/// `dict_writer::append_force_coeffs_function_object`: if a top-level `functions {}` block
/// already exists (written by either writer, whichever ran first), the new entries are inserted
/// into that same block rather than appending a second sibling `functions {}` block that
/// OpenFOAM would never read. Returns `Err` with no file changed when any patch name is not a
/// valid OpenFOAM word — same guard `dict_writer::append_force_coeffs_function_object` applies,
/// since a patch name becomes a bareword list entry in the generated dict text.
pub fn append_forces_function_objects(
    case_dir: &Path,
    wall_patches: &[String],
    moment_centre: [f64; 3],
) -> std::io::Result<()> {
    if wall_patches.is_empty() {
        return Ok(());
    }
    for patch in wall_patches {
        if !crate::functions_block::is_valid_openfoam_word(patch) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("patch name '{patch}' is not a valid OpenFOAM word"),
            ));
        }
    }
    let path = case_dir.join("system").join("controlDict");
    // In the real app flow, `meshing::case_writer` has already written a real `controlDict` by
    // the time this runs. If it hasn't (this crate exercised standalone, e.g. in its own
    // tests), start from an empty string rather than failing — the real flow's ordering means
    // that never happens outside a test.
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let entry = forces_function_object_text(wall_patches, moment_centre);
    let new_text = crate::functions_block::insert_or_append_functions_entry(existing, &entry);
    std::fs::write(&path, new_text)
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
    fn test_append_forces_function_objects_rejects_invalid_patch_name() {
        let dir = unique_dir("invalid");
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/controlDict"), "application simpleFoam;\n").unwrap();

        let result =
            append_forces_function_objects(&dir, &["wing; rm -rf".to_string()], [0.0, 0.0, 0.0]);
        assert!(result.is_err());
        let text = std::fs::read_to_string(dir.join("system/controlDict")).unwrap();
        assert_eq!(
            text, "application simpleFoam;\n",
            "no file change on rejection"
        );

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
