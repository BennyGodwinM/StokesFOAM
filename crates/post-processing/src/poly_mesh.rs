//! Reads `constant/polyMesh/{points,faces,owner,neighbour}` — OpenFOAM's own on-disk mesh
//! format, written in the project's `format ascii;` convention. Documented as a fixed,
//! recognized shape (FoamFile header, then a count, then a parenthesized list), not validated
//! against a real mesh this session — the same disclaimer `meshing::quality_parser` carries for
//! `checkMesh` output; real-mesh confirmation is the nightly/weekly validation gate's job.

use crate::foam_files;
use crate::PostProcessingError;
use std::path::Path;

/// Strips `//` line comments (OpenFOAM's only comment form in these files).
pub(crate) fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|l| l.find("//").map(|i| &l[..i]).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Finds the first `<count>\n(\n...\n)` block — the FoamFile header's dictionary uses `{`/`}`,
/// never a bare `(` line, so the first digit-only line immediately followed by a bare `(` line
/// is always the list's own count, skipping the header.
pub(crate) fn find_count_and_list_body(text: &str) -> Option<(usize, String)> {
    let cleaned = strip_comments(text);
    let lines: Vec<&str> = cleaned.lines().map(|l| l.trim()).collect();
    for i in 0..lines.len() {
        let Ok(count) = lines[i].parse::<usize>() else {
            continue;
        };
        if i + 1 >= lines.len() || lines[i + 1] != "(" {
            continue;
        }
        let mut body = Vec::new();
        let mut j = i + 2;
        while j < lines.len() && lines[j] != ")" {
            if !lines[j].is_empty() {
                body.push(lines[j]);
            }
            j += 1;
        }
        if j >= lines.len() {
            return None; // no closing ")" — an incomplete/truncated write.
        }
        return Some((count, body.join("\n")));
    }
    None
}

/// One `points` line `(x y z)` as its three coordinates. Tokens that are not numbers are
/// ignored (as they always were), so exactly three numbers must remain.
pub(crate) fn parse_point_line(line: &str) -> Option<[f64; 3]> {
    let inner = line.trim().trim_start_matches('(').trim_end_matches(')');
    let mut point = [0.0_f64; 3];
    let mut found = 0;
    for token in inner.split_whitespace() {
        if let Ok(value) = token.parse::<f64>() {
            if found < 3 {
                point[found] = value;
            }
            found += 1;
        }
    }
    (found == 3).then_some(point)
}

/// One `faces` line `N(i0 i1 ... iN-1)` as its point indices.
/// Tokens that are not numbers are skipped (as they always were); a number above `u32::MAX` makes
/// the whole line unreadable. The indices are appended to `out`; `false` when the line is not a
/// face (no `(`, or no index at all), in which case `out` is left as it was.
fn parse_face_line_into(line: &str, out: &mut Vec<u32>) -> bool {
    let line = line.trim();
    let Some(paren_idx) = line.find('(') else {
        return false;
    };
    let Some(inner) = line.get(paren_idx + 1..line.len().saturating_sub(1)) else {
        return false;
    };
    let start = out.len();
    for token in inner.split_whitespace() {
        if let Ok(index) = token.parse::<usize>() {
            match u32::try_from(index) {
                Ok(index) => out.push(index),
                Err(_) => {
                    out.truncate(start);
                    return false;
                }
            }
        }
    }
    if out.len() == start {
        return false;
    }
    true
}

/// Faces parsed from one run of `faces` lines: each face's length and every index, flat — no
/// allocation per face (`list_parse::read_list_folded`).
#[derive(Default)]
pub(crate) struct FaceRun {
    lengths: Vec<u32>,
    indices: Vec<u32>,
}

impl crate::list_parse::LineFold for FaceRun {
    fn with_capacity(bytes: usize) -> Self {
        // A hex face line (`4(a b c d)`) of a large mesh is about 30 to 40 bytes.
        Self {
            lengths: Vec::with_capacity(bytes / 32),
            indices: Vec::with_capacity(bytes / 8),
        }
    }

    fn push_line(&mut self, line: &str) -> Result<(), PostProcessingError> {
        let before = self.indices.len();
        if !parse_face_line_into(line, &mut self.indices) {
            return Err(PostProcessingError::Incomplete);
        }
        self.lengths.push((self.indices.len() - before) as u32);
        Ok(())
    }
}

impl FaceRun {
    /// Appends this run's faces, in order, to `rows` (a streamed read joins run by run).
    pub(crate) fn append_to(self, rows: &mut FaceList) {
        let mut end = rows.indices.len();
        rows.offsets.reserve(self.lengths.len());
        for length in self.lengths {
            end += length as usize;
            rows.offsets.push(end);
        }
        rows.indices.extend_from_slice(&self.indices);
    }

    /// Joins the runs, in order, into one face list.
    pub(crate) fn join(runs: Vec<FaceRun>) -> FaceList {
        let faces: usize = runs.iter().map(|r| r.lengths.len()).sum();
        let entries: usize = runs.iter().map(|r| r.indices.len()).sum();
        let mut offsets = Vec::with_capacity(faces + 1);
        let mut indices = Vec::with_capacity(entries);
        offsets.push(0);
        let mut end = 0usize;
        for run in runs {
            for length in run.lengths {
                end += length as usize;
                offsets.push(end);
            }
            indices.extend_from_slice(&run.indices);
        }
        IndexRows { offsets, indices }
    }
}

