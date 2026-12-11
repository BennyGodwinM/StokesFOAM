//! Release-mode timings for the ASCII STL import and the wrap's triangle grid index on a large
//! sphere (default 1 M triangles).
//!
//! `cargo run --release -p geometry --example perf_ascii_index [triangles]`, once with the default
//! thread count and once with `STOKESFOAM_THREADS=1`. Prints each step's time, the peak resident
//! memory of the process (`VmHWM`, Linux only), and a checksum of each result so runs can be
//! compared for identical output.

use geometry::fixtures::uv_sphere;
use std::time::Instant;

fn peak_rss_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
        })
        .map_or(f64::NAN, |kb| kb / 1024.0)
}

fn time<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    println!(
        "{label:<44} {:>9.0} ms   peak RSS {:>6.0} MB",
        start.elapsed().as_secs_f64() * 1e3,
        peak_rss_mb()
    );
    out
}

fn main() {
    let target: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(1_000_000);
    let n_lat = (((target as f64) / 4.0).sqrt().round() as usize + 1).max(3);
    let sphere = uv_sphere(n_lat, 2 * n_lat);
    println!(
        "model: {} triangles; threads: {}",
        sphere.triangles.len(),
        std::env::var("STOKESFOAM_THREADS").unwrap_or_else(|_| "default".into())
    );
    let path = std::env::temp_dir().join(format!(
        "stokesfoam-perf-ascii-{}.stl",
        std::process::id()
    ));
    geometry::stl::write(&sphere, &path).expect("write ASCII STL");
    let size_mb = std::fs::metadata(&path).map_or(0.0, |m| m.len() as f64 / 1e6);
    println!("ASCII STL: {size_mb:.0} MB");

    let mesh = time("load ASCII STL (read + parse + weld)", || {
        geometry::stl::parse(&path).expect("parse")
    });
    let _ = std::fs::remove_file(&path);
    let vertex_sum: f64 = mesh
        .vertices
        .iter()
        .enumerate()
        .map(|(i, v)| (v[0] as f64 + 2.0 * v[1] as f64 + 3.0 * v[2] as f64) * (i % 5) as f64)
        .sum();
    let triangle_sum: u64 = mesh
        .triangles
        .iter()
        .enumerate()
        .map(|(i, t)| (t[0] as u64 + 3 * t[1] as u64 + 7 * t[2] as u64) * (i as u64 % 11))
        .sum();
    println!(
        "  {} triangles, {} vertices, checksums {vertex_sum:.6e} / {triangle_sum}",
        mesh.triangles.len(),
        mesh.vertices.len()
    );

    // The wrap's cell size for a fine wrap of this model: 1/200 of the bounding-box diagonal.
    let bbox = mesh.bounding_box();
    let diagonal = (0..3)
        .map(|a| ((bbox.max[a] - bbox.min[a]) as f64).powi(2))
        .sum::<f64>()
        .sqrt();
    let cell = diagonal / 200.0;
    let origin = [
        bbox.min[0] as f64 - cell,
        bbox.min[1] as f64 - cell,
        bbox.min[2] as f64 - cell,
    ];
    let index = time("TriangleIndex::new (wrap grid, h = diag/200)", || {
        geometry::wrap::TriangleIndex::new(&mesh, origin, cell)
    });
    let probes: f64 = (0..2000)
        .map(|i| {
            let t = i as f64 * 0.01;
            index.distance([t.sin() * 0.7, t.cos() * 0.6, (t * 0.3).sin() * 0.9])
        })
        .sum();
    println!("  distance checksum {probes:.9e}");
}
