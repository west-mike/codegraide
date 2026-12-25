mod support;
use support::project;

use codegraide_analyzer_rust::{RustAnalyzer, resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::*;
use std::path::Path;
fn parse(source: &[u8]) -> FileAnalysis {
    RustAnalyzer::new().unwrap().analyze(AnalysisInput {
        path: Path::new("src/lib.rs"),
        source,
    })
}

#[test]
fn calls_respect_written_binding_scopes() {
    let source = include_str!("fixtures/binding_scopes.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", source),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for resolution in &calls.resolutions {
        if resolution.reference.callee != "target" {
            continue;
        }
        let line = source
            .lines()
            .nth(resolution.reference.span.start.line - 1)
            .unwrap();
        if let Some((_, expected)) = line.split_once("// resolution: ") {
            checked += 1;
            match expected.split_whitespace().next().unwrap() {
                "exact" => assert!(
                    matches!(&resolution.outcome, CallResolutionOutcome::Exact(s) if s.id.qualified_name == "demo@bin::target"),
                    "{line}: {:?}",
                    resolution.outcome
                ),
                "dynamic" => assert!(
                    matches!(&resolution.outcome, CallResolutionOutcome::Unresolved(_)),
                    "{line}: {:?}",
                    resolution.outcome
                ),
                _ => panic!("unknown fixture expectation"),
            }
        }
    }
    assert_eq!(checked, 9, "all labeled call sites must be checked");
}

#[test]
fn binding_fixture_agrees_with_rustc_and_runtime() {
    compile_and_run_fixture("binding_scopes.rs");
    compile_and_run_fixture("named_imports.rs");
    compile_and_run_fixture("self_constructors.rs");
    compile_and_run_fixture("type_aliases.rs");
}

#[test]
fn written_type_aliases_and_qualified_reference_annotations_supply_candidates() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/type_aliases.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in calls.resolutions {
        let target = match call.reference.callee.as_str() {
            "Renamed::new" | "nested::Local::new" => "demo@bin::Worker::new",
            "worker.value" => "demo@bin::Worker::value",
            _ => continue,
        };
        checked += 1;
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target: s, .. } if s.id.qualified_name == target),
            "{}: {:?}",
            call.reference.callee,
            call.outcome
        );
    }
    assert_eq!(checked, 4);
}

#[test]
fn generic_and_conditional_type_aliases_do_not_guess_nominal_targets() {
    let file = parse(b"struct T; type Alias<T> = T; #[cfg(feature = \"x\")] type Conditional = T; fn local() { struct T; type Local = T; }");
    assert_eq!(file.facts.using_references.len(), 3);
    assert!(!file.facts.using_references[0].complete);
    assert!(!file.facts.using_references[1].complete);
    assert!(file.facts.using_references[2].complete);
}

#[test]
fn generic_receiver_parameters_do_not_inherit_same_named_concrete_types() {
    let file = parse(
        b"struct T; trait Run { fn run(&self); } fn inspect<T: Run>(value: &T) { value.run(); }",
    );
    let call = file
        .facts
        .calls
        .iter()
        .find(|call| call.callee == "value.run")
        .unwrap();
    assert!(call.receiver_type_hint.is_none());
}

#[test]
fn explicit_standard_library_receiver_paths_remain_external() {
    let (_directory, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "fn inspect(value: &std::path::Path) -> bool { value.exists() }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert!(matches!(
        calls.resolutions[0].outcome,
        CallResolutionOutcome::External(_)
    ));
}

#[test]
fn absolute_external_paths_and_shadowed_prelude_names_keep_distinct_outcomes() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/prelude_boundaries.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let absolute = calls
        .resolutions
        .iter()
        .find(|call| call.reference.callee.starts_with("::std::"))
        .unwrap();
    assert!(matches!(
        absolute.outcome,
        CallResolutionOutcome::External(_)
    ));
    for scope in ["local", "disabled"] {
        let call = calls
            .resolutions
            .iter()
            .find(|call| {
                call.source.id.qualified_name == format!("demo@bin::{scope}::run")
                    && call.reference.callee == "Some"
            })
            .unwrap();
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == format!("demo@bin::{scope}::Some"))
        );
    }
}

#[test]
fn self_constructors_and_closures_keep_the_written_impl_owner() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/self_constructors.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in &calls.resolutions {
        match call.reference.callee.as_str() {
            "Self" => {
                checked += 1;
                let target = if call.source.id.qualified_name.contains("Tuple::") {
                    "demo@bin::Tuple"
                } else {
                    "demo@bin::Record"
                };
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::Exact(s) if s.id.qualified_name == target),
                    "{:?}",
                    call.outcome
                );
            }
            "Self::new" => {
                checked += 1;
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::Exact(s) if s.id.qualified_name == "demo@bin::Record::new"),
                    "{:?}",
                    call.outcome
                );
            }
            "self.value" => {
                checked += 1;
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Record::value"),
                    "{:?}",
                    call.outcome
                );
            }
            "Self::step" => {
                checked += 1;
                assert!(matches!(call.outcome, CallResolutionOutcome::Unresolved(_)));
            }
            "Event::Number" | "Self::Number" | "Event::Named" => {
                checked += 1;
                let variant = if call.reference.callee.ends_with("Named") {
                    "Named"
                } else {
                    "Number"
                };
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::Exact(s) if s.id.kind == SymbolKind::EnumVariant && s.id.qualified_name == format!("demo@bin::Event::{variant}")),
                    "{:?}",
                    call.outcome
                );
            }
            _ => {}
        }
    }
    assert_eq!(checked, 9);
}

#[test]
fn enum_variants_have_identity_and_documentation_but_no_callable_metrics() {
    let file = parse(
        b"/// Modes.\npub enum Mode {\n/// Number.\nNumber(u8), Named { value: u8 }, Empty\n}\n",
    );
    let eligibility = file.facts.documentation_eligibility.as_ref().unwrap();
    let variants = file
        .facts
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::EnumVariant)
        .collect::<Vec<_>>();
    assert_eq!(variants.len(), 3);
    for variant in variants {
        assert!(variant.qualified_name.starts_with("Mode::"));
        assert!(variant.measurements.is_empty());
        assert!(!variant.kind.is_callable());
        assert!(eligibility.symbols.contains(&variant.id));
        assert_eq!(
            eligibility.audiences[&variant.id],
            DocumentationAudience::Public
        );
        assert_eq!(
            variant.documentation.as_ref().unwrap().status,
            if variant.name == "Number" {
                DocumentationStatus::Documented
            } else {
                DocumentationStatus::Missing
            }
        );
    }
}

fn compile_and_run_fixture(name: &str) {
    let directory = tempfile::tempdir().unwrap();
    let executable = directory
        .path()
        .join(format!("binding-scopes{}", std::env::consts::EXE_SUFFIX));
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = std::process::Command::new(compiler)
        .arg("--edition=2024")
        .arg(Path::new("tests/fixtures").join(name))
        .arg("-o")
        .arg(&executable)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = std::process::Command::new(executable).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn named_import_chains_retain_written_targets_and_uncertainty() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/named_imports.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    for callee in ["invoke", "module_alias::run"] {
        let resolution = calls
            .resolutions
            .iter()
            .find(|r| r.reference.callee == callee)
            .unwrap();
        assert!(
            matches!(&resolution.outcome, CallResolutionOutcome::Exact(symbol) if symbol.id.qualified_name == "demo@bin::run::run"),
            "{callee}: {:?}",
            resolution.outcome
        );
    }
    for (callee, target) in [
        ("entry", "demo@bin::implementation::run"),
        ("Worker::new", "demo@bin::implementation::Worker::new"),
        (
            "second_facade::Worker::new",
            "demo@bin::implementation::Worker::new",
        ),
    ] {
        let resolution = calls
            .resolutions
            .iter()
            .find(|r| r.reference.callee == callee)
            .unwrap();
        assert!(
            matches!(&resolution.outcome, CallResolutionOutcome::Inferred { target: symbol, .. } if symbol.id.qualified_name == target),
            "{callee}: {:?}",
            resolution.outcome
        );
    }
}

