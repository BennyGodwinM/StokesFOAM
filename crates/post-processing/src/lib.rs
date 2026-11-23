pub mod case_loader;
pub mod cut_plane;
pub mod derived_fields;
pub mod field_reader;
pub mod foam_files;
pub mod forces_reader;
pub mod poly_mesh;
pub mod reconstruct_marker;
pub mod report;

#[derive(Clone, Debug, PartialEq)]
pub enum PostProcessingError {
    /// TOR-05-NdYX1ws: the latest time directory exists but is missing a field file, or a field
    /// file inside it failed to parse (OpenFOAM still mid-write) — never a crash.
    Incomplete,
    Io(String),
    /// Issue #153: a file this reader will not guess at (a compressed `.gz` file, a layout it does
    /// not know). The message names the file and what to do.
    Unsupported(String),
}
