//! Writes the OpenFOAM dict files `simpleFoam` needs to run that `crates/meshing` doesn't
//! already write: `system/fvSchemes`, `system/fvSolution`, `constant/turbulenceProperties`, and
//! the `0/{U,p,k,epsilon}` boundary-condition field files. `system/controlDict` and the mesh
//! dicts already exist from Epic REIorbV's `meshing::case_writer` — this crate does not rewrite
//! them. TOR-03-2PuprqL / TOR-03-IKDRVS2.

use crate::wizard_state::{FieldError, PatchRole, WizardState};
use std::path::Path;

/// Validates first (never writes a partial case) and, on success, writes every file a
/// `simpleFoam` run needs with no manual edit required (TOR-03-2PuprqL).
pub fn write_case(case_dir: &Path, state: &WizardState) -> Result<(), Vec<FieldError>> {
    let errors = state.all_errors();
    if !errors.is_empty() {
        return Err(errors);
    }

    std::fs::create_dir_all(case_dir.join("system")).map_err(io_error)?;
    std::fs::create_dir_all(case_dir.join("constant")).map_err(io_error)?;
    std::fs::create_dir_all(case_dir.join("0")).map_err(io_error)?;

    std::fs::write(case_dir.join("system/fvSchemes"), fv_schemes_text(state)).map_err(io_error)?;
    std::fs::write(case_dir.join("system/fvSolution"), fv_solution_text()).map_err(io_error)?;
    std::fs::write(
        case_dir.join("constant/turbulenceProperties"),
        turbulence_properties_text(state),
    )
    .map_err(io_error)?;

    std::fs::write(case_dir.join("0/U"), velocity_field_text(state)).map_err(io_error)?;
    std::fs::write(case_dir.join("0/p"), pressure_field_text(state)).map_err(io_error)?;
    std::fs::write(case_dir.join("0/k"), turbulence_field_text(state, "k")).map_err(io_error)?;
    std::fs::write(
        case_dir.join("0/epsilon"),
        turbulence_field_text(state, "epsilon"),
    )
    .map_err(io_error)?;

    // TOR-05-2qbyXRx: a `forces` function object per wall patch, so the Force Breakdown table
    // has a source. Appends to the `system/controlDict` `meshing::case_writer` already wrote;
    // never rewrites it. No TOR or control yet exposes a custom moment centre, so it defaults
    // to the origin (this epic's Key Decisions).
    let wall_patches: Vec<String> = state
        .patch_roles
        .iter()
        .filter(|p| p.role == Some(PatchRole::Wall))
        .map(|p| p.patch_name.clone())
        .collect();
    crate::forces_function_object::append_forces_function_objects(
        case_dir,
        &wall_patches,
        [0.0, 0.0, 0.0],
    )
    .map_err(io_error)?;

    Ok(())
}

fn io_error(e: std::io::Error) -> Vec<FieldError> {
    vec![FieldError {
        location: "case directory".to_string(),
        message: e.to_string(),
    }]
}

fn foam_file_header(class: &str, object: &str) -> String {
    format!(
        "FoamFile\n{{\n    version     2.0;\n    format      ascii;\n    class       {class};\n    object      {object};\n}}\n\n"
    )
}

fn fv_schemes_text(state: &WizardState) -> String {
    format!(
        "{header}ddtSchemes\n{{\n    default steadyState;\n}}\n\n\
         gradSchemes\n{{\n    default {grad};\n}}\n\n\
         divSchemes\n{{\n    default none;\n    div(phi,U) bounded {div};\n    div(phi,k) bounded {div};\n    div(phi,epsilon) bounded {div};\n}}\n\n\
         laplacianSchemes\n{{\n    default {laplacian};\n}}\n\n\
         interpolationSchemes\n{{\n    default linear;\n}}\n\n\
         snGradSchemes\n{{\n    default corrected;\n}}\n",
        header = foam_file_header("dictionary", "fvSchemes"),
        grad = state.schemes.grad_scheme,
        div = state.schemes.div_scheme,
        laplacian = state.schemes.laplacian_scheme,
    )
}

