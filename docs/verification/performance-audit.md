# Performance and threading audit

Branch `perf/multithread-audit`, cut from `feature/epic-czhzI0d-rollback-and-suppression`.

Scope: everything outside the files other work is touching (`gui.rs`, `screens/history_trust.rs`,
`project_state.rs`, `case_snapshots.rs`, `history_actions.rs`, change history, project store).
Findings in those files are listed under "Not fixed here" with the exact place and the fix.

## Budgets the audit measured against

| Id | Budget |
|----|--------|
| BAS-08, ARC-05 | UI frame under 50 ms during import, meshing and solving; input delay under 100 ms |
| BAS-07 | cancel in under 3 s |
| GEO-01 | binary STL, 1 M triangles, loads in under 3 s |
| GEO-16 | 10 M triangle STL loads in under 20 s, under 3 GB, 30 FPS |
| REL-04 | UI frame under 50 ms while a 500 MB project autosaves |
| MON-10 | 5 M point history plots at 60 FPS, keeping first, last and peaks |
| MON-03, MON-13 | variable toggle under 0.5 s; cut plane under 5 s after each write |
| MSH-08, UIX-35.4, UIX-36 | 10 M cell preview under 5 s; query panel under 200 ms; highlight under 100 ms |
| RUN-17 | search 1 M log lines under 500 ms |
| PST-16 | a 50 GB case opens in under 30 s and under 4 GB |

## Thread configuration

One helper, the new `crates/parallel` crate, owns every worker thread in the application.

* `STOKESFOAM_THREADS=<n>` sets the worker count. Unset, zero or unparsable means logical cores
  minus one, never below one. `STOKESFOAM_THREADS=1` gives a fully serial run.
* `parallel::install(|| ...)` runs a rayon job on the dedicated pool (built lazily, named
  `stokesfoam-worker-N`), so the global rayon pool is never created behind the helper's back.
* `parallel::worth_parallel(len)` (16 384 elements) and `worth_parallel_over(len, min)` keep small
  inputs on the calling thread, where handing work to a pool would cost more than it saves.
* `parallel::balanced_chunk_len(len, min)` picks a chunk size that gives each worker a few chunks.

Every parallel path was written to give the same answer as the serial one: ordered collects, the
first error in file order, exact minimum and maximum, and sums taken in fixed-size runs so the
result does not depend on the thread count. Where a result is a floating-point sum the tolerance is
stated next to the code (`geometry::mesh::volume_magnitude`, `post_processing::field_stats`).

## Measured results (release build, 1 002 000 triangle sphere, binary STL)

Reproduce with `cargo run --release -p geometry --example perf_bench [triangles]`, once with the
default thread count and once with `STOKESFOAM_THREADS=1`. Each cell is the best of four
alternating runs (before, after, after on one thread) of the same machine; the ms-scale rows take
the best of 60 calls inside each run.

The machine these were taken on is a shared four-core container that other jobs kept at a load
average of 25 to 36 for the whole session. With that much contention a multi-threaded run hands
work to workers that then wait for a core, so the default-thread column understates what an idle
machine gives and sometimes loses to the one-thread column. The one-thread column is therefore
the figure to trust for the algorithmic gain; the thread scaling still needs a run on a quiet
machine.

| Step (1 M triangles) | Before | After, default threads | After, `STOKESFOAM_THREADS=1` |
|----------------------|-------:|-----------------------:|------------------------------:|
| Load binary STL (read, parse, weld) | 400 ms | 184 ms | 147 ms |
| Watertight check, closed mesh | 364 ms | 179 ms | 111 ms |
| Watertight check, 6 holes | 358 ms | 174 ms | 131 ms |
| Repair (volume, loops, fill, recheck) | 771 ms | 327 ms | 320 ms |
| Write ASCII STL (start of every meshing run) | 17 512 ms | 941 ms | 1 033 ms |
| Volume, bounding box, box pick, material-point ray parity, linear ray pick | 0.5 to 26 ms each | unchanged within noise | unchanged within noise |
| Build BVH for repeated ray picks (one-off per mesh revision) | not available | 519 ms | 529 ms |
| Nearest-hit pick through the BVH | not available | under 0.1 ms | under 0.1 ms |