/// `points`: the list is read in line-aligned chunks on the worker threads (`list_parse`).
pub fn parse_points(text: &str) -> Result<Vec<[f64; 3]>, PostProcessingError> {
    let (count, points) = crate::list_parse::read_list(text, |line| {
        parse_point_line(line).ok_or(PostProcessingError::Incomplete)
    })?;
    if points.len() != count {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(points)
}

/// Each face entry is `N(i0 i1 ... iN-1)` — the point-index list for that face. A point index
/// above `u32::MAX` (more than four billion points) is not read: it is `Incomplete`, as any other
/// unreadable entry.
pub fn parse_faces(text: &str) -> Result<FaceList, PostProcessingError> {
    let (count, runs) = crate::list_parse::read_list_folded::<FaceRun>(text)?;
    let faces = FaceRun::join(runs);
    if faces.len() != count {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(faces)
}

/// `owner` and `neighbour` share the same shape: one cell index per line.
pub fn parse_owner_or_neighbour(text: &str) -> Result<Vec<usize>, PostProcessingError> {
    let (count, values) = crate::list_parse::read_list(text, |line| {
        line.trim()
            .parse::<usize>()
            .map_err(|_| PostProcessingError::Incomplete)
    })?;
    if values.len() != count {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(values)
}

/// A wall-boundary face, carried for the derived wall-shear-stress and y+ fields
/// (TOR-05-qfryvEN). `normal` is a unit outward normal computed from the face's own vertices
/// (Newell's method); `distance` is the owner cell center's distance from the face along that
/// normal. `centre` is the face's vertex-average centre, so a readout can name the wall face
/// nearest a picked point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WallFace {
    pub owner_cell: usize,
    pub normal: [f64; 3],
    pub distance: f64,
    pub centre: [f64; 3],
}

/// Rows of indices stored flat (compressed sparse rows): row `i` is
/// `indices[offsets[i]..offsets[i + 1]]`. One allocation for all the rows instead of one per row
/// — a 10-million-cell mesh has 30 million faces and 10 million neighbour lists — and 4-byte
/// indices (`u32`: up to 4 294 967 295 points or cells, far beyond what fits in memory here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexRows {
    /// `len() + 1` entries, starting at 0, never decreasing, ending at `indices.len()`.
    offsets: Vec<usize>,
    indices: Vec<u32>,
}

/// A mesh's faces, each its point indices in order (`constant/polyMesh/faces`).
pub type FaceList = IndexRows;

impl Default for IndexRows {
    fn default() -> Self {
        Self::new()
    }
}

impl IndexRows {
    /// No rows.
    pub fn new() -> Self {
        Self {
            offsets: vec![0],
            indices: Vec::new(),
        }
    }

    /// Rows from their offsets and indices, `None` unless `offsets` starts at 0, never decreases
    /// and ends at `indices.len()`.
    pub fn from_parts(offsets: Vec<usize>, indices: Vec<u32>) -> Option<Self> {
        let valid = offsets.first() == Some(&0)
            && offsets.last() == Some(&indices.len())
            && offsets.windows(2).all(|w| w[0] <= w[1]);
        valid.then_some(Self { offsets, indices })
    }

    /// Rows copied from any nested list (tests, small inputs). Panics on an index above
    /// `u32::MAX`.
    pub fn from_rows<R, I>(rows: R) -> Self
    where
        R: IntoIterator,
        R::Item: IntoIterator<Item = I>,
        I: TryInto<u32>,
    {
        let mut out = Self::new();
        for row in rows {
            out.push_row(
                row.into_iter()
                    .map(|i| i.try_into().ok().expect("an index above u32::MAX")),
            );
        }
        out
    }

    /// Appends one row.
    pub fn push_row(&mut self, row: impl IntoIterator<Item = u32>) {
        self.indices.extend(row);
        self.offsets.push(self.indices.len());
    }

    /// The number of rows.
    pub fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Row `i`. Panics when `i >= len()`.
    pub fn row(&self, i: usize) -> &[u32] {
        &self.indices[self.offsets[i]..self.offsets[i + 1]]
    }

    /// Row `i`, `None` when `i >= len()`.
    pub fn get(&self, i: usize) -> Option<&[u32]> {
        (i < self.len()).then(|| self.row(i))
    }

    /// Every row, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &[u32]> + DoubleEndedIterator + '_ {
        self.offsets.windows(2).map(|w| &self.indices[w[0]..w[1]])
    }

    /// The `len() + 1` row offsets into `indices()`.
    pub fn offsets(&self) -> &[usize] {
        &self.offsets
    }

    /// Every row's indices, back to back.
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    /// The rows as one `Vec` each (for code that still wants that shape).
    pub fn to_nested(&self) -> Vec<Vec<usize>> {
        self.iter()
            .map(|row| row.iter().map(|&i| i as usize).collect())
            .collect()
    }

    /// Rows `range` as their own list.
    fn slice(&self, range: std::ops::Range<usize>) -> Self {
        let base = self.offsets[range.start];
        let end = self.offsets[range.end];
        Self {
            offsets: self.offsets[range.start..=range.end]
                .iter()
                .map(|o| o - base)
                .collect(),
            indices: self.indices[base..end].to_vec(),
        }
    }
}

/// One boundary face, as `BoundaryFaces` hands it out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundaryFace<'a> {
    /// Indices into `PolyMesh::points`.
    pub vertices: &'a [u32],
    pub owner_cell: usize,
}

/// Every boundary face (every face past the internal ones — `faces[neighbour.len()..]`), kept
/// so Post-Processing's 3D viewport can draw the case's own outer surface coloured by its
/// owner cell's field value (TOR-05-jOrfkkV).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoundaryFaces {
    vertices: IndexRows,
    owner_cells: Vec<usize>,
}

impl BoundaryFaces {
    /// Panics unless there is one owner cell per face.
    pub fn new(vertices: IndexRows, owner_cells: Vec<usize>) -> Self {
        assert_eq!(vertices.len(), owner_cells.len(), "one owner per face");
        Self {
            vertices,
            owner_cells,
        }
    }

    pub fn len(&self) -> usize {
        self.owner_cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.owner_cells.is_empty()
    }

