//! The demo data the screenshots show: a neutral project name in a scratch folder, a NACA 0012
//! wing generated here (no file of anyone's is used), and the OpenFOAM case files the stub
//! backend "writes" for it: a body-fitted O-grid around the wing section and the fields of a
//! converged run.

use std::path::{Path, PathBuf};

/// The project every picture shows.
pub(super) const PROJECT_NAME: &str = "wing-demo";

/// Where the demo projects and cases live: a folder of this run's own (two capture runs at
/// once must not wipe each other's cases). The pictures never print it; they print
/// [`case_dir`], so a picture shows no user name or home folder.
pub(super) fn scratch_root() -> PathBuf {
    std::env::temp_dir().join(format!("sf-demo-{}", std::process::id()))
}

/// The case folder every demo case is written in. The meshers are driven through the
/// Windows-to-WSL2 path translation (`wsl2_bridge::windows_to_wsl_path`), which accepts only
/// `<drive>:\...` paths, so the case folder is named as a Windows one. On this (Linux) host that
/// path is one folder name inside the scratch folder, which is the working directory
/// (`capture_screens`); the stub backend resolves `/mnt/c/...` back to the same name.
pub(super) fn case_dir() -> PathBuf {
    PathBuf::from(r"C:\sf-demo\wing-demo\case")
}

/// Empties the scratch folder (created if missing).
pub(super) fn reset_scratch(root: &Path) -> Result<(), String> {
    if root.exists() {
        std::fs::remove_dir_all(root).map_err(|e| {
            format!(
                "Could not clear the scratch folder {}: {e}. Close anything using it, then run \
                 again.",
                // path-ok: debug-only capture mode; the developer running it needs the full path
                root.display()
            )
        })?;
    }
    std::fs::create_dir_all(root).map_err(|e| {
        format!(
            "Could not create the scratch folder {}: {e}. Check the disk has room, then run \
             again.",
            // path-ok: debug-only capture mode; the developer running it needs the full path
            root.display()
        )
    })
}

// ---- ParaView ------------------------------------------------------------------------------

/// The ParaView installations the pictures show: ParaView 5.12.0 in Program Files (with
/// `pvpython` and `pvbatch`) and ParaView 5.11.2 in the `Ubuntu` WSL2 distribution. Nothing on
/// the computer running the capture is looked at.
pub(super) struct DemoParaView;

fn paraview_exe(program: paraview_bridge::discovery::Program) -> PathBuf {
    PathBuf::from(r"C:\Program Files\ParaView 5.12.0\bin").join(program.native_file_name())
}

impl paraview_bridge::discovery::ParaViewProbe for DemoParaView {
    fn native_candidates(&self) -> Vec<(PathBuf, paraview_bridge::discovery::InstallSource)> {
        vec![(
            paraview_exe(paraview_bridge::discovery::Program::ParaView),
            paraview_bridge::discovery::InstallSource::ProgramFiles,
        )]
    }
    fn exists(&self, path: &Path) -> bool {
        use paraview_bridge::discovery::Program;
        [Program::ParaView, Program::PvPython, Program::PvBatch]
            .into_iter()
            .any(|p| paraview_exe(p) == path)
    }
    fn version_output(&self, exe: &Path) -> Option<String> {
        (exe == paraview_exe(paraview_bridge::discovery::Program::PvPython))
            .then(|| "paraview version 5.12.0".to_string())
    }
    fn wsl_distributions(&self) -> Result<Vec<String>, String> {
        Ok(vec!["Ubuntu".to_string()])
    }
    fn wsl_probe(
        &self,
        distribution: &str,
        _: Option<&str>,
        _: Option<&str>,
    ) -> Result<String, String> {
        Ok(if distribution == "Ubuntu" {
            "BIN\tparaview\t/usr/bin/paraview\nBIN\tpvpython\t/usr/bin/pvpython\nBIN\tpvbatch\t\
             /usr/bin/pvbatch\nBIN\tparaFoam\t/usr/lib/openfoam/openfoam2406/bin/paraFoam\n\
             VERSION\tparaview version 5.11.2\n"
                .to_string()
        } else {
            String::new()
        })
    }
}

