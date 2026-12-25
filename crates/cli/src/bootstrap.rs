use std::error::Error;
use std::fmt;

use codegraide_analyzer_cpp::CppAnalyzer;
use codegraide_analyzer_python::PythonAnalyzer;
use codegraide_analyzer_rust::RustAnalyzer;
use codegraide_core::{AnalyzerRegistry, AnalyzerRegistryError, LanguageAnalyzer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct BuiltinAnalyzerFeatures {
    pub(crate) documentation: bool,
}

#[derive(Debug)]
pub(crate) enum BuiltinAnalyzerBootstrapError {
    Initialization {
        analyzer: &'static str,
        source: Box<dyn Error>,
    },
    Registration {
        analyzer: &'static str,
        source: AnalyzerRegistryError,
    },
}

impl fmt::Display for BuiltinAnalyzerBootstrapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Initialization { analyzer, source } => {
                write!(
                    formatter,
                    "could not initialize {analyzer} analyzer: {source}"
                )
            }
            Self::Registration { analyzer, source } => {
                write!(
                    formatter,
                    "could not register {analyzer} analyzer: {source}"
                )
            }
        }
    }
}

impl Error for BuiltinAnalyzerBootstrapError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Initialization { source, .. } => Some(source.as_ref()),
            Self::Registration { source, .. } => Some(source),
        }
    }
}

pub(crate) fn build_builtin_analyzer_registry(
    features: BuiltinAnalyzerFeatures,
) -> Result<AnalyzerRegistry, BuiltinAnalyzerBootstrapError> {
    let mut registry = AnalyzerRegistry::new();
    register_builtin_analyzer(&mut registry, "C++", CppAnalyzer::new)?;
    register_builtin_analyzer(&mut registry, "Python", || {
        if features.documentation {
            PythonAnalyzer::new()
        } else {
            PythonAnalyzer::without_documentation()
        }
    })?;
    register_builtin_analyzer(&mut registry, "Rust", || {
        if features.documentation {
            RustAnalyzer::new()
        } else {
            RustAnalyzer::without_documentation()
        }
    })?;
    Ok(registry)
}

fn register_builtin_analyzer<A, E, F>(
    registry: &mut AnalyzerRegistry,
    analyzer: &'static str,
    factory: F,
) -> Result<(), BuiltinAnalyzerBootstrapError>
where
    A: LanguageAnalyzer + 'static,
    E: Error + 'static,
    F: FnOnce() -> Result<A, E>,
{
    let analyzer_instance =
        factory().map_err(|source| BuiltinAnalyzerBootstrapError::Initialization {
            analyzer,
            source: Box::new(source),
        })?;
    registry
        .register(Box::new(analyzer_instance))
        .map_err(|source| BuiltinAnalyzerBootstrapError::Registration { analyzer, source })
}

/// The CLI composes snapshot capabilities; core only reads the selected blobs.
pub(crate) fn snapshot_input(path: &std::path::Path) -> bool {
    path == std::path::Path::new("pyproject.toml")
        || path.file_name().is_some_and(|name| name == "Cargo.toml")
        || codegraide_core::detect_language(path)
            .is_some_and(|language| matches!(language.as_str(), "cpp" | "python" | "rust"))
}

pub(crate) struct SnapshotResolution {
    pub matching_names: std::collections::BTreeMap<codegraide_core::ProjectSymbolId, String>,
    pub symbols: Vec<codegraide_core::ProjectSymbol>,
    pub calls: Vec<codegraide_core::ProjectCallResolution>,
    pub diagnostics: Vec<String>,
}