    /// Boundary face `i`. Panics when `i >= len()`.
    pub fn face(&self, i: usize) -> BoundaryFace<'_> {
        BoundaryFace {
            vertices: self.vertices.row(i),
            owner_cell: self.owner_cells[i],
        }
    }

    /// Every boundary face, in face order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = BoundaryFace<'_>> + '_ {
        self.vertices
            .iter()
            .zip(&self.owner_cells)
            .map(|(vertices, &owner_cell)| BoundaryFace {
                vertices,
                owner_cell,
            })
    }

    /// Each face's point indices.
    pub fn vertices(&self) -> &IndexRows {
        &self.vertices
    }

    /// Each face's owner cell.
    pub fn owner_cells(&self) -> &[usize] {
        &self.owner_cells
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolyMesh {
    /// The mesh's vertices, as `constant/polyMesh/points` lists them (all finite — a NaN or
    /// infinite coordinate is rejected at load).
    pub points: Vec<[f64; 3]>,
    /// Every boundary face, in face order.
    pub boundary_faces: BoundaryFaces,
    pub cell_centers: Vec<[f64; 3]>,
    /// Cell-adjacency built from `owner`/`neighbour` across internal faces only — the
    /// connectivity the derived gradient-based fields (vorticity, Q-criterion) walk. See this
    /// epic's Key Decisions for the divided-difference gradient this feeds. Row `c` lists cell
    /// `c`'s neighbours in face order (`neighbours_of`).
    pub cell_neighbours: IndexRows,
    /// Keyed by patch name — empty when the case has no `constant/polyMesh/boundary` file, or
    /// no patch declares `type wall;`.
    pub wall_faces: std::collections::BTreeMap<String, Vec<WallFace>>,
}

impl PolyMesh {
    /// The cells sharing an internal face with `cell`, in face order; `None` past the last cell.
    pub fn neighbours_of(&self, cell: usize) -> Option<&[u32]> {
        self.cell_neighbours.get(cell)
    }
}

/// The number of cells `owner` and `neighbour` name (the largest index plus one).
fn cell_count_of(owner: &[usize], neighbour: &[usize]) -> usize {
    let largest = |list: &[usize]| -> Option<usize> {
        if parallel::worth_parallel(list.len()) {
            use parallel::prelude::*;
            parallel::install(|| list.par_iter().copied().max())
        } else {
            list.iter().copied().max()
        }
    };
    largest(owner)
        .max(largest(neighbour))
        .map(|m| m + 1)
        .unwrap_or(0)
}

/// Every face each cell touches, in face order: row `c` lists the faces `c` owns or neighbours,
/// sorted by face index (a face that names `c` on both sides is listed twice). Built as a
/// counting sort on the worker threads; the row sort makes the result independent of which
/// thread placed which face. `None` when there are more faces than a `u32` counts.
fn cell_faces(owner: &[usize], neighbour: &[usize], cell_count: usize) -> Option<IndexRows> {
    use parallel::prelude::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    let face_count = owner.len();
    u32::try_from(face_count).ok()?;
    let internal = neighbour.len().min(face_count);
    let serial = !parallel::worth_parallel(face_count);

    // Per-cell face counts, then their running sum.
    let counts: Vec<AtomicU32> = (0..cell_count).map(|_| AtomicU32::new(0)).collect();
    let count_face = |f: usize| {
        counts[owner[f]].fetch_add(1, Ordering::Relaxed);
        if f < internal {
            counts[neighbour[f]].fetch_add(1, Ordering::Relaxed);
        }
    };
    if serial {
        (0..face_count).for_each(count_face);
    } else {
        parallel::install(|| (0..face_count).into_par_iter().for_each(count_face));
    }
    let mut offsets = Vec::with_capacity(cell_count + 1);
    offsets.push(0usize);
    let mut total = 0usize;
    for count in &counts {
        total += count.swap(0, Ordering::Relaxed) as usize;
        offsets.push(total);
    }

    // Each face into its cells' rows (any order), then each row sorted.
    let slots: Vec<AtomicU32> = (0..total).map(|_| AtomicU32::new(0)).collect();
    let place = |f: usize| {
        let put = |cell: usize| {
            let at = offsets[cell] + counts[cell].fetch_add(1, Ordering::Relaxed) as usize;
            slots[at].store(f as u32, Ordering::Relaxed);
        };
        put(owner[f]);
        if f < internal {
            put(neighbour[f]);
        }
    };
    if serial {
        (0..face_count).for_each(place);
    } else {
        parallel::install(|| (0..face_count).into_par_iter().for_each(place));
    }
    drop(counts);
    let mut indices: Vec<u32> = slots.into_iter().map(AtomicU32::into_inner).collect();
    for_each_row_block(&offsets, &mut indices, |_, block_offsets, block| {
        for w in block_offsets.windows(2) {
            block[w[0]..w[1]].sort_unstable();
        }
    });
    Some(IndexRows { offsets, indices })
}

/// Rows per block when row-wise work is spread over the worker threads.
const ROW_BLOCK: usize = 4096;

/// Calls `work(first_row, offsets, rows)` for consecutive blocks of rows, on the worker threads
/// for a large input. `offsets` are the block's own row offsets rebased to 0 (`rows.len() + 1`
/// entries), and `rows` its slice of `indices`.
fn for_each_row_block(
    offsets: &[usize],
    indices: &mut [u32],
    work: impl Fn(usize, &[usize], &mut [u32]) + Sync,
) {
    use parallel::prelude::*;
    let rows = offsets.len() - 1;
    let mut blocks: Vec<(usize, Vec<usize>, &mut [u32])> = Vec::new();
    let mut rest = indices;
    let mut first = 0;
    while first < rows {
        let last = (first + ROW_BLOCK).min(rows);
        let base = offsets[first];
        let (block, tail) = rest.split_at_mut(offsets[last] - base);
        rest = tail;
        let local = offsets[first..=last].iter().map(|o| o - base).collect();
        blocks.push((first, local, block));
        first = last;
    }
    if parallel::worth_parallel_over(rows, 4 * ROW_BLOCK) {
        parallel::install(|| {
            blocks
                .into_par_iter()
                .for_each(|(first, local, block)| work(first, &local, block))
        });
    } else {
        for (first, local, block) in blocks {
            work(first, &local, block);
        }
    }
}

/// The plain average of a face's points (see `compute_cell_centers`).
fn vertex_average(points: &[[f64; 3]], face: &[u32]) -> [f64; 3] {
    let mut sum = [0.0_f64; 3];
    for &idx in face {
        let p = points[idx as usize];
        sum[0] += p[0];
        sum[1] += p[1];
        sum[2] += p[2];
    }
    let n = face.len() as f64;
    [sum[0] / n, sum[1] / n, sum[2] / n]
}

/// A cell's center is approximated as the average of the centers of every face that touches it
/// — `owner` names every face's owning cell; `neighbour` (shorter — only internal faces have
/// one) names the second cell an internal face also touches. A documented simplification of the
/// true volume-weighted centroid.
///
/// Each cell adds up its faces' centres in face order, whichever worker thread computes it, so
/// the result is bit-for-bit the same for every thread count (and the same as one pass over the
/// faces adding each centre to its cells).
pub fn compute_cell_centers(
    points: &[[f64; 3]],
    faces: &FaceList,
    owner: &[usize],
    neighbour: &[usize],
) -> Vec<[f64; 3]> {
    let cell_count = cell_count_of(owner, neighbour);
    match cell_faces(owner, neighbour, cell_count) {
        Some(rows) => centers_from_cell_faces(points, faces, &rows),
        None => compute_cell_centers_serial(points, faces, owner, neighbour, cell_count),
    }
}

fn centers_from_cell_faces(
    points: &[[f64; 3]],
    faces: &FaceList,
    cell_faces: &IndexRows,
) -> Vec<[f64; 3]> {
    let centre = |row: &[u32]| -> [f64; 3] {
        let mut sum = [0.0_f64; 3];
        for &f in row {
            let c = vertex_average(points, faces.row(f as usize));
            sum[0] += c[0];
            sum[1] += c[1];
            sum[2] += c[2];
        }
        let n = row.len().max(1) as f64;
        [sum[0] / n, sum[1] / n, sum[2] / n]
    };
    if parallel::worth_parallel(cell_faces.len()) {
        use parallel::prelude::*;
        let chunk = parallel::balanced_chunk_len(cell_faces.len(), ROW_BLOCK);
        parallel::install(|| {
            (0..cell_faces.len())
                .into_par_iter()
                .with_min_len(chunk)
                .map(|c| centre(cell_faces.row(c)))
                .collect()
        })
    } else {
        cell_faces.iter().map(centre).collect()
    }
}

/// `compute_cell_centers` as one pass over the faces (more faces than a `u32` counts).
fn compute_cell_centers_serial(
    points: &[[f64; 3]],
    faces: &FaceList,
    owner: &[usize],
    neighbour: &[usize],
    cell_count: usize,
) -> Vec<[f64; 3]> {
    let mut sums = vec![[0.0_f64; 3]; cell_count];
    let mut counts = vec![0usize; cell_count];
    let mut add = |cell: usize, center: [f64; 3]| {
        sums[cell][0] += center[0];
        sums[cell][1] += center[1];
        sums[cell][2] += center[2];
        counts[cell] += 1;
    };
    for (face_idx, face) in faces.iter().enumerate() {
        let center = vertex_average(points, face);
        add(owner[face_idx], center);
        if face_idx < neighbour.len() {
            add(neighbour[face_idx], center);
        }
    }
    (0..cell_count)
        .map(|i| {
            let n = counts[i].max(1) as f64;
            [sums[i][0] / n, sums[i][1] / n, sums[i][2] / n]
        })
        .collect()
}

/// `owner`/`neighbour` restricted to internal faces (the first `neighbour.len()` faces) give
/// each cell its touching-cell adjacency — the connectivity the divided-difference gradient
/// (this epic's Key Decisions) walks. Row `c` lists `c`'s neighbours in face order, the same for
/// every thread count. Cell indices must fit a `u32` (`load_poly_mesh` checks).
pub fn compute_cell_neighbours(owner: &[usize], neighbour: &[usize]) -> IndexRows {
    let cell_count = cell_count_of(owner, neighbour);
    // Only internal faces link cells: build the rows from those alone.
    let internal = neighbour.len().min(owner.len());
    let owner = &owner[..internal];
    let Some(mut rows) = cell_faces(owner, neighbour, cell_count) else {
        let mut adjacency = vec![Vec::new(); cell_count];
        for (face_idx, &n) in neighbour.iter().enumerate() {
            let o = owner[face_idx];
            adjacency[o].push(n as u32);
            adjacency[n].push(o as u32);
        }
        return IndexRows::from_rows(adjacency);
    };
    // Each face in a cell's row becomes the cell on its other side. A face listed twice (both
    // sides the same cell) gives that cell twice, as one pass over the faces would.
    let offsets = std::mem::take(&mut rows.offsets);
    for_each_row_block(&offsets, &mut rows.indices, |first, local, block| {
        for (k, w) in local.windows(2).enumerate() {
            let cell = first + k;
            for slot in &mut block[w[0]..w[1]] {
                let f = *slot as usize;
                *slot = if owner[f] == cell {
                    neighbour[f] as u32
                } else {
                    owner[f] as u32
                };
            }
        }
    });
    rows.offsets = offsets;
    rows
}

/// An out-of-range vertex index is a malformed `faces`/`points` pair — `Incomplete`, never a
/// silently partial average (the same error load_poly_mesh's own `validate_mesh_consistency`
/// already rejects this against before either of these is called; this is strictly belt and
/// braces, since a caller may one day reach it without going through that validation first).
pub(crate) fn face_center(
    points: &[[f64; 3]],
    face: &[u32],
) -> Result<[f64; 3], PostProcessingError> {
    if face.is_empty() {
        return Err(PostProcessingError::Incomplete);
    }
    let mut sum = [0.0_f64; 3];
    for &idx in face {
        let p = points
            .get(idx as usize)
            .ok_or(PostProcessingError::Incomplete)?;
        sum[0] += p[0];
        sum[1] += p[1];
        sum[2] += p[2];
    }
    let n = face.len() as f64;
    Ok([sum[0] / n, sum[1] / n, sum[2] / n])
}

/// Newell's method — a robust unit normal for a planar polygon face, used only for its
/// direction (orientation is not otherwise significant to the wall-shear magnitude this feeds).
/// An out-of-range vertex index is `Incomplete`, for the same reason as `face_center`.
pub(crate) fn face_normal(
    points: &[[f64; 3]],
    face: &[u32],
) -> Result<[f64; 3], PostProcessingError> {
    if face.is_empty() {
        return Err(PostProcessingError::Incomplete);
    }
    let mut n = [0.0_f64; 3];
    let m = face.len();
    for i in 0..m {
        let p0 = points
            .get(face[i] as usize)
            .ok_or(PostProcessingError::Incomplete)?;
        let p1 = points
            .get(face[(i + 1) % m] as usize)
            .ok_or(PostProcessingError::Incomplete)?;
        n[0] += (p0[1] - p1[1]) * (p0[2] + p1[2]);
        n[1] += (p0[2] - p1[2]) * (p0[0] + p1[0]);
        n[2] += (p0[0] - p1[0]) * (p0[1] + p1[1]);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    Ok(if len > 0.0 {
        [n[0] / len, n[1] / len, n[2] / len]
    } else {
        [0.0, 0.0, 0.0]
    })
}

/// One `constant/polyMesh/boundary` patch entry — `name { type …; nFaces …; startFace …; }`.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundaryPatchDef {
    pub name: String,
    pub patch_type: String,
    pub n_faces: usize,
    pub start_face: usize,
}

/// Parses `constant/polyMesh/boundary`: a count, then that many
/// `name { type …; nFaces …; startFace …; }` blocks.
pub fn parse_boundary(text: &str) -> Result<Vec<BoundaryPatchDef>, PostProcessingError> {
    let (count, body) = find_count_and_list_body(text).ok_or(PostProcessingError::Incomplete)?;
    let mut patches = Vec::new();
    let mut lines = body.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            continue;
        }
        let name = line.to_string();
        let mut patch_type = None;
        let mut n_faces = None;
        let mut start_face = None;
        while let Some(&inner) = lines.peek() {
            if inner == "{" {
                lines.next();
                continue;
            }
            if inner == "}" {
                lines.next();
                break;
            }
            let entry = lines.next().unwrap().trim_end_matches(';');
            if let Some(v) = entry.strip_prefix("type") {
                patch_type = Some(v.trim().to_string());
            } else if let Some(v) = entry.strip_prefix("nFaces") {
                n_faces = v.trim().parse().ok();
            } else if let Some(v) = entry.strip_prefix("startFace") {
                start_face = v.trim().parse().ok();
            }
        }
        patches.push(BoundaryPatchDef {
            name,
            patch_type: patch_type.ok_or(PostProcessingError::Incomplete)?,
            n_faces: n_faces.ok_or(PostProcessingError::Incomplete)?,
            start_face: start_face.ok_or(PostProcessingError::Incomplete)?,
        });
    }
    if patches.len() != count {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(patches)
}

