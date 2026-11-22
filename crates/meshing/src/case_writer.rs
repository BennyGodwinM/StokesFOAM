//! Writes the minimal OpenFOAM case files `blockMesh`, `snappyHexMesh`, and `checkMesh` need to
//! run — no prior epic writes any OpenFOAM case file yet (`docs/architecture.md`: "Not built
//! yet: ... any OpenFOAM case-file reader or writer"). `fvSchemes`/`fvSolution` are written in
//! their minimal meshing form: `snappyHexMesh` and `checkMesh` construct an `fvMesh`, which reads
//! both (issue #54: without them real v2406 aborts snappyHexMesh). Case Setup Wizard later
//! overwrites both with the solver's versions.
//!
//! The dict text has been run on the real WSL2 backend (2026-11-19, issue #54 and the PR #56
//! review): blockMesh, decomposePar, `snappyHexMesh -parallel -overwrite` with layers,
//! reconstructParMesh, and `checkMesh -allGeometry` all complete on ESI v2406 and OpenFOAM 11.
//! Ongoing confirmation is the project's nightly/weekly validation gate (`CLAUDE.md`'s
//! Verification & Quality Gates); the tests here check the generator writes the expected
//! *values* into the files.

use geometry::domain::{DomainBox, RefinementBox};
use geometry::mesh::TriangleMesh;
use geometry::patch::PatchSet;
use std::path::Path;

/// Background-block cell counts along each axis — fixed for now; a future epic can expose this
/// as a user setting once case setup needs finer control over mesh resolution.
const BACKGROUND_CELLS_PER_AXIS: u32 = 20;

/// The single outer patch `blockMeshDict` writes for all six faces of the background domain box
/// (`type patch`). Every boundary-condition field file needs an entry for it (Case Setup Wizard,
/// TOR-03-2PuprqL), so the wizard seeds it as a role row whenever no
/// `constant/polyMesh/boundary` exists yet to read the real patch list from.
pub const DOMAIN_PATCH_NAME: &str = "domain";

/// Issue #38: the length unit the geometry's coordinates (the imported STL, the refinement
/// boxes, the material point) are in — the project's unit (TOR-01-SSU1p1F). OpenFOAM reads
/// every length in metres, so the case writer converts each coordinate it writes with
/// `to_metres`; nothing OpenFOAM reads is left in the geometry's own unit. There is no default:
/// the caller names the unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthUnit {
    Millimetre,
    Metre,
    Inch,
}

impl LengthUnit {
    /// The exact metres per one of this unit (1 in = 0.0254 m by definition).
    pub fn metres_per_unit(self) -> f64 {
        match self {
            LengthUnit::Millimetre => 1e-3,
            LengthUnit::Metre => 1.0,
            LengthUnit::Inch => 0.0254,
        }
    }

    /// `value` (in this unit) in metres. Millimetres divide by 1000 rather than multiply by
    /// 1e-3, so a whole number of millimetres converts to the correctly rounded metre value
    /// (1000 mm × 100 mm → exactly the `0.1` a metre project writes).
    pub fn to_metres(self, value: f64) -> f64 {
        match self {
            LengthUnit::Millimetre => value / 1000.0,
            LengthUnit::Metre => value,
            LengthUnit::Inch => value * 0.0254,
        }
    }

    /// `value` (in this unit) as the metre value the case files carry: converted in `f64`, then
    /// written at `f32` precision — the precision the geometry's coordinates are stored in
    /// (`TriangleMesh` is `f32`), so no digit past what the geometry holds is written. Same
    /// physical geometry ⇒ same case text in every unit (a 100 mm edge and a 0.1 m edge both
    /// write `0.1`).
    pub fn to_written_metres(self, value: f64) -> f32 {
        self.to_metres(value) as f32
    }

    /// `metres` converted back to this unit — how a coordinate read from the SI mesh
    /// (`constant/polyMesh/points`) is placed over the geometry, which stays in its own unit.
    pub fn from_metres(self, metres: f64) -> f64 {
        match self {
            LengthUnit::Millimetre => metres * 1000.0,
            LengthUnit::Metre => metres,
            LengthUnit::Inch => metres / 0.0254,
        }
    }
}

/// Issue #38 review: the comment line `write_case` puts in every `blockMeshDict` it writes —
/// the case's own record that its lengths (and so the mesh `blockMesh`/`snappyHexMesh` build
/// from it) are in metres. A case meshed before issue #38 has no such line: in a millimetre or
/// inch project its mesh is in the geometry's unit, so reading it back as metres would put
/// every highlighted cell 1000× (or 39.37×) off. OpenFOAM ignores the comment.
pub const SI_LENGTHS_MARKER: &str =
    "// StokesFOAM: every length in this case is in metres (converted from the project's unit).";

/// Issue #38 review: whether the case's mesh can be read back as metres for a project in
/// `unit`. A case `write_case` wrote carries `SI_LENGTHS_MARKER`; an older case without it is
/// still SI in a metre project (it was written in the geometry's unit, which was metres) but
/// not in a millimetre or inch project. `Err` names the problem; the caller adds the next step
/// (re-mesh).
pub fn check_case_lengths_are_si(case_dir: &Path, unit: LengthUnit) -> Result<(), String> {
    if unit == LengthUnit::Metre {
        return Ok(());
    }
    let path = case_dir.join("system/blockMeshDict");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {} ({e})", path.display()))?;
    if text.lines().any(|l| l.trim() == SI_LENGTHS_MARKER) {
        Ok(())
    } else {
        Err(
            "this mesh was written before StokesFOAM converted lengths to metres, so it is not \
             in the same units as the geometry"
                .to_string(),
        )
    }
}

/// A patch name becomes a bareword in `snappyHexMeshDict` (`refinementSurfaces { <name> { ... } }`)
/// with no quoting — an unchecked name containing `{`, `}`, `;`, or a newline could inject
/// arbitrary dict syntax into the generated file. Patch names are user input (typed into the
/// "Name as patch…" dialog) and, once a project round-trips through a save/load, untrusted file
/// input too, so this is checked here — the point that actually writes the dict — rather than
/// relying only on the caller to have validated it first. OpenFOAM's own word syntax is the
/// standard this follows: starts with a letter or underscore, then letters/digits/underscores.
pub fn is_valid_openfoam_word(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// User-adjustable snappyHexMesh settings — the values a Suggested Fix (TOR-02-tJ0k0k0) changes
/// before re-meshing, and the boundary-layer settings (TOR-02-u3UOhXx) shown on the Mesh
/// Workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MeshSettings {
    /// `refinementSurfaces { geometryShape { level (<min> <max>); } }` — `min` is applied over
    /// the whole surface, `max` where the surface feature angle exceeds `resolveFeatureAngle`
    /// (i.e. at sharp features).
    pub surface_level_min: u32,
    pub surface_level_max: u32,
    /// TOR-02-u3UOhXx: boundary-layer addition on every wall patch (`addLayers true`).
    #[serde(default)]
    pub layers: LayerSettings,
}

