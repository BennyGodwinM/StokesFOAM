//! Watertight check: finds open-edge loops (boundary edges — ones belonging to only one
//! triangle) and groups them into loops. TOR-01-aTvQGp0.

use crate::mesh::TriangleMesh;
use parallel::prelude::*;

/// One open-edge loop: the ordered vertex indices walking its boundary.
///
/// `closed` is `false` when the walk had to stop at a non-manifold junction vertex (shared by
/// more than two boundary edges) before it could trace a full ring back to its start — the
/// vertex list is then a partial chain, not a hole repair can safely fan-triangulate.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenEdgeLoop {
    pub vertices: Vec<u32>,
    pub closed: bool,
}

/// Below this many triangles the edge list is built and sorted on the calling thread.
const MIN_PARALLEL_TRIANGLES: usize = 32 * 1024;

/// An undirected edge as one sortable number: the smaller vertex index in the high half.
fn edge_key(a: u32, b: u32) -> u64 {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    (u64::from(lo) << 32) | u64::from(hi)
}

/// Every edge that belongs to exactly one triangle, as `(lo, hi)` vertex pairs in ascending
/// order. Counting is by sorting the `3 * triangles` edge keys (a parallel sort for a large
/// mesh) and keeping the runs of length one — no hash table, and a deterministic order.
fn boundary_edges(mesh: &TriangleMesh) -> Vec<(u32, u32)> {
    let triangles = &mesh.triangles;
    let mut keys: Vec<u64> = vec![0; triangles.len() * 3];
    let fill = |tris: &[[u32; 3]], out: &mut [u64]| {
        for (tri, slot) in tris.iter().zip(out.chunks_exact_mut(3)) {
            for i in 0..3 {
                slot[i] = edge_key(tri[i], tri[(i + 1) % 3]);
            }
        }
    };
    if parallel::worth_parallel_over(triangles.len(), MIN_PARALLEL_TRIANGLES) {
        parallel::install(|| {
            let chunk = parallel::balanced_chunk_len(triangles.len(), 4096);
            triangles
                .par_chunks(chunk)
                .zip(keys.par_chunks_mut(chunk * 3))
                .for_each(|(tris, out)| fill(tris, out));
            keys.par_sort_unstable();
        });
    } else {
        fill(triangles, &mut keys);
        keys.sort_unstable();
    }

    let mut edges = Vec::new();
    let mut i = 0;
    while i < keys.len() {
        let key = keys[i];
        let mut j = i + 1;
        while j < keys.len() && keys[j] == key {
            j += 1;
        }
        if j == i + 1 {
            edges.push(((key >> 32) as u32, key as u32));
        }
        i = j;
    }
    edges
}