GEO-01 (1 M triangle binary STL under 3 s): 0.15 to 0.4 s, so it passes with a wide margin on both
the old and the new code; the old code's real offender was the 12 to 18 s ASCII write that runs on
the UI thread when meshing starts.

The sub-30 ms rows (volume, bounding box, box pick, point-in-mesh, linear ray pick) are not where
the time goes at 1 M triangles. They are parallel now so they stay flat at 10 M, but at 1 M the
difference is inside the noise of this machine; do not read the table as a speed-up for them.

Timing tests (ignored by default, run in release):
`cargo test --release -p geometry -- --ignored` runs the 1 M triangle load against the GEO-01
3 s budget.

## Findings

Severity: **H** stalls the UI thread for more than 50 ms at the sizes in the requirements, **M**
wasted work that adds up per frame or per load, **L** worth knowing.

### Fixed

| # | Where | Finding | Sev | Fix |
|---|-------|---------|-----|-----|
| 1 | `geometry/src/stl.rs` `write` (reached from `meshing::case_writer::write_case` through `start_mesh_run`, on the UI thread) | One unbuffered `writeln!` per line, three `format!`ed floats per vertex: 12 to 18 s for 1 M triangles before the mesher starts. | H | 1 MiB `BufWriter`; triangle text formatted by workers a wave at a time and written in order. Byte-identical output (test). 17.5 s to 0.9 s. |
| 2 | `crates/app/src/viewport.rs` (`set_mesh` and `set_highlight_overlay`, called every frame by `gui.rs` while the Mesh screen is populated) | Every frame rebuilt the whole vertex buffer twice (once plain, once with overlay), re-fitted the camera, cloned the buffer and re-uploaded it to the GPU. | H | The viewport remembers what it built (buffer addresses, lengths and a sampled hash of each mesh). Unchanged inputs do nothing; a changed highlight rebuilds only the overlay part; `Arc` instead of a clone for the paint callback; vertex building runs on the workers above 16 k triangles. Side effect, deliberate: the camera is only re-fitted when the mesh changes, so mouse-wheel zoom no longer snaps back every frame. |
| 3 | `geometry/src/stl.rs` binary and ASCII parse | `HashMap<[u32;3],u32>` with SipHash for vertex welding, one thread. | M | `weld::WeldTable` (open addressing, bit-pattern keys). Binary files of 32 k triangles or more are decoded and welded in per-worker chunks and merged in file order, so vertex numbering is exactly the first-appearance numbering of a single pass (tested against a reference, including negative zero and cancellation). |
| 4 | `geometry/src/watertight.rs` `open_edge_loops` | Edge counting and vertex adjacency through `HashMap`s of `Vec`s. | M | Edge keys sorted (parallel sort above 32 k triangles), boundary edges are the runs of length one, adjacency by sorted pairs. The result is now deterministic. Tested against a hash-map count on a large holed mesh. |
| 5 | `meshing/src/case_writer.rs` `face_owners`, `patch_outside_domain`, `write_patch_stl` | O(triangles x patches) scans, a `String` clone and a linear solid lookup per face, one `writeln!` per line. | H | Single passes, per-patch flags, grouping once per patch, buffered and parallel-formatted output. Tested against the previous writer's text. |
| 6 | `screens/geometry_workspace.rs` `render_preview` | `selected_faces.contains` (linear) per triangle per frame: up to 20 000 triangles times a box selection of hundreds of thousands of faces. Mesh bounding box recomputed five times per frame. | H / M | One flag array per frame; bounding box cached per `mesh_revision` (and buffer identity). |
| 7 | `screens/run_monitoring.rs` plots | Residual plot rebuilt from the whole history every frame: a name set over every sample, then a map lookup per sample per variable (20 variables x 10 000 iterations = 200 000 lookups and allocations per frame), then the same for Cl, Cd and Cm. | H | `run_control::plot_series` keeps per-variable point lists and appends only new samples (rebuilds if the history is replaced). MON-10: series over 20 000 points are drawn decimated keeping first, last and every bucket minimum and maximum (tested on 1 M points with an injected spike and dip); shorter series are drawn exactly as before. |
| 8 | `run-control/src/session.rs` `check_monitored_convergence` (every poll) | Mapped every force-coefficient sample into a new `Vec` just to look at the last `window`. | M | Maps only the trailing window. |
| 9 | `run-control/src/force_coeffs.rs` `ForceCoeffsTail::poll` (every poll) | Opened, seeked and read the file and allocated strings even when nothing was appended. | L | Returns immediately when the length equals the offset. |
| 10 | `post-processing` `poly_mesh`, `foam_files`, `field_reader` text parsers | Whole file copied up to three times (comment stripping, line collection), a `Vec` per line, one thread. | H at 10 M cells | `list_parse`: no-copy list location, line-aligned parallel chunks, first error in file order, fallback to the previous reader for anything unusual (comments inside a list, miscounts) so every error message is unchanged. Binary points and faces decoded in parallel. Parity tests against the reference readers. |
| 11 | `post-processing/src/derived_fields.rs` | Cloned the velocity field and the 3x3 gradient tensors twice (about 720 MB at 10 M cells), serial passes. | H | Borrowed, one parallel pass for vorticity and Q (first error in cell order, as before), parallel total pressure. |
| 12 | `post-processing/src/cut_plane.rs`, `field_stats.rs`, screen `post_processing.rs` | Nearest-cell search, bounds, field min/max/mean and boundary-surface colouring each scanned all cells serially on the UI thread (on load, on every pick, on every colour change). | M | Parallel scans: nearest cell with ties to the lowest index (as `min_by`), exact min and max, mean in fixed 8192-value runs (identical to the plain sum up to 8192 cells, within rounding of it above; independent of thread count), surface triangles built in ordered groups. |
| 13 | `geometry` `mesh.rs`, `patch.rs`, `domain.rs` | Volume, bounding box, box select and the material-point ray count were serial. | L at 1 M, M at 10 M | Parallel, same results (volume summed in fixed 8192-triangle runs: identical up to 8192 triangles, within rounding above, independent of thread count; property test). |
| 14 | `meshing/src/poly_topology.rs` | `faces_of_cells` looked each face up in a `BTreeSet`; `validate` was serial. | M | Bit map and parallel filter. |
| 15 | `geometry/src/wrap.rs` | Own `available_parallelism` worker count. | L | Uses the shared helper (`STOKESFOAM_THREADS` applies). |
| 16 | `post-processing/src/poly_mesh.rs` `PolyMesh` | `faces: Vec<Vec<usize>>` and `cell_neighbours: Vec<Vec<usize>>` allocated per face and per cell (tens of millions of allocations at 10 M cells); `compute_cell_centers` and `compute_cell_neighbours` were serial. | H at 10 M cells | Flat rows (`IndexRows`: `usize` offsets, `u32` indices), with `FaceList`, `BoundaryFaces` (`face(i)` gives `&[u32]` and the owner cell) and `PolyMesh::neighbours_of(cell)`. The faces are parsed straight into the flat layout. Cell-to-face rows come from a parallel counting sort, and each row is then sorted by face index, so centres are summed in face order. They are bit-identical to the serial pass for any thread count. Tests compare 1 against 4 threads on a 27 000-cell block and on `load_poly_mesh`, and check against the previous nested implementation. `meshing::PolyTopology` now uses the same layout (F4 below). |
| 17 | `post-processing/src/foam_files.rs` `read_bytes`, `field_reader.rs` (PST-16) | Every mesh and field file was read whole into memory before parsing, next to the parsed values. | H at 10 M cells | Files of 64 MB or more are streamed (`foam_stream`) in 16 MiB windows: ascii lists line-aligned and folded on the workers, binary lists decoded block by block. Only the layout OpenFOAM writes is streamed. Anything else (a comment in a list, a bad entry, a count mismatch, a missing `)`, non-UTF-8 text, a `uniform` field) falls back to the whole-file reader, so results and error messages are unchanged (tests compare both on good and broken ascii and binary files). **Streamed rather than memory-mapped:** a mapped file that OpenFOAM truncates mid-read faults the process (SIGBUS) instead of returning an error, and on Windows an open mapping stops the solver from truncating its own output. **Safe while OpenFOAM writes:** every read, whole or streamed, records the file's length and modification time at open. A short read, or a changed length or time at the end, gives `Incomplete` ("it changed while it was being read"), which is tested for truncation, growth and rewrite. Time-directory discovery already ran before any field load (`case_loader::load_case` lists the time folders, then reads only the latest one's `U`, `p`, `k` and `epsilon`), so nothing changed there. |
| 18 | `post-processing/src/derived_fields.rs` wall samples | Cloned the patch name `String` for every wall face. | L | `WallFaceSample::patch` is an `Arc<str>`: one per patch, shared by its samples. |
| 19 | `geometry/src/stl.rs` ASCII parse | One thread, a `String` per line. | M | The file is split after `endfacet` lines (a run then starts with no vertex pending, as the line reader would have it). Runs are parsed and welded on the workers and merged in file order with the binary path's merge, which now accepts runs of different lengths. Vertex numbering is identical. Any problem falls back to the line-by-line parser, so error text is unchanged. Tested against the line parser for 1 and 4 threads, including errors deep in the file. |
| 20 | `geometry/src/wrap.rs` `TriangleIndex::new` | Serial grid build. | L | Runs of 8 k triangles are bucketed on the workers and joined by an order-preserving `reduce`, so every bucket lists ascending triangle numbers whatever the thread count (test: 1 against 4 threads, identical buckets and distances). |