// ---- the wing ------------------------------------------------------------------------------

/// Half the number of points that describe the section's outline (upper surface = lower).
const HALF: usize = 60;

/// The wing's chord and span in metres.
pub(super) const CHORD: f32 = 1.0;
pub(super) const SPAN: f32 = 2.0;

/// The wing as the app's STL import will read it.
pub(super) struct Wing {
    /// ASCII STL text.
    pub stl: String,
    /// How many triangles it has.
    pub faces: u32,
}

/// A closed, outward-wound NACA 0012 wing as ASCII STL. The viewport has no depth buffer (it
/// draws triangles in file order, so a later one hides an earlier one), so the triangles are
/// written farthest first as seen from the viewport's starting camera: the picture then shows
/// the visible side, shaded, whether or not that is fixed in the viewport.
pub(super) fn wing() -> Wing {
    let outline = section_outline();
    let n = outline.len();
    let (z0, z1) = (0.0_f32, SPAN);
    let at = |index: usize, z: f32| [outline[index % n][0], outline[index % n][1], z];
    let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
    // The wing's surface.
    for j in 0..n {
        triangles.push([at(j, z0), at(j + 1, z0), at(j + 1, z1)]);
        triangles.push([at(j, z0), at(j + 1, z1), at(j, z1)]);
    }
    // The end caps, as strips between the upper and lower surface (no fan: a fan from one point
    // draws as a starburst in the top-view preview).
    for i in 0..HALF {
        let upper_near_trailing_edge = (HALF - i - 1) % n;
        let upper_near_leading_edge = (HALF - i) % n;
        let lower_near_leading_edge = (HALF + i) % n;
        let lower_near_trailing_edge = (HALF + i + 1) % n;
        let quad = [
            upper_near_trailing_edge,
            upper_near_leading_edge,
            lower_near_leading_edge,
            lower_near_trailing_edge,
        ];
        for tri in [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]] {
            if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
                continue;
            }
            triangles.push([at(tri[0], z1), at(tri[1], z1), at(tri[2], z1)]);
            triangles.push([at(tri[0], z0), at(tri[2], z0), at(tri[1], z0)]);
        }
    }

    // Farthest first from the viewport's starting camera (`OrbitCamera::default`).
    let eye = {
        let (yaw, pitch): (f32, f32) = (0.6, 0.5);
        [
            pitch.cos() * yaw.sin(),
            pitch.sin(),
            pitch.cos() * yaw.cos(),
        ]
    };
    let centre = [0.5 * CHORD, 0.0, 0.5 * SPAN];
    let depth = |t: &[[f32; 3]; 3]| {
        (0..3)
            .map(|axis| {
                let mid = (t[0][axis] + t[1][axis] + t[2][axis]) / 3.0;
                (mid - centre[axis]) * eye[axis]
            })
            .sum::<f32>()
    };
    triangles.sort_by(|a, b| depth(a).total_cmp(&depth(b)));

    let mut stl = String::from("solid wing\n");
    for t in &triangles {
        let normal = unit_normal(*t);
        stl.push_str(&format!(
            "facet normal {} {} {}\n outer loop\n",
            normal[0], normal[1], normal[2]
        ));
        for v in t {
            stl.push_str(&format!("  vertex {} {} {}\n", v[0], v[1], v[2]));
        }
        stl.push_str(" endloop\nendfacet\n");
    }
    stl.push_str("endsolid wing\n");
    Wing {
        stl,
        faces: triangles.len() as u32,
    }
}