/// TOR-02-u3UOhXx: the `addLayersControls` values written for every wall patch. Thicknesses
/// are relative to the local surface cell size (`relativeSizes true`), so they are
/// dimensionless. The declared defaults (`LayerSettings::default`) are shown on the Mesh
/// Workspace as editable fields with a "Default:" note — never applied unseen — and every value
/// is validated (`validate`) before a dict is written.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayerSettings {
    /// `nSurfaceLayers` for each wall patch: the full number of prism layers requested.
    pub n_surface_layers: u32,
    /// `expansionRatio`: thickness growth from one layer to the next.
    pub expansion_ratio: f64,
    /// `finalLayerThickness`: the outermost layer's thickness relative to the adjacent cell.
    pub final_layer_thickness: f64,
    /// `minThickness`: below this (relative) overall thickness a face gets no layers.
    pub min_thickness: f64,
}

/// TOR-02-u3UOhXx declared defaults: 3 layers, growth 1.2, final layer 0.3 and minimum 0.1 of
/// the local cell size — the `expansionRatio`/`finalLayerThickness`/`minThickness` values of
/// OpenFOAM's own `incompressible/simpleFoam/motorBike` tutorial `snappyHexMeshDict` (v2406 and
/// OpenFOAM 11), with three layers rather than its one so a wall has a resolved near-wall
/// profile to grade.
impl Default for LayerSettings {
    fn default() -> Self {
        Self {
            n_surface_layers: 3,
            expansion_ratio: 1.2,
            final_layer_thickness: 0.3,
            min_thickness: 0.1,
        }
    }
}

/// Upper bounds on the layer settings — beyond these snappyHexMesh either cannot extrude or the
/// value can only have come from a corrupt or hand-edited project file.
pub const MAX_SURFACE_LAYERS: u32 = 50;
pub const MAX_EXPANSION_RATIO: f64 = 3.0;

impl LayerSettings {
    /// Every value finite and in range, or the problem named with its fix.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_SURFACE_LAYERS).contains(&self.n_surface_layers) {
            return Err(format!(
                "the number of boundary layers ({}) must be between 1 and {MAX_SURFACE_LAYERS}",
                self.n_surface_layers
            ));
        }
        if !(self.expansion_ratio.is_finite()
            && (1.0..=MAX_EXPANSION_RATIO).contains(&self.expansion_ratio))
        {
            return Err(format!(
                "the layer expansion ratio ({}) must be between 1 and {MAX_EXPANSION_RATIO}",
                self.expansion_ratio
            ));
        }
        if !(self.final_layer_thickness.is_finite()
            && self.final_layer_thickness > 0.0
            && self.final_layer_thickness <= 1.0)
        {
            return Err(format!(
                "the final layer thickness ({}) must be greater than 0 and at most 1 (relative \
                 to the cell size)",
                self.final_layer_thickness
            ));
        }
        if !(self.min_thickness.is_finite()
            && self.min_thickness > 0.0
            && self.min_thickness <= self.final_layer_thickness)
        {
            return Err(format!(
                "the minimum layer thickness ({}) must be greater than 0 and at most the final \
                 layer thickness ({})",
                self.min_thickness, self.final_layer_thickness
            ));
        }
        Ok(())
    }
}

/// The highest surface refinement level StokesFOAM will write. Each level halves the cell size
/// (8x the cells in 3D), so a level above this is never a sensible request — it comes only from a
/// corrupt or hand-edited project file and would make snappyHexMesh exhaust memory.
pub const MAX_SURFACE_LEVEL: u32 = 10;

impl MeshSettings {
    /// Rejects settings no valid project can hold: `min` above `max`, a level above
    /// `MAX_SURFACE_LEVEL`, or an out-of-range layer setting.
    pub fn validate(&self) -> Result<(), String> {
        if self.surface_level_max > MAX_SURFACE_LEVEL {
            return Err(format!(
                "the surface refinement level {} is above the maximum of {MAX_SURFACE_LEVEL}",
                self.surface_level_max
            ));
        }
        if self.surface_level_min > self.surface_level_max {
            return Err(format!(
                "the surface refinement level range ({} {}) has its minimum above its maximum",
                self.surface_level_min, self.surface_level_max
            ));
        }
        self.layers.validate()
    }
}

/// The STL solid (snappyHexMesh surface region) holding faces no Geometry Workspace patch names.
pub const UNNAMED_REGION: &str = "geometry";

/// Which named patch (if any) each triangle belongs to — a later naming of the same face wins,
/// as it does on screen. Returns the patch names that own at least one face, in naming order.
fn face_owners<'a>(
    mesh: &TriangleMesh,
    patches: &'a PatchSet,
) -> (Vec<Option<usize>>, Vec<&'a str>) {
    let mut owner = vec![None; mesh.triangles.len()];
    for (pi, patch) in patches.patches.iter().enumerate() {
        for &face in &patch.face_indices {
            if let Some(slot) = owner.get_mut(face as usize) {
                *slot = Some(pi);
            }
        }
    }
    let mut used: Vec<&str> = Vec::new();
    for (pi, patch) in patches.patches.iter().enumerate() {
        if owner.contains(&Some(pi)) && !used.contains(&patch.name.as_str()) {
            used.push(&patch.name);
        }
    }
    (owner, used)
}