/// Every `type wall;` patch's faces, as `WallFace`s keyed by patch name. A malformed
/// `startFace`/`nFaces` range (overflowing, or indexing past `faces`/`owner`) or a malformed
/// face/vertex within that range is `Incomplete`, never silently skipped — the same case
/// `load_poly_mesh`'s own `validate_mesh_consistency`/`validate_boundary_consistency` already
/// reject before this runs; this is strictly belt and braces for a caller that reaches it
/// without going through that validation first.
pub fn build_wall_faces(
    points: &[[f64; 3]],
    faces: &FaceList,
    owner: &[usize],
    cell_centers: &[[f64; 3]],
    boundary: &[BoundaryPatchDef],
) -> Result<std::collections::BTreeMap<String, Vec<WallFace>>, PostProcessingError> {
    let mut wall_faces: std::collections::BTreeMap<String, Vec<WallFace>> =
        std::collections::BTreeMap::new();
    for patch in boundary {
        if patch.patch_type != "wall" {
            continue;
        }
        let mut entries = Vec::new();
        let face_range_end = patch
            .start_face
            .checked_add(patch.n_faces)
            .ok_or(PostProcessingError::Incomplete)?;
        let face_range = patch.start_face..face_range_end;
        for (face_idx, &owner_cell) in owner
            .iter()
            .enumerate()
            .take(face_range.end)
            .skip(face_range.start)
        {
            let face = faces.get(face_idx).ok_or(PostProcessingError::Incomplete)?;
            let cc = cell_centers
                .get(owner_cell)
                .ok_or(PostProcessingError::Incomplete)?;
            let normal = face_normal(points, face)?;
            let fc = face_center(points, face)?;
            let d = [cc[0] - fc[0], cc[1] - fc[1], cc[2] - fc[2]];
            let distance = (d[0] * normal[0] + d[1] * normal[1] + d[2] * normal[2]).abs();
            entries.push(WallFace {
                owner_cell,
                normal,
                distance,
                centre: fc,
            });
        }
        wall_faces.insert(patch.name.clone(), entries);
    }
    Ok(wall_faces)
}