/// NACA 0012 (closed trailing edge): trailing edge, upper surface, leading edge, lower surface;
/// counter-clockwise seen from +z; no point repeated. `outline[HALF - i]` is the upper surface
/// at the i-th chord station and `outline[HALF + i]` the lower one.
pub(super) fn section_outline() -> Vec<[f32; 2]> {
    let thickness = 0.12_f32;
    let y_at = |x: f32| {
        5.0 * thickness
            * (0.2969 * x.sqrt() - 0.1260 * x - 0.3516 * x * x + 0.2843 * x.powi(3)
                - 0.1036 * x.powi(4))
    };
    let x_at =
        |i: usize| 0.5 * CHORD * (1.0 - (std::f32::consts::PI * i as f32 / HALF as f32).cos());
    let mut points = Vec::with_capacity(HALF * 2);
    for i in (0..=HALF).rev() {
        let x = x_at(i);
        points.push([x, y_at(x)]);
    }
    for i in 1..HALF {
        let x = x_at(i);
        points.push([x, -y_at(x)]);
    }
    points
}

fn unit_normal(t: [[f32; 3]; 3]) -> [f32; 3] {
    let u = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
    let v = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [n[0] / length, n[1] / length, n[2] / length]
    }
}

// ---- the mesh and the results --------------------------------------------------------------

/// How many cells the O-grid has around the wing and from the wing outwards.
const AROUND: usize = HALF * 2;
const OUTWARDS: usize = 26;
/// The grid's depth (one cell, as a 2D case).
const DEPTH: f64 = 0.1;
/// Where the grid's outer boundary is, in multiples of the section's size about its centre, and
/// how fast the cells grow away from the wing.
const OUTER_SCALE: f64 = 7.0;
const GROWTH: f64 = 1.14;
/// The freestream speed of the demo case, m/s.
pub(super) const FREESTREAM: f64 = 30.0;

/// The geometry of the O-grid: points, faces (owner, neighbour, vertices), and the patches.
pub(super) struct Mesh {
    points: Vec<[f64; 3]>,
    /// Internal faces first (by owner, then neighbour), then each patch's.
    faces: Vec<Vec<usize>>,
    owner: Vec<usize>,
    neighbour: Vec<usize>,
    /// (name, type, first face, face count)
    patches: Vec<(&'static str, &'static str, usize, usize)>,
    cell_centres: Vec<[f64; 3]>,
}

