//! Release-mode timings and peak memory for opening a large case (PST-16: a 50 GB case opens in
//! under 30 s and under 4 GB).
//!
//! ```text
//! cargo run --release -p post-processing --example open_case_bench -- gen <case> <n> ascii|binary
//! cargo run --release -p post-processing --example open_case_bench -- mesh <case>
//! cargo run --release -p post-processing --example open_case_bench -- case <case>
//! ```
//!
//! `gen` writes an `n x n x n` hex block (`n³` cells) as an OpenFOAM case: `constant/polyMesh`
//! (upper-triangular face order, `inlet`/`outlet` patches and a `walls` wall patch), and a `1`
//! time directory holding nonuniform `U` and `p`. `mesh` times `load_poly_mesh`, `case` times
//! the whole Post-Processing load (`load_case`: mesh, fields, derived fields). Each run is one
//! process, so the reported peak resident memory (`VmHWM`, Linux only) is that step's own.
//! Run `mesh` and `case` once with the default thread count and once with
//! `STOKESFOAM_THREADS=1`. The generated case is large (about 0.9 GB in ascii at n = 160):
//! delete it after measuring.

use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn peak_rss_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0)
}

fn report(label: &str, start: Instant) {
    println!(
        "{label:<40} {:>9.0} ms   peak RSS {:>7.0} MB   threads {}",
        start.elapsed().as_secs_f64() * 1e3,
        peak_rss_mb().unwrap_or(f64::NAN),
        std::env::var("STOKESFOAM_THREADS").unwrap_or_else(|_| "default".into())
    );
}

const HEADER_END: &str =
    "}\n// * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * //\n\n";

fn header(out: &mut impl Write, binary: bool, class: &str, object: &str) {
    let format = if binary { "binary" } else { "ascii" };
    let arch = if binary {
        "    arch        \"LSB;label=32;scalar=64\";\n"
    } else {
        ""
    };
    write!(
        out,
        "/*--------------------------------*- C++ -*----------------------------------*\\\n\
         | open_case_bench generated case                                             |\n\
         \\*---------------------------------------------------------------------------*/\n\
         FoamFile\n{{\n    version     2.0;\n    format      {format};\n{arch}    \
         class       {class};\n    object      {object};\n{HEADER_END}"
    )
    .unwrap();
}

fn create(path: &Path) -> BufWriter<std::fs::File> {
    BufWriter::with_capacity(1 << 20, std::fs::File::create(path).unwrap())
}

fn label_list(path: &Path, binary: bool, class: &str, object: &str, values: &[u32]) {
    let mut out = create(path);
    header(&mut out, binary, class, object);
    write!(out, "{}\n(", values.len()).unwrap();
    if binary {
        for v in values {
            out.write_all(&v.to_le_bytes()).unwrap();
        }
    } else {
        out.write_all(b"\n").unwrap();
        for v in values {
            writeln!(out, "{v}").unwrap();
        }
    }
    out.write_all(b")\n").unwrap();
}

