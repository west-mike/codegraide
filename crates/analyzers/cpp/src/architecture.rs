pub use codegraide_core::{
    ARCHITECTURE_SCHEMA_VERSION, ArchitectureError, ArchitectureGroup, apply_architecture_file,
};

/// Compatibility wrapper around the shared language-neutral grouping operation.
pub fn apply_architecture_to_resolution(
    path: &std::path::Path,
    resolution: &mut crate::CppCallResolution,
) -> Result<Vec<ArchitectureGroup>, ArchitectureError> {
    codegraide_core::apply_architecture_to_calls(
        path,
        &mut resolution.symbols,
        &mut resolution.resolutions,
    )
}