#[test]
fn renamed_dependency_imports_distinguish_modules_from_same_named_items() {
    let (_directory, analysis) = project(&[
        ("Cargo.toml", "[workspace]\nmembers=['a','b']\n"),
        (
            "a/Cargo.toml",
            "[package]\nname='a'\nversion='0.1.0'\n[dependencies]\nalias={path='../b',package='b'}\n",
        ),
        ("b/Cargo.toml", "[package]\nname='b'\nversion='0.1.0'\n"),
        ("b/src/lib.rs", "pub mod run { pub fn run() {} }"),
        (
            "a/src/lib.rs",
            "use alias::run::run as invoke; use alias::run as module_alias; fn start() { invoke(); module_alias::run(); }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 2);
    for call in calls.resolutions {
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(symbol) if symbol.id.qualified_name == "b::run::run"),
            "{:?}",
            call.outcome
        );
    }
}

#[test]
fn cyclic_missing_and_conditional_imports_do_not_invent_targets() {
    let (_directory, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "mod a { pub use crate::b::go; } mod b { pub use crate::a::go; } use a::go; use crate::missing::target; fn run() { go(); target(); } mod guarded { #[cfg(feature = \"selected\")] use crate::run as chosen; #[cfg(not(feature = \"selected\"))] fn chosen() {} fn test() { chosen(); } }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 3);
    assert!(
        calls
            .resolutions
            .iter()
            .all(|r| matches!(r.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}

#[test]
fn invalid_function_capture_does_not_fall_back_to_an_exact_module_target() {
    // rustc rejects this with E0434. A syntax-only report must not turn the
    // illegal capture into a confidently resolved call to the module function.
    let file = parse(b"fn target() {} fn outer(target: fn()) { fn inner() { target(); } }");
    assert_eq!(file.facts.calls.len(), 1);
    assert_eq!(file.facts.calls[0].form, CallForm::Functor);
}

#[test]
fn receiver_annotation_does_not_leak_past_a_shadowing_binding() {
    let (_directory, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "struct Worker; impl Worker { fn run(&self) {} } struct Other; impl Other { fn run(&self) {} } fn unknown() -> Other { Other } fn inspect(worker: &Worker) { worker.run(); let worker = unknown(); worker.run(); }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let methods = calls
        .resolutions
        .iter()
        .filter(|r| r.reference.callee == "worker.run")
        .collect::<Vec<_>>();
    assert_eq!(methods.len(), 2);
    assert!(matches!(
        methods[0].outcome,
        CallResolutionOutcome::Inferred { .. }
    ));
    assert!(matches!(
        methods[1].outcome,
        CallResolutionOutcome::Unresolved(_)
    ));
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

#[test]
fn nested_items_resolve_in_nearest_lexical_scope() {
    let (_dir, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "pub fn target() -> i32 { 1 }\npub fn outer() -> i32 { fn target() -> i32 { 9 } fn inner() -> i32 { target() } inner() }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let call = calls
        .resolutions
        .iter()
        .find(|call| call.source.id.qualified_name == "demo::outer::inner")
        .unwrap();
    assert!(
        matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "demo::outer::target"),
        "{:?}",
        call.outcome
    );
}

#[test]
fn missing_imports_do_not_become_exact_ancestor_dependencies() {
    let (_dir, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "use crate::does_not_exist; mod worker; use crate::worker::run; use crate::worker::missing;",
        ),
        ("src/worker.rs", "pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    for resolution in &dependencies.resolutions {
        if let Some(import) = resolution.reference.as_import() {
            let name = import.module.as_deref().unwrap();
            if name.ends_with("missing") || name.ends_with("does_not_exist") {
                assert!(
                    matches!(
                        resolution.outcome,
                        DependencyResolutionOutcome::Unresolved { .. }
                    ),
                    "{resolution:?}"
                );
            } else if name.ends_with("run") {
                assert!(
                    matches!(resolution.outcome, DependencyResolutionOutcome::Exact(_)),
                    "{resolution:?}"
                );
            }
        }
    }
}

#[test]
fn absent_declared_module_and_unlinked_glob_never_create_root_cycles() {
    for files in [
        vec![
            ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
            ("src/lib.rs", "mod missing; use crate::missing::*;"),
        ],
        vec![("fixture.rs", "mod missing; use crate::missing::*;")],
    ] {
        let (_directory, analysis) = project(&files);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        assert!(
            dependencies.resolutions.iter().all(|resolution| !matches!(
                resolution.outcome,
                DependencyResolutionOutcome::Exact(_)
            )),
            "{:?}",
            dependencies.resolutions
        );
    }
}

#[test]
fn prelude_fallback_obeys_source_and_module_context() {
    // Deliberately unresolved snippets check abstention; they are syntax facts,
    // not compiler-valid positive examples (those live in the labeled corpus).
    for source in [
        "#![no_implicit_prelude]\nfn run() { Some(1); Vec::new(); }",
        "#[no_implicit_prelude] mod m { pub fn run() { Some(1); Vec::new(); } }",
        "mod m { #![no_implicit_prelude] mod child { fn run() { Some(1); Vec::new(); } } }",
        "#![cfg_attr(feature = \"bare\", no_std)]\nfn run() { Some(1); Vec::new(); }",
        "struct Vec; fn run() { Vec::new(); }",
        "extern crate missing as Vec; fn run() { Vec::new(); }",
        "type Vec<T> = T; fn run() { Vec::new(); }",
        "use missing::Some; fn run() { Some(1); }",
        "use missing::*; fn run() { Some(1); Vec::new(); }",
        "fn run() { use missing::Some; Some(1); }",
    ] {
        let (_directory, analysis) = project(&[
            ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
            ("src/lib.rs", source),
        ]);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        assert!(!calls.resolutions.is_empty(), "{source}");
        assert!(
            calls.resolutions.iter().all(|call| matches!(
                call.outcome,
                CallResolutionOutcome::Unresolved(_) | CallResolutionOutcome::Unavailable(_)
            )),
            "{source}: {:?}",
            calls.resolutions
        );
    }
}

#[test]
fn crate_attributes_propagate_to_linked_files_without_reading_source_again() {
    let (directory, analysis) = project(&[
        ("Cargo.toml", "[package]\nname='demo'\nversion='0.1.0'\n"),
        (
            "src/lib.rs",
            "#![no_std]\nmod child; #[no_implicit_prelude] mod disabled;",
        ),
        ("src/child.rs", "fn run() { Some(1); Vec::new(); }"),
        ("src/disabled.rs", "fn run() { Some(1); }"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    std::fs::remove_file(directory.path().join("src/lib.rs")).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 3);
    for call in calls.resolutions {
        if call.source.id.qualified_name == "demo::child::run" && call.reference.callee == "Some" {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::External(_)),
                "{call:?}"
            );
        } else {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            );
        }
    }
}

#[test]
fn unlinked_files_do_not_assume_a_crate_prelude() {
    let (_directory, analysis) = project(&[("loose.rs", "fn run() { Some(1); Vec::new(); }")]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 2);
    assert!(
        calls
            .resolutions
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}

#[test]
fn cargo_dependency_kinds_and_activation_do_not_leak_between_targets() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\n[dependencies]\nnormal={path='normal'}\nopt={path='normal', optional=true}\n[dev-dependencies]\ndev={path='dev'}\n[build-dependencies]\nbuild={path='build'}\n[target.'cfg(unix)'.dependencies]\nplatform={path='normal'}\n",
        ),
        (
            "src/lib.rs",
            "use normal::run as n; use dev::run as d; use build::run as b; use opt::run as o; use platform::run as p; fn run() { n(); d(); b(); o(); p(); }",
        ),
        ("tests/integration.rs", "use dev::run; fn test() { run(); }"),
        (
            "build.rs",
            "use build::run as b; use normal::run as n; fn main() { b(); n(); }",
        ),
        (
            "normal/Cargo.toml",
            "[package]\nname='normal'\nversion='0.1.0'\n",
        ),
        ("normal/src/lib.rs", "pub fn run() {}"),
        ("dev/Cargo.toml", "[package]\nname='dev'\nversion='0.1.0'\n"),
        ("dev/src/lib.rs", "pub fn run() {}"),
        (
            "build/Cargo.toml",
            "[package]\nname='build'\nversion='0.1.0'\n",
        ),
        ("build/src/lib.rs", "pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    for resolution in &dependencies.resolutions {
        let Some(import) = resolution.reference.as_import() else {
            continue;
        };
        let requested = import.module.as_deref().unwrap();
        let source = resolution.source_path.to_str().unwrap();
        if (source == "src/lib.rs" && requested == "normal::run")
            || (source == "tests/integration.rs" && requested == "dev::run")
            || (source == "build.rs" && requested == "build::run")
        {
            assert!(
                matches!(resolution.outcome, DependencyResolutionOutcome::Exact(_)),
                "{resolution:?}"
            );
        } else if (source == "src/lib.rs" && requested == "build::run") || source == "build.rs" {
            assert!(
                matches!(
                    resolution.outcome,
                    DependencyResolutionOutcome::Unresolved { .. }
                ),
                "{resolution:?}"
            );
        } else {
            assert!(
                matches!(
                    resolution.outcome,
                    DependencyResolutionOutcome::ContextDependent { .. }
                ),
                "{resolution:?}"
            );
        }
    }
    let calls = resolve_rust_calls(&analysis, &dependencies);
    for call in calls.resolutions {
        if (call.source_path.to_str() == Some("src/lib.rs") && call.reference.callee == "n")
            || call.source_path.to_str() == Some("tests/integration.rs")
            || (call.source_path.to_str() == Some("build.rs") && call.reference.callee == "b")
        {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Exact(_)),
                "{call:?}"
            );
        } else {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            );
        }
    }
}

#[test]
fn inherited_optional_and_missing_library_dependencies_retain_uncertainty() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers=['app','dep']\n[workspace.dependencies]\nrenamed={path='dep',package='dep'}\n",
        ),
        (
            "app/Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\n[dependencies]\nrenamed={workspace=true,optional=true}\nmissing={path='../only_bin'}\n",
        ),
        (
            "app/src/lib.rs",
            "use renamed::run as optional; use missing::run; fn check() { optional(); run(); }",
        ),
        ("dep/Cargo.toml", "[package]\nname='dep'\nversion='0.1.0'\n"),
        ("dep/src/lib.rs", "pub fn run() {}"),
        (
            "only_bin/Cargo.toml",
            "[package]\nname='missing'\nversion='0.1.0'\n",
        ),
        ("only_bin/src/main.rs", "fn main() {} pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    for resolution in &dependencies.resolutions {
        if resolution.reference.as_import().unwrap().module.as_deref() == Some("renamed::run") {
            assert!(matches!(
                resolution.outcome,
                DependencyResolutionOutcome::ContextDependent { .. }
            ));
        } else {
            assert!(matches!(
                resolution.outcome,
                DependencyResolutionOutcome::Unresolved { .. }
            ));
        }
    }
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert!(
        calls
            .resolutions
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}

#[test]
fn scoped_cargo_fixture_compiles_and_runs_without_network_dependencies() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnormal={path='normal'}\n[dev-dependencies]\ndev={path='dev'}\n[build-dependencies]\nbuild={path='build'}\n",
        ),
        (
            "src/lib.rs",
            "use normal::value; pub fn answer() -> u8 { value() }",
        ),
        (
            "tests/integration.rs",
            "use dev::value; #[test] fn check() { assert_eq!(value(), 2); assert_eq!(demo::answer(), 1); }",
        ),
        (
            "build.rs",
            "use build::value; fn main() { assert_eq!(value(), 3); }",
        ),
        (
            "normal/Cargo.toml",
            "[package]\nname='normal'\nversion='0.1.0'\n",
        ),
        ("normal/src/lib.rs", "pub fn value() -> u8 { 1 }"),
        ("dev/Cargo.toml", "[package]\nname='dev'\nversion='0.1.0'\n"),
        ("dev/src/lib.rs", "pub fn value() -> u8 { 2 }"),
        (
            "build/Cargo.toml",
            "[package]\nname='build'\nversion='0.1.0'\n",
        ),
        ("build/src/lib.rs", "pub fn value() -> u8 { 3 }"),
    ]);
    let output = std::process::Command::new("cargo")
        .args(["test", "--offline", "--quiet"])
        .current_dir(directory.path())
        .env("CARGO_TARGET_DIR", directory.path().join("target"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert_eq!(dependencies.resolutions.len(), 3);
    assert!(
        dependencies
            .resolutions
            .iter()
            .all(|resolution| matches!(resolution.outcome, DependencyResolutionOutcome::Exact(_)))
    );
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert!(calls.resolutions.iter().any(|call| matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "normal::value")));
}

#[test]
fn outside_dependency_paths_do_not_collapse_onto_repository_packages() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\n[dependencies]\nother={path='../other'}\n",
        ),
        ("src/lib.rs", "use other::run; pub fn check() { run(); }"),
        (
            "other/Cargo.toml",
            "[package]\nname='other'\nversion='0.1.0'\n",
        ),
        ("other/src/lib.rs", "pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert_eq!(dependencies.resolutions.len(), 1);
    assert!(matches!(
        dependencies.resolutions[0].outcome,
        DependencyResolutionOutcome::Unresolved { .. }
    ));
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 1);
    assert!(matches!(
        calls.resolutions[0].outcome,
        CallResolutionOutcome::Unresolved(_)
    ));
}

#[test]
fn qualified_dependency_calls_use_owned_namespace_evidence() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers=['app','dep']\n[workspace.package]\nedition='2024'\n",
        ),
        (
            "app/Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\nedition.workspace=true\n[dependencies]\nrenamed={path='../dep',package='dep'}\noptional={path='../dep',package='dep',optional=true}\nwrong={path='../dep',package='wrong'}\n[build-dependencies]\nbuilder={path='../dep',package='dep'}\n",
        ),
        (
            "app/src/lib.rs",
            "pub fn run() { renamed::run(); ::renamed::run(); optional::run(); builder::run(); undeclared::run(); wrong::run(); } mod shadow { struct renamed; fn check() { renamed::run(); } }",
        ),
        ("dep/Cargo.toml", "[package]\nname='dep'\nversion='0.1.0'\n"),
        ("dep/src/lib.rs", "pub fn run() {}"),
        (
            "undeclared/Cargo.toml",
            "[package]\nname='undeclared'\nversion='0.1.0'\n",
        ),
        ("undeclared/src/lib.rs", "pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    assert!(
        dependencies.resolutions.is_empty(),
        "qualified calls must not invent written import edges"
    );
    assert!(!dependencies.namespace_bindings.is_empty());
    std::fs::remove_file(directory.path().join("app/Cargo.toml")).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 7);
    for call in calls.resolutions {
        if call.source.id.qualified_name == "app::run"
            && matches!(
                call.reference.callee.as_str(),
                "renamed::run" | "::renamed::run"
            )
        {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "dep::run"),
                "{call:?}"
            );
        } else {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            );
        }
    }
}