pub(super) fn o_grid() -> Mesh {
    let outline = section_outline();
    let centre = [0.3_f64, 0.0];
    let layers = OUTWARDS + 1;
    let scale: Vec<f64> = (0..layers)
        .map(|j| {
            1.0 + (OUTER_SCALE - 1.0) * (GROWTH.powi(j as i32) - 1.0)
                / (GROWTH.powi(OUTWARDS as i32) - 1.0)
        })
        .collect();
    let point = |i: usize, j: usize, k: usize| (k * layers + j) * AROUND + i % AROUND;
    let mut points = vec![[0.0; 3]; 2 * layers * AROUND];
    for k in 0..2 {
        for (j, s) in scale.iter().enumerate() {
            for (i, o) in outline.iter().enumerate() {
                let x = centre[0] + s * (f64::from(o[0]) - centre[0]);
                let y = centre[1] + s * (f64::from(o[1]) - centre[1]);
                points[point(i, j, k)] = [x, y, k as f64 * DEPTH];
            }
        }
    }
    let cell = |i: usize, j: usize| j * AROUND + i % AROUND;

    // Internal faces: (owner, neighbour, vertices) with the normal pointing out of the owner.
    let mut internal: Vec<(usize, usize, Vec<usize>)> = Vec::new();
    for j in 0..OUTWARDS {
        for i in 0..AROUND {
            let this = cell(i, j);
            // Towards increasing angle.
            let next = cell(i + 1, j);
            let around = |at: usize| {
                vec![
                    point(at, j, 0),
                    point(at, j, 1),
                    point(at, j + 1, 1),
                    point(at, j + 1, 0),
                ]
            };
            if i + 1 < AROUND {
                internal.push((this, next, around(i + 1)));
            } else {
                // The wrap-around face: the lower-numbered cell (0) owns it, and its normal
                // points the other way.
                let mut vertices = around(0);
                vertices.reverse();
                internal.push((cell(0, j), this, vertices));
            }
            if j + 1 < OUTWARDS {
                let out = cell(i, j + 1);
                internal.push((
                    this,
                    out,
                    vec![
                        point(i, j + 1, 0),
                        point(i + 1, j + 1, 0),
                        point(i + 1, j + 1, 1),
                        point(i, j + 1, 1),
                    ],
                ));
            }
        }
    }
    internal.sort_by_key(|(owner, neighbour, _)| (*owner, *neighbour));
    let mut faces: Vec<Vec<usize>> = Vec::new();
    let mut owner = Vec::new();
    let mut neighbour = Vec::new();
    for (o, n, vertices) in internal {
        owner.push(o);
        neighbour.push(n);
        faces.push(vertices);
    }
    let mut patches = Vec::new();
    // Far field.
    let start = faces.len();
    for i in 0..AROUND {
        faces.push(vec![
            point(i, OUTWARDS, 0),
            point(i + 1, OUTWARDS, 0),
            point(i + 1, OUTWARDS, 1),
            point(i, OUTWARDS, 1),
        ]);
        owner.push(cell(i, OUTWARDS - 1));
    }
    patches.push(("domain", "patch", start, AROUND));
    // The wing's surface (the normal points into the wing).
    let start = faces.len();
    for i in 0..AROUND {
        faces.push(vec![
            point(i, 0, 0),
            point(i, 0, 1),
            point(i + 1, 0, 1),
            point(i + 1, 0, 0),
        ]);
        owner.push(cell(i, 0));
    }
    patches.push(("wing", "wall", start, AROUND));
    // The two flat sides of the 2D slab.
    let start = faces.len();
    for k in 0..2 {
        for j in 0..OUTWARDS {
            for i in 0..AROUND {
                let mut vertices = vec![
                    point(i, j, k),
                    point(i + 1, j, k),
                    point(i + 1, j + 1, k),
                    point(i, j + 1, k),
                ];
                if k == 1 {
                    vertices.reverse();
                }
                faces.push(vertices);
                owner.push(cell(i, j));
            }
        }
    }
    patches.push(("frontAndBack", "empty", start, 2 * AROUND * OUTWARDS));

    let mut cell_centres = vec![[0.0; 3]; AROUND * OUTWARDS];
    for j in 0..OUTWARDS {
        for i in 0..AROUND {
            let mut sum = [0.0; 3];
            for (dj, k) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                for di in [0, 1] {
                    let p = points[point(i + di, j + dj, k)];
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += v / 8.0;
                    }
                }
            }
            cell_centres[cell(i, j)] = sum;
        }
    }
    Mesh {
        points,
        faces,
        owner,
        neighbour,
        patches,
        cell_centres,
    }
}