fn generate(case: &Path, n: usize, binary: bool) {
    let mesh_dir = case.join("constant").join("polyMesh");
    std::fs::create_dir_all(&mesh_dir).unwrap();
    std::fs::create_dir_all(case.join("system")).unwrap();
    std::fs::create_dir_all(case.join("1")).unwrap();
    std::fs::write(
        case.join("system").join("controlDict"),
        "FoamFile\n{\n    format ascii;\n    class dictionary;\n    object controlDict;\n}\n\
         application simpleFoam;\n",
    )
    .unwrap();
    std::fs::write(
        case.join("constant").join("transportProperties"),
        "FoamFile\n{\n    format ascii;\n    class dictionary;\n    object transportProperties;\n}\n\
         nu 1e-05;\n",
    )
    .unwrap();

    let np = n + 1;
    let point = |i: usize, j: usize, k: usize| (i + np * (j + np * k)) as u32;
    let cell = |i: usize, j: usize, k: usize| (i + n * (j + n * k)) as u32;
    let h = 1.0 / n as f64;

    // points
    {
        let mut out = create(&mesh_dir.join("points"));
        header(&mut out, binary, "vectorField", "points");
        write!(out, "{}\n(", np * np * np).unwrap();
        if !binary {
            out.write_all(b"\n").unwrap();
        }
        for k in 0..np {
            for j in 0..np {
                for i in 0..np {
                    let p = [i as f64 * h, j as f64 * h, k as f64 * h];
                    if binary {
                        for c in p {
                            out.write_all(&c.to_le_bytes()).unwrap();
                        }
                    } else {
                        writeln!(out, "({} {} {})", p[0], p[1], p[2]).unwrap();
                    }
                }
            }
        }
        out.write_all(b")\n").unwrap();
    }

    // faces, in OpenFOAM's order: internal faces by owner then neighbour, then the patches.
    let mut faces: Vec<[u32; 4]> = Vec::new();
    let mut owner: Vec<u32> = Vec::new();
    let mut neighbour: Vec<u32> = Vec::new();
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let c = cell(i, j, k);
                if i + 1 < n {
                    faces.push([
                        point(i + 1, j, k),
                        point(i + 1, j + 1, k),
                        point(i + 1, j + 1, k + 1),
                        point(i + 1, j, k + 1),
                    ]);
                    owner.push(c);
                    neighbour.push(cell(i + 1, j, k));
                }
                if j + 1 < n {
                    faces.push([
                        point(i, j + 1, k),
                        point(i, j + 1, k + 1),
                        point(i + 1, j + 1, k + 1),
                        point(i + 1, j + 1, k),
                    ]);
                    owner.push(c);
                    neighbour.push(cell(i, j + 1, k));
                }
                if k + 1 < n {
                    faces.push([
                        point(i, j, k + 1),
                        point(i + 1, j, k + 1),
                        point(i + 1, j + 1, k + 1),
                        point(i, j + 1, k + 1),
                    ]);
                    owner.push(c);
                    neighbour.push(cell(i, j, k + 1));
                }
            }
        }
    }
    let internal = faces.len();
    let mut patches = Vec::new();
    let mut add_patch = |name: &str,
                         kind: &str,
                         faces: &mut Vec<[u32; 4]>,
                         owner: &mut Vec<u32>,
                         list: Vec<([u32; 4], u32)>| {
        patches.push((name.to_string(), kind.to_string(), list.len(), faces.len()));
        for (f, o) in list {
            faces.push(f);
            owner.push(o);
        }
    };
    let mut inlet = Vec::new();
    let mut outlet = Vec::new();
    let mut walls = Vec::new();
    for k in 0..n {
        for j in 0..n {
            inlet.push((
                [
                    point(0, j, k),
                    point(0, j, k + 1),
                    point(0, j + 1, k + 1),
                    point(0, j + 1, k),
                ],
                cell(0, j, k),
            ));
            outlet.push((
                [
                    point(n, j, k),
                    point(n, j + 1, k),
                    point(n, j + 1, k + 1),
                    point(n, j, k + 1),
                ],
                cell(n - 1, j, k),
            ));
        }
    }
    for k in 0..n {
        for i in 0..n {
            walls.push((
                [
                    point(i, 0, k),
                    point(i + 1, 0, k),
                    point(i + 1, 0, k + 1),
                    point(i, 0, k + 1),
                ],
                cell(i, 0, k),
            ));
            walls.push((
                [
                    point(i, n, k),
                    point(i, n, k + 1),
                    point(i + 1, n, k + 1),
                    point(i + 1, n, k),
                ],
                cell(i, n - 1, k),
            ));
        }
    }
    for j in 0..n {
        for i in 0..n {
            walls.push((
                [
                    point(i, j, 0),
                    point(i, j + 1, 0),
                    point(i + 1, j + 1, 0),
                    point(i + 1, j, 0),
                ],
                cell(i, j, 0),
            ));
            walls.push((
                [
                    point(i, j, n),
                    point(i + 1, j, n),
                    point(i + 1, j + 1, n),
                    point(i, j + 1, n),
                ],
                cell(i, j, n - 1),
            ));
        }
    }
    add_patch("inlet", "patch", &mut faces, &mut owner, inlet);
    add_patch("outlet", "patch", &mut faces, &mut owner, outlet);
    add_patch("walls", "wall", &mut faces, &mut owner, walls);
    assert_eq!(neighbour.len(), internal);

    {
        let path = mesh_dir.join("faces");
        if binary {
            let offsets: Vec<u32> = (0..=faces.len()).map(|i| (4 * i) as u32).collect();
            let labels: Vec<u32> = faces.iter().flatten().copied().collect();
            let mut out = create(&path);
            header(&mut out, true, "faceCompactList", "faces");
            for list in [&offsets, &labels] {
                write!(out, "{}\n(", list.len()).unwrap();
                for v in list.iter() {
                    out.write_all(&v.to_le_bytes()).unwrap();
                }
                out.write_all(b")\n\n").unwrap();
            }
        } else {
            let mut out = create(&path);
            header(&mut out, false, "faceList", "faces");
            write!(out, "{}\n(\n", faces.len()).unwrap();
            for f in &faces {
                writeln!(out, "4({} {} {} {})", f[0], f[1], f[2], f[3]).unwrap();
            }
            out.write_all(b")\n").unwrap();
        }
    }
    label_list(
        &mesh_dir.join("owner"),
        binary,
        "labelList",
        "owner",
        &owner,
    );
    label_list(
        &mesh_dir.join("neighbour"),
        binary,
        "labelList",
        "neighbour",
        &neighbour,
    );
    {
        let mut out = create(&mesh_dir.join("boundary"));
        header(&mut out, false, "polyBoundaryMesh", "boundary");
        writeln!(out, "{}\n(", patches.len()).unwrap();
        for (name, kind, n_faces, start) in &patches {
            writeln!(
                out,
                "    {name}\n    {{\n        type {kind};\n        nFaces {n_faces};\n        \
                 startFace {start};\n    }}"
            )
            .unwrap();
        }
        out.write_all(b")\n").unwrap();
    }

    // Fields: a swirling U and a linear p, one value per cell.
    let cells = n * n * n;
    let centre = |c: usize| {
        let (i, j, k) = (c % n, (c / n) % n, c / (n * n));
        [
            (i as f64 + 0.5) * h,
            (j as f64 + 0.5) * h,
            (k as f64 + 0.5) * h,
        ]
    };
    for (name, class, dims, vector) in [
        ("U", "volVectorField", "[0 1 -1 0 0 0 0]", true),
        ("p", "volScalarField", "[0 2 -2 0 0 0 0]", false),
    ] {
        let mut out = create(&case.join("1").join(name));
        header(&mut out, binary, class, name);
        let kind = if vector { "vector" } else { "scalar" };
        write!(
            out,
            "dimensions      {dims};\n\ninternalField   nonuniform List<{kind}> \n{cells}\n("
        )
        .unwrap();
        if !binary {
            out.write_all(b"\n").unwrap();
        }
        for c in 0..cells {
            let x = centre(c);
            let values: Vec<f64> = if vector {
                vec![0.5 - x[1], x[0] - 0.5, 0.1 * x[2]]
            } else {
                vec![1.0 - x[0]]
            };
            if binary {
                for v in &values {
                    out.write_all(&v.to_le_bytes()).unwrap();
                }
            } else if vector {
                writeln!(out, "({} {} {})", values[0], values[1], values[2]).unwrap();
            } else {
                writeln!(out, "{}", values[0]).unwrap();
            }
        }
        out.write_all(
            b")\n;\n\nboundaryField\n{\n    \".*\"\n    {\n        type zeroGradient;\n    }\n}\n",
        )
        .unwrap();
    }
    println!(
        "generated {cells} cells, {} points, {} faces ({internal} internal), {}",
        np * np * np,
        faces.len(),
        if binary { "binary" } else { "ascii" }
    );
}