#[test]
fn implicit_dependency_names_respect_edition_and_module_prelude_controls() {
    for (edition, source) in [
        ("2015", "fn run() { dep::run(); }"),
        ("2024", "#![no_implicit_prelude]\nfn run() { dep::run(); }"),
        (
            "2024",
            "mod child { #![no_implicit_prelude] fn run() { dep::run(); } }",
        ),
    ] {
        let manifest = format!(
            "[package]\nname='app'\nversion='0.1.0'\nedition='{edition}'\n[dependencies]\ndep={{path='dep'}}\n"
        );
        let (_directory, analysis) = project(&[
            ("Cargo.toml", &manifest),
            ("src/lib.rs", source),
            ("dep/Cargo.toml", "[package]\nname='dep'\nversion='0.1.0'\n"),
            ("dep/src/lib.rs", "pub fn run() {}"),
        ]);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        assert_eq!(calls.resolutions.len(), 1);
        assert!(
            matches!(
                calls.resolutions[0].outcome,
                CallResolutionOutcome::Unresolved(_)
            ),
            "{:?}",
            calls.resolutions
        );
    }
}

#[test]
fn renamed_qualified_calls_and_implicit_own_library_compile_and_run() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nrenamed={path='dep',package='dep'}\n",
        ),
        ("src/lib.rs", "pub fn answer() -> u8 { renamed::value() }"),
        (
            "src/main.rs",
            "fn main() { let a = app::answer(); let b = ::renamed::value(); assert_eq!(a, b); }",
        ),
        ("dep/Cargo.toml", "[package]\nname='dep'\nversion='0.1.0'\n"),
        ("dep/src/lib.rs", "pub fn value() -> u8 { 7 }"),
    ]);
    let output = std::process::Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(directory.path())
        .env("CARGO_TARGET_DIR", directory.path().join("target"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    for call in calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee.contains("::"))
    {
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Exact(_)),
            "{call:?}"
        );
    }
    assert_eq!(
        calls
            .resolutions
            .iter()
            .filter(|call| matches!(call.outcome, CallResolutionOutcome::Exact(_)))
            .count(),
        3
    );
}

#[test]
fn implicit_standard_namespaces_require_actual_availability() {
    for source in [
        "#![no_std]\nfn run() { std::vec::Vec::new(); ::std::vec::Vec::new(); }",
        "fn run() { alloc::boxed::Box::new(1); ::alloc::boxed::Box::new(1); }",
        "#![no_std]\nfn run(value: &::std::string::String) { value.clear(); }",
        "fn run(value: &::alloc::string::String) { value.clear(); }",
        "#![no_implicit_prelude]\nfn run() { core::hint::black_box(1); }",
    ] {
        let (_directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", source),
        ]);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        assert!(!calls.resolutions.is_empty());
        assert!(
            calls
                .resolutions
                .iter()
                .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_))),
            "{source}: {:?}",
            calls.resolutions
        );
    }
}

#[test]
fn block_local_items_do_not_leak_and_nearest_visible_duplicate_wins() {
    let source = "fn target()->u8 { 1 }\nfn run() {\n fn target()->u8 { 2 }\n let _ = target();\n { fn target()->u8 { 3 }\n   let _ = target();\n }\n let _ = target();\n}\nfn other() { let _ = target(); }\n";
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/lib.rs", source),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 4);
    for call in calls.resolutions {
        let expected_line = match call.reference.span.start.line {
            4 | 8 => 3,
            6 => 5,
            10 => 1,
            other => panic!("unexpected call {other}"),
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.span.start.line == expected_line),
            "{call:?}"
        );
    }
}

#[test]
fn blocks_restore_module_items_across_closures_and_hoisted_declarations() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/block_scopes.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "target")
    {
        checked += 1;
        let expected = if call.reference.span.start.line == 5 {
            "demo@bin::run::target"
        } else {
            "demo@bin::target"
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == expected),
            "{call:?}"
        );
    }
    assert_eq!(checked, 4);
}

#[test]
fn shared_target_files_do_not_share_block_visibility_between_crates() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[lib]\npath='src/shared.rs'\n[[bin]]\nname='tool'\npath='src/shared.rs'\n",
        ),
        (
            "src/shared.rs",
            "pub fn run() { fn target() {} app::run::target(); } fn main() {}",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 2);
    assert!(
        calls
            .resolutions
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_))),
        "{:?}",
        calls.resolutions
    );
}

#[test]
fn local_imports_restore_outer_names_and_yield_to_nearer_items() {
    let source = "fn target() {}\nmod other { pub fn target() {} }\nfn run() {\n use crate::other::target;\n { fn target() {}\n   target();\n }\n target();\n}\nfn outside() { target(); }\n";
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/lib.rs", source),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 3);
    for call in calls.resolutions {
        let expected = match call.reference.span.start.line {
            6 => "demo::run::target",
            8 => "demo::other::target",
            10 => "demo::target",
            line => panic!("unexpected {line}"),
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == expected),
            "{call:?}"
        );
    }
}

#[test]
fn uncertain_local_imports_block_false_outer_targets_only_within_their_region() {
    for import in [
        "use missing::target;",
        "use crate::other::*;",
        "#[cfg(feature=\"alternate\")] use crate::other::target;",
    ] {
        let source = format!(
            "fn target() {{}}\nmod other {{ pub fn target() {{}} }}\nfn run() {{\n {{ {import}\n target(); }}\n target();\n}}\n"
        );
        let (_directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", &source),
        ]);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        assert_eq!(calls.resolutions.len(), 2);
        for call in calls.resolutions {
            if call.reference.span.start.line == 5 {
                assert!(
                    matches!(
                        call.outcome,
                        CallResolutionOutcome::Unresolved(_)
                            | CallResolutionOutcome::Unavailable(_)
                    ),
                    "{call:?}"
                );
            } else {
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "demo::target"),
                    "{call:?}"
                );
            }
        }
    }
}

#[test]
fn missing_local_import_regions_do_not_become_outer_exact_targets() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/lib.rs",
            "fn target() {} mod other { pub fn target() {} } fn run() { { use crate::other::target; target(); } target(); } fn outside() { target(); }",
        ),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts.lexical_scopes.clear();
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 3);
    for call in calls.resolutions {
        if call.source.id.qualified_name == "demo::outside" {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "demo::target")
            );
        } else {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            );
        }
    }
}

#[test]
fn missing_import_owner_does_not_restore_a_prelude_claim() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/lib.rs", "fn run() { use missing::Some; Some(1); }"),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts.lexical_scopes.clear();
            for reference in &mut file.facts.dependencies {
                if let DependencyReference::Import(import) = reference {
                    import.enclosing_symbol = None;
                }
            }
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 1);
    assert!(
        matches!(
            calls.resolutions[0].outcome,
            CallResolutionOutcome::Unresolved(_)
        ),
        "{:?}",
        calls.resolutions
    );
}

#[test]
fn local_type_aliases_stop_shadowing_after_their_block() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/type_aliases.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let source = include_str!("fixtures/type_aliases.rs");
    let mut checked = 0;
    for call in calls.resolutions {
        if call.reference.callee != "Worker::new" {
            continue;
        }
        checked += 1;
        let line = source
            .lines()
            .nth(call.reference.span.start.line - 1)
            .unwrap();
        if line.contains("before-local-alias") || line.contains("after-local-alias") {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "demo@bin::Worker::new"),
                "{call:?}"
            );
        } else {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Other::new"),
                "{call:?}"
            );
        }
    }
    assert_eq!(checked, 4);
}

#[test]
fn local_alias_targets_use_declaration_context_and_follow_scoped_chains() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/type_aliases.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in calls.resolutions {
        if !matches!(
            call.reference.callee.as_str(),
            "Alias::new" | "Chain::new" | "FromImport::new"
        ) {
            continue;
        }
        checked += 1;
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Other::new"),
            "{call:?}"
        );
    }
    assert_eq!(checked, 3);
}

#[test]
fn cyclic_and_generic_local_aliases_do_not_invent_targets() {
    for aliases in [
        "type A = B; type B = A;",
        "type A<T> = T;",
        "#[cfg(feature=\"alternate\")] type A = Target;",
    ] {
        let source = format!(
            "struct Target; impl Target {{ fn new() {{}} }} fn run() {{ {aliases} A::new(); }}"
        );
        let (_directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", &source),
        ]);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        assert_eq!(calls.resolutions.len(), 1);
        assert!(
            matches!(
                calls.resolutions[0].outcome,
                CallResolutionOutcome::Unresolved(_)
            ),
            "{:?}",
            calls.resolutions[0]
        );
    }
}

#[test]
fn missing_regions_do_not_expand_local_aliases_as_module_aliases() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/type_aliases.rs")),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts.lexical_scopes.clear();
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| {
            matches!(
                call.reference.callee.as_str(),
                "Worker::new" | "Alias::new" | "Chain::new" | "FromImport::new"
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 7);
    for call in affected {
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{call:?}"
        );
    }
}

#[test]
fn receiver_annotations_resolve_from_their_written_origin() {
    compile_and_run_fixture("receiver_origins.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/receiver_origins.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in calls.resolutions {
        if !matches!(
            call.reference.callee.as_str(),
            "worker.value" | "aliased.value"
        ) {
            continue;
        }
        checked += 1;
        let expected = if call.source.id.qualified_name == "demo@bin::inspect" {
            "demo@bin::Worker::value"
        } else {
            "demo@bin::main::Worker::value"
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == expected && target.span.start.line == if call.source.id.qualified_name == "demo@bin::inspect" { 3 } else { 13 }),
            "{call:?}"
        );
    }
    assert_eq!(checked, 4);
}

#[test]
fn missing_receiver_annotation_origins_do_not_guess_module_types() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/receiver_origins.rs")),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            for call in &mut file.facts.calls {
                call.receiver_type_span = None;
            }
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.receiver_type_hint.is_some())
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 4);
    for call in affected {
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Unresolved(reason) if reason.contains("origin is missing")),
            "{call:?}"
        );
    }
}

#[test]
fn missing_symbol_regions_do_not_choose_local_receiver_targets() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/receiver_origins.rs")),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts.lexical_scopes.clear();
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.receiver_type_hint.is_some())
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 4);
    for call in affected {
        assert!(
            matches!(
                &call.outcome,
                CallResolutionOutcome::Unresolved(_) | CallResolutionOutcome::Ambiguous(_)
            ),
            "{call:?}"
        );
    }
}

#[test]
fn unknown_local_regions_preserve_unrelated_module_calls() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/lib.rs",
            "fn target() {} fn run() { { fn target() {} target(); } target(); } fn outside() { target(); }",
        ),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts.lexical_scopes.clear();
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 3);
    for call in calls.resolutions {
        if call.source.id.qualified_name == "demo::outside" {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "demo::target"),
                "{call:?}"
            );
        } else {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Unresolved(reason) if reason.contains("lexical scope evidence is missing")),
                "{call:?}"
            );
        }
    }
}

#[test]
fn struct_literal_receivers_retain_their_written_type_origin() {
    compile_and_run_fixture("literal_receivers.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/literal_receivers.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in calls.resolutions {
        if !call.reference.callee.ends_with(".read") {
            continue;
        }
        checked += 1;
        let line = if call.reference.callee == "local.read" {
            13
        } else {
            3
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == line && target.id.qualified_name.ends_with("Worker::read")),
            "{call:?}"
        );
    }
    assert_eq!(checked, 4);
}

#[test]
fn initializer_evidence_does_not_override_annotations_or_guess_factory_returns() {
    let file = parse(b"struct Worker {} trait Read { fn read(&self); } impl Read for Worker { fn read(&self) {} } impl Worker { fn new() -> Self { Self {} } } fn run() { let coerced: &dyn Read = &Worker {}; coerced.read(); let factory = Worker::new(); factory.read(); }");
    let receivers = file
        .facts
        .calls
        .iter()
        .filter(|call| matches!(call.callee.as_str(), "coerced.read" | "factory.read"))
        .collect::<Vec<_>>();
    assert_eq!(receivers.len(), 2);
    for call in receivers {
        assert!(call.receiver_type_hint.is_none(), "{call:?}");
    }
}