impl Mesh {
    /// `constant/polyMesh/{points,faces,owner,neighbour,boundary}` as (case-relative path,
    /// contents), in OpenFOAM's ascii layout.
    pub fn poly_mesh_files(&self) -> Vec<(String, String)> {
        let dir = "constant/polyMesh";
        let header = |class: &str, object: &str, note: &str| {
            format!(
                "FoamFile\n{{\n    version     2.0;\n    format      ascii;\n    arch        \
                 \"LSB;label=32;scalar=64\";\n    class       {class};\n{note}    location    \
                 \"{dir}\";\n    object      {object};\n}}\n\n"
            )
        };
        let list = |class: &str, object: &str, note: &str, items: Vec<String>| {
            let mut text = header(class, object, note);
            text.push_str(&format!("{}\n(\n", items.len()));
            for item in items {
                text.push_str(&item);
                text.push('\n');
            }
            text.push_str(")\n");
            text
        };
        let points = list(
            "vectorField",
            "points",
            "",
            self.points
                .iter()
                .map(|p| format!("({} {} {})", p[0], p[1], p[2]))
                .collect(),
        );
        let faces = list(
            "faceList",
            "faces",
            "",
            self.faces
                .iter()
                .map(|f| {
                    let ids: Vec<String> = f.iter().map(usize::to_string).collect();
                    format!("{}({})", f.len(), ids.join(" "))
                })
                .collect(),
        );
        let note = format!(
            "    note        \"nPoints:{}  nCells:{}  nFaces:{}  nInternalFaces:{}\";\n",
            self.points.len(),
            self.cell_centres.len(),
            self.faces.len(),
            self.neighbour.len()
        );
        let owner = list(
            "labelList",
            "owner",
            &note,
            self.owner.iter().map(usize::to_string).collect(),
        );
        let neighbour = list(
            "labelList",
            "neighbour",
            &note,
            self.neighbour.iter().map(usize::to_string).collect(),
        );
        let mut boundary = header("polyBoundaryMesh", "boundary", "");
        boundary.push_str(&format!("{}\n(\n", self.patches.len()));
        for (name, kind, start, count) in &self.patches {
            let groups = if *kind == "wall" {
                "        inGroups        1(wall);\n"
            } else {
                ""
            };
            boundary.push_str(&format!(
                "    {name}\n    {{\n        type            {kind};\n{groups}        nFaces          \
                 {count};\n        startFace       {start};\n    }}\n"
            ));
        }
        boundary.push_str(")\n");
        vec![
            (format!("{dir}/points"), points),
            (format!("{dir}/faces"), faces),
            (format!("{dir}/owner"), owner),
            (format!("{dir}/neighbour"), neighbour),
            (format!("{dir}/boundary"), boundary),
        ]
    }