### Items 16 to 20 measured

Release build, the `open_case_bench` and `perf_ascii_index` examples. The case is a generated
160 x 160 x 160 hex block: 4 096 000 cells, 4 173 281 points, 12 364 800 faces, a `walls` wall
patch, and nonuniform `U` and `p` in time `1`. The ascii case is 975 MB on disk and the binary
case 551 MB. The STL is a 1 002 000-triangle sphere written as 185 MB of ascii. The machine had
4 cores and a load average of about 23 from other work, so times vary by about 30 % from run to
run. The before and after binaries were run alternately on the same inputs. Peak RSS is the
process high-water mark. Every run printed identical checksums (cell-centre sum, vorticity sum,
wall-sample count and y+ sum, STL vertex and triangle checksums, index distance checksum).

| Input / step | Before, default threads | After, default threads | Before, 1 thread | After, 1 thread |
|---|---|---|---|---|
| ascii `load_poly_mesh` | 9 323 ms, 1 661 MB | 8 308 ms, 850 MB | 8 536 ms, 1 653 MB | 8 088 ms, 819 MB |
| ascii `load_case` (mesh, fields, derived) | 13 287 ms, 1 784 MB | 12 035 ms, 989 MB | 13 017 ms, 1 652 MB | 12 187 ms, 833 MB |
| binary `load_poly_mesh` | 6 977 ms, 1 769 MB | 3 394 ms, 819 MB | 4 183 ms, 1 655 MB | 3 090 ms, 819 MB |
| binary `load_case` | 7 190 ms, 1 771 MB | 4 913 ms, 947 MB | 5 625 ms, 1 655 MB | 4 483 ms, 832 MB |
| ascii STL load (1 M triangles) | 1 994 ms, 221 MB | 1 285 ms, 242 MB | 2 157 ms, 218 MB | 1 302 ms, 218 MB |
| `TriangleIndex::new` (h = diagonal / 200) | 323 ms | 352 ms | 376 ms | 257 ms |