#[test]
fn lifetime_only_receiver_arguments_preserve_nominal_targets() {
    compile_and_run_fixture("lifetime_receivers.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/lifetime_receivers.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in calls.resolutions {
        if !call.reference.callee.ends_with(".read") {
            continue;
        }
        checked += 1;
        if call.source.id.qualified_name == "demo@bin::terminal" {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Wrapped::read" && target.span.start.line == 29),
                "{call:?}"
            );
        } else {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Cell::read" && target.span.start.line == 3),
                "{call:?}"
            );
        }
    }
    assert_eq!(checked, 7);
}

#[test]
fn type_and_const_receiver_arguments_are_not_erased() {
    let file = parse(b"struct Wrap<T>(T); struct Array<const N: usize>; struct Mixed<'a, T>(&'a T); fn run(a: &Wrap<bool>, b: &Array<3>, c: &Mixed<'_, u8>) { a.read(); b.read(); c.read(); }");
    assert_eq!(file.facts.calls.len(), 3);
    for call in file.facts.calls {
        assert!(call.receiver_type_hint.is_none(), "{call:?}");
    }
}

#[test]
fn lifetime_aliases_preserve_written_targets_and_reject_type_parameters() {
    let file = parse(b"struct Cell<'a>(&'a u8); type Alias<'a> = Cell<'a>; type Generic<T> = T; type Sized<const N: usize> = [u8; N];");
    assert_eq!(file.facts.using_references.len(), 3);
    assert!(file.facts.using_references[0].complete);
    assert_eq!(file.facts.using_references[0].target, "Cell<'a>");
    assert!(!file.facts.using_references[1].complete);
    assert!(!file.facts.using_references[2].complete);
}

#[test]
fn cyclic_lifetime_aliases_do_not_establish_receiver_targets() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/lib.rs",
            "type A<'a> = B<'a>; type B<'a> = A<'a>; fn run(value: &A<'_>) { value.read(); }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 1);
    assert!(
        matches!(
            calls.resolutions[0].outcome,
            CallResolutionOutcome::Unresolved(_)
        ),
        "{:?}",
        calls.resolutions[0]
    );
}

#[test]
fn self_calls_keep_their_implementation_owner() {
    compile_and_run_fixture("implementation_owners.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/implementation_owners.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "Self::work")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 2);
    for call in affected {
        let line = if call.reference.span.start.line == 5 {
            3
        } else {
            9
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.span.start.line == line),
            "{call:?}"
        );
    }
}

#[test]
fn conflicting_implementation_evidence_does_not_select_a_target() {
    for variant in 0..5 {
        let conflicting = variant != 0;
        for reverse in [false, true] {
            let (_directory, mut analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
                ),
                (
                    "src/main.rs",
                    include_str!("fixtures/implementation_owners.rs"),
                ),
            ]);
            for run in &mut analysis.analyzers {
                for file in &mut run.files {
                    let mut duplicates = file.facts.type_implementations.clone();
                    if conflicting {
                        for implementation in &mut duplicates {
                            match variant {
                                1 => implementation.complete = false,
                                2 => implementation.target = "Other".to_owned(),
                                3 => implementation.parameters.push("T".to_owned()),
                                _ => implementation.interface = Some("Other".to_owned()),
                            }
                        }
                    }
                    file.facts.type_implementations.extend(duplicates);
                    if reverse {
                        file.facts.type_implementations.reverse();
                    }
                }
            }
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let affected = calls
                .resolutions
                .iter()
                .filter(|call| call.reference.callee == "Self::work")
                .collect::<Vec<_>>();
            assert_eq!(affected.len(), 2);
            for call in affected {
                if conflicting {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                        "{call:?}"
                    );
                } else {
                    let line = if call.reference.span.start.line == 5 {
                        3
                    } else {
                        9
                    };
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.span.start.line == line),
                        "{call:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn implementation_evidence_retains_parameters_constraints_and_interface() {
    let source = "impl<'a, T: Copy, const N: usize> Read for Buffer<'a, T, N> where T: Send {} #[cfg(feature=\"optional\")] impl Buffer<'static, u8, 3> {}";
    let file = parse(source.as_bytes());
    assert_eq!(file.facts.type_implementations.len(), 2);
    let implementation = &file.facts.type_implementations[0];
    assert_eq!(implementation.target, "Buffer<'a, T, N>");
    assert_eq!(implementation.interface.as_deref(), Some("Read"));
    assert_eq!(
        implementation.parameters,
        ["'a", "T: Copy", "const N: usize"]
    );
    assert_eq!(implementation.constraints.as_deref(), Some("where T: Send"));
    assert!(implementation.complete);
    assert!(
        source[implementation.span.start_byte..implementation.span.end_byte].starts_with("impl<'a")
    );
    assert!(!file.facts.type_implementations[1].complete);
}

#[test]
fn absent_implementation_evidence_keeps_specialized_self_calls_unresolved() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/implementation_owners.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let complete = resolve_rust_calls(&analysis, &dependencies);
    let known: Vec<_> = complete
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "Self::work")
        .collect();
    assert_eq!(known.len(), 2);
    assert!(
        known
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Exact(_)))
    );
    // Without implementation identity, a formatted owner cannot establish even
    // a complete set of Self candidates.
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts.type_implementations.clear();
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "Self::work")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 2);
    for call in affected {
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{call:?}"
        );
    }
}

#[test]
fn trait_self_paths_prefer_applicable_written_inherent_methods() {
    compile_and_run_fixture("trait_self_precedence.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/trait_self_precedence.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "Self::work")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 3);
    for call in affected {
        let line = match call.reference.span.start.line {
            7 => 2,
            14 => 12,
            _ => 18,
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.span.start.line == line),
            "{call:?}"
        );
    }
}

#[test]
fn trait_self_lookup_does_not_ignore_missing_or_generic_applicability() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/trait_self_precedence.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let complete_calls = resolve_rust_calls(&analysis, &dependencies);
    let fallback = complete_calls
        .resolutions
        .iter()
        .find(|call| {
            call.reference.callee == "Self::work"
                && call.source.id.qualified_name.contains("<Other as Read>")
        })
        .unwrap();
    assert!(matches!(fallback.outcome, CallResolutionOutcome::Exact(_)));
    // Dropping an implementation also drops its transformation evidence. A
    // different written owner can no longer prove the method irrelevant.
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts
                .type_implementations
                .retain(|implementation| implementation.interface.is_some());
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    for call in calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "Self::work")
    {
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{call:?}"
        );
    }
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/lib.rs",
            "struct Wrap<T>(T); trait Read { fn work(); fn run(); } impl Wrap<u8> { fn work() {} } impl Read for Wrap<u16> { fn work() {} fn run() { Self::work(); } }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 1);
    assert!(
        matches!(
            calls.resolutions[0].outcome,
            CallResolutionOutcome::Unresolved(_)
        ),
        "{:?}",
        calls.resolutions[0]
    );
}

#[test]
fn member_self_lookup_checks_initial_receiver_before_trait_owner() {
    compile_and_run_fixture("member_self_precedence.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/member_self_precedence.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.receiver.as_deref() == Some("self"))
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 15);
    for call in affected {
        let definition = [
            (8, 4),
            (16, 14),
            (25, 21),
            (34, 30),
            (43, 41),
            (51, 47),
            (61, 56),
            (72, 68),
            (81, 77),
            (90, 88),
            (98, 96),
            (107, 103),
            (116, 112),
            (124, 120),
            (133, 129),
        ]
        .into_iter()
        .find_map(|(site, target)| (site == call.reference.span.start.line).then_some(target))
        .expect("Unexpected self call site");
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == definition),
            "{call:?}"
        );
    }
}

#[test]
fn member_self_precedence_requires_written_receiver_signatures() {
    for inherent_only in [false, true] {
        let (_directory, mut analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            (
                "src/main.rs",
                include_str!("fixtures/member_self_precedence.rs"),
            ),
        ]);
        for run in &mut analysis.analyzers {
            for file in &mut run.files {
                for symbol in &mut file.facts.symbols {
                    if !inherent_only || !symbol.qualified_name.contains('<') {
                        symbol.callable_signature = None;
                    }
                }
            }
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let affected = calls
            .resolutions
            .iter()
            .filter(|call| call.reference.receiver.as_deref() == Some("self"))
            .collect::<Vec<_>>();
        assert_eq!(affected.len(), 15);
        assert!(
            affected
                .iter()
                .all(|call| matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)))
        );
    }
}

#[test]
fn captured_self_requires_an_enclosing_method_record() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/member_self_precedence.rs"),
        ),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            file.facts.symbols.retain(|symbol| symbol.name != "run");
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| {
            call.reference.receiver.as_deref() == Some("self")
                && call.source.id.kind == SymbolKind::Lambda
        })
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 6);
    assert!(
        affected
            .iter()
            .all(|call| matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}

#[test]
fn absent_parameter_name_does_not_prove_an_associated_function() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/member_self_precedence.rs"),
        ),
    ]);
    let mut removed = 0;
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            for symbol in &mut file.facts.symbols {
                if symbol.qualified_name == "Argument::work" {
                    symbol.callable_signature.as_mut().unwrap().parameters[0].name = None;
                    removed += 1;
                }
            }
        }
    }
    assert_eq!(removed, 1);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let call = calls
        .resolutions
        .iter()
        .find(|call| call.reference.span.start.line == 98)
        .unwrap();
    assert!(
        matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
        "{call:?}"
    );
}

#[test]
fn parameter_only_implementations_supply_self_candidates() {
    compile_and_run_fixture("parameter_implementations.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/parameter_implementations.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "Self::work")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 11);
    for call in affected {
        let definition = [
            (8, 4),
            (16, 12),
            (24, 20),
            (32, 30),
            (40, 38),
            (48, 44),
            (73, 69),
            (81, 79),
            (90, 86),
            (98, 94),
            (106, 102),
        ]
        .into_iter()
        .find_map(|(site, target)| (site == call.reference.span.start.line).then_some(target))
        .expect("Unexpected implementation call");
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.span.start.line == definition),
            "{call:?}"
        );
    }
}

#[test]
fn default_application_requires_consistent_declaration_evidence() {
    for variant in 0..8 {
        for reverse in [false, true] {
            let (_directory, mut analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
                ),
                (
                    "src/main.rs",
                    include_str!("fixtures/parameter_implementations.rs"),
                ),
            ]);
            for run in &mut analysis.analyzers {
                for file in &mut run.files {
                    let declarations = &mut file.facts.generic_declarations;
                    match variant {
                        0 => declarations.extend(declarations.clone()),
                        1 => declarations.clear(),
                        2 => declarations.iter_mut().for_each(|d| d.complete = false),
                        3 => {
                            let mut conflicting = declarations.clone();
                            conflicting.iter_mut().for_each(|d| d.complete = false);
                            declarations.extend(conflicting);
                        }
                        4 => declarations.iter_mut().for_each(|d| d.span.end_byte += 1),
                        5 => {
                            for declaration in declarations.iter_mut() {
                                for parameter in &mut declaration.parameters {
                                    if parameter.default.is_some() {
                                        parameter.default = Some("Unknown".to_owned());
                                    }
                                }
                            }
                        }
                        6 => declarations
                            .iter_mut()
                            .flat_map(|d| &mut d.parameters)
                            .for_each(|p| {
                                p.kind = codegraide_core::GenericParameterKind::Lifetime;
                            }),
                        _ => declarations
                            .iter_mut()
                            .for_each(|d| d.constraints = Some("where T: Copy".to_owned())),
                    }
                    if reverse {
                        declarations.reverse();
                    }
                }
            }
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let affected = calls
                .resolutions
                .iter()
                .filter(|call| {
                    call.reference.callee == "Self::work" && call.reference.span.start.line > 66
                })
                .collect::<Vec<_>>();
            assert_eq!(affected.len(), 5);
            for call in affected {
                if variant == 0 {
                    let definition = [(73, 69), (81, 79), (90, 86), (98, 94), (106, 102)]
                        .into_iter()
                        .find_map(|(site, target)| {
                            (site == call.reference.span.start.line).then_some(target)
                        })
                        .unwrap();
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.span.start.line == definition),
                        "{call:?}"
                    );
                } else {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                        "variant {variant}: {call:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn reference_argument_aliases_check_applicability_and_receiver_shape() {
    compile_and_run_fixture("reference_aliases.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/reference_aliases.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee.ends_with("read"))
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 5);
    for call in affected {
        let line = if call.reference.span.start.line == 21 {
            18
        } else if call.reference.span.start.line == 29 {
            26
        } else if call.reference.span.start.line == 15 {
            12
        } else {
            3
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == line),
            "{call:?}"
        );
    }
}