/// Writes `mesh` as an ASCII STL with one `solid` per named patch (and `UNNAMED_REGION` for the
/// rest) — snappyHexMesh reads each solid as a surface region, which `snappyHexMeshDict` names
/// as that patch. Each vertex is written in metres (`unit.to_metres`, issue #38).
fn write_patch_stl(
    mesh: &TriangleMesh,
    patches: &PatchSet,
    unit: LengthUnit,
    path: &Path,
) -> std::io::Result<()> {
    use std::io::Write;
    let (owner, _) = face_owners(mesh, patches);
    let mut solids: Vec<(String, Vec<usize>)> = Vec::new();
    for (face, owner) in owner.iter().enumerate() {
        let name = match owner {
            Some(pi) => patches.patches[*pi].name.clone(),
            None => UNNAMED_REGION.to_string(),
        };
        match solids.iter_mut().find(|(n, _)| *n == name) {
            Some((_, faces)) => faces.push(face),
            None => solids.push((name, vec![face])),
        }
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    for (name, faces) in &solids {
        writeln!(out, "solid {name}")?;
        for &face in faces {
            writeln!(out, "facet normal 0 0 0\n  outer loop")?;
            for i in mesh.triangles[face] {
                let [x, y, z] = mesh.vertices[i as usize].map(|c| unit.to_written_metres(c as f64));
                writeln!(out, "    vertex {x} {y} {z}")?;
            }
            writeln!(out, "  endloop\nendfacet")?;
        }
        writeln!(out, "endsolid {name}")?;
    }
    out.flush()
}

/// Writes the meshing case. `mesh`, `refinement_boxes`, and `material_point` are in `unit` (the
/// project's length unit); issue #38: every length OpenFOAM reads — the STL's vertices, the
/// background block's vertices, the refinement boxes, and `locationInMesh` — is converted with
/// the same `unit.to_metres` and written in metres under `blockMeshDict`'s `scale 1`, so the case
/// is SI (forces, coefficients, and y+ all assume it) and every length still shares one
/// coordinate system. `material_point` must be finite.
#[allow(clippy::too_many_arguments)]
pub fn write_case(
    case_dir: &Path,
    mesh: &TriangleMesh,
    unit: LengthUnit,
    domain: &DomainBox,
    refinement_boxes: &[RefinementBox],
    patches: &PatchSet,
    material_point: [f32; 3],
    settings: &MeshSettings,
) -> std::io::Result<()> {
    if material_point.iter().any(|c| !c.is_finite()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the material point has a coordinate that is not a finite number",
        ));
    }
    settings
        .validate()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    if patches.patches.iter().any(|p| p.name == UNNAMED_REGION) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("patch name '{UNNAMED_REGION}' is reserved for faces no patch names"),
        ));
    }
    for patch in &patches.patches {
        if !is_valid_openfoam_word(&patch.name) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "patch name '{}' is not a valid OpenFOAM word (letters, digits, underscore; \
                     must not start with a digit)",
                    patch.name
                ),
            ));
        }
    }

    std::fs::create_dir_all(case_dir.join("system"))?;
    std::fs::create_dir_all(case_dir.join("constant/triSurface"))?;

    let bbox = mesh.bounding_box();
    let chord = bbox.extent(0) as f64;
    let (upstream, downstream) = domain.dimensions(chord);

    std::fs::write(case_dir.join("system/controlDict"), control_dict_text())?;
    std::fs::write(case_dir.join("system/fvSchemes"), fv_schemes_text())?;
    std::fs::write(case_dir.join("system/fvSolution"), fv_solution_text())?;
    std::fs::write(
        case_dir.join("system/blockMeshDict"),
        block_mesh_dict_text(&bbox, upstream, downstream, unit),
    )?;
    let (_, wall_patches) = face_owners(mesh, patches);
    let has_unnamed_faces = face_owners(mesh, patches).0.contains(&None);
    std::fs::write(
        case_dir.join("system/snappyHexMeshDict"),
        snappy_hex_mesh_dict_text(
            refinement_boxes,
            &wall_patches,
            has_unnamed_faces,
            material_point,
            settings,
            unit,
        ),
    )?;

    write_patch_stl(
        mesh,
        patches,
        unit,
        &case_dir.join("constant/triSurface/geometry.stl"),
    )?;

    Ok(())
}

fn foam_file_header(object: &str) -> String {
    format!(
        "FoamFile\n{{\n    version     2.0;\n    format      ascii;\n    class       dictionary;\n    object      {object};\n}}\n\n"
    )
}

fn control_dict_text() -> String {
    // `endTime` is 1000, not 1: `blockMesh`/`snappyHexMesh`/`checkMesh` (this crate's own job)
    // never read it, but Epic YptOlU9's `simpleFoam` run does — residualControl (written by
    // `case-writer::dict_writer`) makes it exit on its own once converged, well before 1000.
    format!(
        "{}startFrom       latestTime;\nstopAt          endTime;\nendTime         1000;\ndeltaT          1;\nwriteControl    timeStep;\nwriteInterval   1;\n",
        foam_file_header("controlDict")
    )
}

/// TOR-02-yyvFKQN (issue #54): the minimal `fvSchemes` that `snappyHexMesh` and `checkMesh`
/// need to construct an `fvMesh`. This is the OpenFOAM motorBike tutorial's meshing set. Case Setup
/// (`case-writer::dict_writer`, `system/fvSchemes`) later overwrites it with the solver's schemes.
fn fv_schemes_text() -> String {
    format!(
        "{}ddtSchemes\n{{\n    default         steadyState;\n}}\n\n\
         gradSchemes\n{{\n    default         Gauss linear;\n}}\n\n\
         divSchemes\n{{\n    default         none;\n}}\n\n\
         laplacianSchemes\n{{\n    default         Gauss linear corrected;\n}}\n\n\
         interpolationSchemes\n{{\n    default         linear;\n}}\n\n\
         snGradSchemes\n{{\n    default         corrected;\n}}\n\n\
         wallDist\n{{\n    method          meshWave;\n}}\n",
        foam_file_header("fvSchemes")
    )
}

/// TOR-02-yyvFKQN (issue #54): the minimal `fvSolution` the meshing utilities need to construct
/// an `fvMesh`; they solve no equations. Case Setup overwrites it with the solver's settings.
fn fv_solution_text() -> String {
    format!("{}solvers\n{{\n}}\n", foam_file_header("fvSolution"))
}

