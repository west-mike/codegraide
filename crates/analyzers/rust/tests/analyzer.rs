use codegraide_analyzer_rust::{RustAnalyzer, resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::*;
use std::path::Path;
fn parse(source: &[u8]) -> FileAnalysis {
    RustAnalyzer::new().unwrap().analyze(AnalysisInput {
        path: Path::new("src/lib.rs"),
        source,
    })
}
fn metric(file: &FileAnalysis, name: &str, id: &str) -> Option<u64> {
    file.facts
        .symbols
        .iter()
        .find(|s| s.qualified_name == name)
        .unwrap()
        .measurements
        .iter()
        .find(|m| m.id == id)
        .unwrap()
        .value
}
#[test]
fn extracts_rust_constructs_and_isolates_closure_metrics() {
    let source = include_bytes!("fixtures/syntax.rs");
    let file = parse(source);
    assert_eq!(
        file.status,
        FileAnalysisStatus::Successful,
        "{:?}",
        file.diagnostics
    );
    assert_eq!(file, parse(source));
    for (name, kind) in [
        ("Worker", SymbolKind::Struct),
        ("Mode", SymbolKind::Enum),
        ("Run", SymbolKind::Trait),
        ("Bits", SymbolKind::Union),
        ("Count", SymbolKind::TypeAlias),
    ] {
        assert!(
            file.facts
                .symbols
                .iter()
                .any(|s| s.name == name && s.kind == kind)
        );
    }
    assert!(
        file.facts
            .declarations
            .iter()
            .any(|s| s.qualified_name == "Run::run")
    );
    assert!(
        file.facts
            .symbols
            .iter()
            .any(|s| s.qualified_name == "<Worker as Run>::run")
    );
    assert!(!file.facts.symbols.iter().any(|s| s.name == "generated"));
    assert_eq!(
        metric(&file, "Worker::work", "rust-cyclomatic-complexity"),
        Some(8)
    );
    assert_eq!(
        metric(&file, "Worker::work", "rust-max-control-flow-nesting"),
        Some(2)
    );
    assert_eq!(
        metric(&file, "Worker::work", "rust-declared-parameter-count"),
        Some(2)
    );
    assert_eq!(
        metric(&file, "Worker::work", "rust-caller-parameter-count"),
        Some(1)
    );
    assert_eq!(
        metric(&file, "configured", "rust-cyclomatic-complexity"),
        None
    );
    let work = file
        .facts
        .symbols
        .iter()
        .find(|s| s.name == "work")
        .unwrap();
    assert!(work.modifiers.contains(&SymbolModifier::Async));
    assert_eq!(
        work.documentation.as_ref().unwrap().status,
        DocumentationStatus::Documented
    );
    assert!(file.facts.call_flows.contains_key(&work.id));
    assert!(
        file.facts
            .dependencies
            .iter()
            .filter_map(DependencyReference::as_import)
            .any(|i| i.module.as_deref() == Some("std::collections::HashSet")
                && i.alias.as_deref() == Some("Set"))
    );
    assert!(
        file.facts
            .dependencies
            .iter()
            .filter_map(DependencyReference::as_import)
            .any(|i| i.module.as_deref() == Some("std::fmt"))
    );
    assert!(
        file.facts
            .calls
            .iter()
            .any(|c| c.callee == "hidden" && c.preprocessing_uncertain)
    );
    for s in &file.facts.symbols {
        assert!(source.get(s.span.start_byte..s.span.end_byte).is_some());
    }
}
#[test]
fn recovery_and_non_utf8_are_visible() {
    let file = parse(b"fn broken() { if true {\n");
    assert_eq!(file.status, FileAnalysisStatus::Partial);
    assert!(!file.diagnostics.is_empty());
    let file = parse(b"// \xff\nfn valid() {}\n");
    assert!(file.diagnostics.iter().any(|d| d.code == "source-not-utf8"));
}
fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, RepositoryAnalysis) {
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
#[test]
fn resolves_modules_aliases_reexports_recursion_and_uncertainty() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/lib.rs",
            "mod worker; pub use worker::run; use crate::worker::run as execute; fn start() { execute(); }",
        ),
        (
            "src/worker.rs",
            "pub fn run() { run(); } fn callback(run: fn()) { run(); } fn dynamic(x: &dyn Run) { x.run(); }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert!(
        dependencies
            .local_units
            .iter()
            .any(|m| m.id.qualified_name() == "demo::worker")
    );
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let start = calls
        .resolutions
        .iter()
        .find(|c| c.source.id.qualified_name == "demo::start")
        .unwrap();
    assert!(
        matches!(&start.outcome, CallResolutionOutcome::Exact(s) if s.id.qualified_name == "demo::worker::run"),
        "{:?}",
        start.outcome
    );
    assert!(
        calls
            .resolutions
            .iter()
            .any(|c| c.source.id.qualified_name == "demo::worker::run"
                && matches!(&c.outcome, CallResolutionOutcome::Exact(s) if s.id == c.source.id))
    );
    assert!(
        calls
            .resolutions
            .iter()
            .filter(|c| c.source.id.qualified_name.ends_with("callback")
                || c.source.id.qualified_name.ends_with("dynamic"))
            .all(|c| matches!(c.outcome, CallResolutionOutcome::Unresolved(_)))
    );
    analyze_call_graph(&calls.symbols, &calls.resolutions).unwrap();
}
#[test]
fn path_modules_conditional_dependencies_and_missing_files_are_honest() {
    let (_dir, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "#[path=\"other.rs\"] mod alternate; #[cfg(test)] mod tests; mod missing; mod inline { mod child; }",
        ),
        ("src/other.rs", "fn work() {}"),
        ("src/tests.rs", "fn test_it() {}"),
        ("src/inline/child.rs", "fn child() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert!(
        dependencies
            .local_units
            .iter()
            .any(|m| m.id.qualified_name() == "demo::alternate"
                && m.path == Path::new("src/other.rs"))
    );
    assert!(
        dependencies
            .local_units
            .iter()
            .any(|m| m.id.qualified_name() == "demo::inline::child")
    );
    assert!(dependencies.resolutions.iter().any(|r| matches!(
        r.outcome,
        DependencyResolutionOutcome::ContextDependent { .. }
    )));
    assert!(dependencies.resolutions.iter().any(|r| matches!(&r.outcome, DependencyResolutionOutcome::Unresolved { requested, .. } if requested == "missing")));
}
#[test]
fn cargo_path_dependency_and_library_binary_identities_are_separate() {
    let (_dir, analysis) = project(&[
        ("Cargo.toml", "[workspace]\nmembers=['a','b']\n"),
        (
            "a/Cargo.toml",
            "[package]\nname='a'\nversion='0.1.0'\n[dependencies]\nalias={path='../b', package='b'}\n",
        ),
        ("b/Cargo.toml", "[package]\nname='b'\nversion='0.1.0'\n"),
        ("a/src/lib.rs", "use alias::run; pub fn start() { run(); }"),
        ("a/src/main.rs", "fn main() {}"),
        ("b/src/lib.rs", "pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert!(
        calls
            .symbols
            .iter()
            .any(|s| s.id.qualified_name == "a@bin::main")
    );
    assert!(calls.resolutions.iter().any(
        |c| matches!(&c.outcome, CallResolutionOutcome::Exact(s) if s.id.qualified_name == "b::run")
    ));
}
#[test]
fn invalid_manifests_fail_instead_of_silently_guessing() {
    let (_dir, analysis) = project(&[("Cargo.toml", "[invalid"), ("src/lib.rs", "fn run() {}")]);
    assert!(
        resolve_rust_dependencies(&analysis)
            .unwrap_err()
            .to_string()
            .contains("invalid Cargo.toml")
    );
}

#[test]
fn cfg_whitespace_let_else_shadowing_and_explicit_receiver_types() {
    let file = parse(b"fn choose(x: Option<u8>) { let Some(x) = x else { return; }; #[cfg (test)] if x > 0 {} }\nfn call() { let target = || {}; target(); let worker: Worker = make(); worker.run(); }\nfn target() {}\n");
    assert_eq!(metric(&file, "choose", "rust-cyclomatic-complexity"), None);
    assert!(
        file.facts
            .symbols
            .iter()
            .find(|s| s.name == "choose")
            .unwrap()
            .decision_events
            .len()
            >= 2
    );
    assert!(
        file.facts
            .calls
            .iter()
            .any(|c| c.callee == "target" && c.form == CallForm::Functor)
    );
    assert!(
        file.facts
            .calls
            .iter()
            .any(|c| c.callee == "worker.run" && c.receiver_type_hint.as_deref() == Some("Worker"))
    );
}
#[test]
fn external_imports_do_not_turn_into_self_edges_and_repeated_super_resolves() {
    let (_dir, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "use unavailable_crate::Thing; fn top() {} mod outer { mod inner { use super::super::top; fn run() { top(); } } }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert!(dependencies.resolutions.iter().any(|r| {
        r.reference
            .as_import()
            .is_some_and(|i| i.module.as_deref() == Some("unavailable_crate::Thing"))
            && matches!(r.outcome, DependencyResolutionOutcome::Unresolved { .. })
    }));
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert!(calls.resolutions.iter().any(|r| matches!(&r.outcome, CallResolutionOutcome::Exact(s) if s.id.qualified_name == "demo::top")));
}
#[test]
fn inherits_workspace_path_dependencies_without_running_cargo() {
    let (_dir, analysis) = project(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers=['a','b']\n[workspace.dependencies]\nalias={path='b', package='b'}\n",
        ),
        (
            "a/Cargo.toml",
            "[package]\nname='a'\nversion='0.1.0'\n[dependencies]\nalias.workspace=true\n",
        ),
        ("b/Cargo.toml", "[package]\nname='b'\nversion='0.1.0'\n"),
        ("a/src/lib.rs", "use alias::run; fn start() { run(); }"),
        ("b/src/lib.rs", "pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert!(resolve_rust_calls(&analysis, &dependencies).resolutions.iter().any(|r| matches!(&r.outcome, CallResolutionOutcome::Exact(s) if s.id.qualified_name == "b::run")));
}

#[test]
fn competing_module_files_remain_ambiguous() {
    let (_dir, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        ("src/lib.rs", "mod competing;"),
        ("src/competing.rs", "fn a() {}"),
        ("src/competing/mod.rs", "fn b() {}"),
    ]);
    assert!(resolve_rust_dependencies(&analysis).unwrap().resolutions.iter().any(|r| matches!(&r.outcome, DependencyResolutionOutcome::Ambiguous { candidates, .. } if candidates.len() == 2)));
}

#[test]
fn let_chains_count_written_short_circuit_decisions() {
    let file = parse(b"fn run(x: Option<u8>) { if let Some(v) = x && v > 0 {} }\n");
    assert_eq!(file.status, FileAnalysisStatus::Successful);
    assert_eq!(metric(&file, "run", "rust-cyclomatic-complexity"), Some(3));
}

#[test]
fn module_declaration_does_not_match_nested_modules_in_the_same_file() {
    let (_dir, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        ("src/lib.rs", "mod output;"),
        ("src/output.rs", "mod tests { fn example() {} }"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert!(dependencies.resolutions.iter().any(|resolution| matches!(
        &resolution.outcome,
        DependencyResolutionOutcome::Exact(DependencyTarget::LocalModule(module))
            if module.id.qualified_name() == "demo::output"
    )));
    assert!(!dependencies.resolutions.iter().any(|resolution| matches!(
        resolution.outcome,
        DependencyResolutionOutcome::Ambiguous { .. }
    )));
}