#[test]
fn applied_alias_member_calls_require_annotation_evidence() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/reference_aliases.rs")),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            for symbol in &mut file.facts.symbols {
                if symbol.kind == SymbolKind::Function {
                    symbol.callable_signature = None;
                }
            }
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let members = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.form == codegraide_core::CallForm::Member)
        .collect::<Vec<_>>();
    assert_eq!(members.len(), 4);
    assert!(
        members
            .iter()
            .all(|call| matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}

#[test]
fn alias_evidence_conflicts_are_order_independent_and_duplicates_are_idempotent() {
    let fixture = format!(
        "{}\nstruct Other<T>(T);\nimpl<T> Other<T> {{ fn read(&self) -> u8 {{ 9 }} }}\n",
        include_str!("fixtures/reference_aliases.rs")
    );
    for (target, complete, accepted) in [
        ("Generic<&'a u8>", true, true),
        ("Other<&'a u8>", true, false),
        ("Generic<&'a u16>", true, false),
        ("Generic<&'a u8>", false, false),
    ] {
        for reverse in [false, true] {
            let (_directory, mut analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/main.rs", &fixture),
            ]);
            let mut changed = 0;
            for run in &mut analysis.analyzers {
                for file in &mut run.files {
                    let Some(original) = file
                        .facts
                        .using_references
                        .iter()
                        .find(|reference| reference.alias.as_deref() == Some("Shared"))
                        .cloned()
                    else {
                        continue;
                    };
                    let mut duplicate = original;
                    duplicate.target = target.into();
                    duplicate.complete = complete;
                    file.facts.using_references.push(duplicate);
                    if reverse {
                        file.facts.using_references.reverse();
                    }
                    changed += 1;
                }
            }
            assert_eq!(changed, 1);
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let affected = calls
                .resolutions
                .iter()
                .filter(|call| matches!(call.reference.span.start.line, 6 | 9))
                .collect::<Vec<_>>();
            assert_eq!(affected.len(), 2);
            for call in affected {
                if accepted {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Generic::read"),
                        "{call:?}"
                    );
                } else {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                        "{target} {complete} {reverse}: {call:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn imported_reference_aliases_preserve_application_evidence() {
    compile_and_run_fixture("imported_aliases.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/imported_aliases.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee.ends_with("::read"))
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 3);
    for call in affected {
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Generic::read" && target.span.start.line == 2),
            "{call:?}"
        );
    }
}

#[test]
fn imported_aliases_do_not_bypass_uncertain_declarations() {
    for reverse in [false, true] {
        let (_directory, mut analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", include_str!("fixtures/imported_aliases.rs")),
        ]);
        let mut changed = 0;
        for run in &mut analysis.analyzers {
            for file in &mut run.files {
                if let Some(mut duplicate) = file.facts.using_references.first().cloned() {
                    duplicate.complete = false;
                    file.facts.using_references.push(duplicate);
                    if reverse {
                        file.facts.using_references.reverse();
                    }
                    changed += 1;
                }
            }
        }
        assert_eq!(changed, 1);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let affected = calls
            .resolutions
            .iter()
            .filter(|call| call.reference.callee.ends_with("::read"))
            .collect::<Vec<_>>();
        assert_eq!(affected.len(), 3);
        for call in affected {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            );
        }
    }
}

#[test]
fn competing_imported_alias_and_nominal_targets_do_not_select_the_nominal_method() {
    let fixture = format!(
        "{}\npub struct Other;\nimpl Other {{ pub fn read(_: &Imported) -> u8 {{ 9 }} }}\n",
        include_str!("fixtures/imported_aliases.rs")
    );
    for conditional in [false, true] {
        for name in ["Imported", "Local"] {
            for reverse in [false, true] {
                let (_directory, mut analysis) = project(&[
                    (
                        "Cargo.toml",
                        "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
                    ),
                    ("src/main.rs", &fixture),
                ]);
                let mut changed = 0;
                for run in &mut analysis.analyzers {
                    for file in &mut run.files {
                        let Some(mut duplicate) = file
                            .facts
                            .dependencies
                            .iter()
                            .find(|reference| {
                                reference
                                    .as_import()
                                    .is_some_and(|import| import.alias.as_deref() == Some(name))
                            })
                            .cloned()
                        else {
                            continue;
                        };
                        if let DependencyReference::Import(import) = &mut duplicate {
                            import.module = Some("crate::Other".into());
                            import.context.conditional = conditional;
                        }
                        file.facts.dependencies.push(duplicate);
                        if reverse {
                            file.facts.dependencies.reverse();
                        }
                        changed += 1;
                    }
                }
                assert_eq!(changed, 1);
                let dependencies = resolve_rust_dependencies(&analysis).unwrap();
                let calls = resolve_rust_calls(&analysis, &dependencies);
                let affected = calls
                    .resolutions
                    .iter()
                    .filter(|call| call.reference.callee == format!("{name}::read"))
                    .collect::<Vec<_>>();
                assert_eq!(affected.len(), 1);
                assert!(
                    matches!(
                        &affected[0].outcome,
                        CallResolutionOutcome::Unresolved(_) | CallResolutionOutcome::Ambiguous(_)
                    ),
                    "{name} {reverse}: {:?}",
                    affected[0]
                );
            }
        }
    }
}

#[test]
fn mutable_autoref_requires_written_source_mutability() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/member_self_precedence.rs"),
        ),
    ]);
    let mut changed = 0;
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            for symbol in &mut file.facts.symbols {
                if symbol.name == "run" && symbol.qualified_name.contains("AutoMut") {
                    symbol.callable_signature.as_mut().unwrap().parameters[0].type_spelling =
                        Some("self".into());
                    changed += 1;
                }
            }
        }
    }
    assert_eq!(changed, 2);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| matches!(call.reference.span.start.line, 116 | 133))
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 2);
    assert!(
        affected
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}

#[test]
fn alias_chains_preserve_receiver_parameter_origin() {
    compile_and_run_fixture("alias_receiver_origins.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/alias_receiver_origins.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "value.read")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 1);
    assert!(
        matches!(&affected[0].outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "demo@bin::Generic::read" && target.span.start.line == 2),
        "{:?}",
        affected[0]
    );
}

#[test]
fn alias_chain_receiver_origin_requires_its_parameter_signature() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/alias_receiver_origins.rs"),
        ),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            for symbol in &mut file.facts.symbols {
                if symbol.kind == SymbolKind::Function {
                    symbol.callable_signature = None;
                }
            }
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "value.read")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 1);
    assert!(matches!(
        &affected[0].outcome,
        CallResolutionOutcome::Unresolved(_)
    ));
}

#[test]
fn namespace_evidence_merges_without_order_dependent_target_selection() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\ndep={path='dep'}\nother={path='other'}\noptional={path='optional',optional=true}\n",
        ),
        ("src/lib.rs", "pub fn run() { dep::run(); ::dep::run(); }"),
        ("dep/Cargo.toml", "[package]\nname='dep'\nversion='0.1.0'\n"),
        ("dep/src/lib.rs", "pub fn run() {}"),
        (
            "other/Cargo.toml",
            "[package]\nname='other'\nversion='0.1.0'\n",
        ),
        ("other/src/lib.rs", "pub fn run() {}"),
        (
            "optional/Cargo.toml",
            "[package]\nname='optional'\nversion='0.1.0'\n",
        ),
        ("optional/src/lib.rs", "pub fn run() {}"),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    for alternative in ["dep", "other", "optional"] {
        for reverse in [false, true] {
            let mut evidence = dependencies.clone();
            let mut duplicate = evidence
                .namespace_bindings
                .iter()
                .find(|binding| binding.name == "dep")
                .unwrap()
                .clone();
            duplicate.outcome = evidence
                .namespace_bindings
                .iter()
                .find(|binding| binding.name == alternative)
                .unwrap()
                .outcome
                .clone();
            evidence.namespace_bindings.push(duplicate);
            if reverse {
                evidence.namespace_bindings.reverse();
            }
            let calls = resolve_rust_calls(&analysis, &evidence);
            assert_eq!(calls.resolutions.len(), 2);
            for call in calls.resolutions {
                let correct = match alternative {
                    "dep" => {
                        matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "dep::run")
                    }
                    "other" => {
                        matches!(&call.outcome, CallResolutionOutcome::Ambiguous(targets) if targets.len() == 2)
                    }
                    _ => matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                };
                assert!(correct, "{alternative} {reverse}: {call:?}");
            }
        }
    }
}

#[test]
fn alias_receiver_selection_obeys_caller_trait_imports() {
    compile_and_run_fixture("caller_trait_aliases.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/caller_trait_aliases.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "value.read")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 3);
    for call in affected {
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == if call.source.id.qualified_name.ends_with("::only") { 7 } else { 5 }),
            "{call:?}"
        );
    }
}

#[test]
fn alias_trait_selection_requires_caller_import_evidence() {
    for conditional in [false, true] {
        let (_directory, mut analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            (
                "src/main.rs",
                include_str!("fixtures/caller_trait_aliases.rs"),
            ),
        ]);
        for run in &mut analysis.analyzers {
            for file in &mut run.files {
                if conditional {
                    for reference in &mut file.facts.dependencies {
                        if let DependencyReference::Import(import) = reference {
                            import.context.conditional = true;
                        }
                    }
                } else {
                    file.facts.dependencies.clear();
                }
            }
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let affected = calls
            .resolutions
            .iter()
            .filter(|call| call.reference.callee == "value.read")
            .collect::<Vec<_>>();
        assert_eq!(affected.len(), 3);
        assert!(
            affected
                .iter()
                .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_))),
            "{affected:?}"
        );
    }
}

#[test]
fn alias_trait_fallback_requires_known_inherent_receiver() {
    let (_directory, mut analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/caller_trait_aliases.rs"),
        ),
    ]);
    for run in &mut analysis.analyzers {
        for file in &mut run.files {
            for symbol in &mut file.facts.symbols {
                if symbol.kind == SymbolKind::Method && !symbol.qualified_name.contains('<') {
                    symbol.callable_signature = None;
                }
            }
        }
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|call| {
            call.reference.callee == "value.read"
                && !call.source.id.qualified_name.ends_with("::only")
        })
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 2);
    assert!(
        affected
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_))),
        "{affected:?}"
    );
}