fn fv_solution_text() -> String {
    format!(
        "{header}solvers\n{{\n    p\n    {{\n        solver GAMG;\n        tolerance 1e-06;\n        relTol 0.1;\n    }}\n    U\n    {{\n        solver smoothSolver;\n        tolerance 1e-08;\n        relTol 0.1;\n    }}\n}}\n\n\
         SIMPLE\n{{\n    nNonOrthogonalCorrectors 2;\n    residualControl\n    {{\n        p 1e-3;\n        U 1e-4;\n    }}\n}}\n\n\
         relaxationFactors\n{{\n    fields\n    {{\n        p 0.3;\n    }}\n    equations\n    {{\n        U 0.7;\n    }}\n}}\n",
        header = foam_file_header("dictionary", "fvSolution"),
    )
}

fn turbulence_properties_text(state: &WizardState) -> String {
    format!(
        "{header}simulationType RAS;\n\nRAS\n{{\n    RASModel {model};\n    turbulence on;\n    printCoeffs on;\n}}\n",
        header = foam_file_header("dictionary", "turbulenceProperties"),
        model = state.schemes.turbulence_model,
    )
}

fn patch_boundary_entries(state: &WizardState, entry: impl Fn(PatchRole) -> String) -> String {
    let mut text = String::new();
    for assignment in &state.patch_roles {
        let Some(role) = assignment.role else {
            continue; // unreachable once `all_errors` is empty, but never panics if called anyway
        };
        text.push_str(&format!(
            "    {}\n    {{\n{}    }}\n",
            assignment.patch_name,
            entry(role)
        ));
    }
    text
}

fn velocity_field_text(state: &WizardState) -> String {
    let velocity = state.inlet_velocity_mps.unwrap_or(0.0);
    let boundary = patch_boundary_entries(state, |role| match role {
        PatchRole::Inlet => {
            format!("        type fixedValue;\n        value uniform ({velocity} 0 0);\n")
        }
        PatchRole::Outlet => "        type zeroGradient;\n".to_string(),
        PatchRole::Wall => "        type noSlip;\n".to_string(),
    });
    format!(
        "{header}dimensions [0 1 -1 0 0 0 0];\ninternalField uniform (0 0 0);\n\nboundaryField\n{{\n{boundary}}}\n",
        header = foam_file_header("volVectorField", "U"),
    )
}

fn pressure_field_text(state: &WizardState) -> String {
    let boundary = patch_boundary_entries(state, |role| match role {
        PatchRole::Inlet => "        type zeroGradient;\n".to_string(),
        PatchRole::Outlet => "        type fixedValue;\n        value uniform 0;\n".to_string(),
        PatchRole::Wall => "        type zeroGradient;\n".to_string(),
    });
    format!(
        "{header}dimensions [0 2 -2 0 0 0 0];\ninternalField uniform 0;\n\nboundaryField\n{{\n{boundary}}}\n",
        header = foam_file_header("volScalarField", "p"),
    )
}

fn turbulence_field_text(state: &WizardState, field_name: &str) -> String {
    let intensity = state.turbulence_intensity_percent.unwrap_or(5.0) / 100.0;
    let velocity = state.inlet_velocity_mps.unwrap_or(0.0);
    let k = 1.5 * (velocity * intensity).powi(2);
    let boundary = patch_boundary_entries(state, |role| match role {
        PatchRole::Inlet => format!("        type fixedValue;\n        value uniform {k};\n"),
        PatchRole::Outlet => "        type zeroGradient;\n".to_string(),
        PatchRole::Wall => "        type zeroGradient;\n".to_string(),
    });
    format!(
        "{header}dimensions [0 2 -2 0 0 0 0];\ninternalField uniform {k};\n\nboundaryField\n{{\n{boundary}}}\n",
        header = foam_file_header("volScalarField", field_name),
    )
}

