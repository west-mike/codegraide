//! Application composition for shipped call resolvers. No graph or output policy.
use crate::args::CallLanguageArgument;
use codegraide_analyzer_python::{PythonEnvironmentSelection, PythonResolutionOptions};
use codegraide_core::{
    ProjectCallResolution, ProjectLanguageModule, ProjectSymbol, RepositoryAnalysis,
};
use std::path::Path;

pub(crate) struct ResolvedCalls {
    pub symbols: Vec<ProjectSymbol>,
    pub resolutions: Vec<ProjectCallResolution>,
    pub diagnostics: Vec<String>,
    pub modules: Vec<ProjectLanguageModule>,
}

pub(crate) fn resolve(
    language: CallLanguageArgument,
    analysis: &RepositoryAnalysis,
    python: Option<&Path>,
    venv: Option<&Path>,
    compilation_database: Option<&Path>,
) -> Result<ResolvedCalls, String> {
    match language {
        CallLanguageArgument::Rust => {
            let dependencies = codegraide_analyzer_rust::resolve_rust_dependencies(analysis)
                .map_err(|e| e.to_string())?;
            let resolution = codegraide_analyzer_rust::resolve_rust_calls(analysis, &dependencies);
            Ok(ResolvedCalls {
                symbols: resolution.symbols,
                resolutions: resolution.resolutions,
                diagnostics: dependencies
                    .diagnostics
                    .into_iter()
                    .chain(resolution.diagnostics)
                    .collect(),
                modules: Vec::new(),
            })
        }
        CallLanguageArgument::Python => {
            let environment = python
                .map(|path| PythonEnvironmentSelection::Interpreter(path.into()))
                .or_else(|| {
                    venv.map(|path| PythonEnvironmentSelection::VirtualEnvironment(path.into()))
                });
            let dependencies = codegraide_analyzer_python::resolve_python_dependencies(
                analysis,
                &PythonResolutionOptions { environment },
            )
            .map_err(|e| format!("could not resolve Python imports for call analysis: {e}"))?;
            let resolution =
                codegraide_analyzer_python::resolve_python_calls(analysis, &dependencies);
            Ok(ResolvedCalls {
                symbols: resolution.symbols,
                resolutions: resolution.resolutions,
                diagnostics: dependencies
                    .diagnostics
                    .into_iter()
                    .chain(resolution.diagnostics)
                    .collect(),
                modules: Vec::new(),
            })
        }
        CallLanguageArgument::Cpp => {
            let options = codegraide_analyzer_cpp::CppResolutionOptions {
                compilation_database: compilation_database.map(Path::to_path_buf),
            };
            let dependencies = codegraide_analyzer_cpp::resolve_cpp_dependencies(
                analysis, &options,
            )
            .map_err(|e| format!("could not resolve C++ includes for call analysis: {e}"))?;
            let resolution = codegraide_analyzer_cpp::resolve_cpp_calls(analysis, &dependencies);
            Ok(ResolvedCalls {
                symbols: resolution.symbols,
                resolutions: resolution.resolutions,
                diagnostics: dependencies
                    .diagnostics
                    .into_iter()
                    .chain(resolution.diagnostics)
                    .collect(),
                modules: resolution.modules,
            })
        }
    }
}