pub(crate) fn resolve_snapshot(
    analysis: &codegraide_core::RepositoryAnalysis,
    git: &codegraide_core::git_snapshot::GitSnapshot,
) -> Result<SnapshotResolution, codegraide_core::git_snapshot::SnapshotError> {
    use codegraide_core::git_snapshot::SnapshotError;
    let mut result = SnapshotResolution {
        matching_names: Default::default(),
        symbols: Vec::new(),
        calls: Vec::new(),
        diagnostics: Vec::new(),
    };
    for run in &analysis.analyzers {
        if run.files.is_empty() {
            continue;
        }
        match run.descriptor.language.as_str() {
            "cpp" => {
                let dependencies =
                    codegraide_analyzer_cpp::resolve_cpp_snapshot_dependencies(analysis)
                        .map_err(|e| SnapshotError::Analysis(Box::new(e)))?;
                let resolution =
                    codegraide_analyzer_cpp::resolve_cpp_calls(analysis, &dependencies);
                result
                    .matching_names
                    .extend(resolution.symbols.iter().map(|symbol| {
                        (
                            symbol.id.clone(),
                            codegraide_analyzer_cpp::cpp_review_identity(symbol),
                        )
                    }));
                result.symbols.extend(resolution.symbols);
                result.calls.extend(resolution.resolutions);
                result.diagnostics.extend(dependencies.diagnostics);
                result.diagnostics.extend(resolution.diagnostics);
            }
            "python" => {
                let dependencies =
                    codegraide_analyzer_python::resolve_python_snapshot_dependencies(analysis, git)
                        .map_err(|e| SnapshotError::Analysis(Box::new(e)))?;
                let resolution =
                    codegraide_analyzer_python::resolve_python_calls(analysis, &dependencies);
                result.symbols.extend(resolution.symbols);
                result.calls.extend(resolution.resolutions);
                result.diagnostics.extend(dependencies.diagnostics);
                result.diagnostics.extend(resolution.diagnostics);
            }
            "rust" => {
                let dependencies =
                    codegraide_analyzer_rust::resolve_rust_snapshot_dependencies(analysis, git)
                        .map_err(|e| SnapshotError::Analysis(Box::new(e)))?;
                let resolution =
                    codegraide_analyzer_rust::resolve_rust_calls(analysis, &dependencies);
                result.symbols.extend(resolution.symbols);
                result.calls.extend(resolution.resolutions);
                result.diagnostics.extend(resolution.diagnostics);
            }
            _ => {}
        }
    }
    Ok(result)
}

pub(crate) fn build_dependency_registry(
    python: Option<&std::path::Path>,
    venv: Option<&std::path::Path>,
    compile_commands: Option<&std::path::Path>,
) -> Result<
    codegraide_core::DependencyResolverRegistry,
    codegraide_core::DependencyResolverRegistryError,
> {
    use codegraide_analyzer_cpp::{CppDependencyResolver, CppResolutionOptions};
    use codegraide_analyzer_python::{
        PythonDependencyResolver, PythonEnvironmentSelection, PythonResolutionOptions,
    };
    let environment = python
        .map(|path| PythonEnvironmentSelection::Interpreter(path.into()))
        .or_else(|| venv.map(|path| PythonEnvironmentSelection::VirtualEnvironment(path.into())));
    let mut registry = codegraide_core::DependencyResolverRegistry::new();
    registry.register(Box::new(
        codegraide_analyzer_rust::RustDependencyResolver::new(),
    ))?;
    registry.register(Box::new(CppDependencyResolver::new(CppResolutionOptions {
        compilation_database: compile_commands.map(std::path::Path::to_path_buf),
    })))?;
    registry.register(Box::new(PythonDependencyResolver::new(
        PythonResolutionOptions { environment },
    )))?;
    Ok(registry)
}

/// Standalone counters need no grammar initialization or analysis features.
pub(crate) fn builtin_line_counters() -> codegraide_core::LineCounterRegistry {
    let mut counters = codegraide_core::LineCounterRegistry::default();
    for (language, count, id, version) in [
        (
            "python",
            codegraide_analyzer_python::count_lines as codegraide_core::FileLineCounter,
            codegraide_analyzer_python::LINE_COUNTER_ID,
            codegraide_analyzer_python::LINE_COUNTER_VERSION,
        ),
        (
            "rust",
            codegraide_analyzer_rust::count_lines,
            codegraide_analyzer_rust::LINE_COUNTER_ID,
            codegraide_analyzer_rust::LINE_COUNTER_VERSION,
        ),
        (
            "cpp",
            codegraide_analyzer_cpp::count_lines,
            codegraide_analyzer_cpp::LINE_COUNTER_ID,
            codegraide_analyzer_cpp::LINE_COUNTER_VERSION,
        ),
        (
            "c",
            codegraide_analyzer_cpp::count_c_lines,
            codegraide_analyzer_cpp::C_LINE_COUNTER_ID,
            codegraide_analyzer_cpp::C_LINE_COUNTER_VERSION,
        ),
    ] {
        counters.set_defined_counter(
            codegraide_core::LanguageId::new(language),
            count,
            codegraide_core::LineCounterDefinition {
                id: id.into(),
                version: version.into(),
            },
        );
    }
    counters
}

#[cfg(test)]
mod tests {
    use super::*;
    use codegraide_core::{
        AnalysisFacts, AnalysisInput, AnalysisLevel, AnalyzerCapability, AnalyzerDescriptor,
        FileAnalysis, FileAnalysisStatus, GrammarDescriptor, LanguageId,
    };

    #[derive(Debug)]
    struct TestInitializationError;

