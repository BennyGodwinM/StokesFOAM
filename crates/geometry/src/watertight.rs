//! Watertight check: finds open-edge loops (boundary edges — ones belonging to only one
//! triangle) and groups them into loops. TOR-01-aTvQGp0.

use crate::mesh::TriangleMesh;
use std::collections::HashMap;

/// One open-edge loop: the ordered vertex indices walking its boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenEdgeLoop {
    pub vertices: Vec<u32>,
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

        loop {
            let next_idx = next_unconsumed_edge(current, &adjacency, &mut cursor, &consumed);
            match next_idx {
                Some(idx) => {
                    consumed[idx] = true;
                    let (a, b) = boundary_edges[idx];
                    let next_vertex = if a == current { b } else { a };
                    if next_vertex == start_a {
                        break; // loop closed
                    }
                    ordered.push(next_vertex);
                    current = next_vertex;
                }
                None => break, // open chain (shouldn't happen for a simple hole) — stop here
            }
        }

        loops.push(OpenEdgeLoop { vertices: ordered });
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
}
