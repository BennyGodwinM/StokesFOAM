//! Release-mode timings for the geometry hot paths on a 1M-triangle model.
//!
//! `cargo run --release -p geometry --example perf_bench [triangles]` prints one line per
//! stage: 1M-triangle binary STL load (GEO-01.1: < 3 s), watertight check, repair, volume and
//! bounding box, box pick, material-point (ray parity) pick, ray pick, and ASCII STL write.
//! Results are deterministic apart from timing; nothing here touches the network.

use geometry::fixtures::{binary_stl_bytes, uv_sphere};
use geometry::mesh::TriangleMesh;
use std::time::Instant;

fn time<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    println!(
        "{label:<46} {:>10.1} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    out
}

/// The fastest of `runs` calls: for the stages that take milliseconds, where a single sample on
/// a busy machine mostly measures the scheduler.
fn time_best<T>(label: &str, runs: usize, mut f: impl FnMut() -> T) -> T {
    let mut best = f64::INFINITY;
    let mut out = None;
    for _ in 0..runs {
        let start = Instant::now();
        out = Some(f());
        best = best.min(start.elapsed().as_secs_f64() * 1e3);
    }
    println!("{label:<46} {best:>10.1} ms");
    out.expect("at least one run")
}

fn main() {
    let target: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(1_000_000);
    // 2 * n_lon * (n_lat - 1) = target with n_lon = 2 * n_lat.
    let n_lat = (((target as f64) / 4.0).sqrt().round() as usize + 1).max(3);
    let sphere = uv_sphere(n_lat, 2 * n_lat);
    println!(
        "model: {} triangles, {} welded vertices; threads: {}",
        sphere.triangles.len(),
        sphere.vertices.len(),
        std::env::var("STOKESFOAM_THREADS").unwrap_or_else(|_| "default".into())
    );
    let bytes = binary_stl_bytes(&sphere);
    let path =
        std::env::temp_dir().join(format!("stokesfoam-perf-bench-{}.stl", std::process::id()));
    std::fs::write(&path, &bytes).expect("write bench STL");

    let mesh: TriangleMesh = time("load binary STL (read + parse + weld)", || {
        geometry::stl::parse(&path).expect("parse")
    });
    assert_eq!(mesh.triangles.len(), sphere.triangles.len());
    assert_eq!(mesh.vertices.len(), sphere.vertices.len());
    let _ = std::fs::remove_file(&path);

    let loops = time("watertight check (closed)", || {
        geometry::watertight::open_edge_loops(&mesh)
    });
    assert!(loops.is_empty());

    // Open a few holes: drop 5 well-separated triangles and a 60-triangle strip.
    let mut holed = mesh.clone();
    let n = holed.triangles.len();
    let mut remove: Vec<usize> = (1..=5).map(|i| i * n / 7).collect();
    remove.extend(n / 3..n / 3 + 60);
    remove.sort_unstable();
    for &i in remove.iter().rev() {
        holed.triangles.remove(i);
    }
    let loops = time("watertight check (holed)", || {
        geometry::watertight::open_edge_loops(&holed)
    });
    println!("  open loops: {}", loops.len());
    let report = time("repair (volume + loops + fill + recheck)", || {
        geometry::repair::repair(&mut holed)
    });
    println!(
        "  fixed {} loops, {} remain",
        report.loops_fixed, report.remaining_open_loops
    );

    let volume = time_best("volume_magnitude", 60, || mesh.volume_magnitude());
    println!("  volume {volume:.6}");
    let bbox = time_best("bounding_box", 60, || mesh.bounding_box());
    println!("  bbox {:?} .. {:?}", bbox.min, bbox.max);

    let picked = time_best("box pick (faces_in_box, half the model)", 60, || {
        geometry::patch::faces_in_box(&mesh, 0, 1, [-0.5, -0.5], [0.5, 0.5])
    });
    println!("  picked {} faces", picked.len());

    let inside = time_best("point_in_mesh (ray parity, inside)", 60, || {
        geometry::domain::point_in_mesh([0.1, 0.2, 0.3], &mesh)
    });
    assert!(inside);
    let outside = geometry::domain::point_in_mesh([3.0, 0.2, 0.3], &mesh);
    assert!(!outside);

    ray_bench(&mesh);

    let out = std::env::temp_dir().join(format!(
        "stokesfoam-perf-bench-out-{}.stl",
        std::process::id()
    ));
    time("write ASCII STL", || {
        geometry::stl::write(&mesh, &out).expect("write")
    });
    let _ = std::fs::remove_file(&out);
}

/// Nearest-hit ray pick by scanning every triangle: the baseline a BVH is measured against.
fn brute_force_pick(mesh: &TriangleMesh, origin: [f64; 3], dir: [f64; 3]) -> Option<(u32, f64)> {
    let to64 = |v: [f32; 3]| [v[0] as f64, v[1] as f64, v[2] as f64];
    let mut best: Option<(u32, f64)> = None;
    for (i, tri) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = tri.map(|k| to64(mesh.vertices[k as usize]));
        if let Some(t) = moller_trumbore(origin, dir, a, b, c) {
            if best.is_none_or(|(_, bt)| t < bt) {
                best = Some((i as u32, t));
            }
        }
    }
    best
}

fn moller_trumbore(o: [f64; 3], d: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<f64> {
    let sub = |u: [f64; 3], v: [f64; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];
    let cross = |u: [f64; 3], v: [f64; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let (e1, e2) = (sub(b, a), sub(c, a));
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / det;
    let s = sub(o, a);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = f * dot(d, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * dot(e2, q);
    (t > 1e-9).then_some(t)
}

fn ray_bench(mesh: &TriangleMesh) {
    let origin = [0.3, -0.2, 4.0];
    let dir = [-0.05, 0.03, -1.0];
    let hit = time_best("ray pick, nearest hit (linear scan)", 60, || {
        brute_force_pick(mesh, origin, dir)
    });
    println!("  hit {hit:?}");

    let bvh = time("ray pick: build BVH (once per mesh revision)", || {
        geometry::pick::TriangleBvh::build(mesh).expect("non-empty mesh")
    });
    let bvh_hit = time("ray pick, nearest hit (BVH)", || {
        bvh.nearest_hit(origin, dir)
    });
    println!("  hit {bvh_hit:?}");
    match (hit, bvh_hit) {
        (Some((face, t)), Some(h)) => assert!(
            (h.t - t).abs() < 1e-9 && (h.face == face || (h.t - t).abs() < 1e-12),
            "BVH and scan disagree: {h:?} vs {face} at {t}"
        ),
        (None, None) => {}
        other => panic!("BVH and scan disagree: {other:?}"),
    }
}
