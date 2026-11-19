//! Writes the OpenFOAM dict files a steady incompressible RANS (`simpleFoam`) run needs that
//! `crates/meshing` doesn't already write. `system/controlDict` and the mesh dicts already exist
//! from Epic REIorbV's `meshing::case_writer` — this crate never rewrites `controlDict`
//! wholesale; it only adds missing top-level entries and function objects to it.
//! TOR-03-2PuprqL / TOR-03-IKDRVS2.
//!
//! **Target versions — both, from one case.** StokesFOAM drives OpenFOAM v2406 (ESI) and
//! OpenFOAM 11 (Foundation); their incompressible-RANS inputs differ only in file names and a
//! few keywords, so the written case carries both sets and either version runs it unedited:
//!
//! | Purpose | v2406 (ESI) | OpenFOAM 11 (Foundation) |
//! |---|---|---|
//! | viscosity `nu` | `constant/transportProperties` (`transportModel Newtonian;`) | `constant/physicalProperties` (`viscosityModel constant;`) |
//! | RANS model | `constant/turbulenceProperties` (`RAS { RASModel …; }`) | `constant/momentumTransport` (`RAS { model …; }`) |
//! | pressure-velocity loop | `fvSolution` `SIMPLE {}` | `fvSolution` `PIMPLE {}` (`incompressibleFluid` module) |
//! | solver selection | `controlDict` `application simpleFoam;` | `controlDict` `solver incompressibleFluid;` |
//!
//! Each version ignores the other's files/entries. Everything else (`fvSchemes`, the `0/` field
//! files, wall functions, `wallDist`) is spelled identically in both.
//!
//! **Inflow turbulence (documented formulas, all from validated wizard inputs — no defaults):**
//! with inlet speed `U`, intensity `I` (fraction), length scale `L`, and `C_mu = 0.09`:
//! `k = 1.5 (U I)^2`, `epsilon = C_mu^0.75 k^1.5 / L`, `omega = k^0.5 / (C_mu^0.25 L)`.
//! The inflow direction is +x, the meshing domain's chord/upstream axis.
//!
//! The dict text follows documented OpenFOAM syntax; confirming a real `simpleFoam` run on it is
//! the project's nightly WSL2 validation gate (CLAUDE.md "Verification & Quality Gates"), not a
//! fast unit test.

use crate::wizard_state::{
    ErrorLocation, FieldError, PatchAssignment, PatchRole, PhysicalInputs, TurbulenceModel,
    WizardState,
};
use std::path::Path;

/// The standard k-epsilon model constant used to derive the inflow epsilon/omega from `k` and
/// the turbulence length scale.
pub const C_MU: f64 = 0.09;

/// Inflow turbulence values derived from the wizard's inputs (see the module doc for formulas).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InflowTurbulence {
    /// m^2/s^2
    pub k: f64,
    /// m^2/s^3
    pub epsilon: f64,
    /// 1/s
    pub omega: f64,
}

pub fn inflow_turbulence(inputs: &PhysicalInputs) -> InflowTurbulence {
    let intensity = inputs.turbulence_intensity_percent / 100.0;
    let k = 1.5 * (inputs.inlet_velocity_mps * intensity).powi(2);
    let l = inputs.turbulence_length_scale_m;
    InflowTurbulence {
        k,
        epsilon: C_MU.powf(0.75) * k.powf(1.5) / l,
        omega: k.sqrt() / (C_MU.powf(0.25) * l),
    }
}