fn block_mesh_dict_text(
    bbox: &geometry::mesh::BoundingBox,
    upstream: f64,
    downstream: f64,
    unit: LengthUnit,
) -> String {
    let n = BACKGROUND_CELLS_PER_AXIS;
    // Expand the mesh's own bounding box upstream/downstream along X (the chord axis) and give
    // Y/Z a flat margin equal to the upstream distance, so the domain box fully contains the
    // geometry plus its named clearance. Computed in the geometry's unit, then each vertex
    // coordinate is converted to metres (issue #38) — `scale 1` means OpenFOAM reads it as is.
    let m = |v: f64| unit.to_written_metres(v);
    let x_min = m(bbox.min[0] as f64 - upstream);
    let x_max = m(bbox.max[0] as f64 + downstream);
    let y_min = m(bbox.min[1] as f64 - upstream);
    let y_max = m(bbox.max[1] as f64 + upstream);
    let z_min = m(bbox.min[2] as f64 - upstream);
    let z_max = m(bbox.max[2] as f64 + upstream);

    format!(
        "{header}{marker}\nscale   1;\n\n\
         vertices\n(\n    ({x_min} {y_min} {z_min})\n    ({x_max} {y_min} {z_min})\n    ({x_max} {y_max} {z_min})\n    ({x_min} {y_max} {z_min})\n    ({x_min} {y_min} {z_max})\n    ({x_max} {y_min} {z_max})\n    ({x_max} {y_max} {z_max})\n    ({x_min} {y_max} {z_max})\n);\n\n\
         blocks\n(\n    hex (0 1 2 3 4 5 6 7) ({n} {n} {n}) simpleGrading (1 1 1)\n);\n\n\
         edges\n(\n);\n\n\
         boundary\n(\n    {domain}\n    {{\n        type patch;\n        faces\n        (\n            (0 1 2 3)\n            (4 5 6 7)\n            (0 1 5 4)\n            (1 2 6 5)\n            (2 3 7 6)\n            (3 0 4 7)\n        );\n    }}\n);\n",
        header = foam_file_header("blockMeshDict"),
        marker = SI_LENGTHS_MARKER,
        domain = DOMAIN_PATCH_NAME,
    )
}

/// The `snappyHexMeshDict` text. `wall_patches` are the named patches that own faces (each a
/// `wall`, each getting boundary layers); `has_unnamed_faces` adds the `UNNAMED_REGION` wall for
/// faces no patch names. All three phases are switched on (`castellatedMesh`/`snap`/
/// `addLayers true`), `locationInMesh` is the validated material point, and every keyword each
/// phase requires in v2406 and OpenFOAM 11 is present (values beyond the user's settings follow
/// the `incompressible/simpleFoam/motorBike` tutorial dict of both versions).
fn snappy_hex_mesh_dict_text(
    refinement_boxes: &[RefinementBox],
    wall_patches: &[&str],
    has_unnamed_faces: bool,
    material_point: [f32; 3],
    settings: &MeshSettings,
    unit: LengthUnit,
) -> String {
    // Issue #38: every coordinate below is converted from the geometry's unit to metres.
    let m = |v: f64| unit.to_written_metres(v);
    let mut boxes = String::new();
    for (i, rb) in refinement_boxes.iter().enumerate() {
        let (c, h) = (rb.center.map(f64::from), rb.half_extents.map(f64::from));
        let min = [m(c[0] - h[0]), m(c[1] - h[1]), m(c[2] - h[2])];
        let max = [m(c[0] + h[0]), m(c[1] + h[1]), m(c[2] + h[2])];
        boxes.push_str(&format!(
            "    refinementBox{i}\n    {{\n        type searchableBox;\n        min ({} {} {});\n        max ({} {} {});\n    }}\n",
            min[0], min[1], min[2], max[0], max[1], max[2],
        ));
    }

    let mut walls: Vec<&str> = wall_patches.to_vec();
    if has_unnamed_faces {
        walls.push(UNNAMED_REGION);
    }
    let level_min = settings.surface_level_min;
    let level_max = settings.surface_level_max;
    let mut region_names = String::new();
    let mut region_levels = String::new();
    let mut layer_entries = String::new();
    for wall in &walls {
        region_names.push_str(&format!("            {wall} {{ name {wall}; }}\n"));
        region_levels.push_str(&format!(
            "                {wall}\n                {{\n                    level ({level_min} {level_max});\n                    patchInfo {{ type wall; }}\n                }}\n"
        ));
        layer_entries.push_str(&format!(
            "        {wall}\n        {{\n            nSurfaceLayers {};\n        }}\n",
            settings.layers.n_surface_layers
        ));
    }
    let layers = settings.layers;
    let [px, py, pz] = material_point.map(|p| m(p as f64));

    format!(
        "{header}castellatedMesh true;\nsnap            true;\naddLayers       true;\n\n\
         geometry\n{{\n    geometry.stl\n    {{\n        type triSurfaceMesh;\n        name geometryShape;\n        regions\n        {{\n{region_names}        }}\n    }}\n{boxes}}};\n\n\
         castellatedMeshControls\n{{\n    maxLocalCells 1000000;\n    maxGlobalCells 2000000;\n    minRefinementCells 10;\n    maxLoadUnbalance 0.10;\n    nCellsBetweenLevels 3;\n    features\n    (\n    );\n    refinementSurfaces\n    {{\n        geometryShape\n        {{\n            level ({level_min} {level_max});\n            patchInfo {{ type wall; }}\n            regions\n            {{\n{region_levels}            }}\n        }}\n    }}\n    resolveFeatureAngle {resolve_feature_angle};\n    refinementRegions\n    {{\n    }}\n    locationInMesh ({px} {py} {pz});\n    allowFreeStandingZoneFaces true;\n}};\n\n\
         snapControls\n{{\n    nSmoothPatch 3;\n    tolerance 2.0;\n    nSolveIter 30;\n    nRelaxIter 5;\n    nFeatureSnapIter 10;\n    implicitFeatureSnap true;\n    explicitFeatureSnap false;\n    multiRegionFeatureSnap false;\n}};\n\n\
         addLayersControls\n{{\n    relativeSizes true;\n    layers\n    {{\n{layer_entries}    }}\n    expansionRatio {expansion};\n    finalLayerThickness {final_layer};\n    minThickness {min_thickness};\n    nGrow 0;\n    featureAngle 60;\n    slipFeatureAngle 30;\n    nRelaxIter 3;\n    nSmoothSurfaceNormals 1;\n    nSmoothNormals 3;\n    nSmoothThickness 10;\n    maxFaceThicknessRatio 0.5;\n    maxThicknessToMedialRatio 0.3;\n    minMedialAxisAngle 90;\n    minMedianAxisAngle 90;\n    nBufferCellsNoExtrude 0;\n    nLayerIter 50;\n}};\n\n\
         meshQualityControls\n{{\n    maxNonOrtho 70;\n    maxBoundarySkewness 20;\n    maxInternalSkewness 4;\n    maxConcave 80;\n    minVol 1e-13;\n    minTetQuality 1e-15;\n    minArea -1;\n    minTwist 0.02;\n    minDeterminant 0.001;\n    minFaceWeight 0.05;\n    minVolRatio 0.01;\n    minTriangleTwist -1;\n    nSmoothScale 4;\n    errorReduction 0.75;\n}};\n\n\
         mergeTolerance 1e-6;\n",
        header = foam_file_header("snappyHexMeshDict"),
        resolve_feature_angle = crate::suggested_fix::SHARP_FEATURE_ANGLE_DEG,
        expansion = layers.expansion_ratio,
        final_layer = layers.final_layer_thickness,
        min_thickness = layers.min_thickness,
    )
}