#[test]
fn competing_visible_traits_do_not_select_one_alias_method() {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/lib.rs",
            "struct Value<T>(T); impl<T> Value<T> { fn read(&mut self) {} } trait First { fn read(&self); } trait Second { fn read(&self); } impl<T> First for Value<T> { fn read(&self) {} } impl<T> Second for Value<T> { fn read(&self) {} } type Alias = Value<&'static u8>; fn run(value: &Alias) { value.read(); }",
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    assert_eq!(calls.resolutions.len(), 1);
    assert!(
        matches!(&calls.resolutions[0].outcome, CallResolutionOutcome::Ambiguous(targets) if targets.len() == 2 && targets.iter().all(|target| target.id.qualified_name.contains(" as First>") || target.id.qualified_name.contains(" as Second>"))),
        "{:?}",
        calls.resolutions[0]
    );
}

#[test]
fn unknown_import_alternatives_do_not_prove_trait_availability() {
    for reverse in [false, true] {
        let (_directory, mut analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            (
                "src/main.rs",
                include_str!("fixtures/caller_trait_aliases.rs"),
            ),
        ]);
        let mut changed = 0;
        for run in &mut analysis.analyzers {
            for file in &mut run.files {
                let mut alternatives = Vec::new();
                for reference in &file.facts.dependencies {
                    let Some(import) = reference.as_import() else {
                        continue;
                    };
                    let mut alternative = import.clone();
                    alternative.alias = Some(import.alias.clone().unwrap_or_else(|| "Read".into()));
                    alternative.module = Some("missing::Unknown".into());
                    alternatives.push(DependencyReference::Import(alternative));
                    changed += 1;
                }
                file.facts.dependencies.extend(alternatives);
                if reverse {
                    file.facts.dependencies.reverse();
                }
            }
        }
        assert_eq!(changed, 2);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let affected = calls
            .resolutions
            .iter()
            .filter(|call| call.reference.callee == "value.read")
            .collect::<Vec<_>>();
        assert_eq!(affected.len(), 3);
        assert!(
            affected
                .iter()
                .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_))),
            "{affected:?}"
        );
    }
}

#[test]
fn generic_declarations_preserve_order_defaults_and_uncertainty() {
    use codegraide_core::GenericParameterKind;
    let source = r#"
struct Buffer<'a, T: Copy = u8, const N: usize = 4> where T: Send { values: &'a [T; N] }
#[cfg(any())] struct Conditional<T>(T);
type Alias<T = ()> = Option<T>;
trait Read<T> { fn read<U>(&self, value: U); }
fn generic<T>(value: T) -> T { value }
struct Commented<T /* parameter */ = ()>(T);
"#;
    let file = parse(source.as_bytes());
    let declarations = &file.facts.generic_declarations;
    assert_eq!(declarations.len(), 7);
    let buffer = &declarations[0];
    assert!(buffer.complete);
    assert_eq!(buffer.constraints.as_deref(), Some("where T: Send"));
    assert_eq!(
        buffer.parameters.iter().map(|p| p.kind).collect::<Vec<_>>(),
        [
            GenericParameterKind::Lifetime,
            GenericParameterKind::Type,
            GenericParameterKind::Value
        ]
    );
    assert_eq!(
        buffer
            .parameters
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["'a", "T", "N"]
    );
    assert_eq!(buffer.parameters[1].bounds.as_deref(), Some(": Copy"));
    assert_eq!(buffer.parameters[1].default.as_deref(), Some("u8"));
    assert_eq!(buffer.parameters[2].type_spelling.as_deref(), Some("usize"));
    assert_eq!(buffer.parameters[2].default.as_deref(), Some("4"));
    assert!(!declarations[1].complete);
    assert_eq!(declarations[2].parameters[0].default.as_deref(), Some("()"));
    assert!(declarations[3..].iter().all(|d| d.complete));
    assert_eq!(declarations[4].parameters[0].name, "U");
    assert_eq!(declarations[6].parameters.len(), 1);
    for declaration in declarations {
        assert!(
            file.facts
                .symbols
                .iter()
                .any(|s| s.span == declaration.span)
                || file
                    .facts
                    .declarations
                    .iter()
                    .any(|s| s.span == declaration.span)
        );
        for parameter in &declaration.parameters {
            assert_eq!(
                &source[parameter.span.start_byte..parameter.span.end_byte],
                parameter.spelling
            );
        }
    }
    let attributed = parse(b"struct Value<#[cfg(any())] T>(T);");
    assert!(!attributed.facts.generic_declarations[0].complete);
}

#[test]
fn copy_bounds_distinguish_reference_mutability_and_trait_identity() {
    compile_and_run_fixture("copy_bounds.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", include_str!("fixtures/copy_bounds.rs")),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|c| c.reference.callee == "value.read")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 3);
    for call in affected {
        if call.reference.span.start.line == 22 {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            );
        } else {
            let definition = if call.reference.span.start.line == 9 {
                4
            } else {
                5
            };
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == definition),
                "{call:?}"
            );
        }
    }
}

#[test]
fn implicit_copy_requires_unshadowed_prelude_evidence() {
    for prefix in [
        "#![no_implicit_prelude]\n",
        "use missing::Copy;\n",
        "use missing::*;\n",
    ] {
        let body = include_str!("fixtures/reference_aliases.rs")
            .split_once('\n')
            .unwrap()
            .1;
        let source = format!("#![allow(dead_code)]\n{prefix}{body}");
        let (_directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", &source),
        ]);
        assert!(
            analysis
                .analyzers
                .iter()
                .flat_map(|run| &run.files)
                .flat_map(|file| &file.facts.type_implementations)
                .all(|implementation| implementation.complete)
        );
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let affected = calls
            .resolutions
            .iter()
            .filter(|c| {
                c.reference.callee == "value.read"
                    && c.source.id.qualified_name.ends_with("::bounded")
            })
            .collect::<Vec<_>>();
        assert_eq!(affected.len(), 1);
        assert!(
            matches!(&affected[0].outcome, CallResolutionOutcome::Unresolved(_)),
            "{:?}",
            affected[0]
        );
    }
}

#[test]
fn qualified_copy_bounds_preserve_namespace_and_import_identity() {
    compile_and_run_fixture("qualified_copy_bounds.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/qualified_copy_bounds.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|c| c.reference.callee == "value.read")
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 6);
    for call in affected {
        if call.reference.span.start.line == 39 {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            );
        } else {
            let definition = [(7, 4), (13, 10), (19, 16), (27, 24), (45, 42)]
                .into_iter()
                .find_map(|(site, target)| {
                    (site == call.reference.span.start.line).then_some(target)
                })
                .unwrap();
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == definition),
                "{call:?}"
            );
        }
    }
}

#[test]
fn renamed_copy_bounds_require_complete_import_evidence() {
    for conditional in [false, true] {
        for reverse in [false, true] {
            let (_directory, mut analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
                ),
                (
                    "src/main.rs",
                    include_str!("fixtures/qualified_copy_bounds.rs"),
                ),
            ]);
            let mut changed = 0;
            for run in &mut analysis.analyzers {
                for file in &mut run.files {
                    let mut alternatives = Vec::new();
                    for reference in &mut file.facts.dependencies {
                        let Some(import) = reference.as_import() else {
                            continue;
                        };
                        if !matches!(import.alias.as_deref(), Some("Duplicate" | "LocalCopy")) {
                            continue;
                        }
                        let mut alternative = import.clone();
                        if conditional {
                            alternative.context.conditional = true;
                            *reference = DependencyReference::Import(alternative);
                        } else {
                            alternative.module = Some("missing::Unknown".to_owned());
                            alternatives.push(DependencyReference::Import(alternative));
                        }
                        changed += 1;
                    }
                    file.facts.dependencies.extend(alternatives);
                    if reverse {
                        file.facts.dependencies.reverse();
                    }
                }
            }
            assert_eq!(changed, 2);
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let affected = calls
                .resolutions
                .iter()
                .filter(|c| {
                    c.reference.callee == "value.read"
                        && matches!(c.reference.span.start.line, 19 | 27)
                })
                .collect::<Vec<_>>();
            assert_eq!(affected.len(), 2);
            assert!(
                affected
                    .iter()
                    .all(|c| matches!(&c.outcome, CallResolutionOutcome::Unresolved(_))),
                "{affected:?}"
            );
        }
    }
}

#[test]
fn named_writer_aliases_resolve_standard_argument_and_bound_identity() {
    compile_and_run_fixture("named_writer_aliases.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/named_writer_aliases.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|c| {
            matches!(
                c.reference.callee.as_str(),
                "terminal.line" | "Terminal::line" | "Terminal::new"
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 4);
    for call in affected {
        let definition = if call.reference.callee == "Terminal::new" {
            5
        } else {
            6
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == definition),
            "{call:?}"
        );
    }
}

#[test]
fn named_writer_arguments_and_bounds_require_independent_import_evidence() {
    for import_path in ["std::io", "std::io::StdoutLock", "std::io::Write"] {
        for conditional in [false, true] {
            for reverse in [false, true] {
                let (_directory, mut analysis) = project(&[
                    (
                        "Cargo.toml",
                        "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
                    ),
                    (
                        "src/main.rs",
                        include_str!("fixtures/named_writer_aliases.rs"),
                    ),
                ]);
                let mut changed = 0;
                for run in &mut analysis.analyzers {
                    for file in &mut run.files {
                        let mut alternatives = Vec::new();
                        for reference in &mut file.facts.dependencies {
                            let Some(import) = reference.as_import() else {
                                continue;
                            };
                            if import.module.as_deref() != Some(import_path) {
                                continue;
                            }
                            let mut alternative = import.clone();
                            if conditional {
                                alternative.context.conditional = true;
                                *reference = DependencyReference::Import(alternative);
                            } else {
                                alternative.alias =
                                    Some(import.alias.clone().unwrap_or_else(|| {
                                        import_path.rsplit("::").next().unwrap().to_owned()
                                    }));
                                alternative.module = Some("missing::Unknown".to_owned());
                                alternatives.push(DependencyReference::Import(alternative));
                            }
                            changed += 1;
                        }
                        file.facts.dependencies.extend(alternatives);
                        if reverse {
                            file.facts.dependencies.reverse();
                        }
                    }
                }
                assert_eq!(changed, 1);
                let dependencies = resolve_rust_dependencies(&analysis).unwrap();
                let calls = resolve_rust_calls(&analysis, &dependencies);
                let affected = calls
                    .resolutions
                    .iter()
                    .filter(|c| {
                        matches!(
                            c.reference.callee.as_str(),
                            "terminal.line" | "Terminal::line" | "Terminal::new"
                        )
                    })
                    .collect::<Vec<_>>();
                assert_eq!(affected.len(), 4);
                for call in affected {
                    let renamed = call.reference.span.start.line == 17;
                    let unknown = match import_path {
                        "std::io" => !renamed,
                        "std::io::StdoutLock" => renamed,
                        _ => true,
                    };
                    if unknown {
                        assert!(
                            matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                            "{import_path}: {call:?}"
                        );
                    } else {
                        assert!(
                            matches!(&call.outcome, CallResolutionOutcome::Inferred { .. }),
                            "{import_path}: {call:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn prelude_type_receivers_respect_generic_and_local_shadowing() {
    compile_and_run_fixture("prelude_type_receivers.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/main.rs",
            include_str!("fixtures/prelude_type_receivers.rs"),
        ),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let affected = calls
        .resolutions
        .iter()
        .filter(|c| {
            (matches!(c.reference.span.start.line, 3 | 8 | 11 | 16 | 19 | 25)
                || c.source.id.qualified_name.ends_with("::raw_construct"))
                && matches!(
                    c.reference.callee.as_str(),
                    "value.push_str" | "String::new"
                )
        })
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 7);
    for call in affected {
        match call.reference.span.start.line {
            3 | 19 => assert!(
                matches!(&call.outcome, CallResolutionOutcome::External(_)),
                "{call:?}"
            ),
            25 => assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.span.start.line == 23),
                "{call:?}"
            ),
            _ => assert!(
                matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{call:?}"
            ),
        }
    }
}

#[test]
fn prelude_type_identity_requires_generic_names_and_enabled_import_context() {
    for (prefix, missing_generics) in [
        ("", true),
        ("#![no_implicit_prelude]\n", false),
        ("#![no_std]\n", false),
        ("use missing::*;\n", false),
    ] {
        let body = include_str!("fixtures/prelude_type_receivers.rs")
            .split_once('\n')
            .unwrap()
            .1;
        let source = format!("#![allow(dead_code)]\n{prefix}{body}");
        let (_directory, mut analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", &source),
        ]);
        if missing_generics {
            for run in &mut analysis.analyzers {
                for file in &mut run.files {
                    file.facts.generic_declarations.clear();
                }
            }
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let affected = calls
            .resolutions
            .iter()
            .filter(|c| {
                c.reference.callee == "value.push_str"
                    && (c.source.id.qualified_name.ends_with("::standard")
                        || c.source.id.qualified_name.ends_with("::ordinary_generic"))
            })
            .collect::<Vec<_>>();
        assert_eq!(affected.len(), 2);
        for call in affected {
            if missing_generics && call.source.id.qualified_name.ends_with("::standard") {
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::External(_)),
                    "{call:?}"
                );
            } else {
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                    "{call:?}"
                );
            }
        }
    }
}

