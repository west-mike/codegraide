//! Prepare dependency bundles without terminal or publication side effects.
use crate::args::{DependencyDirectionArgument, DependencyOutputFormat};
use crate::bootstrap::{self, BuiltinAnalyzerFeatures, build_builtin_analyzer_registry};
use codegraide_core::{
    AnalysisOptions, DependencyDirection, DependencyEnvironmentReport, DependencyGraphAnalysis,
    DependencyGraphFilter, DependencyGraphInputExclusions, DependencyGraphQuery,
    DependencyGraphQueryResult, DependencyGraphView, DependencyQueryDirection, DependencyResolver,
    DependencyResolverContextReport, DependencyResolverReport, LanguageId, RepositoryAnalysis,
    UnavailableDependencyLanguage, analyze_dependency_graph, analyze_repository,
    dependency_query_view, filter_dependency_graph, query_dependency_graph,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Debug, Clone, Copy)]
pub(crate) struct DependencyRequest<'a> {
    pub(crate) path: &'a Path,
    pub(crate) languages: &'a [String],
    pub(crate) compile_commands: Option<&'a Path>,
    pub(crate) python: Option<&'a Path>,
    pub(crate) venv: Option<&'a Path>,
    pub(crate) focus: &'a [String],
    pub(crate) direction: Option<DependencyDirectionArgument>,
    pub(crate) depth: Option<usize>,
    pub(crate) path_from: Option<&'a str>,
    pub(crate) path_to: Option<&'a str>,
    pub(crate) closure: Option<&'a str>,
    pub(crate) exact_only: bool,
    pub(crate) local_only: bool,
    pub(crate) cycles_only: bool,
    pub(crate) exclusions: DependencyGraphInputExclusions,
    pub(crate) top: Option<usize>,
    pub(crate) format: DependencyOutputFormat,
    pub(crate) output: Option<&'a Path>,
    pub(crate) open: bool,
}

pub(crate) struct LanguageDependencyRun {
    pub(crate) node_labels: BTreeMap<String, String>,
    pub(crate) local_unit_kind: codegraide_core::DependencyUnitKind,
    pub(crate) input_provenance: BTreeMap<String, String>,
    pub(crate) language: String,
    pub(crate) resolver: DependencyResolverReport,
    pub(crate) environment: Option<DependencyEnvironmentReport>,
    pub(crate) summary_lines: Vec<String>,
    pub(crate) graph: DependencyGraphAnalysis,
    pub(crate) view: DependencyGraphView,
    pub(crate) query: Option<DependencyGraphQueryResult>,
    pub(crate) diagnostics: Vec<String>,
}

pub(crate) struct PreparedDependencies {
    pub runs: Vec<LanguageDependencyRun>,
    pub unavailable: Vec<UnavailableDependencyLanguage>,
}
impl DependencyRequest<'_> {
    fn validate(&self) -> Result<(), String> {
        if self.output.is_some() && self.format != DependencyOutputFormat::Html {
            return Err("--output requires --format html".into());
        }
        if self.open && self.format != DependencyOutputFormat::Html {
            return Err("--open requires --format html".into());
        }
        if self.direction.is_some() && self.focus.is_empty() && self.closure.is_none() {
            return Err("--direction requires --focus or --closure".into());
        }
        if self.closure.is_some() && self.direction == Some(DependencyDirectionArgument::Both) {
            return Err("--closure direction must be dependencies or dependents, not both".into());
        }
        Ok(())
    }
}