    impl fmt::Display for TestInitializationError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("test initialization failed")
        }
    }

    impl Error for TestInitializationError {}

    struct StubAnalyzer {
        descriptor: AnalyzerDescriptor,
    }

    impl StubAnalyzer {
        fn new(language: &str) -> Self {
            Self {
                descriptor: AnalyzerDescriptor {
                    documentation: None,
                    id: format!("stub-{language}"),
                    language: LanguageId::new(language),
                    version: "0.1.0".to_owned(),
                    level: AnalysisLevel::Syntax,
                    capabilities: [AnalyzerCapability::Parse].into_iter().collect(),
                    grammar: None,
                    queries: Vec::new(),
                    measurements: Vec::new(),
                    limitations: Vec::new(),
                },
            }
        }
    }

    impl LanguageAnalyzer for StubAnalyzer {
        fn descriptor(&self) -> &AnalyzerDescriptor {
            &self.descriptor
        }

        fn analyze(&mut self, input: AnalysisInput<'_>) -> FileAnalysis {
            FileAnalysis {
                path: input.path.to_path_buf(),
                status: FileAnalysisStatus::Successful,
                diagnostics: Vec::new(),
                facts: AnalysisFacts::default(),
            }
        }
    }

    #[test]
    fn registers_any_language_analyzer_implementation() {
        let mut registry = AnalyzerRegistry::new();
        register_builtin_analyzer(&mut registry, "Stub", || {
            Ok::<_, TestInitializationError>(StubAnalyzer::new("stub"))
        })
        .expect("stub analyzer should register");

        assert!(registry.analyzer_for(&LanguageId::new("stub")));
    }

    #[test]
    fn initialization_errors_preserve_analyzer_context_and_source() {
        let mut registry = AnalyzerRegistry::new();
        let error = register_builtin_analyzer(&mut registry, "Stub", || {
            Err::<StubAnalyzer, _>(TestInitializationError)
        })
        .expect_err("initialization should fail");

        assert_eq!(
            error.to_string(),
            "could not initialize Stub analyzer: test initialization failed"
        );
        assert_eq!(
            error.source().map(ToString::to_string).as_deref(),
            Some("test initialization failed")
        );
    }

    #[test]
    fn duplicate_registration_errors_preserve_analyzer_context_and_source() {
        let mut registry = AnalyzerRegistry::new();
        register_builtin_analyzer(&mut registry, "Stub", || {
            Ok::<_, TestInitializationError>(StubAnalyzer::new("stub"))
        })
        .expect("first registration should succeed");

        let error = register_builtin_analyzer(&mut registry, "Stub", || {
            Ok::<_, TestInitializationError>(StubAnalyzer::new("stub"))
        })
        .expect_err("duplicate registration should fail");
        assert_eq!(
            error.to_string(),
            "could not register Stub analyzer: analyzer already registered for stub"
        );
        assert_eq!(
            error.source().map(ToString::to_string).as_deref(),
            Some("analyzer already registered for stub")
        );
    }

    #[test]
    fn documentation_feature_changes_only_python_documentation_provenance() {
        let with_documentation = build_builtin_analyzer_registry(BuiltinAnalyzerFeatures {
            documentation: true,
        })
        .expect("Python analyzer with documentation should initialize");
        let without_documentation = build_builtin_analyzer_registry(BuiltinAnalyzerFeatures {
            documentation: false,
        })
        .expect("Python analyzer without documentation should initialize");
        let language = LanguageId::new("python");
        let with_descriptor = with_documentation
            .descriptor_for(&language)
            .expect("Python should be registered");
        let without_descriptor = without_documentation
            .descriptor_for(&language)
            .expect("Python should be registered");

        assert_eq!(with_descriptor.id, without_descriptor.id);
        assert_eq!(with_descriptor.version, without_descriptor.version);
        assert_eq!(with_descriptor.level, without_descriptor.level);
        assert_eq!(
            with_descriptor.grammar,
            Some(GrammarDescriptor {
                name: "tree-sitter-python".to_owned(),
                version: "0.25.0".to_owned(),
            })
        );
        assert_eq!(with_descriptor.grammar, without_descriptor.grammar);
        assert!(
            with_descriptor
                .capabilities
                .contains(&AnalyzerCapability::Documentation)
        );
        assert!(
            !without_descriptor
                .capabilities
                .contains(&AnalyzerCapability::Documentation)
        );
        let mut expected_capabilities = with_descriptor.capabilities.clone();
        expected_capabilities.remove(&AnalyzerCapability::Documentation);
        assert_eq!(expected_capabilities, without_descriptor.capabilities);
        assert!(
            with_descriptor
                .queries
                .iter()
                .any(|query| query.name == "docstrings")
        );
        let non_documentation_queries = with_descriptor
            .queries
            .iter()
            .filter(|query| query.name != "docstrings")
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(non_documentation_queries, without_descriptor.queries);
    }
}
