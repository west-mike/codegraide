//! Call-command preparation: validate input, compose analysis and build its view.
//! Terminal messages, serialization, HTML publication and exit codes stay in main.
use crate::args::{CallDirectionArgument, CallLanguageArgument, CallOutputFormat};
use crate::bootstrap::{BuiltinAnalyzerFeatures, build_builtin_analyzer_registry};
use crate::call_resolution;
use codegraide_core::{
    AnalysisOptions, AnalyzerCapability, CallDirection, CallGraphAnalysis, CallGraphFilter,
    CallGraphView, RepositoryAnalysis, analyze_call_graph_with_modules, analyze_repository,
    filter_call_graph,
};
use std::{collections::BTreeSet, path::Path};

#[derive(Debug, Clone, Copy)]
pub(crate) struct CallRequest<'a> {
    pub(crate) path: &'a Path,
    pub(crate) language: Option<CallLanguageArgument>,
    pub(crate) compile_commands: Option<&'a Path>,
    pub(crate) architecture: Option<&'a Path>,
    pub(crate) python: Option<&'a Path>,
    pub(crate) venv: Option<&'a Path>,
    pub(crate) focus: &'a [String],
    pub(crate) direction: Option<CallDirectionArgument>,
    pub(crate) depth: Option<usize>,
    pub(crate) exact_only: bool,
    pub(crate) local_only: bool,
    pub(crate) cycles_only: bool,
    pub(crate) format: CallOutputFormat,
    pub(crate) output: Option<&'a Path>,
    pub(crate) open: bool,
    pub(crate) include_source: bool,
    pub(crate) max_expansion_depth: Option<u8>,
}

pub(crate) struct PreparedCalls {
    pub language: CallLanguageArgument,
    pub graph: CallGraphAnalysis,
    pub view: CallGraphView,
    pub diagnostics: Vec<String>,
}

impl CallRequest<'_> {
    fn validate(&self) -> Result<(), String> {
        for (active, message) in [
            (self.output.is_some(), "--output requires --format html"),
            (self.open, "--open requires --format html"),
            (
                self.include_source,
                "--include-source requires --format html",
            ),
        ] {
            if active && self.format != CallOutputFormat::Html {
                return Err(message.into());
            }
        }
        if self.max_expansion_depth.is_some()
            && (!self.include_source || self.format != CallOutputFormat::Html)
        {
            return Err("--max-expansion-depth requires --include-source and --format html".into());
        }
        if !self.path.is_dir() {
            return Err(format!(
                "call analysis requires a project directory: {}",
                self.path.display()
            ));
        }
        Ok(())
    }

    fn validate_language(&self, language: CallLanguageArgument) -> Result<(), String> {
        if language != CallLanguageArgument::Python
            && (self.python.is_some() || self.venv.is_some())
        {
            return Err("--python and --venv apply only to --language python".into());
        }
        if language != CallLanguageArgument::Cpp && self.compile_commands.is_some() {
            return Err("--compile-commands applies only to --language cpp".into());
        }
        Ok(())
    }
}

fn select_language(
    analysis: &RepositoryAnalysis,
    requested: Option<CallLanguageArgument>,
) -> Result<CallLanguageArgument, String> {
    let present = analysis
        .analyzers
        .iter()
        .filter(|run| {
            !run.files.is_empty()
                && run
                    .descriptor
                    .capabilities
                    .contains(&AnalyzerCapability::CallReferences)
        })
        .map(|run| run.descriptor.language.as_str())
        .collect::<BTreeSet<_>>();
    match requested {
        Some(language) if present.contains(language.as_str()) => Ok(language),
        Some(language) => Err(format!("no {} files with call analysis support were found", language.as_str())),
        None if present.len() > 1 => Err("call analysis found multiple languages; select --language python, --language cpp, or --language rust".into()),
        None => [CallLanguageArgument::Cpp, CallLanguageArgument::Rust, CallLanguageArgument::Python]
            .into_iter().find(|language| present.contains(language.as_str()))
            .ok_or_else(|| "no files with call analysis support were found".into()),
    }
}

pub(crate) fn prepare(request: &CallRequest<'_>) -> Result<PreparedCalls, String> {
    request.validate()?;
    let mut registry = build_builtin_analyzer_registry(BuiltinAnalyzerFeatures {
        documentation: false,
    })
    .map_err(|error| error.to_string())?;
    let analysis = analyze_repository(
        &AnalysisOptions {
            target: request.path.to_path_buf(),
            ..AnalysisOptions::default()
        },
        &mut registry,
    )
    .map_err(|error| format!("failed to analyze call project: {error}"))?;
    let language = select_language(&analysis, request.language)?;
    request.validate_language(language)?;
    let call_resolution::ResolvedCalls {
        mut symbols,
        mut resolutions,
        diagnostics,
        modules,
    } = call_resolution::resolve(
        language,
        &analysis,
        request.python,
        request.venv,
        request.compile_commands,
    )?;
    if let Some(path) = request.architecture {
        codegraide_core::apply_architecture_to_calls(path, &mut symbols, &mut resolutions)
            .map_err(|error| error.to_string())?;
    }
    let graph = analyze_call_graph_with_modules(&symbols, &resolutions, modules)
        .map_err(|error| format!("invalid call graph: {error}"))?;
    let view = filter_call_graph(
        &graph,
        &CallGraphFilter {
            focus_symbols: request.focus.to_vec(),
            direction: request
                .direction
                .map(Into::into)
                .unwrap_or(CallDirection::Both),
            depth: request.depth.unwrap_or(1),
            exact_only: request.exact_only,
            local_only: request.local_only,
            cycles_only: request.cycles_only,
        },
    )
    .map_err(|error| format!("could not filter call graph: {error}"))?;
    Ok(PreparedCalls {
        language,
        graph,
        view,
        diagnostics,
    })
}
