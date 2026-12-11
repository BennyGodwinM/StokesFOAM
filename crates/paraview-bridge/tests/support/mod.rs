//! Test-only: a small, exact OpenFOAM case written by hand (no OpenFOAM needed) — a uniform
//! hex block with affine `p` and `U` fields, so every interpolation ParaView or StokesFOAM does
//! is exact and any difference is a real discrepancy, not discretisation error.

#![allow(dead_code)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub const NX: usize = 6;
pub const NY: usize = 4;
pub const NZ: usize = 3;
pub const LX: f64 = 3.0;
pub const LY: f64 = 2.0;
pub const LZ: f64 = 1.5;

pub fn cell_count() -> usize {
    NX * NY * NZ
}

/// The affine pressure (kinematic, m²/s²), always > 0 so percentages are meaningful.
pub fn p(x: [f64; 3]) -> f64 {
    2.0 * x[0] + 3.0 * x[1] - x[2] + 10.0
}

/// The affine velocity: curl = (-3, -1, -2) everywhere, |ω| = √14.
pub fn u(x: [f64; 3]) -> [f64; 3] {
    [1.0 + 2.0 * x[1], 3.0 * x[2], x[0]]
}

fn header(class: &str, object: &str, location: Option<&str>) -> String {
    let location = location
        .map(|l| format!("    location \"{l}\";\n"))
        .unwrap_or_default();
    format!(
        "FoamFile\n{{\n    version 2.0;\n    format ascii;\n    class {class};\n{location}    object {object};\n}}\n\n"
    )
}

fn point_index(i: usize, j: usize, k: usize) -> usize {
    k * (NX + 1) * (NY + 1) + j * (NX + 1) + i
}

fn cell_index(i: usize, j: usize, k: usize) -> usize {
    k * NX * NY + j * NX + i
}

pub struct Mesh {
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<Vec<usize>>,
    pub owner: Vec<usize>,
    pub neighbour: Vec<usize>,
    /// (name, type, start, count)
    pub patches: Vec<(String, String, usize, usize)>,
}

pub fn mesh() -> Mesh {
    let (dx, dy, dz) = (LX / NX as f64, LY / NY as f64, LZ / NZ as f64);
    let mut points = Vec::new();
    for k in 0..=NZ {
        for j in 0..=NY {
            for i in 0..=NX {
                points.push([i as f64 * dx, j as f64 * dy, k as f64 * dz]);
            }
        }
    }
    // Faces normal to x at i, y at j, z at k, ordered so the right-hand normal points +axis.
    let fx = |i, j, k| {
        vec![
            point_index(i, j, k),
            point_index(i, j + 1, k),
            point_index(i, j + 1, k + 1),
            point_index(i, j, k + 1),
        ]
    };
    let fy = |i, j, k| {
        vec![
            point_index(i, j, k),
            point_index(i, j, k + 1),
            point_index(i + 1, j, k + 1),
            point_index(i + 1, j, k),
        ]
    };
    let fz = |i, j, k| {
        vec![
            point_index(i, j, k),
            point_index(i + 1, j, k),
            point_index(i + 1, j + 1, k),
            point_index(i, j + 1, k),
        ]
    };
    let rev = |mut f: Vec<usize>| {
        f.reverse();
        f
    };
    let mut faces = Vec::new();
    let mut owner = Vec::new();
    let mut neighbour = Vec::new();
    // Internal faces in upper-triangular order: by owner, then neighbour (+x < +y < +z).
    for k in 0..NZ {
        for j in 0..NY {
            for i in 0..NX {
                let c = cell_index(i, j, k);
                if i + 1 < NX {
                    faces.push(fx(i + 1, j, k));
                    owner.push(c);
                    neighbour.push(cell_index(i + 1, j, k));
                }
                if j + 1 < NY {
                    faces.push(fy(i, j + 1, k));
                    owner.push(c);
                    neighbour.push(cell_index(i, j + 1, k));
                }
                if k + 1 < NZ {
                    faces.push(fz(i, j, k + 1));
                    owner.push(c);
                    neighbour.push(cell_index(i, j, k + 1));
                }
            }
        }
    }
    let mut patches = Vec::new();
    let mut add_patch = |name: &str,
                         kind: &str,
                         list: Vec<(Vec<usize>, usize)>,
                         faces: &mut Vec<Vec<usize>>,
                         owner: &mut Vec<usize>| {
        let start = faces.len();
        let n = list.len();
        for (f, c) in list {
            faces.push(f);
            owner.push(c);
        }
        patches.push((name.to_string(), kind.to_string(), start, n));
    };
    let mut inlet = Vec::new();
    let mut outlet = Vec::new();
    for k in 0..NZ {
        for j in 0..NY {
            inlet.push((rev(fx(0, j, k)), cell_index(0, j, k)));
            outlet.push((fx(NX, j, k), cell_index(NX - 1, j, k)));
        }
    }
    add_patch("inlet", "patch", inlet, &mut faces, &mut owner);
    add_patch("outlet", "patch", outlet, &mut faces, &mut owner);
    let mut walls = Vec::new();
    for k in 0..NZ {
        for i in 0..NX {
            walls.push((fy(i, 0, k), cell_index(i, 0, k)));
            walls.push((rev(fy(i, NY, k)), cell_index(i, NY - 1, k)));
        }
    }
    for j in 0..NY {
        for i in 0..NX {
            walls.push((fz(i, j, 0), cell_index(i, j, 0)));
            walls.push((rev(fz(i, j, NZ)), cell_index(i, j, NZ - 1)));
        }
    }
    // A y-normal face built by fy points -y; flip so boundary faces point outward.
    let walls = walls
        .into_iter()
        .map(|(f, c)| {
            let centre = face_centre(&points, &f);
            let n = normal(&points, &f);
            let cell_centre = cell_centre(c);
            let out = [
                centre[0] - cell_centre[0],
                centre[1] - cell_centre[1],
                centre[2] - cell_centre[2],
            ];
            if n[0] * out[0] + n[1] * out[1] + n[2] * out[2] < 0.0 {
                (rev(f), c)
            } else {
                (f, c)
            }
        })
        .collect();
    add_patch("walls", "wall", walls, &mut faces, &mut owner);
    Mesh {
        points,
        faces,
        owner,
        neighbour,
        patches,
    }
}