fn checksum(values: &[[f64; 3]]) -> f64 {
    values
        .iter()
        .enumerate()
        .map(|(i, c)| (c[0] + 2.0 * c[1] + 3.0 * c[2]) * ((i % 7) as f64 + 1.0))
        .sum()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: open_case_bench gen <case> <n> ascii|binary | mesh <case> | case <case>";
    let case = Path::new(args.get(1).expect(usage));
    match args.first().map(String::as_str) {
        Some("gen") => {
            let n: usize = args.get(2).and_then(|a| a.parse().ok()).expect(usage);
            let binary = args.get(3).map(String::as_str) == Some("binary");
            let start = Instant::now();
            generate(case, n, binary);
            report("generate", start);
        }
        Some("mesh") => {
            let start = Instant::now();
            let mesh = post_processing::poly_mesh::load_poly_mesh(case).expect("load mesh");
            report("load_poly_mesh", start);
            println!(
                "  {} points, {} cells, walls {:?}, centre checksum {:.9e}",
                mesh.points.len(),
                mesh.cell_centers.len(),
                mesh.wall_faces.keys().collect::<Vec<_>>(),
                checksum(&mesh.cell_centers)
            );
        }
        Some("case") => {
            let start = Instant::now();
            let loaded = post_processing::case_loader::load_case(case, &AtomicBool::new(false))
                .expect("load case");
            report("load_case (mesh + fields + derived)", start);
            println!(
                "  {} cells, time {}, fields {:?}, centre checksum {:.9e}",
                loaded.poly_mesh.cell_centers.len(),
                loaded.time_name,
                loaded.fields.fields.keys().collect::<Vec<_>>(),
                checksum(&loaded.poly_mesh.cell_centers)
            );
            let vorticity: f64 = loaded
                .derived
                .vorticity
                .as_ref()
                .map(|v| v.iter().sum())
                .unwrap_or(f64::NAN);
            let wall = loaded.derived.wall.as_ref().map(|w| {
                (
                    w.len(),
                    w.iter().map(|s| s.y_plus).sum::<f64>(),
                    w.last().map(|s| (s.patch.to_string(), s.index_in_patch)),
                )
            });
            println!("  vorticity sum {vorticity:.9e}, wall samples {wall:?}");
        }
        _ => panic!("{usage}"),
    }
}
