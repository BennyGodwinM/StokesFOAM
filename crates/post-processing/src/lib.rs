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
    /// Issue #151: a mesh or result file that could not be read, typed by what is wrong
    /// (`FileErrorKind`), naming the file relative to the case, the cause, and the next action.
    File(foam_files::FileError),
}

impl From<foam_files::FileError> for PostProcessingError {
    fn from(error: foam_files::FileError) -> Self {
        PostProcessingError::File(error)
    }
}