/// Validates first (never writes a partial case) and, on success, writes every file a
/// `simpleFoam` run needs with no manual edit required (TOR-03-2PuprqL). Requires the
/// `system/controlDict` the meshing step writes.
pub fn write_case(case_dir: &Path, state: &WizardState) -> Result<(), Vec<FieldError>> {
    let mut errors = state.all_errors();
    // Its errors, if any, are already in `errors`.
    let inputs = state.physical_inputs().ok();
    let control_dict_path = case_dir.join("system/controlDict");
    if !control_dict_path.is_file() {
        errors.push(FieldError {
            location: ErrorLocation::CaseDirectory,
            message: "The case has no system/controlDict. Generate the mesh on the Mesh \
                      Workspace first, then click Solve again."
                .to_string(),
        });
    }
    let Some(inputs) = inputs.filter(|_| errors.is_empty()) else {
        return Err(errors);
    };

    let model = state.schemes.turbulence_model;
    let turbulence = inflow_turbulence(&inputs);

    let mut files: Vec<(&str, String)> = vec![
        ("system/fvSchemes", fv_schemes_text(state)),
        ("system/fvSolution", fv_solution_text(model)),
        (
            "constant/transportProperties",
            transport_properties_text(&inputs),
        ),
        (
            "constant/physicalProperties",
            physical_properties_text(&inputs),
        ),
        (
            "constant/turbulenceProperties",
            turbulence_properties_text(model),
        ),
        ("constant/momentumTransport", momentum_transport_text(model)),
        ("0/U", velocity_field_text(state, &inputs)),
        ("0/p", pressure_field_text(state)),
        ("0/k", turbulence_field_text(state, "k", turbulence.k)),
        ("0/nut", nut_field_text(state)),
    ];
    files.push(match model {
        TurbulenceModel::KEpsilon => (
            "0/epsilon",
            turbulence_field_text(state, "epsilon", turbulence.epsilon),
        ),
        TurbulenceModel::KOmegaSst => (
            "0/omega",
            turbulence_field_text(state, "omega", turbulence.omega),
        ),
    });

    for dir in ["system", "constant", "0"] {
        std::fs::create_dir_all(case_dir.join(dir)).map_err(|e| io_error(dir, e))?;
    }
    for (relative, text) in &files {
        std::fs::write(case_dir.join(relative), text).map_err(|e| io_error(relative, e))?;
    }

    let control_dict = std::fs::read_to_string(&control_dict_path)
        .map_err(|e| io_error("system/controlDict", e))?;
    let control_dict = ensure_top_level_entry(control_dict, "application", "simpleFoam");
    let control_dict = ensure_top_level_entry(control_dict, "solver", "incompressibleFluid");
    std::fs::write(&control_dict_path, &control_dict)
        .map_err(|e| io_error("system/controlDict", e))?;

    // TOR-05-2qbyXRx: a `forces` function object per wall patch, so the Force Breakdown table
    // has a source. Appends to the `system/controlDict` `meshing::case_writer` already wrote;
    // never rewrites it. Moments are about the project moment centre `MOMENT_CENTRE` — the
    // same single value `forceCoeffs1` uses and the Review step declares; Post-Processing reads
    // it back from this file (`forces_reader::read_forces_settings`) for the table header. A
    // patch whose function object an earlier write (Retry, re-Solve) already added is skipped,
    // so re-writing never duplicates it.
    let wall_patches: Vec<String> = state
        .patch_roles
        .iter()
        .filter(|p| p.constraint_type().is_none() && p.role == Some(PatchRole::Wall))
        .map(|p| p.patch_name.clone())
        .filter(|name| !control_dict.contains(&format!("{name}_forces\n")))
        .collect();
    crate::forces_function_object::append_forces_function_objects(
        case_dir,
        &wall_patches,
        MOMENT_CENTRE,
    )
    .map_err(|e| io_error("system/controlDict", e))?;

    // TOR-04-PAzJ5Rl: live Cl/Cd/Cm on every Wall patch, from the validated wizard inputs —
    // magUInf is the inlet speed, lRef/Aref the reference fields (both validated above via
    // `all_errors`). A re-write replaces the earlier `forceCoeffs1`, so it always carries the
    // current values.
    if let Some(config) = force_coeffs_config(state, &inputs) {
        append_force_coeffs_function_object(case_dir, &config)
            .map_err(|e| io_error("system/controlDict", e))?;
    }

    Ok(())
}

/// The project moment centre (m) — the one source of truth both the per-patch `forces` and the
/// `forceCoeffs` function objects are written with, and the value the Case Setup Review step
/// declares: the origin of the geometry's coordinates (no control makes it user-configurable
/// yet). It persists in the written `system/controlDict` (`CofR`), which Post-Processing reads.
pub const MOMENT_CENTRE: [f64; 3] = [0.0, 0.0, 0.0];
/// TOR-04-PAzJ5Rl: the force-coefficient axes, from the case's own conventions — drag along the
/// inflow direction (+x, see the module doc), lift along +y normal to it, pitching moment about
/// +z (declared on the Review step).
pub const DRAG_DIR: [f64; 3] = [1.0, 0.0, 0.0];
pub const LIFT_DIR: [f64; 3] = [0.0, 1.0, 0.0];
pub const PITCH_AXIS: [f64; 3] = [0.0, 0.0, 1.0];
/// TOR-04-PAzJ5Rl: `rhoInf` for the incompressible solver. Its kinematic pressure makes the
/// forces scale with `rhoInf` exactly as the coefficients' dynamic pressure `0.5 rhoInf U^2` does,
/// so Cl/Cd/Cm are independent of the value; 1 keeps the written forces kinematic (m^4/s^2).
pub const KINEMATIC_RHO_INF: f64 = 1.0;