/// A malformed or still-being-written mesh (an out-of-range vertex/owner index, a count
/// mismatch, or a boundary face range past the end of `faces`) is `Incomplete`, the same error
/// TOR-05-NdYX1ws already covers for a partial time-directory write — never silently dropped or
/// clamped. `load_poly_mesh` calls this before building anything downstream from the raw
/// indices, so the screen's Error state (with Retry) is what the user sees, not a quietly wrong
/// or partial derived field.
fn validate_mesh_consistency(
    points: &[[f64; 3]],
    faces: &FaceList,
    owner: &[usize],
    neighbour: &[usize],
) -> Result<(), PostProcessingError> {
    use parallel::prelude::*;
    if owner.len() != faces.len() {
        return Err(PostProcessingError::Incomplete); // every face needs exactly one owner.
    }
    if neighbour.len() > owner.len() {
        return Err(PostProcessingError::Incomplete); // internal faces can't outnumber all faces.
    }
    // A NaN/infinite coordinate (`"nan"` parses as an `f64`) would poison every cell centre,
    // nearest-cell lookup, and camera fit downstream — rejected here instead.
    let not_finite = |p: &[f64; 3]| p.iter().any(|c| !c.is_finite());
    let bad_points = if parallel::worth_parallel(points.len()) {
        parallel::install(|| points.par_iter().any(not_finite))
    } else {
        points.iter().any(not_finite)
    };
    if bad_points {
        return Err(PostProcessingError::Incomplete);
    }
    // Every face's point indices are one flat list.
    let point_count = points.len();
    let out_of_range = |&idx: &u32| idx as usize >= point_count;
    let bad_index = if parallel::worth_parallel(faces.indices().len()) {
        parallel::install(|| faces.indices().par_iter().any(out_of_range))
    } else {
        faces.indices().iter().any(out_of_range)
    };
    if bad_index {
        return Err(PostProcessingError::Incomplete);
    }
    // Every cell owns at least one face, so a valid cell index is always below the face count.
    // Bounding it here keeps `compute_cell_centers`/`compute_cell_neighbours` from sizing their
    // per-cell buffers (or overflowing `max + 1`) from a hostile or corrupt `owner`/`neighbour`.
    // The adjacency stores cell indices as `u32`; a mesh with more faces than that also has
    // more cells than anything here could hold in memory.
    let cell_limit = faces.len().min(u32::MAX as usize);
    let too_big = |&cell: &usize| cell >= cell_limit;
    let bad_cell = if parallel::worth_parallel(owner.len()) {
        parallel::install(|| owner.par_iter().chain(neighbour.par_iter()).any(too_big))
    } else {
        owner.iter().chain(neighbour.iter()).any(too_big)
    };
    if bad_cell {
        return Err(PostProcessingError::Incomplete);
    }
    Ok(())
}

fn validate_boundary_consistency(
    boundary: &[BoundaryPatchDef],
    face_count: usize,
) -> Result<(), PostProcessingError> {
    for patch in boundary {
        let Some(end) = patch.start_face.checked_add(patch.n_faces) else {
            return Err(PostProcessingError::Incomplete);
        };
        if end > face_count {
            return Err(PostProcessingError::Incomplete);
        }
    }
    Ok(())
}