/// Finds every open-edge loop in the mesh. An edge shared by exactly one triangle is a boundary
/// edge; boundary edges are grouped into loops by connectivity (two boundary edges are in the
/// same loop if they share a vertex, transitively).
pub fn open_edge_loops(mesh: &TriangleMesh) -> Vec<OpenEdgeLoop> {
    let boundary_edges = boundary_edges(mesh);

    // Adjacency: vertex -> the indices (into `boundary_edges`) of the boundary edges touching
    // it, built once as `(vertex, edge)` pairs sorted by vertex. Each vertex also gets a cursor
    // into its own run that only ever moves forward, skipping consumed edges in place rather
    // than removing them. Every boundary edge is skipped past at most twice in total (once from
    // each endpoint's cursor) regardless of how many times its vertex is otherwise visited, so
    // a vertex where many boundary edges meet (a degenerate or crafted input) can't force the
    // walk past O(E) total work.
    let mut incident: Vec<(u32, u32)> = Vec::with_capacity(boundary_edges.len() * 2);
    for (i, &(a, b)) in boundary_edges.iter().enumerate() {
        incident.push((a, i as u32));
        incident.push((b, i as u32));
    }
    if parallel::worth_parallel_over(incident.len(), MIN_PARALLEL_TRIANGLES) {
        parallel::install(|| incident.par_sort_unstable());
    } else {
        incident.sort_unstable();
    }
    // `groups[g]` = (vertex, first position in `incident`); a group ends where the next starts.
    let mut groups: Vec<(u32, usize)> = Vec::new();
    for (pos, &(vertex, _)) in incident.iter().enumerate() {
        if groups.last().is_none_or(|&(v, _)| v != vertex) {
            groups.push((vertex, pos));
        }
    }
    let group_of =
        |vertex: u32| -> Option<usize> { groups.binary_search_by_key(&vertex, |&(v, _)| v).ok() };
    let group_end = |g: usize| {
        groups
            .get(g + 1)
            .map_or(incident.len(), |&(_, start)| start)
    };
    let mut cursor: Vec<usize> = groups.iter().map(|&(_, start)| start).collect();

    // A simple hole's boundary touches exactly two boundary edges at every vertex. A vertex
    // touched by more than two (or by one) is a non-manifold junction — e.g. two separate holes
    // that happen to share one corner vertex — where pure connectivity can't say which edge
    // continues which loop. Walking through such a vertex by picking an arbitrary unconsumed
    // edge would splice unrelated loops together and silently hand repair() a bogus ring to
    // fan-triangulate. `degree` lets the walk stop at a junction instead of guessing.
    let degree = |v: u32| -> usize { group_of(v).map_or(0, |g| group_end(g) - groups[g].1) };

    // Advances `vertex`'s cursor past any already-consumed edges and returns the next
    // unconsumed edge index touching it, or `None` if it has none left.
    let next_unconsumed_edge = |vertex: u32, cursor: &mut [usize], consumed: &[bool]| {
        let g = group_of(vertex)?;
        let end = group_end(g);
        while cursor[g] < end {
            let idx = incident[cursor[g]].1 as usize;
            if !consumed[idx] {
                return Some(idx);
            }
            cursor[g] += 1;
        }
        None
    };

    let mut consumed = vec![false; boundary_edges.len()];
    let mut loops = Vec::new();

    for start_idx in 0..boundary_edges.len() {
        if consumed[start_idx] {
            continue;
        }

        // Walk the boundary in order: a simple hole's boundary has exactly two boundary
        // edges touching each vertex, so from the current vertex, following whichever
        // incident edge remains unconsumed (the one we arrived on is already marked
        // consumed) traces the loop in order — needed for repair's fan triangulation,
        // which assumes an ordered ring, not an arbitrary vertex set.
        let (start_a, start_b) = boundary_edges[start_idx];
        consumed[start_idx] = true;
        let mut ordered = vec![start_a, start_b];
        let mut current = start_b;
        let mut closed = false;

        // Only extend past the seed edge while both of its own endpoints are simple
        // (degree-2) vertices — a seed edge touching a junction is recorded as its own
        // short, unclosed loop rather than guessed at.
        if degree(start_a) == 2 && degree(start_b) == 2 {
            loop {
                let next_idx = next_unconsumed_edge(current, &mut cursor, &consumed);
                match next_idx {
                    Some(idx) => {
                        consumed[idx] = true;
                        let (a, b) = boundary_edges[idx];
                        let next_vertex = if a == current { b } else { a };
                        if next_vertex == start_a {
                            closed = true;
                            break; // loop closed
                        }
                        if degree(next_vertex) != 2 {
                            // Stepping onto `next_vertex` would mean continuing the walk
                            // through a junction shared with another loop — stop here
                            // instead of picking one of its edges arbitrarily.
                            break;
                        }
                        ordered.push(next_vertex);
                        current = next_vertex;
                    }
                    None => break, // open chain (shouldn't happen for a simple hole) — stop here
                }
            }
        }

        loops.push(OpenEdgeLoop {
            vertices: ordered,
            closed,
        });
    }

    loops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::TriangleMesh;

    fn closed_tetrahedron() -> TriangleMesh {
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let triangles = vec![[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]];
        TriangleMesh {
            vertices,
            triangles,
        }
    }

    /// A clean, closed mesh has zero open-edge loops (the "clean sphere reports zero" case).
    #[test]
    fn test_closed_mesh_reports_zero_loops() {
        let mesh = closed_tetrahedron();
        assert_eq!(open_edge_loops(&mesh).len(), 0);
    }

    /// TOR-01-aTvQGp0: a mesh with 5 disjoint single-triangle holes reports exactly 5
    /// open-edge loops (one per removed triangle's exposed boundary).
    #[test]
    fn test_five_injected_holes_report_five_loops() {
        let mut mesh = closed_tetrahedron();
        // Remove one face to inject one hole in the tetrahedron, then build 4 more fully
        // disjoint single-triangle "sheets" (not watertight at all, each a lone triangle),
        // so the total open-edge-loop count across the whole mesh is exactly 5: 1 from the
        // tetrahedron's missing face, plus 4 lone triangles whose 3 edges each merge into a
        // single boundary loop (they don't share vertices with anything else).
        mesh.triangles.remove(3); // drop triangle [1, 3, 2] -> opens one hole

        let mut next_vertex = mesh.vertices.len() as u32;
        for i in 0..4 {
            let base = [100.0 + i as f32 * 10.0, 0.0, 0.0];
            mesh.vertices.push(base);
            mesh.vertices.push([base[0] + 1.0, base[1], base[2]]);
            mesh.vertices.push([base[0], base[1] + 1.0, base[2]]);
            mesh.triangles
                .push([next_vertex, next_vertex + 1, next_vertex + 2]);
            next_vertex += 3;
        }

        let loops = open_edge_loops(&mesh);
        assert_eq!(
            loops.len(),
            5,
            "expected 5 open-edge loops, got {}",
            loops.len()
        );
    }

    /// Two holes that share exactly one corner vertex must not be spliced into one bogus loop.
    /// The shared vertex has 4 boundary edges touching it (a non-manifold junction), so the walk
    /// must stop there rather than guessing which hole continues. `boundary_edges`' own order
    /// comes from draining a `HashMap` (unspecified between runs), so this asserts only the
    /// invariants that must hold regardless of that order, not an exact loop count/partition.
    #[test]
    fn test_two_holes_sharing_a_vertex_are_not_spliced_into_one_loop() {
        let vertices = vec![
            [0.0, 0.0, 0.0], // 0
            [1.0, 0.0, 0.0], // 1
            [0.0, 1.0, 0.0], // 2 (unused corner of triangle A's hole)
            [1.0, 1.0, 0.0], // 3 (shared junction)
            [2.0, 1.0, 0.0], // 4
            [2.0, 2.0, 0.0], // 5 (unused corner of triangle B's hole)
        ];
        // Two single-triangle "sheets" (not a closed solid) that touch only at vertex 3 — every
        // edge of both triangles is a boundary edge, and vertex 3 has 4 of them.
        let triangles = vec![[0, 1, 3], [3, 4, 5]];
        let mesh = TriangleMesh {
            vertices,
            triangles,
        };

        let loops = open_edge_loops(&mesh);

        // The two triangles can never be walked into a single loop that crosses vertex 3: at
        // least the "far" vertices of each triangle (1 and 4, each two steps from the junction)
        // must end up in different loop entries.
        let loop_of =
            |v: u32| -> Option<usize> { loops.iter().position(|l| l.vertices.contains(&v)) };
        assert_ne!(
            loop_of(1),
            loop_of(4),
            "vertices from the two different triangles ended up in the same loop: {:?}",
            loops
        );
        // Nothing closed into a usable ring — a closed loop here would mean repair fan-
        // triangulates a chain that crossed the junction, silently corrupting the mesh.
        for loop_ in &loops {
            assert!(
                !loop_.closed,
                "a loop touching the shared junction closed, which can only happen by \
                 incorrectly walking through it: {:?}",
                loop_
            );
        }
    }

    /// The sort-based boundary-edge finder agrees with a plain hash-map edge count on a mesh
    /// large enough to take the parallel path, with holes punched at scattered places, and the
    /// loops it reports cover exactly those edges.
    #[test]
    fn test_boundary_edges_match_a_hash_map_count_on_a_large_holed_mesh() {
        let mut mesh = crate::fixtures::uv_sphere(150, 300);
        assert!(mesh.triangles.len() > MIN_PARALLEL_TRIANGLES);
        // Remove a scattering of single triangles and one run of neighbours.
        let mut keep = vec![true; mesh.triangles.len()];
        for i in (1000..mesh.triangles.len()).step_by(9973) {
            keep[i] = false;
        }
        for flag in keep.iter_mut().skip(20_000).take(7) {
            *flag = false;
        }
        let mut flags = keep.iter();
        mesh.triangles.retain(|_| *flags.next().unwrap());

        let mut counts: std::collections::HashMap<(u32, u32), u32> =
            std::collections::HashMap::new();
        for tri in &mesh.triangles {
            for i in 0..3 {
                let (a, b) = (tri[i], tri[(i + 1) % 3]);
                *counts.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let mut expected: Vec<(u32, u32)> = counts
            .into_iter()
            .filter_map(|(e, n)| (n == 1).then_some(e))
            .collect();
        expected.sort_unstable();
        assert!(!expected.is_empty());
        assert_eq!(boundary_edges(&mesh), expected);

        let loops = open_edge_loops(&mesh);
        let mut covered: Vec<(u32, u32)> = Vec::new();
        for l in &loops {
            let n = l.vertices.len();
            let edge_count = if l.closed { n } else { n - 1 };
            for i in 0..edge_count {
                let (a, b) = (l.vertices[i], l.vertices[(i + 1) % n]);
                covered.push((a.min(b), a.max(b)));
            }
        }
        covered.sort_unstable();
        assert_eq!(covered, expected);
        // Deterministic: a second run reports the identical loops.
        assert_eq!(open_edge_loops(&mesh), loops);
    }
}