/// TOR-04-PAzJ5Rl: the `forceCoeffs1` configuration for `state` — every Wall-role patch, magUInf
/// from the inlet velocity, lRef/Aref from the reference fields — or `None` with no Wall patch.
pub fn force_coeffs_config(
    state: &WizardState,
    inputs: &PhysicalInputs,
) -> Option<ForceCoeffsConfig> {
    let (l_ref, a_ref) = state.force_coefficient_references().ok()??;
    let patches: Vec<String> = state
        .patch_roles
        .iter()
        .filter(|p| p.constraint_type().is_none() && p.role == Some(PatchRole::Wall))
        .map(|p| p.patch_name.clone())
        .collect();
    Some(ForceCoeffsConfig {
        patches,
        lift_dir: LIFT_DIR,
        drag_dir: DRAG_DIR,
        pitch_axis: PITCH_AXIS,
        mag_u_inf: inputs.inlet_velocity_mps,
        rho_inf: KINEMATIC_RHO_INF,
        l_ref,
        a_ref,
        cof_r: MOMENT_CENTRE,
    })
}

fn io_error(relative: &str, e: std::io::Error) -> Vec<FieldError> {
    vec![FieldError {
        location: ErrorLocation::CaseDirectory,
        message: format!(
            "Could not write {relative}: {e}. Check that the project folder exists and is \
             writable, then click Retry."
        ),
    }]
}

/// Appends `key value;` unless `text` already has a top-level line starting with `key`.
fn ensure_top_level_entry(mut text: String, key: &str, value: &str) -> String {
    let present = text.lines().any(|line| {
        line.strip_prefix(key)
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_whitespace()))
    });
    if !present {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("{key:<16}{value};\n"));
    }
    text
}

fn foam_file_header(class: &str, object: &str) -> String {
    format!(
        "FoamFile\n{{\n    version     2.0;\n    format      ascii;\n    class       {class};\n    object      {object};\n}}\n\n"
    )
}

/// The user's divergence scheme, written as `bounded <scheme>` (steady-state convection);
/// a leading `bounded` the user typed is not doubled.
fn bounded(div_scheme: &str) -> String {
    let scheme = div_scheme.trim();
    let scheme = scheme.strip_prefix("bounded ").unwrap_or(scheme).trim();
    format!("bounded {scheme}")
}

fn fv_schemes_text(state: &WizardState) -> String {
    let div = bounded(&state.schemes.div_scheme);
    let dissipation = state.schemes.turbulence_model.dissipation_field();
    format!(
        "{header}ddtSchemes\n{{\n    default steadyState;\n}}\n\n\
         gradSchemes\n{{\n    default {grad};\n}}\n\n\
         divSchemes\n{{\n    default none;\n    div(phi,U) {div};\n    div(phi,k) {div};\n    div(phi,{dissipation}) {div};\n    div((nuEff*dev2(T(grad(U))))) Gauss linear;\n}}\n\n\
         laplacianSchemes\n{{\n    default {laplacian};\n}}\n\n\
         interpolationSchemes\n{{\n    default linear;\n}}\n\n\
         snGradSchemes\n{{\n    default corrected;\n}}\n\n\
         wallDist\n{{\n    method meshWave;\n}}\n",
        header = foam_file_header("dictionary", "fvSchemes"),
        grad = state.schemes.grad_scheme.trim(),
        laplacian = state.schemes.laplacian_scheme.trim(),
    )
}

fn fv_solution_text(model: TurbulenceModel) -> String {
    let dissipation = model.dissipation_field();
    let smooth = |field: &str, tolerance: &str| {
        format!(
            "    {field}\n    {{\n        solver smoothSolver;\n        smoother symGaussSeidel;\n        tolerance {tolerance};\n        relTol 0.1;\n    }}\n"
        )
    };
    // The same pressure-velocity controls under both names: v2406's simpleFoam reads `SIMPLE`,
    // OpenFOAM 11's incompressibleFluid module reads `PIMPLE`. `pRefCell`/`pRefValue` are read
    // only when no patch fixes the pressure level.
    let loop_controls = format!(
        "{{\n    nNonOrthogonalCorrectors 0;\n    pRefCell 0;\n    pRefValue 0;\n    residualControl\n    {{\n        p 1e-4;\n        U 1e-5;\n        k 1e-5;\n        {dissipation} 1e-5;\n    }}\n}}\n"
    );
    format!(
        "{header}solvers\n{{\n    p\n    {{\n        solver GAMG;\n        smoother GaussSeidel;\n        tolerance 1e-06;\n        relTol 0.1;\n    }}\n{u}{k}{d}}}\n\n\
         SIMPLE\n{loop_controls}\n\
         PIMPLE\n{loop_controls}\n\
         relaxationFactors\n{{\n    fields\n    {{\n        p 0.3;\n    }}\n    equations\n    {{\n        U 0.7;\n        k 0.7;\n        {dissipation} 0.7;\n    }}\n}}\n",
        header = foam_file_header("dictionary", "fvSolution"),
        u = smooth("U", "1e-08"),
        k = smooth("k", "1e-08"),
        d = smooth(dissipation, "1e-08"),
    )
}