Peak memory for opening a case roughly halves. What remains is the mesh itself (points, flat
faces, owner, neighbour, centres and neighbour rows), so it now grows with the mesh, not with
the files. Extrapolated linearly, PST-16's 4 GB holds a mesh of about 20 M cells. A 50 GB case
whose latest time directory and mesh are smaller than that should open within the budget. The
30 s target was not measured at 50 GB here (no such fixture on this shared disk). The ascii
read is bound by number parsing on 4 busy cores. The index build shows no gain at this load;
its parallel speed-up needs idle cores.

New primitive, not yet wired in: `geometry::pick::TriangleBvh`, a bounding-volume hierarchy for
repeated ray picks (hover highlight, UIX-36). A single linear pick over 1 M triangles already
costs about 10 ms, so one-off picks do not need it; hover picks do (a pick is under 0.1 ms once
the 0.5 s build is done off the UI thread).

### Not fixed here (files outside this branch's scope, or too invasive)

| Where | Finding | Suggested fix |
|-------|---------|---------------|
| `run_monitoring.rs` | Plot point lists are copied once per frame because `egui_plot::PlotPoints` takes ownership (about 3 MB for 20 variables x 10 000). | None needed below the decimation threshold. |

### Fixed in the UI-thread follow-up (`gui.rs`, `mesh_workspace.rs`, project state and store)