#[test]
fn written_visibility_preserves_restrictions_and_inherited_access() {
    let source = "pub struct Public;\nstruct Private;\npub(crate) struct Crate;\npub(super) use super::Item;\npub(in crate::parent) mod restricted {}\npub trait Api { fn method(); }\npub enum Choice { Variant }\n#[cfg(any())] pub struct Conditional;\n#[cfg(any())] mod hidden { pub fn nested() {} }\n";
    let file = parse(source.as_bytes());
    let evidence = &file.facts.declaration_visibility;
    let record = |spelling: &str| {
        evidence
            .iter()
            .find(|item| &source[item.span.start_byte..item.span.end_byte] == spelling)
            .unwrap_or_else(|| panic!("missing visibility for {spelling}"))
    };
    assert_eq!(
        record("pub struct Public;").visibility,
        WrittenVisibility::Public
    );
    assert_eq!(
        record("struct Private;").visibility,
        WrittenVisibility::Inherited
    );
    for (spelling, restriction) in [
        ("pub(crate) struct Crate;", "pub(crate)"),
        ("pub(super) use super::Item;", "pub(super)"),
        (
            "pub(in crate::parent) mod restricted {}",
            "pub(in crate::parent)",
        ),
    ] {
        assert_eq!(
            record(spelling).visibility,
            WrittenVisibility::Restricted(restriction.into())
        );
        assert!(record(spelling).complete);
    }
    assert_eq!(
        record("fn method();").visibility,
        WrittenVisibility::Inherited
    );
    assert_eq!(record("Variant").visibility, WrittenVisibility::Inherited);
    assert!(!record("pub struct Conditional;").complete);
    assert!(!record("pub fn nested() {}").complete);
    let without_docs = RustAnalyzer::without_documentation()
        .unwrap()
        .analyze(AnalysisInput {
            path: Path::new("src/lib.rs"),
            source: source.as_bytes(),
        });
    assert_eq!(evidence, &without_docs.facts.declaration_visibility);
    let recovered = parse(b"pub fn broken() { let x = ; }");
    assert!(!recovered.facts.declaration_visibility.is_empty());
    assert!(
        recovered
            .facts
            .declaration_visibility
            .iter()
            .all(|item| !item.complete)
    );
}