pub fn cell_centre(c: usize) -> [f64; 3] {
    let (dx, dy, dz) = (LX / NX as f64, LY / NY as f64, LZ / NZ as f64);
    let i = c % NX;
    let j = (c / NX) % NY;
    let k = c / (NX * NY);
    [
        (i as f64 + 0.5) * dx,
        (j as f64 + 0.5) * dy,
        (k as f64 + 0.5) * dz,
    ]
}

pub fn face_centre(points: &[[f64; 3]], f: &[usize]) -> [f64; 3] {
    let mut c = [0.0; 3];
    for &p in f {
        for a in 0..3 {
            c[a] += points[p][a] / f.len() as f64;
        }
    }
    c
}

fn normal(points: &[[f64; 3]], f: &[usize]) -> [f64; 3] {
    let (a, b, c) = (points[f[0]], points[f[1]], points[f[2]]);
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

/// Writes the case to `dir` (replacing it): mesh, `0/` (uniform), and result times `1` and `2`
/// (affine fields, exact boundary values), controlDict, transportProperties.
pub fn write_case(dir: &Path) -> PathBuf {
    let _ = std::fs::remove_dir_all(dir);
    let poly = dir.join("constant/polyMesh");
    std::fs::create_dir_all(&poly).unwrap();
    std::fs::create_dir_all(dir.join("system")).unwrap();
    let m = mesh();

    let mut s = header("vectorField", "points", Some("constant/polyMesh"));
    let _ = writeln!(s, "{}\n(", m.points.len());
    for p in &m.points {
        let _ = writeln!(s, "({} {} {})", p[0], p[1], p[2]);
    }
    s.push_str(")\n");
    std::fs::write(poly.join("points"), s).unwrap();

    let mut s = header("faceList", "faces", Some("constant/polyMesh"));
    let _ = writeln!(s, "{}\n(", m.faces.len());
    for f in &m.faces {
        let list: Vec<String> = f.iter().map(|v| v.to_string()).collect();
        let _ = writeln!(s, "{}({})", f.len(), list.join(" "));
    }
    s.push_str(")\n");
    std::fs::write(poly.join("faces"), s).unwrap();

    for (name, list) in [("owner", &m.owner), ("neighbour", &m.neighbour)] {
        let note = format!(
            "    note \"nPoints:{} nCells:{} nFaces:{} nInternalFaces:{}\";\n",
            m.points.len(),
            cell_count(),
            m.faces.len(),
            m.neighbour.len()
        );
        let mut s = header("labelList", name, Some("constant/polyMesh")).replacen(
            "    object",
            &format!("{note}    object"),
            1,
        );
        let _ = writeln!(s, "{}\n(", list.len());
        for v in list.iter() {
            let _ = writeln!(s, "{v}");
        }
        s.push_str(")\n");
        std::fs::write(poly.join(name), s).unwrap();
    }

    let mut s = header("polyBoundaryMesh", "boundary", Some("constant/polyMesh"));
    let _ = writeln!(s, "{}\n(", m.patches.len());
    for (name, kind, start, n) in &m.patches {
        let groups = if kind == "wall" {
            "        inGroups 1(wall);\n"
        } else {
            ""
        };
        let _ = writeln!(
            s,
            "    {name}\n    {{\n        type {kind};\n{groups}        nFaces {n};\n        startFace {start};\n    }}"
        );
    }
    s.push_str(")\n");
    std::fs::write(poly.join("boundary"), s).unwrap();

    std::fs::write(
        dir.join("system/controlDict"),
        header("dictionary", "controlDict", Some("system"))
            + "application simpleFoam;\nstartFrom startTime;\nstartTime 0;\nstopAt endTime;\nendTime 2;\ndeltaT 1;\nwriteControl timeStep;\nwriteInterval 1;\n",
    )
    .unwrap();
    // Utilities such as foamToVTK construct an fvMesh, which reads these two.
    std::fs::write(
        dir.join("system/fvSchemes"),
        header("dictionary", "fvSchemes", Some("system"))
            + "ddtSchemes { default steadyState; }\ngradSchemes { default Gauss linear; }\n\
               divSchemes { default none; }\nlaplacianSchemes { default Gauss linear corrected; }\n\
               interpolationSchemes { default linear; }\nsnGradSchemes { default corrected; }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("system/fvSolution"),
        header("dictionary", "fvSolution", Some("system")) + "solvers {}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("constant/transportProperties"),
        header("dictionary", "transportProperties", Some("constant"))
            + "transportModel Newtonian;\nnu [0 2 -1 0 0 0 0] 1e-05;\n",
    )
    .unwrap();

    for (time, affine) in [("0", false), ("1", true), ("2", true)] {
        write_fields(dir, &m, time, affine, if time == "2" { 1.0 } else { 0.0 });
    }
    dir.to_path_buf()
}

/// Writes `p` and `U` at `time`: uniform (initial conditions) or affine (plus `offset` on p).
pub fn write_fields(dir: &Path, m: &Mesh, time: &str, affine: bool, offset: f64) {
    let tdir = dir.join(time);
    std::fs::create_dir_all(&tdir).unwrap();
    let cells: Vec<[f64; 3]> = (0..cell_count()).map(cell_centre).collect();
    let scalar = |x: [f64; 3]| p(x) + offset;
    let fmt_s = |v: f64| format!("{v:?}");
    let fmt_v = |v: [f64; 3]| format!("({:?} {:?} {:?})", v[0], v[1], v[2]);

    let mut ps = header("volScalarField", "p", Some(time)) + "dimensions [0 2 -2 0 0 0 0];\n\n";
    let mut us = header("volVectorField", "U", Some(time)) + "dimensions [0 1 -1 0 0 0 0];\n\n";
    if affine {
        let _ = writeln!(
            ps,
            "internalField nonuniform List<scalar>\n{}\n(",
            cells.len()
        );
        let _ = writeln!(
            us,
            "internalField nonuniform List<vector>\n{}\n(",
            cells.len()
        );
        for c in &cells {
            let _ = writeln!(ps, "{}", fmt_s(scalar(*c)));
            let _ = writeln!(us, "{}", fmt_v(u(*c)));
        }
        // As OpenFOAM writes it: the closing bracket alone on its line, then `;`.
        ps.push_str(")\n;\n\n");
        us.push_str(")\n;\n\n");
    } else {
        ps.push_str("internalField uniform 10;\n\n");
        us.push_str("internalField uniform (1 0 0);\n\n");
    }
    ps.push_str("boundaryField\n{\n");
    us.push_str("boundaryField\n{\n");
    for (name, _, start, n) in &m.patches {
        if affine {
            let centres: Vec<[f64; 3]> = (*start..start + n)
                .map(|f| face_centre(&m.points, &m.faces[f]))
                .collect();
            let _ = writeln!(
                ps,
                "    {name}\n    {{\n        type calculated;\n        value nonuniform List<scalar> {n}({});\n    }}",
                centres.iter().map(|c| fmt_s(scalar(*c))).collect::<Vec<_>>().join(" ")
            );
            let _ = writeln!(
                us,
                "    {name}\n    {{\n        type calculated;\n        value nonuniform List<vector> {n}({});\n    }}",
                centres.iter().map(|c| fmt_v(u(*c))).collect::<Vec<_>>().join(" ")
            );
        } else {
            let _ = writeln!(
                ps,
                "    {name}\n    {{\n        type calculated;\n        value uniform 10;\n    }}"
            );
            let _ = writeln!(us, "    {name}\n    {{\n        type calculated;\n        value uniform (1 0 0);\n    }}");
        }
    }
    ps.push_str("}\n");
    us.push_str("}\n");
    std::fs::write(tdir.join("p"), ps).unwrap();
    std::fs::write(tdir.join("U"), us).unwrap();
}

/// A fresh scratch folder for one test.
pub fn scratch(label: &str) -> PathBuf {
    let base = std::env::var_os("STOKESFOAM_VALIDATION_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("sf-pv-validation-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