/// OpenFOAM v2406.
fn transport_properties_text(inputs: &PhysicalInputs) -> String {
    format!(
        "{header}transportModel Newtonian;\n\nnu [0 2 -1 0 0 0 0] {nu};\n",
        header = foam_file_header("dictionary", "transportProperties"),
        nu = inputs.kinematic_viscosity_m2ps,
    )
}

/// OpenFOAM 11.
fn physical_properties_text(inputs: &PhysicalInputs) -> String {
    format!(
        "{header}viscosityModel constant;\n\nnu [0 2 -1 0 0 0 0] {nu};\n",
        header = foam_file_header("dictionary", "physicalProperties"),
        nu = inputs.kinematic_viscosity_m2ps,
    )
}

/// OpenFOAM v2406.
fn turbulence_properties_text(model: TurbulenceModel) -> String {
    format!(
        "{header}simulationType RAS;\n\nRAS\n{{\n    RASModel {model};\n    turbulence on;\n    printCoeffs on;\n}}\n",
        header = foam_file_header("dictionary", "turbulenceProperties"),
        model = model.name(),
    )
}

/// OpenFOAM 11.
fn momentum_transport_text(model: TurbulenceModel) -> String {
    format!(
        "{header}simulationType RAS;\n\nRAS\n{{\n    model {model};\n    turbulence on;\n    printCoeffs on;\n}}\n",
        header = foam_file_header("dictionary", "momentumTransport"),
        model = model.name(),
    )
}

/// One `boundaryField` entry per mesh patch: a constraint patch (`empty`, `symmetry`, …) always
/// gets its own type; every other patch gets `entry(role)`. Only called after `write_case`'s
/// `all_errors` check, which guarantees every non-constraint patch has a role.
fn patch_boundary_entries(state: &WizardState, entry: impl Fn(PatchRole) -> String) -> String {
    let mut text = String::new();
    for assignment in &state.patch_roles {
        let body = boundary_entry_body(assignment, &entry);
        text.push_str(&format!(
            "    {}\n    {{\n{}    }}\n",
            assignment.patch_name, body
        ));
    }
    text
}

fn boundary_entry_body(
    assignment: &PatchAssignment,
    entry: &impl Fn(PatchRole) -> String,
) -> String {
    match (assignment.constraint_type(), assignment.role) {
        (Some(constraint), _) => format!("        type {constraint};\n"),
        (None, Some(role)) => entry(role),
        (None, None) => unreachable!("write_case validates every non-constraint patch's role"),
    }
}

fn field_file(class: &str, object: &str, dims: &str, internal: &str, boundary: String) -> String {
    format!(
        "{header}dimensions {dims};\n\ninternalField uniform {internal};\n\nboundaryField\n{{\n{boundary}}}\n",
        header = foam_file_header(class, object),
    )
}

fn velocity_field_text(state: &WizardState, inputs: &PhysicalInputs) -> String {
    let u = format!("({} 0 0)", inputs.inlet_velocity_mps);
    let boundary = patch_boundary_entries(state, |role| {
        match role {
        PatchRole::Inlet => format!("        type fixedValue;\n        value uniform {u};\n"),
        PatchRole::Outlet => "        type zeroGradient;\n".to_string(),
        PatchRole::Wall => "        type noSlip;\n".to_string(),
        PatchRole::Freestream => format!(
            "        type freestreamVelocity;\n        freestreamValue uniform {u};\n        value uniform {u};\n"
        ),
    }
    });
    field_file("volVectorField", "U", "[0 1 -1 0 0 0 0]", &u, boundary)
}

fn pressure_field_text(state: &WizardState) -> String {
    let boundary = patch_boundary_entries(state, |role| {
        match role {
        PatchRole::Inlet | PatchRole::Wall => "        type zeroGradient;\n".to_string(),
        PatchRole::Outlet => "        type fixedValue;\n        value uniform 0;\n".to_string(),
        PatchRole::Freestream => {
            "        type freestreamPressure;\n        freestreamValue uniform 0;\n        value uniform 0;\n"
                .to_string()
        }
    }
    });
    field_file("volScalarField", "p", "[0 2 -2 0 0 0 0]", "0", boundary)
}