#[test]
fn glob_exports_follow_access_and_named_precedence() {
    compile_and_run_fixture("glob_exports.rs");
    let source = include_str!("fixtures/glob_exports.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", source),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for resolution in &calls.resolutions {
        let line = source
            .lines()
            .nth(resolution.reference.span.start.line - 1)
            .unwrap();
        if let Some((_, label)) = line.split_once("// @call ") {
            let target = label.rsplit('|').next().unwrap().trim();
            assert!(
                matches!(&resolution.outcome, CallResolutionOutcome::Inferred { target: s, .. } if s.id.qualified_name == target),
                "{line}: {:?}",
                resolution.outcome
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 5);
}

#[test]
fn glob_exports_preserve_missing_conflicting_and_cyclic_evidence() {
    let source = include_str!("fixtures/glob_exports.rs");
    for case in [
        "missing-item",
        "missing-use",
        "conflicting-item",
        "conditional-use",
        "competing-glob",
        "cyclic-glob",
        "conditional-module",
    ] {
        for reverse in [false, true] {
            let (_directory, mut analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/main.rs", source),
            ]);
            let file = analysis
                .analyzers
                .iter_mut()
                .flat_map(|a| &mut a.files)
                .find(|f| f.path == Path::new("src/main.rs"))
                .unwrap();
            let spelling = if case == "missing-use" {
                "pub use crate::model::*;"
            } else if case == "conditional-module" {
                "mod model {"
            } else {
                "pub struct Item;"
            };
            let record = file
                .facts
                .declaration_visibility
                .iter()
                .position(|v| source[v.span.start_byte..v.span.end_byte].starts_with(spelling))
                .unwrap();
            match case {
                "missing-item" | "missing-use" => {
                    file.facts.declaration_visibility.remove(record);
                }
                "conflicting-item" => {
                    let mut conflict = file.facts.declaration_visibility[record].clone();
                    conflict.visibility = WrittenVisibility::Inherited;
                    file.facts.declaration_visibility.push(conflict);
                }
                "conditional-module" => file.facts.declaration_visibility[record].complete = false,
                _ => {}
            }
            if reverse {
                file.facts.declaration_visibility.reverse();
            }
            let mut dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let index = dependencies
                .resolutions
                .iter()
                .position(|r| {
                    r.source_module.qualified_name() == "corpus@bin::facade"
                        && r.reference.as_import().is_some_and(|i| i.wildcard)
                })
                .unwrap();
            match case {
                "conditional-use" => {
                    if let DependencyReference::Import(import) =
                        &mut dependencies.resolutions[index].reference
                    {
                        import.context.conditional = true;
                    }
                }
                "competing-glob" | "cyclic-glob" => {
                    let name = if case == "cyclic-glob" {
                        "facade"
                    } else {
                        "competing"
                    };
                    let mut alternative = dependencies.resolutions[index].clone();
                    if let DependencyReference::Import(import) = &mut alternative.reference {
                        import.module = Some(format!("crate::{name}"));
                    }
                    alternative.outcome =
                        DependencyResolutionOutcome::Exact(DependencyTarget::LocalModule(
                            dependencies
                                .local_units
                                .iter()
                                .find(|m| m.id.qualified_name() == format!("corpus@bin::{name}"))
                                .unwrap()
                                .clone(),
                        ));
                    dependencies.resolutions.push(alternative);
                }
                _ => {}
            }
            if reverse {
                dependencies.resolutions.reverse();
            }
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let call = calls
                .resolutions
                .iter()
                .find(|r| r.reference.span.start.line == 17 && r.reference.callee == "value.value")
                .unwrap();
            assert!(
                matches!(
                    call.outcome,
                    CallResolutionOutcome::Unresolved(_) | CallResolutionOutcome::Ambiguous(_)
                ),
                "{case}/{reverse}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn conflicting_lexical_regions_do_not_establish_item_precedence() {
    for source in [
        include_str!("fixtures/block_scopes.rs"),
        "mod other { pub fn target() {} }\nfn run() { use crate::other::target; { fn target() {} target(); } }\nfn main() { run(); }\n",
    ] {
        for variant in ["identical", "shifted", "positions"] {
            for reverse in [false, true] {
                let (_directory, mut analysis) = project(&[
                    (
                        "Cargo.toml",
                        "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
                    ),
                    ("src/main.rs", source),
                ]);
                let file = analysis
                    .analyzers
                    .iter_mut()
                    .flat_map(|a| &mut a.files)
                    .find(|f| f.path == Path::new("src/main.rs"))
                    .unwrap();
                let target = file
                    .facts
                    .symbols
                    .iter()
                    .find(|s| s.qualified_name == "run::target")
                    .unwrap()
                    .span;
                let region = *file
                    .facts
                    .lexical_scopes
                    .iter()
                    .filter(|r| r.start_byte <= target.start_byte && r.end_byte >= target.end_byte)
                    .min_by_key(|r| r.end_byte - r.start_byte)
                    .unwrap();
                let mut duplicate = region;
                match variant {
                    "shifted" => {
                        duplicate.start_byte += 1;
                        duplicate.end_byte += 1;
                    }
                    "positions" => {
                        duplicate.start.column += 1;
                    }
                    _ => {}
                }
                file.facts.lexical_scopes.push(duplicate);
                if reverse {
                    file.facts.lexical_scopes.reverse();
                }
                let dependencies = resolve_rust_dependencies(&analysis).unwrap();
                let calls = resolve_rust_calls(&analysis, &dependencies);
                let affected = calls
                    .resolutions
                    .iter()
                    .filter(|r| {
                        r.reference.callee == "target"
                            && r.reference.span.start_byte >= region.start_byte
                            && r.reference.span.end_byte <= region.end_byte
                    })
                    .collect::<Vec<_>>();
                assert_eq!(affected.len(), 1);
                if variant == "identical" {
                    assert!(
                        matches!(&affected[0].outcome, CallResolutionOutcome::Exact(s) if s.span == target),
                        "{:?}",
                        affected[0].outcome
                    );
                } else {
                    assert!(
                        matches!(&affected[0].outcome, CallResolutionOutcome::Unresolved(_)),
                        "{variant}/{reverse}: {:?}",
                        affected[0].outcome
                    );
                }
            }
        }
    }
}

#[test]
fn qualified_associated_calls_select_available_traits_after_inherent_lookup() {
    compile_and_run_fixture("associated_traits.rs");
    let source = include_str!("fixtures/associated_traits.rs");
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", source),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for resolution in &calls.resolutions {
        if let Some((_, label)) = source
            .lines()
            .nth(resolution.reference.span.start.line - 1)
            .unwrap()
            .split_once("// @call ")
        {
            if !label
                .split('|')
                .nth(1)
                .unwrap()
                .trim()
                .eq(&resolution.reference.callee)
            {
                continue;
            }
            let target = label.rsplit('|').next().unwrap().trim();
            assert!(
                match &resolution.outcome {
                    CallResolutionOutcome::Inferred { target: s, .. } =>
                        s.id.qualified_name == target,
                    CallResolutionOutcome::Exact(s) =>
                        resolution.reference.callee == "Inherent::default"
                            && s.id.qualified_name == target,
                    _ => false,
                },
                "{label}: {:?}",
                resolution.outcome
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 4);
}

#[test]
fn associated_default_requires_trait_availability_and_complete_implementation() {
    for case in [
        "hidden-default",
        "no-prelude",
        "incomplete",
        "conflicting",
        "missing-signature",
        "missing-declaration",
        "conditional-method",
    ] {
        for reverse in [false, true] {
            let source = format!(
                "{}\nstruct Value;\nimpl ::core::default::Default for Value {{ fn default() -> Self {{ Self }} }}\nfn run() {{ let _ = Value::default(); }}\n",
                match case {
                    "hidden-default" => "trait Default {}",
                    "no-prelude" => "#![no_implicit_prelude]\nextern crate core;",
                    _ => "",
                }
            );
            let (_directory, mut analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/lib.rs", &source),
            ]);
            let file = analysis
                .analyzers
                .iter_mut()
                .flat_map(|a| &mut a.files)
                .find(|f| f.path == Path::new("src/lib.rs"))
                .unwrap();
            match case {
                "incomplete" => file.facts.type_implementations[0].complete = false,
                "conflicting" => {
                    let mut conflict = file.facts.type_implementations[0].clone();
                    conflict.interface = Some("Unknown".into());
                    file.facts.type_implementations.push(conflict);
                }
                "missing-declaration" | "conditional-method" => {
                    let span = file
                        .facts
                        .symbols
                        .iter()
                        .find(|s| s.name == "default")
                        .unwrap()
                        .span;
                    if case == "missing-declaration" {
                        file.facts.declaration_visibility.retain(|d| d.span != span);
                    } else {
                        file.facts
                            .declaration_visibility
                            .iter_mut()
                            .find(|d| d.span == span)
                            .unwrap()
                            .complete = false;
                    }
                }
                "missing-signature" => {
                    file.facts
                        .symbols
                        .iter_mut()
                        .find(|s| s.name == "default")
                        .unwrap()
                        .callable_signature = None
                }
                _ => {}
            }
            if reverse {
                file.facts.type_implementations.reverse();
            }
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let call = calls
                .resolutions
                .iter()
                .find(|r| r.reference.callee == "Value::default")
                .unwrap();
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{case}/{reverse}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn associated_reexports_require_unique_cargo_namespace_evidence() {
    for case in ["complete", "missing", "conflicting", "shadowed"] {
        for reverse in [false, true] {
            let (_directory, analysis) = project(&[
                ("Cargo.toml", "[workspace]\nmembers=['app','model']\n"),
                (
                    "app/Cargo.toml",
                    "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nmodel_alias={path='../model',package='model'}\n",
                ),
                (
                    "model/Cargo.toml",
                    "[package]\nname='model'\nversion='0.1.0'\nedition='2024'\n",
                ),
                (
                    "model/src/lib.rs",
                    "mod implementation; pub use implementation::Value;",
                ),
                (
                    "model/src/implementation.rs",
                    "pub struct Value; impl Default for Value { fn default() -> Self { Self } }",
                ),
                (
                    "app/src/lib.rs",
                    if case == "shadowed" {
                        "enum model_alias { Value } use model_alias::Value; fn run() { let _ = Value::default(); }"
                    } else {
                        "use model_alias::Value; fn run() { let _ = Value::default(); }"
                    },
                ),
            ]);
            let mut dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let original = dependencies
                .namespace_bindings
                .iter()
                .find(|n| n.name == "model_alias")
                .unwrap()
                .clone();
            match case {
                "missing" => dependencies
                    .namespace_bindings
                    .retain(|n| n.name != "model_alias"),
                "conflicting" => {
                    let mut alternative = original;
                    alternative.outcome = DependencyResolutionOutcome::Unresolved {
                        requested: "missing".into(),
                        reason: UnresolvedDependencyReason::ModuleNotFound,
                    };
                    dependencies.namespace_bindings.push(alternative);
                }
                _ => {}
            }
            if reverse {
                dependencies.namespace_bindings.reverse();
            }
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let call = calls
                .resolutions
                .iter()
                .find(|r| r.reference.callee == "Value::default")
                .unwrap();
            if case == "complete" {
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. }
                    if target.id.qualified_name == "model::implementation::<Value as Default>::default"),
                    "{:?}",
                    call.outcome
                );
            } else {
                assert!(
                    matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                    "{case}/{reverse}: {:?}",
                    call.outcome
                );
            }
        }
    }
}

#[test]
fn unlinked_inline_modules_keep_imports_out_of_the_file_root() {
    let source = include_str!("fixtures/associated_traits.rs");
    for linked in [false, true] {
        let files = if linked {
            vec![
                (
                    "Cargo.toml",
                    "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/main.rs", source),
            ]
        } else {
            vec![("loose.rs", source)]
        };
        let root = if linked {
            "corpus@bin"
        } else {
            "unlinked@loose.rs"
        };
        let (_directory, analysis) = project(&files);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let renamed = dependencies
            .resolutions
            .iter()
            .find(|r| {
                r.reference
                    .as_import()
                    .is_some_and(|i| i.alias.as_deref() == Some("Factory"))
            })
            .unwrap();
        assert_eq!(
            renamed.source_module.qualified_name(),
            format!("{root}::renamed")
        );
        for module in ["hidden", "renamed"] {
            assert!(
                dependencies
                    .local_units
                    .iter()
                    .any(|m| m.id.qualified_name() == format!("{root}::{module}"))
            );
        }
        if !linked {
            assert!(
                dependencies
                    .resolutions
                    .iter()
                    .all(|r| !matches!(r.outcome, DependencyResolutionOutcome::Exact(_)))
            );
        }
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let local = calls
            .resolutions
            .iter()
            .find(|r| r.reference.callee == "Value::make")
            .unwrap();
        assert!(
            matches!(&local.outcome, CallResolutionOutcome::Inferred { target, .. }
            if target.id.qualified_name == format!("{root}::<Value as Build>::make")),
            "{linked}: {:?}",
            local.outcome
        );
        let default = calls
            .resolutions
            .iter()
            .find(|r| r.reference.callee == "Value::default")
            .unwrap();
        assert_eq!(
            matches!(default.outcome, CallResolutionOutcome::Unresolved(_)),
            !linked
        );
    }
}

#[test]
fn qualified_prelude_types_keep_generic_and_local_shadowing() {
    for (fixture, source) in [
        (
            "qualified_prelude_types.rs",
            include_str!("fixtures/qualified_prelude_types.rs"),
        ),
        (
            "qualified_prelude_vectors.rs",
            include_str!("fixtures/qualified_prelude_vectors.rs"),
        ),
    ] {
        compile_and_run_fixture(fixture);
        check_qualified_prelude_labels(source);
    }
}

fn check_qualified_prelude_labels(source: &str) {
    let (_directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", source),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in &calls.resolutions {
        let line = source
            .lines()
            .nth(call.reference.span.start.line - 1)
            .unwrap();
        let Some((_, label)) = line.split_once("// @call ") else {
            continue;
        };
        let parts = label.split('|').map(str::trim).collect::<Vec<_>>();
        if parts[1] != call.reference.callee {
            continue;
        }
        match parts[2] {
            "dynamic" => assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{label}: {:?}",
                call.outcome
            ),
            "external" => assert!(
                matches!(call.outcome, CallResolutionOutcome::External(_)),
                "{label}: {:?}",
                call.outcome
            ),
            "exact" => assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == parts[3]),
                "{label}: {:?}",
                call.outcome
            ),
            _ => panic!("unexpected fixture label"),
        }
        checked += 1;
    }
    assert_eq!(checked, 5);
}

#[test]
fn qualified_prelude_boundaries_require_enabled_unshadowed_context() {
    for (name, namespace, fixture) in [
        (
            "String",
            "alloc::string",
            include_str!("fixtures/qualified_prelude_types.rs"),
        ),
        (
            "Vec",
            "alloc::vec",
            include_str!("fixtures/qualified_prelude_vectors.rs"),
        ),
    ] {
        check_qualified_prelude_context(name, namespace, fixture);
    }
}

fn check_qualified_prelude_context(name: &str, namespace: &str, fixture: &str) {
    let (attribute, body) = fixture.split_once('\n').unwrap();
    for case in [
        "linked",
        "no-std",
        "disabled",
        "wildcard",
        "conditional-import",
        "unlinked",
    ] {
        let prefix = match case {
            "no-std" => "#![no_std]",
            "disabled" => "#![no_implicit_prelude]",
            "wildcard" => "use missing::*;",
            "conditional-import" => {
                "#[cfg(any())] use missing::String; #[cfg(any())] use missing::Vec;"
            }
            _ => "",
        };
        let source = format!(
            "{attribute}\n{prefix}\n{body}\nfn constructors() {{ {name}::new(); {name}::with_capacity(1); }}\n"
        );
        let inputs = if case == "unlinked" {
            vec![("loose.rs", source.as_str())]
        } else {
            vec![
                (
                    "Cargo.toml",
                    "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/main.rs", source.as_str()),
            ]
        };
        let (_directory, analysis) = project(&inputs);
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let main = calls
            .resolutions
            .iter()
            .filter(|r| {
                r.source.id.qualified_name.ends_with("::main")
                    && matches!(
                        r.reference.callee.as_str(),
                        "String::from"
                            | "String::from_utf8"
                            | "Vec::from"
                            | "Vec::<(String, String)>::new"
                    )
            })
            .collect::<Vec<_>>();
        assert_eq!(main.len(), 2);
        for call in main {
            if case == "linked" {
                assert!(matches!(call.outcome, CallResolutionOutcome::External(_)));
            } else {
                assert!(
                    matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                    "{case}: {:?}",
                    call.outcome
                );
            }
        }
        let local = calls
            .resolutions
            .iter()
            .find(|r| {
                r.source.id.qualified_name.ends_with("::local::run")
                    && r.reference.callee == format!("{name}::from")
            })
            .unwrap();
        assert!(
            matches!(&local.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name.ends_with(&format!("::local::{name}::from"))),
            "{case}: {:?}",
            local.outcome
        );
        if case == "linked" {
            let constructors = calls
                .resolutions
                .iter()
                .filter(|r| r.source.id.qualified_name.ends_with("::constructors"))
                .collect::<Vec<_>>();
            assert_eq!(constructors.len(), 2);
            for call in constructors {
                assert!(
                    matches!(&call.outcome, CallResolutionOutcome::External(target)
                    if target == &format!("{namespace}::{}", call.reference.callee)),
                    "{:?}",
                    call.outcome
                );
            }
        }
    }
}

#[test]
fn implementation_methods_distinguish_empty_explicit_and_generated_members() {
    compile_and_run_fixture("implementation_members.rs");
    let file = parse(include_bytes!("fixtures/implementation_members.rs"));
    let methods: Vec<_> = file
        .facts
        .type_implementations
        .iter()
        .map(|implementation| {
            (
                implementation.target.as_str(),
                implementation.declared_methods.clone(),
            )
        })
        .collect();
    assert_eq!(
        methods,
        vec![
            ("Empty", Some(vec![])),
            ("Explicit", Some(vec!["choose".into()])),
            ("Generated", None)
        ]
    );
}

#[test]
fn attributed_or_incomplete_implementations_do_not_claim_complete_method_inventory() {
    for source in [
        "struct V; #[custom] impl V {}",
        "struct V; impl V { #[cfg(any())] fn choose() {} }",
        "struct V; impl V { #[inline] fn choose() {} }",
        "struct V; impl V { fn choose( }",
    ] {
        let file = parse(source.as_bytes());
        assert!(!file.facts.type_implementations.is_empty(), "{source}");
        assert!(
            file.facts
                .type_implementations
                .iter()
                .all(|implementation| implementation.declared_methods.is_none()),
            "{source}"
        );
    }
}

#[test]
fn where_only_methods_retain_constraint_evidence() {
    let file = parse(b"trait T { fn run(self) where Self: Sized {} }");
    let method = file
        .facts
        .symbols
        .iter()
        .find(|symbol| symbol.name == "run")
        .unwrap();
    let declaration = file
        .facts
        .generic_declarations
        .iter()
        .find(|declaration| declaration.span == method.span)
        .unwrap();
    assert!(declaration.parameters.is_empty());
    assert_eq!(
        declaration.constraints.as_deref(),
        Some("where Self: Sized")
    );
    assert!(declaration.complete);
}