Measured with `cargo test --release -p app --lib perf_tests -- --ignored --nocapture
--test-threads=1` (`crates/app/src/gui/tests/perf_tests.rs`). The same benches ran on the base
commit for the "before" column. The project has a 1 002 528 triangle surface in four named patches
and a finished mesh run with a 4 MB log and one failed check listing 200 000 cells. The highlight
bench uses a 200 000 cell `constant/polyMesh`. Each cell gives the range of two runs on the same
loaded four-core container as above.

| # | Where | Finding | Fix | Before | After |
|---|-------|---------|-----|-------:|------:|
| U1 | `gui.rs` `with_undo_snapshot`, `project_state::fingerprint` | Every frame serialised the project state to JSON to fingerprint it, including the multi-megabyte mesh log and every failed-cell and patch face list. | Two changes. (1) Each frame checks for an edit only when one of these holds: the frame had input (that frame and the next three); a revision counter moved (`GeometryWorkspace::mesh_revision`, the new `MeshWorkspace::revision`, and the app's `state_revision`, bumped by undo/redo/load, history jobs, native menu commands, mesh-currency marks and core detection); or one second has passed since the last check (a backstop for any background change without a counter). (2) The fingerprint keys large buffers (log text, failed cells, patch face lists) by identity: address, length and a 64-element sample hash. Direct `with_undo_snapshot` calls still check every time. Undo/redo behaviour is unchanged: every existing undo test passes as before. A new test shows an idle frame computes no fingerprint. | idle S-01 frame 6.1 to 7.1 ms; fingerprint 5.9 to 7.1 ms | idle S-01 frame 0.13 to 0.19 ms; fingerprint 0.003 to 0.005 ms, and none on an idle frame |
| U2 | `gui.rs` `render_mesh_workspace` | Handed the viewport the mesh and highlight every frame. | Handed over only when a key changes. The key is made of the mesh revision, the mesh and highlight buffers, and the selected check. A test counts the hand-overs. | 512 sample hashes per frame | none on an unchanged frame |
| U3 | `screens/mesh_workspace.rs` `begin_mesh` | The material-point check, the patch-inside-domain check, `write_case` (STL and dictionaries), the history entry and an uncached surface read for the resolution panel ran on the UI thread at the Mesh click. Separately, `gui/currency.rs` `record_pending_mesh_basis` stored the surface in the snapshot store on the click's frame. | The checks, the case writing and the history entry now run first on the run's own thread. It reports `CaseWritten` or `Refused` through the existing channel, then `Finished`. The banners keep the same problem and next action. Run & Monitor relocks when `CaseWritten` arrives, whichever screen is showing. The click shows the Loading state at once, with "Checking the geometry and writing the case files…" until the case is written. The resolution panel reuses its per-revision cache. The mesh basis is worked out on a thread from the state at the click and taken when the run finishes. | Mesh click 762 to 836 ms on the UI thread | Mesh click 8 to 14 ms; checks and case writing finish 0.9 to 1.0 s later, off the UI thread |
| U4 | `screens/mesh_workspace.rs` `topology()` | The first highlight click read the whole `constant/polyMesh` on the UI thread. | A run with a failed check reads the mesh back on its own thread before it reports `Finished`. A restored outcome (project load, undo) has its mesh read ahead on a thread the first time S-02 shows it. A click that still finds no mesh returns at once, shows "Reading the mesh to highlight the failed cells…", and highlights when the read arrives. The error text is unchanged. | first click 218 to 292 ms on the UI thread | first click 0.05 ms; highlight shown 0.38 to 0.46 s later (usually already read ahead) |
| U5 | Project store / autosave (REL-04) | Audited. Two items were already off the UI thread: the autosave itself (`project_store::autosave::BackgroundWriter` serialises and writes on its own thread) and the settings file (`StateSaver`). The UI thread only captures the state, which shares the surface by `Arc`. One large copy was found on the UI thread: `shared_mesh` copied the whole surface on the first snapshot (undo check, autosave, save) after each import, repair and wrap, and `begin_repair` and `begin_wrap` copied it again. | The import, repair and wrap threads make the shared copy and hand it over with the result. Repair and wrap start from the shared copy. The remaining UI-thread work (history append, `set_shared_mesh`) is fixed in F2 and F3 below. | first snapshot after a repair 17 to 39 ms; autosave tick 0.7 to 0.8 ms | 2.8 to 3.7 ms; autosave tick 0.7 to 0.9 ms (unchanged) |

Design notes and risks:

* **The identity key assumes replacement, not in-place edits.** The fingerprint keys large buffers by identity plus samples. The app replaces logs, failed-cell lists and face lists; it never edits them in place. An in-place edit that kept a buffer's address and length and missed every sampled element would go unrecorded as an edit. Patch face lists are the exposed case; today they are rebuilt on every naming.
* **Missed counters cost delay, not edits.** A background change that bumps no counter is still detected, by the one-second backstop, so it is recorded up to one second late. It always lands as one edit against the same last snapshot.
* **The run's preparation is now asynchronous.** A test or caller of `begin_mesh` that expects a refusal or written files straight after the call must wait. `MeshWorkspace::wait_for_preparation` and `wait_for_topology` are the test helpers. A refusal now arrives a frame or more after the click, as an Error state with the same banner.
* **Undo during preparation (edge case).** Undo/redo during the fraction of a second while the case is being written is applied first; the run's settings land when `CaseWritten` arrives.

### Fixed in the second UI-budget follow-up (presets, history, shared surface, `PolyTopology`)

Measured the same way (release, `--ignored --nocapture`, same four-core container, load average
1 to 5) with the benches in `crates/app/src/gui/tests/perf_tests.rs` and
`crates/meshing/src/poly_topology.rs`. "Before" ran on the base commit with the same bench code.
Values are single runs, or the range of two or three.

| # | Where | Finding | Fix | Before | After |
|---|-------|---------|-----|-------:|------:|
| F1 | `presets/ui.rs` `picker` → `presets/apply.rs` `MeshTarget::settings_after` (S-02, every frame) | Each preset chip, each frame, worked out `default_base_cell_size` and `default_surface_levels` from the whole surface to tell which chip is selected. | `meshing::GeometryDefaults` holds the base cell size and the per-region targets, from one pass over the surface. `MeshWorkspace::geometry_defaults` caches it per `mesh_revision` and patch set (name, face-list address, length and a 64-element sample hash). `MeshTarget` takes the cached defaults instead of the surface. A test counts one surface read per revision over many frames and chip diffs, and a new read after the patches change. | idle S-02 frame 44 to 64 ms at 1 002 528 triangles | 1.9 ms (S-01 idle 0.15 ms, unchanged) |
| F2 | `gui.rs` `flush_state_history` / `flush_case_history` → `change_history::append_entries` | Each flushed batch counted the lines of the whole history file to number its snapshot, then appended with `sync_data`, on the UI thread. | `change_history::HistoryLineCount` keeps the count running. It counts only the added bytes when the file grew and still has the same creation time and last 64 bytes, and recounts in full otherwise (a test checks it against the whole-file count through appends, a roll-back to fewer lines, an in-place rewrite and a partial last line). The append (`append_entries_unsynced`) stays on the UI thread, still all-or-nothing, so a failed write is known on the frame and every issue #149 rule applies unchanged. The `sync_data` moves to the background writer (`BackgroundWriter::sync_before_saves`), queued ahead of the project save. If it fails, the writer holds back every project save after it (recovery segments are still written) until a later flush passes or the user chooses to save anyway, and reports the failure, which sets the issue #149 hold and message. Leaving a project and exiting wait for the flush and treat a failure as a failed history write. | 3.2 to 3.4 ms per edit, history of 20 000 entries (7.5 MB) | 0.7 to 0.8 ms per edit; 20 020 lines after 20 edits, as before |
| F3 | `GeometryWorkspace::set_shared_mesh` (undo, redo, project load, recovery) | Copied the restored surface into `imported_mesh`. | `imported_mesh` is an `Arc<TriangleMesh>`: import, repair, wrap and restore hand the same allocation to the screen, the snapshots and the store. Repair edits through `Arc::make_mut`, which copies only while a snapshot still shares it. A test checks undo and redo give back the snapshot's own allocation. | undo 11.6 to 12.8 ms, redo 11.9 to 13.0 ms at 1 M triangles | undo 5.7 ms, redo 5.4 ms (the rest is the other screens' state) |
| F4 | `meshing/src/poly_topology.rs` `PolyTopology` | Faces as `Vec<Vec<usize>>` (an allocation and 24 bytes per face, 8 bytes per index), and files read whole. | `faces: FaceList` (flat rows: 8 bytes per face, 4 per index), loaded with `read_face_list`, which streams files of 64 MB or more. `validate` checks the indices in parallel. `paraview_bridge::vtk_legacy::faces_of_cells` takes any face-row iterator and copies only the selected faces. A test compares validation errors, highlight faces and cell centres and sizes with the previous nested implementation on 30 000 cells for 1 and 4 threads (bit-identical). | 400 000 cells, 2 000 001 faces: load 396 to 447 ms; highlight of 57 143 cells 39 to 46 ms | load 303 to 378 ms; highlight 25 ms |