    /// Writes the fields of a finished run into `case_dir/<time>`: the kinematic pressure and the
    /// velocity of potential flow past a cylinder of the wing's size, as a stand-in for what the
    /// solver writes (the Post-Processing screen reads these files as it reads a real run's).
    pub fn write_results(&self, case_dir: &Path, time: u32) -> Result<(), String> {
        let dir = case_dir.join(time.to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not write the results: {e}"))?;
        let radius = 0.3;
        let header = |class: &str, object: &str, dims: &str| {
            format!(
                "FoamFile\n{{\n    version     2.0;\n    format      ascii;\n    class       \
                 {class};\n    location    \"{time}\";\n    object      {object};\n}}\n\n\
                 dimensions      {dims};\n\n"
            )
        };
        let mut p_text = header("volScalarField", "p", "[0 2 -2 0 0 0 0]");
        let mut u_text = header("volVectorField", "U", "[0 1 -1 0 0 0 0]");
        let n = self.cell_centres.len();
        p_text.push_str(&format!(
            "internalField   nonuniform List<scalar>\n{n}\n(\n"
        ));
        u_text.push_str(&format!(
            "internalField   nonuniform List<vector>\n{n}\n(\n"
        ));
        for c in &self.cell_centres {
            let (x, y) = (c[0] - 0.3, c[1]);
            let r = (x * x + y * y).sqrt().max(radius);
            let theta = y.atan2(x);
            let a2 = radius * radius / (r * r);
            let radial = FREESTREAM * (1.0 - a2) * theta.cos();
            let tangential = -FREESTREAM * (1.0 + a2) * theta.sin();
            let ux = radial * theta.cos() - tangential * theta.sin();
            let uy = radial * theta.sin() + tangential * theta.cos();
            let speed2 = ux * ux + uy * uy;
            p_text.push_str(&format!("{}\n", 0.5 * (FREESTREAM * FREESTREAM - speed2)));
            u_text.push_str(&format!("({ux} {uy} 0)\n"));
        }
        p_text.push_str(
            ")\n;\n\nboundaryField\n{\n    wing\n    {\n        type            zeroGradient;\n    }\n}\n",
        );
        u_text.push_str(
            ")\n;\n\nboundaryField\n{\n    wing\n    {\n        type            noSlip;\n    }\n}\n",
        );
        std::fs::write(dir.join("p"), p_text)
            .and_then(|()| std::fs::write(dir.join("U"), u_text))
            .map_err(|e| format!("could not write the results: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// The facets of an ASCII STL as three-vertex triangles.
    fn triangles(stl: &str) -> Vec<[[f64; 3]; 3]> {
        let vertices: Vec<[f64; 3]> = stl
            .lines()
            .filter_map(|l| l.trim().strip_prefix("vertex "))
            .map(|rest| {
                let v: Vec<f64> = rest
                    .split_whitespace()
                    .map(|n| n.parse().unwrap())
                    .collect();
                [v[0], v[1], v[2]]
            })
            .collect();
        vertices.chunks(3).map(|c| [c[0], c[1], c[2]]).collect()
    }

    fn key(p: [f64; 3]) -> [i64; 3] {
        [
            (p[0] * 1e6).round() as i64,
            (p[1] * 1e6).round() as i64,
            (p[2] * 1e6).round() as i64,
        ]
    }

    #[test]
    fn test_the_wing_is_a_closed_outward_wound_solid() {
        let wing = wing();
        let tris = triangles(&wing.stl);
        assert_eq!(tris.len() as u32, wing.faces);

        // Closed and consistently wound: every directed edge has its reverse once.
        let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        for t in &tris {
            for i in 0..3 {
                *edges.entry((key(t[i]), key(t[(i + 1) % 3]))).or_default() += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "edge used {n} times in one direction");
            assert_eq!(edges.get(&(b, a)), Some(&1), "edge has no opposite");
        }

        // Positive signed volume means the winding points outwards.
        let volume: f64 = tris
            .iter()
            .map(|t| {
                let cross = [
                    t[1][1] * t[2][2] - t[1][2] * t[2][1],
                    t[1][2] * t[2][0] - t[1][0] * t[2][2],
                    t[1][0] * t[2][1] - t[1][1] * t[2][0],
                ];
                (t[0][0] * cross[0] + t[0][1] * cross[1] + t[0][2] * cross[2]) / 6.0
            })
            .sum();
        // A NACA 0012 section is about 0.082 m^2 and the span is 2 m.
        assert!((0.12..0.2).contains(&volume), "volume {volume}");
    }

    #[test]
    fn test_the_o_grid_is_a_consistent_polymesh() {
        let mesh = o_grid();
        let cells = mesh.cell_centres.len();
        assert_eq!(mesh.owner.len(), mesh.faces.len());
        assert_eq!(
            mesh.neighbour.len() + mesh.patches.iter().map(|p| p.3).sum::<usize>(),
            mesh.faces.len()
        );
        // Patches follow the internal faces, one after the other.
        let mut next = mesh.neighbour.len();
        for (name, _, start, count) in &mesh.patches {
            assert_eq!(
                *start, next,
                "patch {name} does not start where the last ended"
            );
            next += count;
        }
        for (face, n) in mesh.neighbour.iter().enumerate() {
            assert!(
                mesh.owner[face] < *n,
                "face {face} is not owner < neighbour"
            );
            assert!(*n < cells);
        }
        // Every cell is a hexahedron: six faces.
        let mut per_cell = vec![0; cells];
        for &o in &mesh.owner {
            per_cell[o] += 1;
        }
        for &n in &mesh.neighbour {
            per_cell[n] += 1;
        }
        assert!(
            per_cell.iter().all(|&n| n == 6),
            "a cell is not a hexahedron"
        );
        for face in &mesh.faces {
            assert_eq!(face.len(), 4);
            assert!(face.iter().all(|&p| p < mesh.points.len()));
        }
        let names: Vec<_> = mesh.patches.iter().map(|p| p.0).collect();
        assert_eq!(names, ["domain", "wing", "frontAndBack"]);
    }

    #[test]
    fn test_the_case_dir_is_a_windows_path_the_bridge_accepts() {
        let text = case_dir().to_string_lossy().to_string();
        assert!(text.starts_with(r"C:\sf-demo\wing-demo"), "{text}");
        assert!(!text.contains("/home/"), "{text}");
    }
}
