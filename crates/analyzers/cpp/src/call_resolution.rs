use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use codegraide_core::{
    CallForm, CallReference, CallResolutionOutcome, CallableSignature, DependencyResolutionOutcome,
    DependencyTarget, ProjectCallResolution, ProjectLanguageModule, ProjectSymbol,
    RepositoryAnalysis, SymbolKind, SymbolLinkStatus, UsingReference, UsingReferenceKind,
};

use crate::CppDependencyResolution;

pub const CPP_SYMBOL_INDEX_DEFINITION_VERSION: &str = "cpp-symbol-index-v2";
pub const CPP_DECLARATION_LINK_DEFINITION_VERSION: &str = "cpp-declaration-definition-linking-v2";
pub const CPP_CALL_RESOLUTION_DEFINITION_VERSION: &str = "cpp-call-resolution-v1";

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct CppCallResolution {
    pub symbols: Vec<ProjectSymbol>,
    pub resolutions: Vec<ProjectCallResolution>,
    pub modules: Vec<ProjectLanguageModule>,
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct CandidateRank {
    qualification: u8,
    visibility: u8,
    signature: u8,
}

pub fn resolve_cpp_calls(
    analysis: &RepositoryAnalysis,
    dependencies: &CppDependencyResolution,
) -> CppCallResolution {
    let mut visibility = build_visibility(dependencies);
    let crate::symbol_index::CallIndex {
        symbols,
        by_syntax_id,
        file_initializers,
    } = crate::symbol_index::build(analysis, &visibility);
    add_module_visibility(analysis, &symbols, &mut visibility);
    let using_by_path = analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
        .flat_map(|run| run.files.iter())
        .map(|file| (file.path.clone(), file.facts.using_references.clone()))
        .collect::<BTreeMap<_, _>>();
    let by_terminal = symbols.iter().enumerate().fold(
        BTreeMap::<String, Vec<usize>>::new(),
        |mut catalog, (index, symbol)| {
            catalog
                .entry(terminal_name(&symbol.id.qualified_name).to_owned())
                .or_default()
                .push(index);
            catalog
        },
    );
    let mut resolutions = Vec::new();
    let diagnostics = Vec::new();
    for run in analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
    {
        for file in &run.files {
            for call in &file.facts.calls {
                let source_index = call
                    .enclosing_symbol
                    .as_ref()
                    .and_then(|id| by_syntax_id.get(&(file.path.clone(), id.as_str().to_owned())))
                    .or_else(|| file_initializers.get(&file.path))
                    .expect("a C++ file with calls has a synthetic initialization owner");
                let source = symbols[*source_index].clone();
                let outcome = resolve_call(
                    call,
                    &source,
                    &file.path,
                    &symbols,
                    &by_terminal,
                    &visibility,
                    using_by_path
                        .get(&file.path)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                );
                resolutions.push(ProjectCallResolution {
                    source,
                    source_path: file.path.clone(),
                    reference: call.clone(),
                    outcome,
                });
            }
        }
    }
    resolutions.sort_by(|left, right| {
        left.source_path.cmp(&right.source_path).then_with(|| {
            left.reference
                .span
                .start_byte
                .cmp(&right.reference.span.start_byte)
        })
    });
    let modules = analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
        .flat_map(|run| run.files.iter())
        .flat_map(|file| {
            file.facts
                .modules
                .iter()
                .cloned()
                .map(|module| ProjectLanguageModule {
                    path: file.path.clone(),
                    module,
                    imports: file.facts.module_imports.clone(),
                    exports: file.facts.module_exports.clone(),
                })
        })
        .collect();
    CppCallResolution {
        symbols,
        resolutions,
        modules,
        diagnostics,
    }
}

fn build_visibility(
    dependencies: &CppDependencyResolution,
) -> BTreeMap<PathBuf, BTreeMap<PathBuf, u8>> {
    let mut adjacency = BTreeMap::<PathBuf, Vec<(PathBuf, u8)>>::new();
    for resolution in &dependencies.resolutions {
        let (target, rank) = match &resolution.outcome {
            DependencyResolutionOutcome::Exact(DependencyTarget::LocalModule(target)) => {
                (&target.path, 1)
            }
            DependencyResolutionOutcome::Inferred {
                target: DependencyTarget::LocalModule(target),
                ..
            } => (&target.path, 2),
            _ => continue,
        };
        adjacency
            .entry(resolution.source_path.clone())
            .or_default()
            .push((target.clone(), rank));
    }
    let mut result = BTreeMap::new();
    for source in dependencies
        .local_modules
        .iter()
        .map(|module| module.path.clone())
    {
        let mut visible = BTreeMap::from([(source.clone(), 0)]);
        let mut queue = VecDeque::from([(source.clone(), 0u8)]);
        while let Some((current, inherited_rank)) = queue.pop_front() {
            for (target, edge_rank) in adjacency.get(&current).into_iter().flatten() {
                let rank = inherited_rank.max(*edge_rank);
                if visible.get(target).is_none_or(|existing| rank < *existing) {
                    visible.insert(target.clone(), rank);
                    queue.push_back((target.clone(), rank));
                }
            }
        }
        result.insert(source, visible);
    }
    result
}

fn add_module_visibility(
    analysis: &RepositoryAnalysis,
    symbols: &[ProjectSymbol],
    visibility: &mut BTreeMap<PathBuf, BTreeMap<PathBuf, u8>>,
) {
    let paths_by_module = symbols.iter().fold(
        BTreeMap::<String, BTreeSet<PathBuf>>::new(),
        |mut result, symbol| {
            if let Some(module) = &symbol.language_module {
                result
                    .entry(module.clone())
                    .or_default()
                    .insert(symbol.path.clone());
            }
            result
        },
    );
    for run in analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
    {
        for file in &run.files {
            let visible = visibility.entry(file.path.clone()).or_default();
            for import in &file.facts.module_imports {
                let rank = u8::from(import.conditional || !import.complete);
                for path in paths_by_module.get(&import.target).into_iter().flatten() {
                    visible
                        .entry(path.clone())
                        .and_modify(|current| *current = (*current).min(rank))
                        .or_insert(rank);
                }
            }
        }
    }
}

fn resolve_call(
    call: &CallReference,
    source: &ProjectSymbol,
    source_path: &PathBuf,
    symbols: &[ProjectSymbol],
    by_terminal: &BTreeMap<String, Vec<usize>>,
    visibility: &BTreeMap<PathBuf, BTreeMap<PathBuf, u8>>,
    using_references: &[UsingReference],
) -> CallResolutionOutcome {
    if !call.syntax_complete || call.preprocessing_uncertain {
        return CallResolutionOutcome::Unavailable(
            "parser recovery or conditional preprocessing affects this call".to_owned(),
        );
    }
    if call.form == CallForm::Unknown {
        return CallResolutionOutcome::Unavailable(
            "function-pointer or otherwise unknown callable ownership".to_owned(),
        );
    }
    let active_using = using_references
        .iter()
        .filter(|reference| reference.span.start_byte < call.span.start_byte)
        .collect::<Vec<_>>();
    let alias_terminal = active_using.iter().find_map(|reference| {
        (reference.kind == UsingReferenceKind::Alias
            && reference.alias.as_deref() == call.components.last().map(String::as_str))
        .then(|| terminal_name(&reference.target))
    });
    let terminal = if call.form == CallForm::Functor {
        "operator()"
    } else {
        alias_terminal.unwrap_or_else(|| {
            call.components
                .last()
                .map(String::as_str)
                .unwrap_or(call.callee.as_str())
        })
    };
    let mut ranked = by_terminal
        .get(terminal)
        .into_iter()
        .flatten()
        .filter_map(|index| {
            let candidate = &symbols[*index];
            if !callable_kind_compatible(call, candidate) {
                return None;
            }
            let visibility_rank = candidate_visibility_rank(
                candidate,
                source_path,
                call.span.start_byte,
                visibility.get(source_path)?,
            )?;
            let signature_rank = signature_rank(call, candidate.signature.as_ref())?;
            let qualification = crate::qualification::rank(
                call,
                &source.id.qualified_name,
                &candidate.id.qualified_name,
                using_references,
            )?;
            Some((
                CandidateRank {
                    qualification,
                    visibility: visibility_rank,
                    signature: signature_rank,
                },
                candidate.clone(),
            ))
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    let Some((best_rank, best)) = ranked.first().cloned() else {
        if call.callee.starts_with("std::") {
            return CallResolutionOutcome::External(call.callee.clone());
        }
        return CallResolutionOutcome::Unresolved(format!(
            "no visible signature-compatible target for {}",
            call.callee
        ));
    };
    let best_ties = ranked
        .iter()
        .take_while(|(rank, _)| *rank == best_rank)
        .map(|(_, candidate)| candidate.clone())
        .collect::<Vec<_>>();
    if best_ties.len() > 1 {
        return CallResolutionOutcome::Ambiguous(
            ranked.into_iter().map(|(_, candidate)| candidate).collect(),
        );
    }
    let alternatives = ranked
        .into_iter()
        .skip(1)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    let exact = best_rank.qualification == 0
        && best_rank.visibility <= 1
        && best_rank.signature == 0
        && best.link_status != SymbolLinkStatus::Ambiguous
        && !best
            .signature
            .as_ref()
            .is_some_and(|signature| signature.virtual_dispatch);
    if exact {
        CallResolutionOutcome::Exact(best)
    } else {
        let virtual_note = if best
            .signature
            .as_ref()
            .is_some_and(|signature| signature.virtual_dispatch)
        {
            "; virtual dispatch may select an override"
        } else {
            ""
        };
        CallResolutionOutcome::Inferred {
            target: best,
            alternatives,
            reason: format!(
                "best syntactic candidate (qualification={}, visibility={}, signature={}){}",
                best_rank.qualification, best_rank.visibility, best_rank.signature, virtual_note
            ),
        }
    }
}

fn callable_kind_compatible(call: &CallReference, candidate: &ProjectSymbol) -> bool {
    if !matches!(
        candidate.id.kind,
        SymbolKind::Function | SymbolKind::Method | SymbolKind::Lambda
    ) {
        return false;
    }
    let name = terminal_name(&candidate.id.qualified_name);
    match call.form {
        CallForm::Constructor => candidate
            .id
            .qualified_name
            .rsplit_once("::")
            .is_some_and(|(owner, _)| terminal_name(owner) == name),
        CallForm::Functor => name == "operator()",
        _ => true,
    }
}

fn candidate_visibility_rank(
    candidate: &ProjectSymbol,
    source_path: &PathBuf,
    call_start: usize,
    visible: &BTreeMap<PathBuf, u8>,
) -> Option<u8> {
    candidate
        .declarations
        .iter()
        .chain(candidate.definition.iter())
        .filter(|location| location.path != *source_path || location.span.start_byte < call_start)
        .map(|location| &location.path)
        .chain(
            ((candidate.path != *source_path || candidate.span.start_byte < call_start)
                && candidate.declarations.is_empty()
                && candidate.definition.is_none())
            .then_some(&candidate.path),
        )
        .filter_map(|path| visible.get(path).copied())
        .min()
}

fn signature_rank(call: &CallReference, signature: Option<&CallableSignature>) -> Option<u8> {
    let Some(signature) = signature else {
        return Some(2);
    };
    let required = signature
        .parameters
        .iter()
        .filter(|parameter| !parameter.has_default && !parameter.variadic)
        .count();
    let maximum = signature
        .parameters
        .iter()
        .all(|parameter| !parameter.variadic)
        .then_some(signature.parameters.len());
    let count = call.arguments.positional;
    if count < required || maximum.is_some_and(|maximum| count > maximum) {
        return None;
    }
    if call.argument_details.is_empty() && signature.parameters.is_empty() {
        return Some(0);
    }
    if call.argument_details.is_empty() || signature.parameters.is_empty() {
        return Some(1);
    }
    let mut known = 0;
    for (argument, parameter) in call.argument_details.iter().zip(&signature.parameters) {
        let (Some(argument), Some(parameter)) = (
            argument.type_hint.as_deref(),
            parameter.type_spelling.as_deref(),
        ) else {
            continue;
        };
        if !type_compatible(argument, parameter) {
            return None;
        }
        known += 1;
    }
    Some(u8::from(known != call.argument_details.len()))
}

fn type_compatible(argument: &str, parameter: &str) -> bool {
    let parameter = parameter.replace([' ', '\t', '\n', '\r'], "");
    match argument {
        "string-literal" => {
            parameter.contains("string")
                || parameter.contains("char*")
                || parameter.contains("char[")
                || parameter.contains("string_view")
        }
        "bool" => parameter.contains("bool"),
        "integer-literal" => ["int", "long", "short", "size_t", "uint", "char"]
            .iter()
            .any(|name| parameter.contains(name)),
        "floating-literal" => {
            parameter.contains("float")
                || parameter.contains("double")
                || parameter.contains("longdouble")
        }
        "null-pointer" => parameter.contains('*') || parameter.contains("nullptr_t"),
        declared => {
            let declared = declared.replace([' ', '\t', '\n', '\r'], "");
            parameter.trim_matches(['&', '*']) == declared.trim_matches(['&', '*'])
                || parameter.ends_with(&declared)
        }
    }
}

fn terminal_name(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}
