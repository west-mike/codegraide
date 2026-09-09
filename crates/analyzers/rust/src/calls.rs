use crate::project::{enclosing_module, expand_path, file_roots, files};
use crate::syntax::qualify;
use codegraide_core::{
    CallForm, CallReference, CallResolutionOutcome, DependencyResolutionOutcome, DependencyTarget,
    ImportScope, LanguageId, ModuleId, ProjectCallResolution, ProjectSymbol, ProjectSymbolId,
    ProjectSymbolLocation, RepositoryAnalysis, ResolvedProjectDependencies, SymbolKind,
    SymbolLinkStatus, SymbolQualification,
};
use std::collections::{BTreeMap, BTreeSet};

pub struct RustCallResolution {
    pub symbols: Vec<ProjectSymbol>,
    pub resolutions: Vec<ProjectCallResolution>,
    pub diagnostics: Vec<String>,
}

/// Index each written definition independently. Trait requirements are declarations,
/// never automatically merged with implementations on unrelated concrete types.
pub fn resolve_rust_calls(
    analysis: &RepositoryAnalysis,
    dependencies: &ResolvedProjectDependencies,
) -> RustCallResolution {
    let catalog = dependencies
        .local_units
        .iter()
        .map(|m| (m.id.qualified_name().to_owned(), m.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut symbols = vec![];
    let mut syntax = BTreeMap::new();
    let mut ordinals = BTreeMap::new();
    let mut contexts = BTreeMap::new();
    for file in files(analysis) {
        for root in file_roots(&catalog, &file.path) {
            for s in &file.facts.symbols {
                let name = qualify(&root, &s.qualified_name);
                let ordinal = ordinals.entry((name.clone(), s.kind)).or_insert(0);
                *ordinal += 1;
                let location = ProjectSymbolLocation {
                    path: file.path.clone(),
                    span: s.span,
                };
                let symbol = ProjectSymbol {
                    id: ProjectSymbolId {
                        qualification: SymbolQualification::Project,
                        language: LanguageId::new("rust"),
                        module: ModuleId::new(LanguageId::new("rust"), &root),
                        qualified_name: name,
                        kind: s.kind,
                        duplicate_ordinal: *ordinal,
                    },
                    path: file.path.clone(),
                    span: s.span,
                    signature: s.callable_signature.clone(),
                    declarations: vec![],
                    definition: Some(location),
                    link_status: SymbolLinkStatus::DefinitionOnly,
                    language_module: Some(qualify(
                        &root,
                        &enclosing_module(file, s.parent_id.as_ref()),
                    )),
                    architecture_groups: vec![],
                    primary_architecture_group: None,
                    call_flow: file
                        .facts
                        .call_flows
                        .get(&s.id)
                        .cloned()
                        .map(std::sync::Arc::new),
                };
                syntax.insert(
                    (file.path.clone(), root.clone(), s.id.clone()),
                    symbols.len(),
                );
                contexts.insert(
                    symbol.id.clone(),
                    qualify(&root, &enclosing_module(file, s.parent_id.as_ref())),
                );
                symbols.push(symbol);
            }
            for d in &file.facts.declarations {
                let name = qualify(&root, &d.qualified_name);
                let ordinal = ordinals.entry((name.clone(), d.kind)).or_insert(0);
                *ordinal += 1;
                symbols.push(ProjectSymbol {
                    id: ProjectSymbolId {
                        qualification: SymbolQualification::Project,
                        language: LanguageId::new("rust"),
                        module: ModuleId::new(LanguageId::new("rust"), &root),
                        qualified_name: name,
                        kind: d.kind,
                        duplicate_ordinal: *ordinal,
                    },
                    path: file.path.clone(),
                    span: d.span,
                    signature: d.callable_signature.clone(),
                    declarations: vec![ProjectSymbolLocation {
                        path: file.path.clone(),
                        span: d.span,
                    }],
                    definition: None,
                    link_status: SymbolLinkStatus::DeclarationOnly,
                    language_module: Some(root.clone()),
                    architecture_groups: vec![],
                    primary_architecture_group: None,
                    call_flow: None,
                });
            }
        }
    }
    let mut by_name = BTreeMap::<String, Vec<usize>>::new();
    for (i, s) in symbols.iter().enumerate() {
        by_name
            .entry(s.id.qualified_name.clone())
            .or_default()
            .push(i);
    }
    let mut bindings = BTreeMap::<String, BTreeSet<String>>::new();
    for resolution in &dependencies.resolutions {
        let Some(import) = resolution.reference.as_import() else {
            continue;
        };
        if import.wildcard
            || import.context.conditional
            || import.context.scope == ImportScope::Callable
        {
            continue;
        }
        let Some(requested) = &import.module else {
            continue;
        };
        let spelling = requested.rsplit("::").next().unwrap_or(requested);
        let target = match &resolution.outcome {
            DependencyResolutionOutcome::Exact(DependencyTarget::LocalModule(m)) => {
                if m.id.qualified_name().rsplit("::").next() == Some(spelling) {
                    m.id.qualified_name().to_owned()
                } else {
                    qualify(m.id.qualified_name(), spelling)
                }
            }
            DependencyResolutionOutcome::Exact(DependencyTarget::StandardLibrary(_)) => {
                requested.clone()
            }
            _ => continue,
        };
        let binding = import.alias.as_deref().unwrap_or(spelling);
        bindings
            .entry(qualify(resolution.source_module.qualified_name(), binding))
            .or_default()
            .insert(target);
    }
    let mut resolutions = vec![];
    for file in files(analysis) {
        for root in file_roots(&catalog, &file.path) {
            for call in &file.facts.calls {
                let Some(id) = &call.enclosing_symbol else {
                    continue;
                };
                let Some(&source_index) =
                    syntax.get(&(file.path.clone(), root.clone(), id.clone()))
                else {
                    continue;
                };
                let source = &symbols[source_index];
                let context = &contexts[&source.id];
                let outcome = if !call.syntax_complete
                    || call.preprocessing_uncertain
                    || call.form == CallForm::Unknown
                {
                    CallResolutionOutcome::Unavailable(
                        "Macro expansion, cfg selection or complete syntax is required".into(),
                    )
                } else {
                    resolve_call(call, source, context, &symbols, &by_name, &bindings)
                };
                resolutions.push(ProjectCallResolution {
                    source: source.clone(),
                    source_path: file.path.clone(),
                    reference: call.clone(),
                    outcome,
                });
            }
        }
    }
    RustCallResolution { symbols, resolutions, diagnostics: vec!["Rust calls use written lexical paths and imports; receiver inference, trait dispatch, callbacks and macros are not compiler-resolved".into()] }
}
fn resolve_call(
    call: &CallReference,
    source: &ProjectSymbol,
    context: &str,
    symbols: &[ProjectSymbol],
    by_name: &BTreeMap<String, Vec<usize>>,
    bindings: &BTreeMap<String, BTreeSet<String>>,
) -> CallResolutionOutcome {
    if call.form == CallForm::Functor {
        return CallResolutionOutcome::Unresolved(
            "Callable expression needs type information".into(),
        );
    }
    let mut paths = Vec::new();
    let mut inferred = false;
    if call.form == CallForm::Member {
        let method = call
            .components
            .last()
            .map(String::as_str)
            .unwrap_or(&call.callee);
        let owner = if call.receiver.as_deref() == Some("self") {
            source
                .id
                .qualified_name
                .rsplit_once("::")
                .map(|(owner, _)| owner.to_owned())
        } else if let Some(ty) = &call.receiver_type_hint {
            Some(qualify(
                context,
                ty.trim_start_matches('&').trim_start_matches("mut "),
            ))
        } else {
            source
                .signature
                .as_ref()
                .and_then(|s| {
                    s.parameters
                        .iter()
                        .find(|p| p.name.as_deref() == call.receiver.as_deref())
                })
                .and_then(|p| p.type_spelling.as_deref())
                .map(|ty| {
                    qualify(
                        context,
                        ty.trim_start_matches('&').trim_start_matches("mut "),
                    )
                })
        };
        if let Some(owner) = owner {
            paths.push(qualify(&owner, method));
            inferred = true;
        } else {
            return CallResolutionOutcome::Unresolved(
                "Receiver type and trait dispatch are unknown".into(),
            );
        }
    } else if let Some(tail) = call.callee.strip_prefix("Self::") {
        if let Some((owner, _)) = source.id.qualified_name.rsplit_once("::") {
            paths.push(qualify(owner, tail));
        }
    } else if call.callee.starts_with("crate::")
        || call.callee.starts_with("self::")
        || call.callee.starts_with("super::")
    {
        paths.push(expand_path(&call.callee, context, None));
    } else {
        // Nested item scope first, then the containing module. Never use a global
        // unique-name search: another crate's private function is not visible here.
        paths.push(qualify(&source.id.qualified_name, &call.callee));
        paths.push(qualify(context, &call.callee));
        paths.push(call.callee.clone());
    }
    if call.form == CallForm::Free
        && source.signature.as_ref().is_some_and(|s| {
            s.parameters
                .iter()
                .any(|p| p.name.as_deref() == Some(&call.callee))
        })
    {
        return CallResolutionOutcome::Unresolved(
            "Call through a parameter; runtime target is unknown".into(),
        );
    }
    for path in paths {
        let expanded = expand_bindings(&path, bindings, &mut BTreeSet::new(), 0);
        let mut candidates = expanded
            .iter()
            .filter_map(|p| by_name.get(p))
            .flatten()
            .map(|&i| &symbols[i])
            .filter(|s| {
                matches!(
                    s.id.kind,
                    SymbolKind::Function
                        | SymbolKind::Method
                        | SymbolKind::Lambda
                        | SymbolKind::Struct
                        | SymbolKind::Enum
                        | SymbolKind::Union
                )
            })
            .cloned()
            .collect::<Vec<_>>();
        candidates.sort();
        candidates.dedup();
        match candidates.as_slice() {
            [target] if target.definition.is_none() => {
                return CallResolutionOutcome::Unavailable(
                    "Trait or extern declaration has no unique written implementation".into(),
                );
            }
            [target] if inferred => {
                return CallResolutionOutcome::Inferred {
                    target: target.clone(),
                    alternatives: vec![],
                    reason:
                        "Written receiver owner/type; trait selection and autoderef are not checked"
                            .into(),
                };
            }
            [target] => return CallResolutionOutcome::Exact(target.clone()),
            [] => {}
            _ => return CallResolutionOutcome::Ambiguous(candidates),
        }
        if expanded
            .iter()
            .any(|p| matches!(p.split("::").next(), Some("std" | "core" | "alloc")))
        {
            return CallResolutionOutcome::External(call.callee.clone());
        }
    }
    CallResolutionOutcome::Unresolved("No unique visible written target; external dependencies, reexports or type information may be required".into())
}
fn expand_bindings(
    path: &str,
    bindings: &BTreeMap<String, BTreeSet<String>>,
    visited: &mut BTreeSet<String>,
    depth: usize,
) -> BTreeSet<String> {
    if depth > 32 || !visited.insert(path.into()) {
        return BTreeSet::new();
    }
    let mut prefix = path;
    loop {
        if let Some(targets) = bindings.get(prefix) {
            let tail = &path[prefix.len()..];
            return targets
                .iter()
                .flat_map(|target| {
                    expand_bindings(&format!("{target}{tail}"), bindings, visited, depth + 1)
                })
                .collect();
        }
        let Some((parent, _)) = prefix.rsplit_once("::") else {
            break;
        };
        prefix = parent;
    }
    [path.into()].into_iter().collect()
}
