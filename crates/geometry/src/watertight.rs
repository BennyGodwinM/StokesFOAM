//! Watertight check: finds open-edge loops (boundary edges — ones belonging to only one
//! triangle) and groups them into loops. TOR-01-aTvQGp0.

use crate::mesh::TriangleMesh;
use std::collections::HashMap;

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

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Finds every open-edge loop in the mesh. An edge shared by exactly one triangle is a boundary
/// edge; boundary edges are grouped into loops by connectivity (two boundary edges are in the
/// same loop if they share a vertex, transitively).
pub fn open_edge_loops(mesh: &TriangleMesh) -> Vec<OpenEdgeLoop> {
    let mut edge_count: HashMap<(u32, u32), u32> = HashMap::new();
    for tri in &mesh.triangles {
        for i in 0..3 {
            let a = tri[i];
            let b = tri[(i + 1) % 3];
            *edge_count.entry(edge_key(a, b)).or_insert(0) += 1;
        }
    }

    let boundary_edges: Vec<(u32, u32)> = edge_count
        .into_iter()
        .filter(|&(_, count)| count == 1)
        .map(|(edge, _)| edge)
        .collect();

    // Adjacency: vertex -> the indices (into `boundary_edges`) of the boundary edges touching
    // it, built once. Each vertex also gets a cursor into its own list that only ever moves
    // forward, skipping consumed edges in place rather than removing them. Every boundary edge
    // is skipped past at most twice in total (once from each endpoint's cursor) regardless of
    // how many times its vertex is otherwise visited, so a vertex where many boundary edges
    // meet (a degenerate or crafted input) can't force the walk past O(E) total work — unlike a
    // hash-set `remove`/iterate approach, whose worst-case cost depends on the table's internal
    // layout after many removals.
    let mut adjacency: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, &(a, b)) in boundary_edges.iter().enumerate() {
        adjacency.entry(a).or_default().push(i);
        adjacency.entry(b).or_default().push(i);
    }
    let mut cursor: HashMap<u32, usize> = HashMap::new();

    // A simple hole's boundary touches exactly two boundary edges at every vertex. A vertex
    // touched by more than two (or by one) is a non-manifold junction — e.g. two separate holes
    // that happen to share one corner vertex — where pure connectivity can't say which edge
    // continues which loop. Walking through such a vertex by picking an arbitrary unconsumed
    // edge would splice unrelated loops together and silently hand repair() a bogus ring to
    // fan-triangulate. `degree` lets the walk stop at a junction instead of guessing.
    let degree = |v: u32| -> usize { adjacency.get(&v).map(|e| e.len()).unwrap_or(0) };

    // Advances `vertex`'s cursor past any already-consumed edges and returns the next
    // unconsumed edge index touching it, or `None` if it has none left.
    fn next_unconsumed_edge(
        vertex: u32,
        adjacency: &HashMap<u32, Vec<usize>>,
        cursor: &mut HashMap<u32, usize>,
        consumed: &[bool],
    ) -> Option<usize> {
        let edges = adjacency.get(&vertex)?;
        let pos = cursor.entry(vertex).or_insert(0);
        while *pos < edges.len() {
            let idx = edges[*pos];
            if !consumed[idx] {
                return Some(idx);
            }
            *pos += 1;
        }
        None
    }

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
                let next_idx = next_unconsumed_edge(current, &adjacency, &mut cursor, &consumed);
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
}