/// `k`, `epsilon`, or `omega`: fixed at the inflow value on inlets, `inletOutlet` on outlets and
/// freestream patches, the model's wall function on walls.
fn turbulence_field_text(state: &WizardState, field: &str, value: f64) -> String {
    let (dims, wall_function) = match field {
        "k" => ("[0 2 -2 0 0 0 0]", "kqRWallFunction"),
        "epsilon" => ("[0 2 -3 0 0 0 0]", "epsilonWallFunction"),
        "omega" => ("[0 0 -1 0 0 0 0]", "omegaWallFunction"),
        other => unreachable!("not a turbulence field: {other}"),
    };
    let boundary = patch_boundary_entries(state, |role| {
        match role {
        PatchRole::Inlet => format!("        type fixedValue;\n        value uniform {value};\n"),
        PatchRole::Outlet | PatchRole::Freestream => format!(
            "        type inletOutlet;\n        inletValue uniform {value};\n        value uniform {value};\n"
        ),
        PatchRole::Wall => {
            format!("        type {wall_function};\n        value uniform {value};\n")
        }
    }
    });
    field_file("volScalarField", field, dims, &value.to_string(), boundary)
}

fn nut_field_text(state: &WizardState) -> String {
    let boundary = patch_boundary_entries(state, |role| match role {
        PatchRole::Wall => "        type nutkWallFunction;\n        value uniform 0;\n".to_string(),
        PatchRole::Inlet | PatchRole::Outlet | PatchRole::Freestream => {
            "        type calculated;\n        value uniform 0;\n".to_string()
        }
    });
    field_file("volScalarField", "nut", "[0 2 -1 0 0 0 0]", "0", boundary)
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
        if !crate::functions_block::is_valid_openfoam_word(patch) {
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
    let existing = crate::functions_block::remove_functions_entry(&existing, "forceCoeffs1");
    let new_text = crate::functions_block::insert_or_append_functions_entry(existing, &entry);
    std::fs::write(&control_dict_path, new_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wizard_state::{MeshPatch, SolverFamily};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_dir(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    /// Every boundary patch of the test mesh: (name, polyMesh type, role).
    const MESH: [(&str, &str, Option<PatchRole>); 5] = [
        ("inlet", "patch", Some(PatchRole::Inlet)),
        ("outlet", "patch", Some(PatchRole::Outlet)),
        ("walls", "wall", Some(PatchRole::Wall)),
        ("domain", "patch", Some(PatchRole::Freestream)),
        ("frontAndBack", "empty", None),
    ];

    fn valid_state() -> WizardState {
        let mut state = WizardState {
            solver_family: Some(SolverFamily::SteadyIncompressibleRans),
            inlet_velocity_text: "20".to_string(),
            turbulence_intensity_text: "5".to_string(),
            turbulence_length_scale_text: "0.01".to_string(),
            kinematic_viscosity_text: "1.5e-5".to_string(),
            reference_length_text: "0.5".to_string(),
            reference_area_text: "0.25".to_string(),
            ..WizardState::default()
        };
        let patches: Vec<MeshPatch> = MESH
            .iter()
            .map(|(name, t, _)| MeshPatch {
                name: name.to_string(),
                patch_type: Some(t.to_string()),
            })
            .collect();
        state.seed_patch_roles(&patches);
        for (assignment, (_, _, role)) in state.patch_roles.iter_mut().zip(MESH) {
            assignment.role = role;
        }
        state
    }

    /// A case directory as the meshing step leaves it: `system/controlDict` present.
    fn meshed_case_dir(label: &str) -> std::path::PathBuf {
        let dir = unique_dir(label);
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(
            dir.join("system/controlDict"),
            "startFrom       latestTime;\nstopAt          endTime;\nendTime         1000;\n",
        )
        .unwrap();
        dir
    }

    fn read(dir: &Path, file: &str) -> String {
        std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
    }

    /// The body of `boundaryField { <patch> { … } }` in a field file.
    fn boundary_entry(text: &str, patch: &str) -> Option<String> {
        let field = &text[text.find("boundaryField")?..];
        let start = field.find(&format!("\n    {patch}\n    {{\n"))?;
        let body = &field[start..];
        let open = body.find("{\n")? + 2;
        let close = body.find("\n    }\n")?;
        Some(body[open..close].to_string())
    }

    fn internal_value(text: &str) -> f64 {
        let line = text
            .lines()
            .find(|l| l.starts_with("internalField uniform "))
            .expect("internalField");
        line["internalField uniform ".len()..]
            .trim_end_matches(';')
            .parse()
            .expect("scalar internalField")
    }

    fn assert_close(actual: f64, expected: f64, what: &str) {
        assert!(
            ((actual - expected) / expected).abs() < 1e-9,
            "{what}: {actual} != {expected}"
        );
    }

    /// TOR-03-2PuprqL: Given a meshed case (controlDict present), When the wizard's values for a
    /// steady incompressible RANS case are written (what "Solve" does), Then the case directory
    /// has a valid controlDict, fvSchemes, fvSolution, and boundary-condition files for BOTH
    /// OpenFOAM v2406 and OpenFOAM 11, And nothing in them needs a manual edit: every field
    /// file has an entry for every mesh patch, wall functions on walls, the right dimensions
    /// and derived values; fvSolution has a solver and relaxation for p, U, and each
    /// turbulence field; fvSchemes has every div term simpleFoam evaluates. Checked for each
    /// turbulence model. (A real simpleFoam run on it is the nightly WSL2 validation gate.)
    #[test]
    fn test_tor_03_2puprql_written_case_is_complete_for_each_turbulence_model() {
        for model in TurbulenceModel::ALL {
            let dir = meshed_case_dir(model.name());
            let mut state = valid_state();
            state.schemes.turbulence_model = model;
            write_case(&dir, &state).expect("a fully valid state should write");

            let diss = model.dissipation_field();
            let field_files = ["U", "p", "k", "nut", diss];

            // Every file exists and has balanced braces.
            let mut all_files: Vec<String> = [
                "system/controlDict",
                "system/fvSchemes",
                "system/fvSolution",
                "constant/transportProperties",
                "constant/turbulenceProperties",
                "constant/physicalProperties",
                "constant/momentumTransport",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            all_files.extend(field_files.iter().map(|f| format!("0/{f}")));
            for file in &all_files {
                let text = read(&dir, file);
                assert_eq!(
                    text.matches('{').count(),
                    text.matches('}').count(),
                    "{model:?} {file}: unbalanced braces"
                );
                assert!(!text.contains("$internalField"), "{file}");
            }

            // controlDict: original entries kept; both versions' solver selection added; a
            // forces function object for the wall patch.
            let control = read(&dir, "system/controlDict");
            assert!(control.contains("endTime         1000;"));
            assert!(control.contains("application     simpleFoam;"));
            assert!(control.contains("solver          incompressibleFluid;"));
            assert!(control.contains("walls_forces"));

            // fvSchemes: every div term simpleFoam evaluates for this model, plus wallDist.
            let schemes = read(&dir, "system/fvSchemes");
            for term in [
                "div(phi,U) bounded Gauss upwind;".to_string(),
                "div(phi,k) bounded Gauss upwind;".to_string(),
                format!("div(phi,{diss}) bounded Gauss upwind;"),
                "div((nuEff*dev2(T(grad(U))))) Gauss linear;".to_string(),
                "default steadyState;".to_string(),
                "method meshWave;".to_string(),
            ] {
                assert!(schemes.contains(&term), "{model:?} fvSchemes lacks {term}");
            }

            // fvSolution: a solver (with smoother) for p, U, k, and the dissipation field;
            // relaxation for each; SIMPLE (v2406) and PIMPLE (OF11) loop controls.
            let solution = read(&dir, "system/fvSolution");
            let solvers = &solution[..solution.find("SIMPLE").unwrap()];
            for field in ["p", "U", "k", diss] {
                let at = solvers
                    .find(&format!("\n    {field}\n    {{\n"))
                    .unwrap_or_else(|| panic!("{model:?} fvSolution: no solver for {field}"));
                let block = &solvers[at..at + solvers[at..].find("\n    }\n").unwrap()];
                assert!(block.contains("solver "), "{field}");
                assert!(block.contains("smoother "), "{field}");
                assert!(block.contains("tolerance "), "{field}");
            }
            let relax = &solution[solution.find("relaxationFactors").unwrap()..];
            for entry in ["p 0.3;", "U 0.7;", "k 0.7;", &format!("{diss} 0.7;")] {
                assert!(relax.contains(entry), "{model:?} relaxation lacks {entry}");
            }
            assert!(solution.contains("\nSIMPLE\n{"));
            assert!(solution.contains("\nPIMPLE\n{"));
            assert!(solution.contains("pRefCell 0;"));

            // Viscosity and turbulence model, for both versions.
            for file in [
                "constant/transportProperties",
                "constant/physicalProperties",
            ] {
                assert!(
                    read(&dir, file).contains("nu [0 2 -1 0 0 0 0] 0.000015;"),
                    "{file}"
                );
            }
            assert!(
                read(&dir, "constant/transportProperties").contains("transportModel Newtonian;")
            );
            assert!(read(&dir, "constant/physicalProperties").contains("viscosityModel constant;"));
            assert!(read(&dir, "constant/turbulenceProperties")
                .contains(&format!("RASModel {};", model.name())));
            assert!(read(&dir, "constant/momentumTransport")
                .contains(&format!("model {};", model.name())));

            // Every field file: right dimensions, and an entry for every mesh patch.
            let expected_dims = |f: &str| match f {
                "U" => "[0 1 -1 0 0 0 0]",
                "p" => "[0 2 -2 0 0 0 0]",
                "k" => "[0 2 -2 0 0 0 0]",
                "nut" => "[0 2 -1 0 0 0 0]",
                "epsilon" => "[0 2 -3 0 0 0 0]",
                "omega" => "[0 0 -1 0 0 0 0]",
                _ => unreachable!(),
            };
            for f in field_files {
                let text = read(&dir, &format!("0/{f}"));
                assert!(
                    text.contains(&format!("dimensions {};", expected_dims(f))),
                    "{model:?} 0/{f} dimensions"
                );
                for (patch, _, _) in MESH {
                    assert!(
                        boundary_entry(&text, patch).is_some(),
                        "{model:?} 0/{f} has no boundaryField entry for patch '{patch}'"
                    );
                }
                assert_eq!(
                    boundary_entry(&text, "frontAndBack").unwrap().trim(),
                    "type empty;",
                    "0/{f}"
                );
            }

            // Wall functions on the wall patch; the velocity BCs per role.
            let wall_type = |f: &str| {
                boundary_entry(&read(&dir, &format!("0/{f}")), "walls")
                    .unwrap()
                    .lines()
                    .next()
                    .unwrap()
                    .trim()
                    .to_string()
            };
            assert_eq!(wall_type("U"), "type noSlip;");
            assert_eq!(wall_type("k"), "type kqRWallFunction;");
            assert_eq!(wall_type("nut"), "type nutkWallFunction;");
            assert_eq!(wall_type(diss), format!("type {diss}WallFunction;"));
            let u = read(&dir, "0/U");
            assert!(boundary_entry(&u, "inlet")
                .unwrap()
                .contains("value uniform (20 0 0);"));
            assert!(boundary_entry(&u, "domain")
                .unwrap()
                .contains("type freestreamVelocity;"));
            assert!(boundary_entry(&read(&dir, "0/p"), "outlet")
                .unwrap()
                .contains("type fixedValue;"));

            // Derived inflow turbulence (U = 20 m/s, I = 5 %, L = 0.01 m, C_mu = 0.09).
            let k = 1.5 * (20.0_f64 * 0.05).powi(2);
            assert_close(internal_value(&read(&dir, "0/k")), k, "k");
            let expected_diss = match model {
                TurbulenceModel::KEpsilon => 0.09_f64.powf(0.75) * k.powf(1.5) / 0.01,
                TurbulenceModel::KOmegaSst => k.sqrt() / (0.09_f64.powf(0.25) * 0.01),
            };
            assert_close(
                internal_value(&read(&dir, &format!("0/{diss}"))),
                expected_diss,
                diss,
            );

            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Analytical check of the documented inflow-turbulence formulas (k = 1.5 (U I)^2,
    /// epsilon = C_mu^0.75 k^1.5 / L, omega = k^0.5 / (C_mu^0.25 L)), and the identity
    /// epsilon = C_mu k omega that ties them together, to 1e-9.
    #[test]
    fn test_inflow_turbulence_matches_analytical_values() {
        let t = inflow_turbulence(&PhysicalInputs {
            inlet_velocity_mps: 10.0,
            turbulence_intensity_percent: 2.0,
            turbulence_length_scale_m: 0.1,
            kinematic_viscosity_m2ps: 1e-5,
        });
        assert_close(t.k, 0.06, "k");
        assert_close(
            t.epsilon,
            0.09_f64.powf(0.75) * 0.06_f64.powf(1.5) / 0.1,
            "epsilon",
        );
        assert_close(t.epsilon, C_MU * t.k * t.omega, "epsilon = C_mu k omega");
    }

    /// TOR-03-IKDRVS2: solving without changing the scheme defaults writes exactly the declared
    /// default strings.
    #[test]
    fn test_solve_without_changing_defaults_writes_declared_defaults() {
        let dir = meshed_case_dir("defaults");
        let state = valid_state();
        assert_eq!(state.schemes, Default::default());

        write_case(&dir, &state).expect("defaults should be valid");

        let fv_schemes = read(&dir, "system/fvSchemes");
        assert!(fv_schemes.contains(&state.schemes.div_scheme));
        assert!(fv_schemes.contains(&state.schemes.grad_scheme));
        assert!(fv_schemes.contains(&state.schemes.laplacian_scheme));
        assert!(read(&dir, "constant/turbulenceProperties")
            .contains(state.schemes.turbulence_model.name()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Validation failures — including a missing controlDict — mean nothing is written, never a
    /// partial case.
    #[test]
    fn test_write_case_rejects_invalid_state_and_writes_nothing() {
        let dir = meshed_case_dir("invalid");
        let mut state = valid_state();
        state.patch_roles[0].role = None;
        assert!(write_case(&dir, &state).is_err());
        assert!(!dir.join("system/fvSchemes").exists());
        assert!(!dir.join("0").exists());

        let empty = unique_dir("no-control-dict");
        let errors = write_case(&empty, &valid_state()).unwrap_err();
        assert_eq!(
            errors[0].message,
            "The case has no system/controlDict. Generate the mesh on the Mesh Workspace \
             first, then click Solve again."
        );
        assert!(!empty.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-PAzJ5Rl: the case write path itself adds `forceCoeffs1` over every Wall patch,
    /// with magUInf from the validated inlet velocity and lRef/Aref from the reference fields; a
    /// re-write with a new inlet velocity replaces it (one entry, the new value).
    #[test]
    fn test_write_case_adds_force_coeffs_from_wizard_inputs_and_rewrites_it() {
        let dir = meshed_case_dir("force-coeffs-write");
        let mut state = valid_state();
        write_case(&dir, &state).unwrap();
        let control = read(&dir, "system/controlDict");
        let block = &control[control.find("    forceCoeffs1\n").expect("forceCoeffs1")..];
        let block = &block[..block.find("\n    }\n").unwrap()];
        for line in [
            "type            forceCoeffs;",
            "patches         (walls);",
            "magUInf         20;",
            "lRef            0.5;",
            "Aref            0.25;",
            "liftDir         (0 1 0);",
            "dragDir         (1 0 0);",
            "pitchAxis       (0 0 1);",
            "CofR            (0 0 0);",
            "writeInterval   1;",
        ] {
            assert!(block.contains(line), "{line} missing from {block}");
        }

        state.inlet_velocity_text = "35".to_string();
        write_case(&dir, &state).unwrap();
        let control = read(&dir, "system/controlDict");
        assert_eq!(control.matches("forceCoeffs1").count(), 1, "{control}");
        assert!(control.contains("magUInf         35;"));
        assert!(!control.contains("magUInf         20;"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TOR-04-PAzJ5Rl: with a Wall patch, a missing reference area blocks the write (no silent
    /// default) and names the field.
    #[test]
    fn test_missing_reference_area_blocks_write() {
        let dir = meshed_case_dir("no-aref");
        let mut state = valid_state();
        state.reference_area_text.clear();
        let errors = write_case(&dir, &state).unwrap_err();
        assert!(errors.iter().any(|e| e.location
            == ErrorLocation::Field(crate::wizard_state::FieldId::ReferenceArea)
            && e.message == "Reference area is required. Enter a value in m^2."));
        assert!(!dir.join("0").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Writing twice adds the controlDict solver-selection entries only once.
    #[test]
    fn test_rewriting_case_does_not_duplicate_control_dict_entries() {
        let dir = meshed_case_dir("rewrite");
        write_case(&dir, &valid_state()).unwrap();
        write_case(&dir, &valid_state()).unwrap();
        let control = read(&dir, "system/controlDict");
        assert_eq!(control.matches("application ").count(), 1);
        assert_eq!(control.matches("solver ").count(), 1);
        assert_eq!(control.matches("walls_forces").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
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

    /// Whichever of the two controlDict function-object writers (`forces_function_object` from
    /// Epic QS1WSmb, `append_force_coeffs_function_object` from this epic) runs first, the other
    /// must merge into the same `functions {}` block rather than appending a second one — tested
    /// in both orders.
    #[test]
    fn test_forces_and_force_coeffs_writers_share_one_functions_block_either_order() {
        for forces_first in [true, false] {
            let dir = unique_dir(if forces_first {
                "dual-order-forces-first"
            } else {
                "dual-order-coeffs-first"
            });
            std::fs::create_dir_all(dir.join("system")).unwrap();
            std::fs::write(dir.join("system/controlDict"), "startFrom latestTime;\n").unwrap();

            let write_forces = |dir: &std::path::Path| {
                crate::forces_function_object::append_forces_function_objects(
                    dir,
                    &["wing".to_string()],
                    [0.0, 0.0, 0.0],
                )
                .expect("forces writer should succeed");
            };
            let write_force_coeffs = |dir: &std::path::Path| {
                append_force_coeffs_function_object(dir, &force_coeffs_config(vec!["wing"]))
                    .expect("forceCoeffs writer should succeed");
            };

            if forces_first {
                write_forces(&dir);
                write_force_coeffs(&dir);
            } else {
                write_force_coeffs(&dir);
                write_forces(&dir);
            }

            let text = std::fs::read_to_string(dir.join("system/controlDict")).unwrap();
            assert_eq!(
                text.matches("functions").count(),
                1,
                "forces_first={forces_first}: expected exactly one functions block: {text}"
            );
            assert!(text.contains("wing_forces"), "forces_first={forces_first}");
            assert!(text.contains("forceCoeffs1"), "forces_first={forces_first}");

            let _ = std::fs::remove_dir_all(&dir);
        }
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