/// TOR-07-NFsnsuB: rescales every `hex (v0 … v7) (nx ny nz)` block's cell counts in a
/// `blockMeshDict` by `factor` (rounded to the nearest whole cell, never below 1) — how a
/// convergence study produces a mesh refined by a chosen ratio from the same case. Every
/// `snappyHexMesh` refinement level is relative to this background mesh, so scaling it scales
/// the whole mesh. Errors (rather than writing an unrefined copy) when the dict has no `hex`
/// block or a block's cell counts cannot be read.
pub fn rescale_block_mesh_cells(dict_text: &str, factor: f64) -> std::io::Result<String> {
    let invalid = |msg: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, msg.to_string());
    if !(factor.is_finite() && factor > 0.0) {
        return Err(invalid("refinement factor must be a positive number"));
    }
    let mut out = String::with_capacity(dict_text.len());
    let mut rest = dict_text;
    let mut blocks = 0;
    while let Some(pos) = find_hex_keyword(rest) {
        let after_kw = pos + "hex".len();
        out.push_str(&rest[..after_kw]);
        let tail = &rest[after_kw..];
        // Vertex list `( … )`, then the cell-count list `( nx ny nz )`.
        let v_open = tail
            .find('(')
            .ok_or_else(|| invalid("hex block has no vertex list"))?;
        let v_close = v_open
            + tail[v_open..]
                .find(')')
                .ok_or_else(|| invalid("hex block vertex list is not closed"))?;
        let c_open = v_close
            + 1
            + tail[v_close + 1..]
                .find('(')
                .ok_or_else(|| invalid("hex block has no cell counts"))?;
        let c_close = c_open
            + tail[c_open..]
                .find(')')
                .ok_or_else(|| invalid("hex block cell counts are not closed"))?;
        let counts: Vec<u64> = tail[c_open + 1..c_close]
            .split_whitespace()
            .map(|s| s.parse::<u64>())
            .collect::<Result<_, _>>()
            .map_err(|_| invalid("hex block cell counts are not whole numbers"))?;
        if counts.len() != 3 {
            return Err(invalid("hex block must have exactly three cell counts"));
        }
        let scaled: Vec<String> = counts
            .iter()
            .map(|&n| ((n as f64 * factor).round() as u64).max(1).to_string())
            .collect();
        out.push_str(&tail[..c_open]);
        out.push_str(&format!("({})", scaled.join(" ")));
        rest = &tail[c_close + 1..];
        blocks += 1;
    }
    if blocks == 0 {
        return Err(invalid("blockMeshDict has no hex block to refine"));
    }
    out.push_str(rest);
    Ok(out)
}