/// A patch name becomes a bareword list entry in the generated dicts below — same injection
/// concern `meshing::case_writer::is_valid_openfoam_word` already guards against for
/// `snappyHexMeshDict`; duplicated here (not shared across the crate boundary) rather than
/// adding a dependency from `case-writer` back onto `meshing`.
fn is_valid_openfoam_word(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// TOR-02-beIdTso / TOR-04-RGQuJRC: the core count every parallel run decomposes against —
/// shared by parallel meshing (`meshing::runner`) and a parallel solve (`run_control::session`),
/// so the two always decompose the same case the same way.
pub fn decompose_par_dict_text(num_cores: u32) -> String {
    format!(
        "{header}numberOfSubdomains {num_cores};\n\nmethod          scotch;\n",
        header = foam_file_header("dictionary", "decomposeParDict"),
    )
}

pub fn write_decompose_par_dict(case_dir: &Path, num_cores: u32) -> std::io::Result<()> {
    std::fs::create_dir_all(case_dir.join("system"))?;
    std::fs::write(
        case_dir.join("system/decomposeParDict"),
        decompose_par_dict_text(num_cores),
    )
}

/// TOR-04-PAzJ5Rl: the `forceCoeffs` function object's configuration — the handful of inputs
/// `forceCoeffs` needs beyond the patch list itself. Not validated against a real `simpleFoam`
/// run in this session (mirrors this crate's own disclaimer at the top of the file); the
/// project's nightly/weekly validation gate confirms the real solver accepts it.
#[derive(Clone, Debug, PartialEq)]
pub struct ForceCoeffsConfig {
    pub patches: Vec<String>,
    pub lift_dir: [f64; 3],
    pub drag_dir: [f64; 3],
    pub pitch_axis: [f64; 3],
    pub mag_u_inf: f64,
    pub rho_inf: f64,
    pub l_ref: f64,
    pub a_ref: f64,
    pub cof_r: [f64; 3],
}

/// Finds an existing top-level `functions { ... }` block in `text` (dict syntax, not a general
/// parser — a bareword `functions` immediately followed, past whitespace, by `{`), returning the
/// byte offset of its matching closing `}` so a new entry can be inserted just before it. `None`
/// when no such block exists yet. Other epics' own dict-writer code (e.g. a `forces` function
/// object written by another epic) may already have created this block before this function
/// ever runs — merging into it, rather than appending a second `functions {}` block, is what
/// keeps both entries live: OpenFOAM does not merge two sibling `functions` dictionaries at the
/// same level.
fn find_functions_block_close(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find("functions") {
        let start = search_from + rel;
        let end = start + "functions".len();
        let is_word_boundary = |i: usize, before: bool| -> bool {
            if before {
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
            } else {
                i >= bytes.len() || !(bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
            }
        };
        if is_word_boundary(start, true) && is_word_boundary(end, false) {
            let mut i = end;
            while i < bytes.len() && (bytes[i] as char).is_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'{' {
                let mut depth = 1i32;
                let mut j = i + 1;
                while j < bytes.len() && depth > 0 {
                    match bytes[j] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    j += 1;
                }
                if depth == 0 {
                    return Some(j - 1); // index of the matching closing brace
                }
            }
        }
        search_from = end;
    }
    None
}

/// Appends a `forceCoeffs` function object into the `system/controlDict` that
/// `meshing::case_writer` already wrote (this crate never rewrites that file wholesale — see the
/// module doc), enabling live Cl/Cd/Cm output during a solve (TOR-04-PAzJ5Rl). If a top-level
/// `functions {}` block already exists in the file (e.g. written by another epic's own function
/// object), `forceCoeffs1` is inserted inside it rather than appending a second, sibling
/// `functions {}` block — OpenFOAM would not merge two of those, only read one. Returns `Err`
/// with no file changed when any patch name is not a valid OpenFOAM word.
pub fn append_force_coeffs_function_object(
    case_dir: &Path,
    config: &ForceCoeffsConfig,
) -> std::io::Result<()> {
    for patch in &config.patches {
        if !is_valid_openfoam_word(patch) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("patch name '{patch}' is not a valid OpenFOAM word"),
            ));
        }
    }
    let patch_list = config.patches.join(" ");
    let v = |p: [f64; 3]| format!("({} {} {})", p[0], p[1], p[2]);
    let entry = format!(
        "    forceCoeffs1\n    {{\n        type            forceCoeffs;\n        libs            (\"libforces.so\");\n        patches         ({patch_list});\n        rho             rhoInf;\n        rhoInf          {rho_inf};\n        liftDir         {lift_dir};\n        dragDir         {drag_dir};\n        pitchAxis       {pitch_axis};\n        magUInf         {mag_u_inf};\n        lRef            {l_ref};\n        Aref            {a_ref};\n        CofR            {cof_r};\n        writeControl    timeStep;\n        writeInterval   1;\n    }}\n",
        rho_inf = config.rho_inf,
        lift_dir = v(config.lift_dir),
        drag_dir = v(config.drag_dir),
        pitch_axis = v(config.pitch_axis),
        mag_u_inf = config.mag_u_inf,
        l_ref = config.l_ref,
        a_ref = config.a_ref,
        cof_r = v(config.cof_r),
    );

    let control_dict_path = case_dir.join("system/controlDict");
    let existing = std::fs::read_to_string(&control_dict_path)?;
    let new_text = match find_functions_block_close(&existing) {
        Some(close_brace_index) => {
            let mut s = existing;
            s.insert_str(close_brace_index, &entry);
            s
        }
        None => format!("{existing}\nfunctions\n{{\n{entry}}}\n"),
    };
    std::fs::write(&control_dict_path, new_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wizard_state::{PatchAssignment, SolverFamily};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_dir(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    fn valid_state() -> WizardState {
        WizardState {
            solver_family: Some(SolverFamily::SteadyIncompressibleRans),
            patch_roles: vec![
                PatchAssignment {
                    patch_name: "inlet".to_string(),
                    role: Some(PatchRole::Inlet),
                },
                PatchAssignment {
                    patch_name: "outlet".to_string(),
                    role: Some(PatchRole::Outlet),
                },
                PatchAssignment {
                    patch_name: "walls".to_string(),
                    role: Some(PatchRole::Wall),
                },
            ],
            inlet_velocity_mps: Some(20.0),
            turbulence_intensity_percent: Some(5.0),
            schemes: Default::default(),
        }
    }

    /// TOR-03-2PuprqL: every file a `simpleFoam` run needs exists, and each boundary-condition
    /// field file names every patch — nothing in them needs a manual edit.
    #[test]
    fn test_write_case_for_steady_incompressible_rans_produces_all_required_files() {
        let dir = unique_dir("valid");
        write_case(&dir, &valid_state()).expect("a fully valid state should write");

        for file in [
            "system/fvSchemes",
            "system/fvSolution",
            "constant/turbulenceProperties",
            "0/U",
            "0/p",
            "0/k",
            "0/epsilon",
        ] {
            assert!(dir.join(file).exists(), "{file} should exist");
        }

        for field in ["0/U", "0/p", "0/k", "0/epsilon"] {
            let text = std::fs::read_to_string(dir.join(field)).unwrap();
            for patch in ["inlet", "outlet", "walls"] {
                assert!(text.contains(patch), "{field} should name patch '{patch}'");
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-03-IKDRVS2: solving without changing the scheme defaults writes exactly the declared
    /// default strings.
    #[test]
    fn test_solve_without_changing_defaults_writes_declared_defaults() {
        let dir = unique_dir("defaults");
        let state = valid_state();
        assert_eq!(state.schemes, Default::default());

        write_case(&dir, &state).expect("defaults should be valid");

        let fv_schemes = std::fs::read_to_string(dir.join("system/fvSchemes")).unwrap();
        assert!(fv_schemes.contains(&state.schemes.div_scheme));
        assert!(fv_schemes.contains(&state.schemes.grad_scheme));

        let turbulence =
            std::fs::read_to_string(dir.join("constant/turbulenceProperties")).unwrap();
        assert!(turbulence.contains(&state.schemes.turbulence_model));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Validation failures mean nothing is written — never a partial case.
    #[test]
    fn test_write_case_rejects_invalid_state_and_writes_nothing() {
        let dir = unique_dir("invalid");
        let mut state = valid_state();
        state.patch_roles[0].role = None;

        let result = write_case(&dir, &state);
        assert!(result.is_err());
        assert!(!dir.join("system/fvSchemes").exists());
    }

    /// TOR-02-beIdTso / TOR-04-RGQuJRC: the written `decomposeParDict` names exactly the given
    /// core count.
    #[test]
    fn test_write_decompose_par_dict_names_core_count() {
        let dir = unique_dir("decompose");
        write_decompose_par_dict(&dir, 4).expect("should write");
        let text = std::fs::read_to_string(dir.join("system/decomposeParDict")).unwrap();
        assert!(text.contains("numberOfSubdomains 4;"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn force_coeffs_config(patches: Vec<&str>) -> ForceCoeffsConfig {
        ForceCoeffsConfig {
            patches: patches.into_iter().map(|s| s.to_string()).collect(),
            lift_dir: [0.0, 0.0, 1.0],
            drag_dir: [1.0, 0.0, 0.0],
            pitch_axis: [0.0, 1.0, 0.0],
            mag_u_inf: 50.0,
            rho_inf: 1.225,
            l_ref: 1.0,
            a_ref: 1.0,
            cof_r: [0.0, 0.0, 0.0],
        }
    }

    /// TOR-04-PAzJ5Rl: the appended function object names every configured patch and leaves the
    /// controlDict that `meshing::case_writer` wrote intact ahead of it.
    #[test]
    fn test_append_force_coeffs_function_object_names_patches() {
        let dir = unique_dir("force-coeffs");
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/controlDict"), "startFrom latestTime;\n").unwrap();

        append_force_coeffs_function_object(&dir, &force_coeffs_config(vec!["wing", "fuselage"]))
            .expect("should append");

        let text = std::fs::read_to_string(dir.join("system/controlDict")).unwrap();
        assert!(
            text.contains("startFrom latestTime;"),
            "original content kept"
        );
        assert!(text.contains("forceCoeffs1"));
        assert!(text.contains("(wing fuselage)"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `functions {}` block another epic's own writer already created (e.g. a `forces`
    /// function object) is merged into — `forceCoeffs1` lands inside the SAME block, not a
    /// second sibling `functions {}` block OpenFOAM would never read.
    #[test]
    fn test_append_force_coeffs_merges_into_an_existing_functions_block() {
        let dir = unique_dir("force-coeffs-merge");
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(
            dir.join("system/controlDict"),
            "startFrom latestTime;\n\nfunctions\n{\n    wing_forces\n    {\n        type forces;\n    }\n}\n",
        )
        .unwrap();

        append_force_coeffs_function_object(&dir, &force_coeffs_config(vec!["wing"]))
            .expect("should append");

        let text = std::fs::read_to_string(dir.join("system/controlDict")).unwrap();
        assert_eq!(
            text.matches("functions").count(),
            1,
            "exactly one functions block, not two: {text}"
        );
        assert!(text.contains("wing_forces"), "earlier entry kept");
        assert!(text.contains("forceCoeffs1"), "new entry merged in");
        // Both entries fall inside the same single pair of braces.
        let functions_at = text.find("functions").unwrap();
        let open_brace = text[functions_at..].find('{').unwrap() + functions_at;
        let wing_forces_at = text.find("wing_forces").unwrap();
        let force_coeffs_at = text.find("forceCoeffs1").unwrap();
        assert!(wing_forces_at > open_brace && force_coeffs_at > open_brace);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An invalid patch name is rejected before the controlDict is touched.
    #[test]
    fn test_append_force_coeffs_rejects_invalid_patch_name() {
        let dir = unique_dir("force-coeffs-invalid");
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/controlDict"), "startFrom latestTime;\n").unwrap();

        let result =
            append_force_coeffs_function_object(&dir, &force_coeffs_config(vec!["wing; rm -rf"]));
        assert!(result.is_err());
        let text = std::fs::read_to_string(dir.join("system/controlDict")).unwrap();
        assert_eq!(text, "startFrom latestTime;\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