pub(crate) fn prepare(request: &DependencyRequest<'_>) -> Result<PreparedDependencies, String> {
    request.validate()?;
    let dependency_registry = bootstrap::build_dependency_registry(
        request.python,
        request.venv,
        request.compile_commands,
    )
    .map_err(|error| format!("could not register dependency resolver: {error}"))?;
    let supported = dependency_registry
        .languages()
        .map(|language| language.as_str().to_owned())
        .collect::<BTreeSet<_>>();
    let requested = request
        .languages
        .iter()
        .map(|language| language.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    if let Some(language) = requested
        .iter()
        .find(|language| !supported.contains(language.as_str()))
    {
        return Err(format!(
            "dependency resolver {language:?} is not installed; installed resolvers: {}",
            supported.iter().cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    let metadata = request.path.metadata().map_err(|error| {
        format!(
            "cannot access dependency project {}: {error}",
            request.path.display()
        )
    })?;
    if !metadata.is_dir() {
        return Err(format!(
            "dependency analysis requires a project directory: {}",
            request.path.display()
        ));
    }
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
    .map_err(|error| {
        format!(
            "failed to analyze dependency project {}: {error}",
            request.path.display()
        )
    })?;
    let present = analysis
        .analyzers
        .iter()
        .filter(|run| !run.files.is_empty())
        .map(|run| run.descriptor.language.as_str().to_owned())
        .collect::<BTreeSet<_>>();
    let selected = supported
        .iter()
        .filter(|language| {
            (requested.is_empty() && present.contains(*language)) || requested.contains(*language)
        })
        .collect::<Vec<_>>();
    if request.compile_commands.is_some()
        && !selected.iter().any(|language| language.as_str() == "cpp")
    {
        return Err("--compile-commands requires the C++ dependency resolver".into());
    }
    if selected.len() > 1 && selectors_need_language(request) {
        return Err("graph selectors in a multi-language run must use language:identity, such as python:shop.api or cpp:src/main.cpp".into());
    }
    let runs = selected
        .into_iter()
        .map(|language| {
            let resolver = dependency_registry
                .get(&LanguageId::new(language))
                .ok_or_else(|| format!("selected dependency resolver {language} is unavailable"))?;
            build_dependency_run(&analysis, request, resolver)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let unavailable = analysis
        .inventory_languages
        .keys()
        .filter(|language| !supported.contains(language.as_str()))
        .map(|language| UnavailableDependencyLanguage {
            language: language.as_str().to_owned(),
            status: "resolver-not-installed",
            installation_hint: None,
        })
        .collect();
    Ok(PreparedDependencies { runs, unavailable })
}

fn selectors_need_language(request: &DependencyRequest<'_>) -> bool {
    request
        .focus
        .iter()
        .map(String::as_str)
        .chain(request.path_from)
        .chain(request.path_to)
        .chain(request.closure)
        .any(|selector| !selector.contains(':'))
}

fn selector_for_language(selector: &str, language: &str) -> Option<String> {
    match selector.split_once(':') {
        Some((prefix, value)) => (prefix == language).then(|| value.to_owned()),
        None => Some(selector.to_owned()),
    }
}

fn graph_projection(
    language: &str,
    graph: &DependencyGraphAnalysis,
    request: &DependencyRequest<'_>,
) -> Result<(DependencyGraphView, Option<DependencyGraphQueryResult>), String> {
    let focus_modules = request
        .focus
        .iter()
        .filter_map(|selector| selector_for_language(selector, language))
        .collect::<Vec<_>>();
    let query = match (request.path_from, request.path_to, request.closure) {
        (Some(from), Some(to), _) => {
            let from = selector_for_language(from, language);
            let to = selector_for_language(to, language);
            match (from, to) {
                (Some(from), Some(to)) => Some(DependencyGraphQuery::ShortestPath { from, to }),
                (None, None) => None,
                _ => return Err("dependency path endpoints must use the same language".to_owned()),
            }
        }
        (_, _, Some(module)) => {
            selector_for_language(module, language).map(|module| DependencyGraphQuery::Closure {
                module,
                direction: match request.direction {
                    Some(DependencyDirectionArgument::Dependents) => {
                        DependencyQueryDirection::Dependents
                    }
                    _ => DependencyQueryDirection::Dependencies,
                },
            })
        }
        _ => None,
    };
    let query_result = query
        .as_ref()
        .map(|query| query_dependency_graph(graph, query))
        .transpose()
        .map_err(|error| format!("could not query {language} dependency graph: {error}"))?;
    let mut view = if let Some(result) = &query_result {
        dependency_query_view(graph, result)
    } else {
        filter_dependency_graph(
            graph,
            &DependencyGraphFilter {
                focus_modules,
                direction: request
                    .direction
                    .map(Into::into)
                    .unwrap_or(DependencyDirection::Both),
                depth: request.depth.unwrap_or(1),
                exact_only: request.exact_only,
                local_only: request.local_only,
                cycles_only: request.cycles_only,
            },
        )
        .map_err(|error| format!("could not filter {language} dependency graph: {error}"))?
    };
    for node in &mut view.nodes {
        node.id = format!("{language}_{}", node.id);
    }
    Ok((view, query_result))
}

fn build_dependency_run(
    analysis: &RepositoryAnalysis,
    request: &DependencyRequest<'_>,
    resolver: &dyn DependencyResolver,
) -> Result<LanguageDependencyRun, String> {
    let descriptor = resolver.descriptor();
    let language = descriptor.language.as_str();
    let resolution = resolver
        .resolve(analysis)
        .map_err(|error| format!("could not resolve {language} dependencies: {error}"))?;
    let included = resolution
        .resolutions
        .iter()
        .filter(|resolution| request.exclusions.retains(&resolution.reference))
        .cloned()
        .collect::<Vec<_>>();
    let graph = analyze_dependency_graph(&resolution.local_units, &included)
        .map_err(|error| format!("could not build {language} dependency graph: {error}"))?;
    let (view, query) = graph_projection(language, &graph, request)?;
    let environment_report = environment_report(&resolution.metadata)
        .map_err(|error| format!("invalid {language} resolver environment: {error}"))?;
    Ok(LanguageDependencyRun {
        node_labels: view
            .nodes
            .iter()
            .filter(|node| {
                descriptor.local_unit_kind != codegraide_core::DependencyUnitKind::File
                    || node.node.kind() != codegraide_core::DependencyNodeKind::LocalModule
            })
            .map(|node| (node.id.clone(), resolver.display_label(node.node.name())))
            .collect(),
        local_unit_kind: descriptor.local_unit_kind,
        input_provenance: [
            (
                "match_patterns".into(),
                format!("{:?}", analysis.selection.match_patterns),
            ),
            ("include_ignored".into(), "[]".into()),
            (
                "input_exclusions".into(),
                format!("{:?}", request.exclusions),
            ),
            (
                "resolution_metadata".into(),
                format!("{:?}", resolution.metadata),
            ),
            (
                "compile_commands".into(),
                if request.compile_commands.is_some() {
                    "explicit (content not fingerprinted)".into()
                } else {
                    "none".into()
                },
            ),
        ]
        .into_iter()
        .collect(),
        language: language.to_owned(),
        resolver: DependencyResolverReport {
            id: descriptor.id.clone(),
            version: descriptor.version.clone(),
            definition_version: descriptor.definition_version.clone(),
            unit_kind: descriptor.local_unit_kind.as_str(),
            hierarchy_behavior: descriptor.hierarchy_behavior.clone(),
            resolution_capabilities: descriptor.resolution_capabilities.clone(),
            status: "available",
            context: resolution
                .context_coverage
                .iter()
                .map(|context| DependencyResolverContextReport {
                    kind: context.kind.clone(),
                    selected: context.selected,
                    total: context.total,
                    supported: context.supported,
                    unsupported: context.unsupported,
                })
                .collect(),
            limitations: descriptor.limitations.clone(),
        },
        environment: environment_report,
        summary_lines: resolution.summary_lines,
        graph,
        view,
        query,
        diagnostics: resolution.diagnostics,
    })
}

fn environment_report(
    metadata: &BTreeMap<String, String>,
) -> Result<Option<DependencyEnvironmentReport>, String> {
    let Some(selection) = metadata.get("environment-selection") else {
        return Ok(None);
    };
    let field = |name: &str| metadata.get(name).ok_or_else(|| format!("missing {name}"));
    Ok(Some(DependencyEnvironmentReport {
        selection: selection.clone(),
        implementation: field("environment-implementation")?.clone(),
        runtime_version: field("environment-version")?.clone(),
        virtual_environment: field("environment-is-virtual")?
            .parse()
            .map_err(|_| "environment-is-virtual must be true or false".to_owned())?,
        distribution_count: field("environment-distributions")?
            .parse()
            .map_err(|_| "environment-distributions must be a nonnegative integer".to_owned())?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_or_invalid_environment_metadata_returns_errors() {
        let mut metadata = BTreeMap::new();
        assert!(environment_report(&metadata).unwrap().is_none());
        metadata.insert("environment-selection".into(), "test".into());
        assert!(
            environment_report(&metadata)
                .unwrap_err()
                .contains("environment-implementation")
        );
        metadata.extend([
            ("environment-implementation".into(), "test-runtime".into()),
            ("environment-version".into(), "1".into()),
            ("environment-is-virtual".into(), "true".into()),
            ("environment-distributions".into(), "2".into()),
        ]);
        assert_eq!(
            environment_report(&metadata)
                .unwrap()
                .unwrap()
                .distribution_count,
            2
        );
        metadata.insert("environment-distributions".into(), "unknown".into());
        assert!(
            environment_report(&metadata)
                .unwrap_err()
                .contains("nonnegative integer")
        );
        metadata.insert("environment-distributions".into(), "2".into());
        metadata.insert("environment-is-virtual".into(), "unknown".into());
        assert!(
            environment_report(&metadata)
                .unwrap_err()
                .contains("true or false")
        );
    }
}