pub fn load_poly_mesh(case_dir: &Path) -> Result<PolyMesh, PostProcessingError> {
    let dir = case_dir.join("constant").join("polyMesh");
    // Issue #153: the format-aware readers (ascii and binary), shared with the meshing crate.
    let points = foam_files::read_points(&dir.join("points"))?;
    let faces = foam_files::read_face_list(&dir.join("faces"))?;
    let owner = foam_files::read_labels(&dir.join("owner"))?;
    let neighbour = foam_files::read_labels(&dir.join("neighbour"))?;
    validate_mesh_consistency(&points, &faces, &owner, &neighbour).map_err(|_| {
        foam_files::FileProblem::new(
            foam_files::FileErrorKind::Damaged,
            "the points, faces, owner and neighbour files do not agree (a face names a point that does not exist, or an owner list does not match the faces)",
        )
        .for_file(&dir)
    })?;

    let cell_centers = compute_cell_centers(&points, &faces, &owner, &neighbour);
    let cell_neighbours = compute_cell_neighbours(&owner, &neighbour);

    let boundary_path = dir.join("boundary");
    let wall_faces = if boundary_path.exists() {
        let damaged = |_| {
            foam_files::FileProblem::new(
                foam_files::FileErrorKind::Damaged,
                "a patch entry is missing, or names faces the mesh does not have",
            )
            .for_file(&boundary_path)
        };
        let boundary =
            parse_boundary(&foam_files::read_checked_text(&boundary_path)?).map_err(damaged)?;
        validate_boundary_consistency(&boundary, faces.len()).map_err(damaged)?;
        build_wall_faces(&points, &faces, &owner, &cell_centers, &boundary).map_err(damaged)?
    } else {
        std::collections::BTreeMap::new()
    };

    let internal = neighbour.len();
    let boundary_faces = BoundaryFaces::new(
        faces.slice(internal..faces.len()),
        owner[internal..].to_vec(),
    );

    Ok(PolyMesh {
        points,
        boundary_faces,
        cell_centers,
        cell_neighbours,
        wall_faces,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS_FIXTURE: &str = "\
FoamFile
{
    version     2.0;
    format      ascii;
    class       vectorField;
    object      points;
}

4
(
(0 0 0)
(1 0 0)
(1 1 0)
(0 1 0)
)
";

    #[test]
    fn test_parse_points_reads_a_small_fixture() {
        let points = parse_points(POINTS_FIXTURE).unwrap();
        assert_eq!(points.len(), 4);
        assert_eq!(points[0], [0.0, 0.0, 0.0]);
        assert_eq!(points[2], [1.0, 1.0, 0.0]);
    }

    const FACES_FIXTURE: &str = "\
FoamFile
{
    format ascii;
    class faceList;
    object faces;
}

2
(
4(0 1 2 3)
3(0 1 2)
)
";

    #[test]
    fn test_parse_faces_reads_mixed_face_sizes() {
        let faces = parse_faces(FACES_FIXTURE).unwrap();
        assert_eq!(faces.len(), 2);
        assert_eq!(faces.row(0), [0, 1, 2, 3]);
        assert_eq!(faces.row(1), [0, 1, 2]);
    }

    /// A toy 2-cell fixture: cell 0 touches faces at z=1 (shared, internal) and z=0; cell 1
    /// touches the shared face and z=2. Each face is a unit square, so its center is easy to
    /// verify by hand, and so is the resulting per-cell average.
    #[test]
    fn test_cell_centers_average_every_touching_face_for_a_two_cell_fixture() {
        let points = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 2.0],
            [1.0, 0.0, 2.0],
            [1.0, 1.0, 2.0],
            [0.0, 1.0, 2.0],
        ];
        // Face 0 (internal, z=1), face 1 (boundary, z=0), face 2 (boundary, z=2).
        let faces = FaceList::from_rows([[4, 5, 6, 7], [0, 1, 2, 3], [8, 9, 10, 11]]);
        let owner = vec![0, 0, 1];
        let neighbour = vec![1]; // only face 0 is internal.

        let centers = compute_cell_centers(&points, &faces, &owner, &neighbour);
        assert_eq!(centers.len(), 2);
        assert_eq!(centers[0], [0.5, 0.5, 0.5]);
        assert_eq!(centers[1], [0.5, 0.5, 1.5]);
    }

    #[test]
    fn test_find_count_and_list_body_returns_none_on_truncated_file() {
        let truncated = "4\n(\n(0 0 0)\n(1 0 0)\n"; // never closes with ")"
        assert!(find_count_and_list_body(truncated).is_none());
    }

    #[test]
    fn test_compute_cell_neighbours_only_links_cells_across_internal_faces() {
        // Same 2-cell fixture as the cell-center test above: face 0 is internal, faces 1/2 are
        // boundary — only face 0 should produce an adjacency link.
        let owner = vec![0, 0, 1];
        let neighbour = vec![1]; // only face 0 is internal.
        let adjacency = compute_cell_neighbours(&owner, &neighbour);
        assert_eq!(adjacency.len(), 2);
        assert_eq!(adjacency.row(0), [1]);
        assert_eq!(adjacency.row(1), [0]);
    }

    const BOUNDARY_FIXTURE: &str = "\
FoamFile
{
    format ascii;
    class polyBoundaryMesh;
    object boundary;
}

2
(
    inlet
    {
        type patch;
        nFaces 1;
        startFace 0;
    }
    walls
    {
        type wall;
        nFaces 2;
        startFace 1;
    }
)
";

    #[test]
    fn test_parse_boundary_reads_patch_type_nfaces_and_startface() {
        let patches = parse_boundary(BOUNDARY_FIXTURE).unwrap();
        assert_eq!(patches.len(), 2);
        assert_eq!(patches[0].name, "inlet");
        assert_eq!(patches[0].patch_type, "patch");
        assert_eq!(patches[0].n_faces, 1);
        assert_eq!(patches[0].start_face, 0);
        assert_eq!(patches[1].name, "walls");
        assert_eq!(patches[1].patch_type, "wall");
        assert_eq!(patches[1].n_faces, 2);
        assert_eq!(patches[1].start_face, 1);
    }

    #[test]
    fn test_build_wall_faces_only_keeps_type_wall_patches() {
        // A unit cube: owner cell 0 touches a bottom face (z=0) that is the sole "walls" patch
        // face. The owner cell center (0.5,0.5,0.5) is distance 0.5 from that face along z.
        let points = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let faces = FaceList::from_rows([[0, 1, 2, 3]]);
        let owner = vec![0usize];
        let cell_centers = vec![[0.5, 0.5, 0.5]];
        let boundary = vec![
            BoundaryPatchDef {
                name: "inlet".to_string(),
                patch_type: "patch".to_string(),
                n_faces: 0,
                start_face: 0,
            },
            BoundaryPatchDef {
                name: "walls".to_string(),
                patch_type: "wall".to_string(),
                n_faces: 1,
                start_face: 0,
            },
        ];
        let wall_faces =
            build_wall_faces(&points, &faces, &owner, &cell_centers, &boundary).unwrap();
        assert!(!wall_faces.contains_key("inlet"));
        let walls = wall_faces.get("walls").unwrap();
        assert_eq!(walls.len(), 1);
        assert_eq!(walls[0].owner_cell, 0);
        assert!((walls[0].distance - 0.5).abs() < 1e-9);
        assert!((walls[0].normal[2].abs() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_face_center_rejects_an_out_of_range_vertex_index() {
        let points = vec![[0.0, 0.0, 0.0]];
        assert_eq!(
            face_center(&points, &[0, 5]),
            Err(PostProcessingError::Incomplete)
        );
    }

    #[test]
    fn test_face_normal_rejects_an_out_of_range_vertex_index() {
        let points = vec![[0.0, 0.0, 0.0]];
        assert_eq!(
            face_normal(&points, &[0, 5]),
            Err(PostProcessingError::Incomplete)
        );
    }

    /// `build_wall_faces` itself (not just `load_poly_mesh`'s validation ahead of it) rejects a
    /// wall patch whose face range runs past the end of `faces` — belt and braces for a caller
    /// that reaches it without going through `validate_boundary_consistency` first.
    #[test]
    fn test_build_wall_faces_rejects_a_face_index_past_the_end_of_faces() {
        let points = vec![[0.0, 0.0, 0.0]];
        let faces = FaceList::new(); // no faces at all.
        let owner = vec![0usize]; // but `owner` claims one exists.
        let cell_centers = vec![[0.0, 0.0, 0.0]];
        let boundary = vec![BoundaryPatchDef {
            name: "walls".to_string(),
            patch_type: "wall".to_string(),
            n_faces: 1,
            start_face: 0,
        }];
        assert_eq!(
            build_wall_faces(&points, &faces, &owner, &cell_centers, &boundary),
            Err(PostProcessingError::Incomplete)
        );
    }

    // --- Malformed-mesh validation (reviewer follow-up): an out-of-range index is the mesh
    // being malformed or still being written — TOR-05-NdYX1ws's `Incomplete`, surfaced to the
    // user as the screen's Error state with Retry, never silently dropped or clamped. ---

    fn unique_mesh_dir(label: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "stokesfoam-poly-mesh-validation-test-{label}-{}-{n}",
            std::process::id()
        ))
    }

    #[test]
    fn test_validate_mesh_consistency_rejects_an_owner_count_that_does_not_match_faces() {
        let points = vec![[0.0, 0.0, 0.0]];
        let faces = FaceList::from_rows([[0, 0, 0, 0]]);
        let owner: Vec<usize> = vec![]; // one face, but no owner for it.
        let neighbour: Vec<usize> = vec![];
        assert_eq!(
            validate_mesh_consistency(&points, &faces, &owner, &neighbour),
            Err(PostProcessingError::Incomplete)
        );
    }

    #[test]
    fn test_validate_mesh_consistency_rejects_an_out_of_range_vertex_index() {
        let points = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        // Index 5 does not exist in `points` — a malformed or truncated `faces` file.
        let faces = FaceList::from_rows([[0, 1, 5, 0]]);
        let owner = vec![0usize];
        let neighbour: Vec<usize> = vec![];
        assert_eq!(
            validate_mesh_consistency(&points, &faces, &owner, &neighbour),
            Err(PostProcessingError::Incomplete)
        );
    }

    #[test]
    fn test_validate_mesh_consistency_rejects_a_cell_index_at_or_above_the_face_count() {
        let points = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let faces = FaceList::from_rows([[0, 1, 1, 0]]);
        // A hostile `owner` value would otherwise overflow `max + 1` or size a huge buffer.
        for bad_cell in [1usize, usize::MAX] {
            assert_eq!(
                validate_mesh_consistency(&points, &faces, &[bad_cell], &[]),
                Err(PostProcessingError::Incomplete)
            );
        }
    }

    #[test]
    fn test_validate_mesh_consistency_accepts_the_two_cell_fixture() {
        let points = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 2.0],
            [1.0, 0.0, 2.0],
            [1.0, 1.0, 2.0],
            [0.0, 1.0, 2.0],
        ];
        let faces = FaceList::from_rows([[4, 5, 6, 7], [0, 1, 2, 3], [8, 9, 10, 11]]);
        let owner = vec![0, 0, 1];
        let neighbour = vec![1];
        assert_eq!(
            validate_mesh_consistency(&points, &faces, &owner, &neighbour),
            Ok(())
        );
    }

    #[test]
    fn test_validate_boundary_consistency_rejects_a_range_past_the_end_of_faces() {
        let boundary = vec![BoundaryPatchDef {
            name: "walls".to_string(),
            patch_type: "wall".to_string(),
            n_faces: 5,
            start_face: 2,
        }];
        // Only 4 faces exist in total — this patch's range (2..7) runs past the end.
        assert_eq!(
            validate_boundary_consistency(&boundary, 4),
            Err(PostProcessingError::Incomplete)
        );
    }

    #[test]
    fn test_validate_boundary_consistency_rejects_start_face_plus_n_faces_overflow() {
        let boundary = vec![BoundaryPatchDef {
            name: "walls".to_string(),
            patch_type: "wall".to_string(),
            n_faces: usize::MAX,
            start_face: 1,
        }];
        assert_eq!(
            validate_boundary_consistency(&boundary, 4),
            Err(PostProcessingError::Incomplete)
        );
    }

    /// End to end: `load_poly_mesh` on a case whose `owner` file is truncated relative to
    /// `faces` reports `Incomplete`, so the Post-Processing screen shows its Error state with
    /// Retry (TOR-05-NdYX1ws) instead of building wrong or partial derived fields from it.
    #[test]
    fn test_load_poly_mesh_reports_incomplete_for_a_malformed_owner_file() {
        let case_dir = unique_mesh_dir("malformed-owner");
        let dir = case_dir.join("constant").join("polyMesh");
        std::fs::create_dir_all(&dir).unwrap();
        // Every real OpenFOAM mesh file starts with a `FoamFile` header.
        let header = "FoamFile\n{\n    format ascii;\n    class dictionary;\n    object x;\n}\n";
        std::fs::write(
            dir.join("points"),
            format!("{header}4\n(\n(0 0 0)\n(1 0 0)\n(1 1 0)\n(0 1 0)\n)\n"),
        )
        .unwrap();
        // 2 faces, but `owner` (parses cleanly — its own count matches its own body) has only
        // 1 entry — a case still being written, not a truncated-list parse failure.
        std::fs::write(
            dir.join("faces"),
            format!("{header}2\n(\n4(0 1 2 3)\n4(0 1 2 3)\n)\n"),
        )
        .unwrap();
        std::fs::write(dir.join("owner"), format!("{header}1\n(\n0\n)\n")).unwrap();
        std::fs::write(dir.join("neighbour"), format!("{header}0\n(\n)\n")).unwrap();

        let result = load_poly_mesh(&case_dir);
        match result {
            Err(PostProcessingError::File(e)) => {
                assert_eq!(e.kind, foam_files::FileErrorKind::Damaged);
                assert_eq!(e.file, "constant/polyMesh");
            }
            other => panic!("a named mesh error, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&case_dir);
    }

    /// An `n`x`n`x`n` block of unit hex cells in OpenFOAM order: internal faces sorted by
    /// owner then neighbour, then every boundary face in one `walls` patch.
    struct BlockMesh {
        points: Vec<[f64; 3]>,
        faces: Vec<Vec<usize>>,
        owner: Vec<usize>,
        neighbour: Vec<usize>,
        internal: usize,
    }

    fn block_mesh(n: usize) -> BlockMesh {
        let np = n + 1;
        let p = |i: usize, j: usize, k: usize| i + np * (j + np * k);
        let c = |i: usize, j: usize, k: usize| i + n * (j + n * k);
        let mut points = Vec::new();
        for k in 0..np {
            for j in 0..np {
                for i in 0..np {
                    // A slight shear so face centres are not all on a lattice.
                    points.push([i as f64 + 0.01 * j as f64, j as f64, k as f64 * 1.5]);
                }
            }
        }
        let x_face = |i, j, k| {
            vec![
                p(i, j, k),
                p(i, j + 1, k),
                p(i, j + 1, k + 1),
                p(i, j, k + 1),
            ]
        };
        let y_face = |i, j, k| {
            vec![
                p(i, j, k),
                p(i, j, k + 1),
                p(i + 1, j, k + 1),
                p(i + 1, j, k),
            ]
        };
        let z_face = |i, j, k| {
            vec![
                p(i, j, k),
                p(i + 1, j, k),
                p(i + 1, j + 1, k),
                p(i, j + 1, k),
            ]
        };
        let (mut faces, mut owner, mut neighbour) = (Vec::new(), Vec::new(), Vec::new());
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    if i + 1 < n {
                        faces.push(x_face(i + 1, j, k));
                        owner.push(c(i, j, k));
                        neighbour.push(c(i + 1, j, k));
                    }
                    if j + 1 < n {
                        faces.push(y_face(i, j + 1, k));
                        owner.push(c(i, j, k));
                        neighbour.push(c(i, j + 1, k));
                    }
                    if k + 1 < n {
                        faces.push(z_face(i, j, k + 1));
                        owner.push(c(i, j, k));
                        neighbour.push(c(i, j, k + 1));
                    }
                }
            }
        }
        let internal = faces.len();
        for a in 0..n {
            for b in 0..n {
                for (face, cell) in [
                    (x_face(0, a, b), c(0, a, b)),
                    (x_face(n, a, b), c(n - 1, a, b)),
                    (y_face(a, 0, b), c(a, 0, b)),
                    (y_face(a, n, b), c(a, n - 1, b)),
                    (z_face(a, b, 0), c(a, b, 0)),
                    (z_face(a, b, n), c(a, b, n - 1)),
                ] {
                    faces.push(face);
                    owner.push(cell);
                }
            }
        }
        BlockMesh {
            points,
            faces,
            owner,
            neighbour,
            internal,
        }
    }

    /// The nested, single-pass implementations this module had before the flat layout: the
    /// reference the parallel versions must match exactly.
    fn reference_centres_and_neighbours(m: &BlockMesh) -> (Vec<[f64; 3]>, Vec<Vec<usize>>) {
        let cells = m.owner.iter().chain(&m.neighbour).max().unwrap() + 1;
        let mut sums = vec![[0.0_f64; 3]; cells];
        let mut counts = vec![0usize; cells];
        for (f, face) in m.faces.iter().enumerate() {
            let mut c = [0.0_f64; 3];
            for &v in face {
                for (sum, x) in c.iter_mut().zip(m.points[v]) {
                    *sum += x;
                }
            }
            let c = c.map(|x| x / face.len() as f64);
            let mut cells_of = vec![m.owner[f]];
            if f < m.neighbour.len() {
                cells_of.push(m.neighbour[f]);
            }
            for cell in cells_of {
                for a in 0..3 {
                    sums[cell][a] += c[a];
                }
                counts[cell] += 1;
            }
        }
        let centres = (0..cells)
            .map(|i| sums[i].map(|s| s / counts[i].max(1) as f64))
            .collect();
        let mut adjacency = vec![Vec::new(); cells];
        for (f, &n) in m.neighbour.iter().enumerate() {
            adjacency[m.owner[f]].push(n);
            adjacency[n].push(m.owner[f]);
        }
        (centres, adjacency)
    }

    /// Large enough (27 000 cells, about 87 000 faces) that several worker threads split it.
    #[test]
    fn test_cell_centres_and_neighbours_match_the_serial_reference_for_1_and_4_threads() {
        let m = block_mesh(30);
        let faces = FaceList::from_rows(m.faces.iter().map(|f| f.iter().copied()));
        let (want_centres, want_neighbours) = reference_centres_and_neighbours(&m);
        for threads in [1, 4] {
            let (centres, neighbours) = parallel::install_with_threads(threads, || {
                (
                    compute_cell_centers(&m.points, &faces, &m.owner, &m.neighbour),
                    compute_cell_neighbours(&m.owner, &m.neighbour),
                )
            });
            // Bit-for-bit, not within a tolerance.
            let bits = |v: &[[f64; 3]]| -> Vec<[u64; 3]> {
                v.iter().map(|c| c.map(f64::to_bits)).collect()
            };
            assert_eq!(bits(&centres), bits(&want_centres), "{threads} threads");
            assert_eq!(neighbours.to_nested(), want_neighbours, "{threads} threads");
        }
    }

    #[test]
    fn test_load_poly_mesh_is_identical_for_1_and_4_threads() {
        let m = block_mesh(26);
        let case_dir = unique_mesh_dir("threads");
        let dir = case_dir.join("constant").join("polyMesh");
        std::fs::create_dir_all(&dir).unwrap();
        let header = |class: &str, object: &str| {
            format!(
                "FoamFile\n{{\n    format ascii;\n    class {class};\n    object {object};\n}}\n"
            )
        };
        let mut text = header("vectorField", "points");
        text += &format!("{}\n(\n", m.points.len());
        for p in &m.points {
            text += &format!("({} {} {})\n", p[0], p[1], p[2]);
        }
        text += ")\n";
        std::fs::write(dir.join("points"), text).unwrap();
        let mut text = header("faceList", "faces");
        text += &format!("{}\n(\n", m.faces.len());
        for f in &m.faces {
            text += &format!("4({} {} {} {})\n", f[0], f[1], f[2], f[3]);
        }
        text += ")\n";
        std::fs::write(dir.join("faces"), text).unwrap();
        for (name, list) in [("owner", &m.owner), ("neighbour", &m.neighbour)] {
            let mut text = header("labelList", name);
            text += &format!("{}\n(\n", list.len());
            for v in list {
                text += &format!("{v}\n");
            }
            text += ")\n";
            std::fs::write(dir.join(name), text).unwrap();
        }
        let mut text = header("polyBoundaryMesh", "boundary");
        text += &format!(
            "1\n(\nwalls\n{{\n    type wall;\n    nFaces {};\n    startFace {};\n}}\n)\n",
            m.faces.len() - m.internal,
            m.internal
        );
        std::fs::write(dir.join("boundary"), text).unwrap();

        let one = parallel::install_with_threads(1, || load_poly_mesh(&case_dir)).unwrap();
        let four = parallel::install_with_threads(4, || load_poly_mesh(&case_dir)).unwrap();
        let _ = std::fs::remove_dir_all(&case_dir);
        assert_eq!(one.boundary_faces.len(), m.faces.len() - m.internal);
        assert_eq!(one.wall_faces["walls"].len(), m.faces.len() - m.internal);
        assert_eq!(
            one.boundary_faces.face(0).vertices,
            &[0u32, 27, 27 * 27 + 27, 27 * 27][..]
        );
        // PartialEq on f64 fields would accept -0.0 == 0.0; Debug output compares the bits
        // that matter here (every value printed exactly).
        assert_eq!(format!("{one:?}"), format!("{four:?}"));
    }
}
