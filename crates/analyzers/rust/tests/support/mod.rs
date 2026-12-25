//! Shared fixture setup for Rust analyzer integration tests.
use codegraide_analyzer_rust::RustAnalyzer;
use codegraide_core::{AnalyzerRegistry, RepositoryAnalysis, analyze_source_files};

pub(super) fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, RepositoryAnalysis) {
    let directory = tempfile::tempdir().unwrap();
    for (path, source) in files {
        let path = directory.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let mut registry = AnalyzerRegistry::new();
    registry
        .register(Box::new(RustAnalyzer::new().unwrap()))
        .unwrap();
    let mut analysis = analyze_source_files(
        files
            .iter()
            .filter(|(p, _)| p.ends_with(".rs"))
            .map(|(p, s)| (p.into(), s.as_bytes().to_vec()))
            .collect(),
        &mut registry,
    );
    analysis.selection.root = directory.path().into();
    (directory, analysis)
}