/// Finds `hex` as a whole word (so a patch named e.g. `hexagon` is not mistaken for a block).
fn find_hex_keyword(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(i) = text[start..].find("hex") {
        let pos = start + i;
        let before_ok =
            pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
        let end = pos + 3;
        let after_ok =
            end >= bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
        if before_ok && after_ok {
            return Some(pos);
        }
        start = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::domain::DomainBox;

    /// A closed axis-aligned box `size` long, its min corner at the origin, all faces named
    /// `body`.
    fn box_geometry(size: [f32; 3]) -> (TriangleMesh, PatchSet) {
        let [a, b, c] = size;
        let mesh = TriangleMesh {
            vertices: vec![
                [0.0, 0.0, 0.0],
                [a, 0.0, 0.0],
                [a, b, 0.0],
                [0.0, b, 0.0],
                [0.0, 0.0, c],
                [a, 0.0, c],
                [a, b, c],
                [0.0, b, c],
            ],
            triangles: vec![
                [0, 2, 1],
                [0, 3, 2],
                [4, 5, 6],
                [4, 6, 7],
                [0, 1, 5],
                [0, 5, 4],
                [1, 2, 6],
                [1, 6, 5],
                [2, 3, 7],
                [2, 7, 6],
                [3, 0, 4],
                [3, 4, 7],
            ],
        };
        let mut patches = PatchSet::default();
        patches.name_patch(&(0..12).collect::<Vec<_>>(), "body");
        (mesh, patches)
    }

    /// One project's geometry, all in `unit`: box size, one refinement box (center,
    /// half-extents), and the material point.
    struct UnitCase {
        unit: LengthUnit,
        size: [f32; 3],
        refinement: ([f32; 3], [f32; 3]),
        material_point: [f32; 3],
    }

    /// The files OpenFOAM reads lengths from, as written for `case` (CR stripped: git's
    /// autocrlf may check the golden files out with CRLF).
    fn written_length_files(case: &UnitCase, label: &str) -> Vec<(&'static str, String)> {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-si-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let (mesh, patches) = box_geometry(case.size);
        write_case(
            &dir,
            &mesh,
            case.unit,
            &DomainBox {
                upstream_chords: 5.0,
                downstream_chords: 10.0,
            },
            &[RefinementBox {
                center: case.refinement.0,
                half_extents: case.refinement.1,
            }],
            &patches,
            case.material_point,
            &MeshSettings::default(),
        )
        .expect("write_case");
        let files = [
            "system/blockMeshDict",
            "system/snappyHexMeshDict",
            "constant/triSurface/geometry.stl",
        ]
        .map(|f| {
            let text = std::fs::read_to_string(dir.join(f)).expect(f);
            (f, text.replace('\r', ""))
        });
        let _ = std::fs::remove_dir_all(&dir);
        files.to_vec()
    }

    /// Compares `files` with `crates/meshing/tests/golden/issue-38/<golden>/`. Run with
    /// `STOKESFOAM_BLESS_GOLDEN=1` to (re)write the golden files after an intended change.
    fn assert_matches_golden(files: &[(&str, String)], golden: &str) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden/issue-38")
            .join(golden);
        for (name, text) in files {
            let path = root.join(name.rsplit('/').next().unwrap());
            if std::env::var_os("STOKESFOAM_BLESS_GOLDEN").is_some() {
                std::fs::create_dir_all(&root).unwrap();
                std::fs::write(&path, text).unwrap();
            }
            let expected = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("golden file {}: {e}", path.display()))
                .replace('\r', "");
            assert_eq!(
                text,
                &expected,
                "{name} differs from golden {}",
                path.display()
            );
        }
    }

    const MM_BOX: UnitCase = UnitCase {
        unit: LengthUnit::Millimetre,
        size: [1000.0, 100.0, 200.0],
        refinement: ([500.0, 50.0, 100.0], [600.0, 100.0, 150.0]),
        material_point: [-2000.0, 50.0, 100.0],
    };
    const M_BOX: UnitCase = UnitCase {
        unit: LengthUnit::Metre,
        size: [1.0, 0.1, 0.2],
        refinement: ([0.5, 0.05, 0.1], [0.6, 0.1, 0.15]),
        material_point: [-2.0, 0.05, 0.1],
    };
    const IN_BOX: UnitCase = UnitCase {
        unit: LengthUnit::Inch,
        size: [40.0, 4.0, 8.0],
        refinement: ([20.0, 2.0, 4.0], [24.0, 4.0, 6.0]),
        material_point: [-80.0, 2.0, 4.0],
    };
    /// `IN_BOX` in metres (1 in = 0.0254 m).
    const M_BOX_OF_IN: UnitCase = UnitCase {
        unit: LengthUnit::Metre,
        size: [1.016, 0.1016, 0.2032],
        refinement: ([0.508, 0.0508, 0.1016], [0.6096, 0.1016, 0.1524]),
        material_point: [-2.032, 0.0508, 0.1016],
    };

    /// Issue #38 / TOR-01-SSU1p1F: a millimetre project's 1000 × 100 × 200 mm box writes every
    /// length OpenFOAM reads in metres — the background block spans -5 … 11 m in x (5 and 10
    /// chords of 1 m), the STL's far corner is (1 0.1 0.2), and the refinement box and
    /// `locationInMesh` are in metres — matching the golden case.
    #[test]
    fn test_issue_38_millimetre_project_writes_si_case_golden() {
        let files = written_length_files(&MM_BOX, "mm");
        let block = &files[0].1;
        assert!(block.contains("scale   1;"), "{block}");
        assert!(block.contains("    (-5 -5 -5)\n"), "{block}");
        assert!(block.contains("    (11 5.1 5.2)\n"), "{block}");
        let snappy = &files[1].1;
        assert_eq!(snappy_entry(snappy, "locationInMesh"), "(-2 0.05 0.1)");
        assert!(snappy.contains("min (-0.1 -0.05 -0.05);"), "{snappy}");
        assert!(snappy.contains("max (1.1 0.15 0.25);"), "{snappy}");
        assert!(files[2].1.contains("    vertex 1 0.1 0.2\n"));
        assert_matches_golden(&files, "box-1000x100x200mm");
    }

    /// Same physical geometry, two unit systems ⇒ the same SI case: every non-numeric token
    /// identical, every number equal to within the geometry's own storage precision. The
    /// geometry is `f32` (`TriangleMesh`), so 0.6 m is held as 0.600000024 m while 600 mm is
    /// exact; 4 f32 ulps relative is the tightest bound the inputs themselves support.
    fn assert_same_si_case(a: &[(&str, String)], b: &[(&str, String)]) {
        assert_eq!(a.len(), b.len());
        for ((name_a, text_a), (name_b, text_b)) in a.iter().zip(b) {
            assert_eq!(name_a, name_b);
            let tokens = |s: &str| -> Vec<String> {
                s.split(|c: char| c.is_whitespace() || "();{}".contains(c))
                    .filter(|w| !w.is_empty())
                    .map(str::to_string)
                    .collect()
            };
            let (ta, tb) = (tokens(text_a), tokens(text_b));
            assert_eq!(ta.len(), tb.len(), "{name_a}: token count");
            for (x, y) in ta.iter().zip(&tb) {
                match (x.parse::<f64>(), y.parse::<f64>()) {
                    (Ok(p), Ok(q)) => {
                        let tol = 4.0 * f32::EPSILON as f64 * p.abs().max(q.abs());
                        assert!((p - q).abs() <= tol, "{name_a}: {x} vs {y}");
                    }
                    _ => assert_eq!(x, y, "{name_a}"),
                }
            }
        }
    }

    /// Issue #38: the same box modelled in a metre project (1 × 0.1 × 0.2 m) writes the same
    /// SI case as the millimetre project, and its own golden case.
    #[test]
    fn test_issue_38_metre_project_writes_the_same_si_case_golden() {
        let mm = written_length_files(&MM_BOX, "mm-vs-m");
        let m = written_length_files(&M_BOX, "m");
        assert_same_si_case(&mm, &m);
        assert!(m[2].1.contains("    vertex 1 0.1 0.2\n"));
        assert_matches_golden(&m, "box-1x0.1x0.2m");
    }

    /// Issue #38: an inch project's 40 × 4 × 8 in box writes metres (1 in = 0.0254 m: the far
    /// corner is (1.016 0.1016 0.2032)) — the same case as the box modelled in metres, and the
    /// golden case.
    #[test]
    fn test_issue_38_inch_project_writes_si_case_golden() {
        let inch = written_length_files(&IN_BOX, "in");
        assert!(inch[2].1.contains("    vertex 1.016 0.1016 0.2032\n"));
        assert_eq!(
            snappy_entry(&inch[1].1, "locationInMesh"),
            "(-2.032 0.0508 0.1016)"
        );
        let m = written_length_files(&M_BOX_OF_IN, "m-of-in");
        assert_same_si_case(&inch, &m);
        assert_matches_golden(&inch, "box-40x4x8in");
    }

    /// Issue #38: the unit conversions are exact definitions, and back-conversion recovers the
    /// geometry's unit (the overlay of SI mesh points on the geometry).
    #[test]
    fn test_issue_38_length_unit_round_trips() {
        assert_eq!(LengthUnit::Millimetre.to_metres(100.0), 0.1);
        assert_eq!(LengthUnit::Metre.to_metres(0.1), 0.1);
        assert_eq!(LengthUnit::Inch.to_metres(1.0), 0.0254);
        assert_eq!(LengthUnit::Millimetre.metres_per_unit(), 1e-3);
        assert_eq!(LengthUnit::Inch.metres_per_unit(), 0.0254);
        for unit in [LengthUnit::Millimetre, LengthUnit::Metre, LengthUnit::Inch] {
            for v in [-2000.0, 0.0, 0.5, 39.37, 1234.5] {
                let back = unit.from_metres(unit.to_metres(v));
                assert!(
                    (back - v).abs() <= 1e-9 * v.abs().max(1.0),
                    "{unit:?} {v} -> {back}"
                );
            }
        }
    }

    /// The value of the single `key value;` line in `text`.
    fn snappy_entry(text: &str, key: &str) -> String {
        text.lines()
            .map(str::trim)
            .find_map(|l| l.strip_prefix(key))
            .map(|rest| rest.trim().trim_end_matches(';').to_string())
            .unwrap_or_else(|| panic!("no {key} in {text}"))
    }

    #[test]
    fn test_mesh_settings_validate_bounds_levels() {
        let ok = MeshSettings {
            surface_level_min: 0,
            surface_level_max: MAX_SURFACE_LEVEL,
            ..Default::default()
        };
        assert_eq!(ok.validate(), Ok(()));
        let too_high = MeshSettings {
            surface_level_min: 0,
            surface_level_max: MAX_SURFACE_LEVEL + 1,
            ..Default::default()
        };
        assert!(too_high.validate().is_err());
        let inverted = MeshSettings {
            surface_level_min: 2,
            surface_level_max: 1,
            ..Default::default()
        };
        assert!(inverted.validate().is_err());
    }

    fn test_mesh() -> TriangleMesh {
        TriangleMesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        }
    }

    /// Required plumbing for TOR-02-yyvFKQN: `write_case` produces the files `blockMesh` and
    /// `snappyHexMesh` need, with the domain box's margins and each refinement box reflected in
    /// the generated dict text.
    #[test]
    fn test_write_case_produces_expected_dict_content() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let mesh = test_mesh();
        let domain = DomainBox {
            upstream_chords: 10.0,
            downstream_chords: 20.0,
        };
        let refinement_boxes = vec![RefinementBox {
            center: [0.5, 0.5, 0.0],
            half_extents: [0.5, 0.5, 0.1],
        }];
        let patches = PatchSet::default();

        write_case(
            &dir,
            &mesh,
            LengthUnit::Metre,
            &domain,
            &refinement_boxes,
            &patches,
            [-5.0, 0.5, 0.0],
            &MeshSettings::default(),
        )
        .expect("write_case");

        let block_mesh_dict =
            std::fs::read_to_string(dir.join("system/blockMeshDict")).expect("blockMeshDict");
        assert!(block_mesh_dict.contains(&format!(
            "({BACKGROUND_CELLS_PER_AXIS} {BACKGROUND_CELLS_PER_AXIS} {BACKGROUND_CELLS_PER_AXIS})"
        )));

        let snappy_dict = std::fs::read_to_string(dir.join("system/snappyHexMeshDict"))
            .expect("snappyHexMeshDict");
        assert!(snappy_dict.contains("geometry.stl"));
        assert!(snappy_dict.contains("refinementBox0"));

        assert!(dir.join("constant/triSurface/geometry.stl").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A patch name becomes a bareword in the generated `snappyHexMeshDict` with no quoting —
    /// a name carrying dict-breaking characters (here, one that would close the enclosing block
    /// early and open a new one) must be rejected before anything is written, not interpolated.
    #[test]
    fn test_write_case_rejects_patch_name_with_dict_injection_characters() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-injection-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let mesh = test_mesh();
        let domain = DomainBox {
            upstream_chords: 1.0,
            downstream_chords: 1.0,
        };
        let mut patches = PatchSet::default();
        patches.name_patch(&[0], "inlet } }; patch { type wall");

        let result = write_case(
            &dir,
            &mesh,
            LengthUnit::Metre,
            &domain,
            &[],
            &patches,
            [-5.0, 0.5, 0.0],
            &MeshSettings::default(),
        );
        assert!(result.is_err());
        assert!(!dir.join("system/snappyHexMeshDict").exists());
    }

    /// TOR-02-tJ0k0k0: the surface refinement levels and feature angle come from the settings a
    /// Suggested Fix changes.
    #[test]
    fn test_snappy_dict_reflects_mesh_settings() {
        let text = snappy_hex_mesh_dict_text(
            &[],
            &[],
            true,
            [0.0, 0.0, 0.0],
            &MeshSettings {
                surface_level_min: 0,
                surface_level_max: 1,
                ..Default::default()
            },
            LengthUnit::Metre,
        );
        assert!(text.contains("            level (0 1);\n"));
        assert!(text.contains("    resolveFeatureAngle 30;\n"));
    }

    /// The value of the top-level-or-nested `key value;` line inside `block` of a dict text.
    fn entry<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
        text.lines()
            .filter_map(|l| {
                let l = l.trim();
                l.strip_prefix(key)
                    .filter(|rest| rest.starts_with(char::is_whitespace))
                    .map(|rest| rest.trim().trim_end_matches(';'))
            })
            .collect()
    }

    /// A box mesh whose first two faces are named `wing` and the next two `fuselage`.
    fn wing_fuselage() -> (TriangleMesh, PatchSet) {
        let mesh = TriangleMesh {
            vertices: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3], [0, 1, 5], [0, 5, 4], [3, 2, 1]],
        };
        let mut patches = PatchSet::default();
        patches.name_patch(&[0, 1], "wing");
        patches.name_patch(&[2, 3], "fuselage");
        (mesh, patches)
    }

    /// HIGH (code review) / TOR-02-LHT4CV6 / TOR-02-u3UOhXx: the written `snappyHexMeshDict`
    /// switches every phase on, uses the validated material point as `locationInMesh` (same
    /// coordinates as the STL and blockMeshDict, `scale 1`), names each patch as a surface
    /// region with `patchInfo { type wall; }`, and requests the configured layers on each wall
    /// patch with the configured, validated layer settings.
    #[test]
    fn test_snappy_dict_has_switches_location_regions_and_layers_per_wall_patch() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-layers-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let (mesh, patches) = wing_fuselage();
        let settings = MeshSettings {
            surface_level_min: 1,
            surface_level_max: 2,
            layers: LayerSettings {
                n_surface_layers: 4,
                expansion_ratio: 1.15,
                final_layer_thickness: 0.4,
                min_thickness: 0.05,
            },
        };
        write_case(
            &dir,
            &mesh,
            LengthUnit::Metre,
            &DomainBox {
                upstream_chords: 5.0,
                downstream_chords: 10.0,
            },
            &[],
            &patches,
            [-2.5, 0.25, 0.75],
            &settings,
        )
        .unwrap();
        let text = std::fs::read_to_string(dir.join("system/snappyHexMeshDict")).unwrap();

        assert_eq!(entry(&text, "castellatedMesh"), vec!["true"]);
        assert_eq!(entry(&text, "snap"), vec!["true"]);
        assert_eq!(entry(&text, "addLayers"), vec!["true"]);
        assert_eq!(entry(&text, "locationInMesh"), vec!["(-2.5 0.25 0.75)"]);
        assert_eq!(entry(&text, "nSurfaceLayers"), vec!["4", "4", "4"]);
        assert_eq!(entry(&text, "expansionRatio"), vec!["1.15"]);
        assert_eq!(entry(&text, "finalLayerThickness"), vec!["0.4"]);
        assert_eq!(entry(&text, "minThickness"), vec!["0.05"]);
        assert_eq!(entry(&text, "relativeSizes"), vec!["true"]);
        for patch in ["wing", "fuselage", UNNAMED_REGION] {
            assert!(
                text.contains(&format!("            {patch} {{ name {patch}; }}\n")),
                "{patch} region"
            );
        }
        let layers_block = &text[text.find("    layers\n").unwrap()..];
        let layers_block = &layers_block[..layers_block.find("\n    }\n").unwrap()];
        for patch in ["wing", "fuselage", UNNAMED_REGION] {
            assert!(
                layers_block.contains(&format!(
                    "        {patch}\n        {{\n            nSurfaceLayers 4;"
                )),
                "{patch} layers"
            );
        }
        // The STL carries one solid per patch region.
        let stl = std::fs::read_to_string(dir.join("constant/triSurface/geometry.stl")).unwrap();
        let solids: Vec<&str> = stl
            .lines()
            .filter_map(|l| l.strip_prefix("solid "))
            .collect();
        assert_eq!(solids, vec!["wing", "fuselage", UNNAMED_REGION]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// No silent defaults: invalid layer settings or a non-finite material point are refused
    /// with the problem named, and nothing is written.
    #[test]
    fn test_write_case_rejects_invalid_layer_settings_and_material_point() {
        let (mesh, patches) = wing_fuselage();
        let domain = DomainBox {
            upstream_chords: 1.0,
            downstream_chords: 1.0,
        };
        for (layers, point) in [
            (
                LayerSettings {
                    n_surface_layers: 0,
                    ..Default::default()
                },
                [-1.0, 0.0, 0.0],
            ),
            (
                LayerSettings {
                    min_thickness: 0.9,
                    ..Default::default()
                },
                [-1.0, 0.0, 0.0],
            ),
            (LayerSettings::default(), [f32::NAN, 0.0, 0.0]),
        ] {
            let dir = std::env::temp_dir().join(format!(
                "stokesfoam-case-writer-invalid-{}-{}",
                std::process::id(),
                layers.n_surface_layers
            ));
            let _ = std::fs::remove_dir_all(&dir);
            let settings = MeshSettings {
                layers,
                ..Default::default()
            };
            let err = write_case(
                &dir,
                &mesh,
                LengthUnit::Metre,
                &domain,
                &[],
                &patches,
                point,
                &settings,
            )
            .expect_err("must be refused");
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
            assert!(!dir.join("system/snappyHexMeshDict").exists());
        }
    }

    #[test]
    fn test_is_valid_openfoam_word() {
        assert!(is_valid_openfoam_word("inlet"));
        assert!(is_valid_openfoam_word("_inlet_1"));
        assert!(!is_valid_openfoam_word("1inlet"));
        assert!(!is_valid_openfoam_word("inlet;patch"));
        assert!(!is_valid_openfoam_word("inlet}"));
        assert!(!is_valid_openfoam_word(""));
    }

    /// TOR-07-NFsnsuB: a √2 refinement of the fixed 20³ background block gives 28³ (20·√2 =
    /// 28.28 → 28), and a second √2 step (factor 2) gives 40³; nothing else in the dict changes.
    #[test]
    fn test_tor_07_nfsnsub_rescale_block_mesh_cells_by_root2_and_2() {
        let bbox = geometry::mesh::BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 1.0, 1.0],
        };
        let original = block_mesh_dict_text(&bbox, 1.0, 2.0, LengthUnit::Metre);
        assert!(original.contains("(20 20 20)"));

        let r1 = rescale_block_mesh_cells(&original, std::f64::consts::SQRT_2).unwrap();
        assert!(r1.contains("hex (0 1 2 3 4 5 6 7) (28 28 28)"), "{r1}");
        let r2 = rescale_block_mesh_cells(&original, 2.0).unwrap();
        assert!(r2.contains("hex (0 1 2 3 4 5 6 7) (40 40 40)"), "{r2}");
        assert_eq!(
            r1.replace("(28 28 28)", "(20 20 20)"),
            original,
            "only the cell counts change"
        );
    }

    #[test]
    fn test_rescale_block_mesh_cells_without_hex_block_is_an_error() {
        assert!(rescale_block_mesh_cells("blocks\n(\n);\n", 2.0).is_err());
        assert!(rescale_block_mesh_cells("hex (0 1 2 3 4 5 6 7) (a b c)", 2.0).is_err());
        assert!(rescale_block_mesh_cells("hex (0 1 2 3 4 5 6 7) (2 2 2)", 0.0).is_err());
    }

    /// TOR-02-yyvFKQN / TOR-02-beIdTso (issue #54): snappyHexMesh and checkMesh construct an
    /// `fvMesh`, which reads `system/fvSchemes` and `system/fvSolution`. Without them, real
    /// OpenFOAM v2406 aborts snappyHexMesh with `cannot find file ".../system/fvSchemes"`
    /// (seen on the real WSL2 backend; the stub backend cannot catch it).
    #[test]
    fn test_tor_02_yyvfkqn_write_case_writes_fv_schemes_and_fv_solution() {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-case-writer-fv-dicts-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        write_case(
            &dir,
            &test_mesh(),
            LengthUnit::Metre,
            &DomainBox {
                upstream_chords: 10.0,
                downstream_chords: 20.0,
            },
            &[],
            &PatchSet::default(),
            [-5.0, 0.5, 0.0],
            &MeshSettings::default(),
        )
        .expect("write_case");

        let schemes =
            std::fs::read_to_string(dir.join("system/fvSchemes")).expect("system/fvSchemes");
        assert!(schemes.contains("object      fvSchemes;"));
        for entry in [
            "ddtSchemes",
            "gradSchemes",
            "divSchemes",
            "laplacianSchemes",
            "interpolationSchemes",
            "snGradSchemes",
            "wallDist",
        ] {
            assert!(schemes.contains(entry), "fvSchemes is missing {entry}");
        }
        let solution =
            std::fs::read_to_string(dir.join("system/fvSolution")).expect("system/fvSolution");
        assert!(solution.contains("object      fvSolution;"));
        assert!(solution.contains("solvers"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