Design notes and risks:

* **The history's fsync is now reported a frame or more later.** A disk that accepts the write
  but fails the flush is learned from the writer's report, not on the frame of the edit. The
  project saves queued after it are held until then, so the order of issue #149 still holds on
  disk: no project save reaches the disk ahead of a history that failed to flush. A failed `fsync`
  can leave the kernel's page cache marked clean ("fsyncgate"), so a later successful flush does
  not prove the earlier bytes reached the disk; this was already true of the synchronous code.
* **The running line count trusts length, creation time and the last 64 bytes.** A rewrite that
  keeps the creation time, makes the file longer and ends in the same 64 bytes would be counted
  from the old count. The app only appends to and rolls back its own log; on platforms without a
  creation time the length and tail checks remain.
* **API changes inside the workspace.** `MeshTarget` takes `defaults` instead of `geometry` and
  `patches`; `GeometryWorkspace::imported_mesh` is an `Arc`; `PolyTopology::faces` is a
  `FaceList`; `faces_of_cells` is generic over the face rows.
* **Project load was not benched separately.** It goes through the same `set_shared_mesh`, so it
  saves the same copy as undo.

## Tests

* New unit tests for everything above, including: parallel against serial or reference results
  for the STL parse and write, `open_edge_loops`, volume and bounding box, `faces_in_box`,
  `point_in_mesh` (checked against BVH crossing parity), all four text parsers and the field
  statistics, nearest cell, the case-writer helpers and solid-per-patch text, the viewport's
  no-op frames, and the plot series.
* `cargo test -p geometry -p meshing -p numerical-trust -p run-control -p post-processing -p
  parallel` fails exactly the tests that fail on the base commit on Linux (Windows-path
  assumptions: 15 in `meshing`, 8 in `numerical-trust`, 43 in `run-control`, 3 in
  `post-processing`), and the same ones with this branch; nothing new fails and nothing was
  removed or weakened.
* `cargo test -p app --lib`: the same set of failing tests as the recorded baseline, plus
  `schema_guard_tests::test_issue_118_change_entry_keys_match_the_recorded_snapshot`, which
  fails on the feature branch's `ChangeEntry` shape and is unrelated to this work.
* UI-thread follow-up: `cargo test --workspace` fails the same 156 tests as the base commit on
  Linux. Under full-workspace load `test_tor_08_uzi6vgm_autosave_follows_the_interval_set_in_settings_and_keeps_it`
  sometimes fails as well. It fails at a different assertion each time, passes when run alone, and
  fails the same way in other branches' full runs, so it is a load flake that predates this work.
  The new tests (`gui/tests/perf_tests.rs` and the highlight and preparing tests in
  `mesh_workspace.rs`) assert counts and states, not times. Existing tests that expected an
  immediate refusal now wait with `wait_for_preparation` / `wait_for_topology`; none were weakened.
* Second follow-up (F1 to F4): `cargo test --workspace` again fails only tests in the 156-test
  Linux baseline. The new tests (`perf_tests.rs`, `test_geometry_defaults_match_the_direct_computation`,
  `test_running_line_count_matches_the_whole_file_count`,
  `test_project_saves_wait_for_the_history_check_before_them`, the `PolyTopology` parity tests)
  assert counts, states and identity, not times. The issue #149 tests pass unchanged.
