use crate::imports::ImportIndex;
use crate::local_imports::LocalImports;
use crate::modules::file_roots;
use crate::names::{LookupPath, LookupPaths, lexical_name_exists, local_import_paths};
use crate::paths::qualify;
use crate::prelude::{PreludeIndex, import_may_shadow};
use crate::project::files;
use crate::scopes::VisibleSymbols;
use crate::symbol_index::SymbolIndex;
use codegraide_core::{
    CallForm, CallReference, CallResolutionOutcome, ProjectCallResolution, ProjectSymbol,
    RepositoryAnalysis, ResolvedProjectDependencies, SymbolKind,
};
use std::collections::BTreeMap;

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
    let index = SymbolIndex::new(analysis, &catalog);
    let visible = VisibleSymbols::new(&index.symbols, &index.by_name, files(analysis), &catalog);
    let local_imports = LocalImports::new(files(analysis), dependencies);
    let mut bindings = ImportIndex::new(dependencies);
    bindings.add_type_aliases(analysis, dependencies);
    bindings.add_exports(analysis, dependencies);
    let prelude = PreludeIndex::new(analysis, dependencies);
    let resolver = CallLookup {
        receiver_origin: None,
        visible: &visible,
        bindings: &bindings,
        prelude: &prelude,
        local_imports: &local_imports,
    };
    let mut resolutions = vec![];
    for file in files(analysis) {
        for root in file_roots(&catalog, &file.path) {
            let uncertain_tests = crate::test_attributes::uncertain_bodies(&file.facts, |parent| {
                let module = qualify(&root, &crate::modules::enclosing_module(file, parent));
                !prelude.builtin_tests_available(&module) || bindings.test_may_be_imported(&module)
            });
            for call in &file.facts.calls {
                let Some(id) = &call.enclosing_symbol else {
                    continue;
                };
                let Some((source, context)) = index.source(&file.path, &root, id) else {
                    continue;
                };
                let mut reference = call.clone();
                reference.preprocessing_uncertain |= uncertain_tests
                    .iter()
                    .any(|body| crate::scopes::contains(*body, call.span));
                let mut outcome = if !call.syntax_complete
                    || reference.preprocessing_uncertain
                    || call.form == CallForm::Unknown
                {
                    CallResolutionOutcome::Unavailable(
                        "Macro expansion, cfg selection or complete syntax is required".into(),
                    )
                } else {
                    resolver.resolve(call, source, context, 0)
                };
                if matches!(outcome, CallResolutionOutcome::Unresolved(_)) {
                    if let Some(boundary) = prelude.boundary(context, call) {
                        let head = call.callee.split("::").next().unwrap_or_default();
                        if !visible.type_parameter_may_shadow(source, head)
                            && !import_may_shadow(file, call, head)
                            && !lexical_name_exists(
                                call, source, context, head, &visible, &bindings,
                            )
                        {
                            outcome = CallResolutionOutcome::External(boundary);
                        }
                    }
                }
                outcome = validate_target_identity(outcome, &visible);
                resolutions.push(ProjectCallResolution {
                    source: source.clone(),
                    source_path: file.path.clone(),
                    reference,
                    outcome,
                });
            }
        }
    }
    RustCallResolution { symbols: index.symbols, resolutions, diagnostics: vec!["Rust calls use written lexical paths and imports; receiver inference, trait dispatch, callbacks and macros are not compiler-resolved".into()] }
}
// Target evidence is independent of the path, alias or receiver policy that
// selected it. Failed proof must not trigger another unsupported fallback.
fn validate_target_identity(
    outcome: CallResolutionOutcome,
    visible: &VisibleSymbols<'_>,
) -> CallResolutionOutcome {
    match &outcome {
        CallResolutionOutcome::Exact(target) | CallResolutionOutcome::Inferred { target, .. }
            if !visible.target_identity_stable(target) =>
        {
            CallResolutionOutcome::Unresolved(
                "Selected target requires stable declaration identity".into(),
            )
        }
        _ => outcome,
    }
}

#[derive(Clone, Copy)]
struct ReceiverOrigin<'a> {
    parameter_owner: &'a ProjectSymbol,
    call_owner: &'a ProjectSymbol,
    reference: &'a CallReference,
}

struct CallLookup<'a> {
    // Receiver evidence remains at the call origin while alias lookup changes scope.
    receiver_origin: Option<ReceiverOrigin<'a>>,
    visible: &'a VisibleSymbols<'a>,
    bindings: &'a ImportIndex,
    prelude: &'a PreludeIndex,
    local_imports: &'a LocalImports,
}
impl CallLookup<'_> {
    fn names(&self) -> crate::names::Lookup<'_> {
        crate::names::Lookup {
            visible: self.visible,
            bindings: self.bindings,
            prelude: self.prelude,
            local_imports: self.local_imports,
        }
    }

    fn resolve(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        context: &str,
        depth: usize,
    ) -> CallResolutionOutcome {
        if depth >= 32 {
            return CallResolutionOutcome::Unresolved(
                "Type alias expansion exceeded its bounded depth (possibly cyclic)".into(),
            );
        }
        if let Some(outcome) = self.resolve_receiver_origin(call, source, context, depth) {
            return outcome;
        }
        let Self {
            visible,
            bindings,
            local_imports,
            ..
        } = self;
        let LookupPaths { paths, inferred } =
            match lookup_paths(call, source, context, &self.names()) {
                Ok(paths) => paths,
                Err(reason) => return CallResolutionOutcome::Unresolved(reason.into()),
            };
        let expanded_paths =
            match local_import_paths(call, source, context, visible, local_imports, bindings) {
                Err(reason) => return CallResolutionOutcome::Unresolved(reason.into()),
                Ok(Some(local)) => vec![bindings.expand_candidates(local)],
                Ok(None) => {
                    if let Some(outcome) = self.resolve_type_alias(call, source, &paths, depth) {
                        return outcome;
                    }
                    crate::names::expand(paths, context, self.bindings, self.prelude)
                }
            };
        if let Some(outcome) = self.resolve_imported_alias(call, source, &expanded_paths, depth) {
            return outcome;
        }
        let outcome = self.classify_targets(&expanded_paths, source, call, inferred);
        let traits = crate::trait_visibility::TraitVisibility {
            visible: self.visible,
            bindings: self.bindings,
            prelude: self.prelude,
            local_imports: self.local_imports,
        };
        if matches!(outcome, CallResolutionOutcome::External(_)) {
            if let Some(selected) =
                self.external_competition(call, source, &expanded_paths, &traits)
            {
                return selected;
            }
            // A selected catalog boundary is not a local declaration. Reusing
            // local nominal search would let an unused fallback replace it.
            if crate::standard_members::StandardMember::identify(&expanded_paths)
                .is_some_and(|member| member.supports_boundary())
            {
                return outcome;
            }
        }
        // Owned receivers may select a trait method before borrowing for an inherent method.
        // Borrowed/alias lookup has separate established applicability handling.
        if !matches!(outcome, CallResolutionOutcome::Unresolved(_))
            && !self
                .receiver_steps(call, source)
                .is_some_and(|steps| steps.is_owned())
        {
            return outcome;
        }
        let candidates = self
            .receiver_candidates(call, source, &expanded_paths, &traits)
            .or_else(|| {
                matches!(outcome, CallResolutionOutcome::Unresolved(_))
                    .then(|| crate::associated::candidates(call, source, &expanded_paths, &traits))
                    .flatten()
            });
        match candidates {
            Some(Ok(candidates)) => classify_candidates(
                candidates
                    .into_iter()
                    .map(|index| &self.visible.symbols[index])
                    .collect(),
                true,
            )
            .unwrap_or_else(|| match outcome {
                CallResolutionOutcome::Unresolved(_) => outcome,
                _ => CallResolutionOutcome::Unresolved(
                    "No applicable receiver candidate was established".into(),
                ),
            }),
            Some(Err(reason)) => CallResolutionOutcome::Unresolved(reason.into()),
            None => outcome,
        }
    }

    fn external_competition(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        expanded_paths: &[crate::imports::ExpandedPaths],
        traits: &crate::trait_visibility::TraitVisibility<'_>,
    ) -> Option<CallResolutionOutcome> {
        let (origin_source, origin_call) = self.receiver_origin.map_or((source, call), |origin| {
            (origin.call_owner, origin.reference)
        });
        let initial_inherent = crate::standard_members::StandardMember::identify(expanded_paths)
            .and_then(|member| member.inherent_receiver())
            .zip(self.receiver_steps(call, source))
            .is_some_and(|(receiver, steps)| steps.begins_with(receiver));
        if !initial_inherent
            && origin_call.form == CallForm::Member
            && crate::standard_members::StandardMember::identify(expanded_paths).is_some()
            && traits.has_unknown_trait_evidence(origin_source, origin_call)
        {
            return Some(CallResolutionOutcome::Unresolved(
                "Visible trait candidates require complete declaration and member evidence".into(),
            ));
        }
        if !initial_inherent
            && origin_call.form == CallForm::Member
            && origin_call
                .components
                .last()
                .is_some_and(|method| traits.has_local_method(method, origin_source, origin_call))
        {
            if let Some(member) = crate::standard_members::StandardMember::identify(expanded_paths)
                .filter(|member| member.dereferenced_inherent())
            {
                if let Some(receiver) = self.receiver_steps(call, source) {
                    return Some(
                        match crate::external_candidates::select(
                            member,
                            &receiver,
                            traits,
                            origin_source,
                            origin_call,
                        ) {
                            Ok(indices) => classify_candidates(
                                indices
                                    .into_iter()
                                    .map(|index| &self.visible.symbols[index])
                                    .collect(),
                                true,
                            )
                            .unwrap_or_else(|| {
                                CallResolutionOutcome::Unresolved(
                                    "No checked local trait method for external receiver".into(),
                                )
                            }),
                            Err(reason) => CallResolutionOutcome::Unresolved(reason.into()),
                        },
                    );
                }
            }
            return Some(CallResolutionOutcome::Unresolved("Visible local trait method requires external receiver applicability and precedence evidence".into()));
        }
        None
    }

    fn receiver_steps(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
    ) -> Option<crate::receivers::ReceiverSteps> {
        use crate::receivers::ReceiverSteps;
        if let Some(origin) = self.receiver_origin {
            ReceiverSteps::parameter(origin.parameter_owner, origin.reference)
                .or_else(|| ReceiverSteps::written(origin.reference))
        } else if call.form == CallForm::Member && call.receiver.as_deref() == Some("self") {
            ReceiverSteps::self_parameter(enclosing_method(
                source,
                self.visible.symbols,
                self.visible.by_name,
            )?)
        } else {
            None
        }
    }

    fn receiver_candidates(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        expanded: &[crate::imports::ExpandedPaths],
        traits: &crate::trait_visibility::TraitVisibility<'_>,
    ) -> Option<Result<Vec<usize>, &'static str>> {
        use crate::implementation_patterns::Application;
        let receiver = self.receiver_steps(call, source)?;
        let application = if let Some(origin) = self.receiver_origin {
            if origin.reference.receiver_type_hint.as_deref() == Some("Self") {
                Application::Implementation(self.visible.implementation(origin.parameter_owner)?)
            } else {
                Application::Arguments(&[])
            }
        } else {
            let owner = enclosing_method(source, self.visible.symbols, self.visible.by_name)?;
            Application::Implementation(self.visible.implementation(owner)?)
        };
        crate::associated::receiver_candidates(
            call,
            source,
            expanded,
            traits,
            &receiver,
            application,
            self.receiver_origin.map_or((source, call), |origin| {
                (origin.call_owner, origin.reference)
            }),
        )
    }

    // Import expansion supplies candidate paths; only a unique path may enter
    // typed alias dispatch. Declaration applicability remains in alias lookup.
    fn resolve_imported_alias(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        expanded_paths: &[crate::imports::ExpandedPaths],
        depth: usize,
    ) -> Option<CallResolutionOutcome> {
        if call.form != CallForm::Qualified {
            return None;
        }
        for expanded in expanded_paths {
            if expanded.incomplete {
                return Some(CallResolutionOutcome::Unresolved(
                    "Import candidate evidence is incomplete".into(),
                ));
            }
            if expanded.targets.len() > 1
                && expanded.targets.iter().any(|path| {
                    path.rsplit_once("::").is_some_and(|(prefix, _)| {
                        self.visible
                            .indices(prefix, source, call)
                            .iter()
                            .any(|&index| {
                                self.visible.symbols[index].id.kind == SymbolKind::TypeAlias
                            })
                    })
                })
            {
                return Some(CallResolutionOutcome::Unresolved(
                    "Competing import paths require alias resolution before target selection"
                        .into(),
                ));
            }
            if expanded.targets.len() == 1 {
                if let Some(outcome) = expanded
                    .targets
                    .iter()
                    .find_map(|path| self.resolve_alias_path(call, source, path, depth))
                {
                    return Some(outcome);
                }
            }
        }
        None
    }

    // Path lookup establishes visibility context; classification only evaluates
    // the resulting targets and the certainty supplied by that lookup.
    fn classify_targets(
        &self,
        expanded_paths: &[crate::imports::ExpandedPaths],
        source: &ProjectSymbol,
        call: &CallReference,
        inferred: bool,
    ) -> CallResolutionOutcome {
        for expanded in expanded_paths {
            if expanded.incomplete {
                return CallResolutionOutcome::Unresolved(
                    "Import candidate evidence is incomplete".into(),
                );
            }
            let candidates = match self.select_candidates(expanded, source, call) {
                Ok(candidates) => candidates,
                Err(reason) => return CallResolutionOutcome::Unresolved(reason.into()),
            };
            if let Some(outcome) = classify_candidates(
                candidates,
                inferred || expanded.inferred || expanded.unchecked,
            ) {
                return outcome;
            }
            if !expanded.unchecked
                && !expanded.targets.is_empty()
                && expanded
                    .targets
                    .iter()
                    .all(|p| matches!(p.split("::").next(), Some("std" | "core" | "alloc")))
            {
                // Preserve established constructor labels when canonical identity agrees.
                let label = source
                    .language_module
                    .as_deref()
                    .and_then(|context| self.prelude.boundary(context, call))
                    .filter(|target| {
                        call.receiver_type_hint.is_none()
                            && expanded.targets.len() == 1
                            && expanded.targets.contains(target)
                    })
                    .unwrap_or_else(|| call.callee.clone());
                return CallResolutionOutcome::External(label);
            }
            if expanded.unchecked {
                return CallResolutionOutcome::Unresolved(
                "Written import binding requires visibility, build context or a resolvable target"
                    .into(),
            );
            }
        }
        CallResolutionOutcome::Unresolved("No unique visible written target; external dependencies, reexports or type information may be required".into())
    }

    // Rust visibility and Self precedence select candidates before reporting.
    fn select_candidates<'a>(
        &'a self,
        expanded: &crate::imports::ExpandedPaths,
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> Result<Vec<&'a ProjectSymbol>, &'static str> {
        let visible = self.visible;
        let mut candidates = expanded
            .targets
            .iter()
            .flat_map(|p| visible.indices(p, source, call))
            .map(|i| &visible.symbols[i])
            .filter(|s| {
                matches!(
                    s.id.kind,
                    SymbolKind::Function
                        | SymbolKind::Method
                        | SymbolKind::Lambda
                        | SymbolKind::Struct
                        | SymbolKind::Enum
                        | SymbolKind::EnumVariant
                        | SymbolKind::Union
                )
            })
            .collect::<Vec<_>>();
        if candidates
            .iter()
            .any(|candidate| !visible.scope_known(candidate))
        {
            return Err(
                "Local target visibility is unknown because lexical scope evidence is missing or conflicting",
            );
        }
        if call.callee.starts_with("Self::")
            && candidates
                .iter()
                .any(|target| visible.same_implementation(source, target))
        {
            candidates.retain(|target| visible.same_implementation(source, target));
        }
        candidates.sort();
        candidates.dedup();
        Ok(candidates)
    }

    fn resolve_receiver_origin(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        context: &str,
        depth: usize,
    ) -> Option<CallResolutionOutcome> {
        if call.form != CallForm::Member {
            return None;
        }
        let ty = call.receiver_type_hint.as_ref()?;
        let Some(origin) = call.receiver_type_span else {
            return Some(CallResolutionOutcome::Unresolved(
                "Receiver type evidence origin is missing".into(),
            ));
        };
        let owner = self
            .visible
            .symbols
            .iter()
            .filter(|symbol| {
                symbol.path == source.path
                    && symbol.id.module == source.id.module
                    && symbol.id.kind.is_callable()
                    && crate::scopes::contains(symbol.span, origin)
            })
            .min_by_key(|symbol| symbol.span.end_byte - symbol.span.start_byte);
        let Some(owner) = owner else {
            return Some(CallResolutionOutcome::Unresolved(
                "Receiver type evidence has no known lexical owner".into(),
            ));
        };
        let method = call.components.last()?;
        let mut rewritten = call.clone();
        rewritten.callee = qualify(ty, method);
        rewritten.components = rewritten.callee.split("::").map(str::to_owned).collect();
        rewritten.form = CallForm::Qualified;
        rewritten.span = origin;
        rewritten.receiver = None;
        let receiver_lookup = CallLookup {
            receiver_origin: Some(ReceiverOrigin {
                parameter_owner: owner,
                call_owner: source,
                reference: call,
            }),
            ..*self
        };
        Some(match receiver_lookup.resolve(&rewritten, owner, context, depth + 1) {
            CallResolutionOutcome::Exact(target) => CallResolutionOutcome::Inferred {
                target, alternatives: vec![], reason: "Written receiver type resolved at its source location; type dispatch remains inferred".into(),
            },
            outcome => outcome,
        })
    }

    fn resolve_type_alias(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        paths: &[LookupPath],
        depth: usize,
    ) -> Option<CallResolutionOutcome> {
        if call.form != CallForm::Qualified {
            return None;
        }
        for path in paths {
            let LookupPath::Written(path) = path else {
                continue;
            };
            if let Some(outcome) = self.resolve_alias_path(call, source, path, depth) {
                return Some(outcome);
            }
        }
        None
    }

    fn resolve_alias_path(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        path: &str,
        depth: usize,
    ) -> Option<CallResolutionOutcome> {
        let (prefix, _) = path.rsplit_once("::")?;
        let indices = self.visible.indices(prefix, source, call);
        let [index] = indices.as_slice() else {
            return None;
        };
        let alias = &self.visible.symbols[*index];
        if alias.id.kind != SymbolKind::TypeAlias || alias.id == source.id {
            return None;
        }
        let binding = self.bindings.alias(alias)?;
        Some(self.resolve_alias_binding(call, source, alias, binding, depth))
    }

    fn resolve_alias_binding(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        alias: &ProjectSymbol,
        binding: &crate::imports::AliasBinding,
        depth: usize,
    ) -> CallResolutionOutcome {
        let (target, context) = match binding {
            crate::imports::AliasBinding::Uncertain => {
                return CallResolutionOutcome::Unresolved(
                    "Alias declaration evidence is conflicting or incomplete".into(),
                );
            }
            crate::imports::AliasBinding::Applied(binding) => {
                return self.resolve_applied_alias(call, source, alias, binding, depth);
            }
            crate::imports::AliasBinding::Nominal { target, context } => (target, context),
        };
        let method = call.callee.rsplit("::").next().unwrap_or_default();
        let mut rewritten = call.clone();
        rewritten.callee = qualify(target, method);
        rewritten.span = alias.span;
        match self.resolve(&rewritten, alias, context, depth + 1) {
            CallResolutionOutcome::Exact(target) => CallResolutionOutcome::Inferred {
                target, alternatives: vec![], reason: "Written local type alias resolved at its declaration; compiler type validity is not checked".into(),
            },
            outcome => outcome,
        }
    }

    fn resolve_alias_interface(
        &self,
        ty: &ProjectSymbol,
        method: &str,
        call: &CallReference,
        arguments: &[crate::type_applications::ArgumentProperties],
    ) -> CallResolutionOutcome {
        let Some(origin) = self.receiver_origin else {
            return CallResolutionOutcome::Unresolved(
                "Alias receiver has no original call context".into(),
            );
        };
        let traits = crate::trait_visibility::TraitVisibility {
            visible: self.visible,
            bindings: self.bindings,
            prelude: self.prelude,
            local_imports: self.local_imports,
        };
        let indices = match (crate::method_candidates::Search {
            ty: ty.into(),
            source: origin.call_owner,
            call: origin.reference,
            names: self.names(),
            application: crate::implementation_patterns::Application::Arguments(arguments),
            traits: Some(&traits),
        })
        .interfaces(method)
        {
            Ok(indices) => indices,
            Err(reason) => return CallResolutionOutcome::Unresolved(reason.into()),
        };
        let mut candidates = Vec::new();
        for index in indices {
            let target = &self.visible.symbols[index];
            let Some(interface) = traits.implemented_trait(target, origin.reference) else {
                return CallResolutionOutcome::Unresolved(
                    "Trait implementation identity is unknown".into(),
                );
            };
            if !traits.available(interface, origin.call_owner, origin.reference) {
                continue;
            }
            if !crate::receivers::receiver_known(target) {
                return CallResolutionOutcome::Unresolved(
                    "Trait receiver signature is unknown".into(),
                );
            }
            if alias_receiver_matches(call, origin.parameter_owner, target) {
                candidates.push(target);
            }
        }
        candidates.sort();
        candidates.dedup();
        classify_candidates(candidates, true).unwrap_or_else(|| {
            CallResolutionOutcome::Unresolved(
                "No unique applicable trait method is visible at the receiver call".into(),
            )
        })
    }

    fn resolve_applied_alias(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        alias: &ProjectSymbol,
        binding: &crate::imports::AppliedAlias,
        depth: usize,
    ) -> CallResolutionOutcome {
        let mut lookup = call.clone();
        lookup.callee = binding.application.constructor().to_owned();
        lookup.components = lookup.callee.split("::").map(str::to_owned).collect();
        lookup.span = alias.span;
        lookup.receiver_type_hint = None;
        lookup.receiver_type_span = None;
        let ty = match self.resolve(&lookup, alias, &binding.context, depth + 1) {
            CallResolutionOutcome::Exact(ty)
                if matches!(
                    ty.id.kind,
                    SymbolKind::Struct | SymbolKind::Enum | SymbolKind::Union
                ) =>
            {
                ty
            }
            _ => {
                return CallResolutionOutcome::Unresolved(
                    "Applied alias requires a unique nominal constructor at its declaration".into(),
                );
            }
        };
        let method = call.callee.rsplit("::").next().unwrap_or_default();
        let traits = crate::trait_visibility::TraitVisibility {
            visible: self.visible,
            bindings: self.bindings,
            prelude: self.prelude,
            local_imports: self.local_imports,
        };
        let Some(arguments) = crate::type_properties::arguments(
            &binding.application,
            &traits.names(),
            alias,
            &lookup,
        ) else {
            return CallResolutionOutcome::Unresolved(
                "Applied alias argument properties require type identity evidence".into(),
            );
        };
        let paths = match (crate::method_candidates::Search {
            ty: (&ty).into(),
            source: alias,
            call: &lookup,
            names: self.names(),
            application: crate::implementation_patterns::Application::Arguments(&arguments),
            traits: Some(&traits),
        })
        .paths(method)
        {
            Ok(paths) => paths,
            Err(reason) => return CallResolutionOutcome::Unresolved(reason.into()),
        };
        let expanded = crate::imports::ExpandedPaths {
            inferred: true,
            targets: paths.into_iter().collect(),
            unchecked: false,
            incomplete: false,
        };
        let outcome = self.classify_targets(&[expanded], alias, &lookup, true);
        match outcome {
            CallResolutionOutcome::Inferred {
                target,
                alternatives,
                ..
            } => {
                if !alias_receiver_matches(
                    call,
                    self.receiver_origin
                        .map_or(source, |origin| origin.parameter_owner),
                    &target,
                ) {
                    if !crate::receivers::receiver_known(&target) {
                        return CallResolutionOutcome::Unresolved(
                            "Inherent receiver signature is unknown".into(),
                        );
                    }
                    return self.resolve_alias_interface(&ty, method, call, &arguments);
                }
                CallResolutionOutcome::Inferred { target, alternatives, reason: "Written alias arguments satisfy the selected implementation at its declaration".into() }
            }
            CallResolutionOutcome::Unresolved(_) if call.receiver_type_hint.is_some() => {
                self.resolve_alias_interface(&ty, method, call, &arguments)
            }
            outcome => outcome,
        }
    }
}

// Outcome construction needs only selected symbols and certainty, not Rust
// syntax, import expansion, visibility indexes or implementation rules.
fn classify_candidates(
    candidates: Vec<&ProjectSymbol>,
    inferred: bool,
) -> Option<CallResolutionOutcome> {
    Some(match candidates.as_slice() {
        [target] if target.definition.is_none() => CallResolutionOutcome::Unavailable(
            "Trait or extern declaration has no unique written implementation".into(),
        ),
        [target] if inferred => CallResolutionOutcome::Inferred {
            target: (*target).clone(),
            alternatives: vec![],
            reason: "Written receiver or import-chain target; type dispatch and import visibility are not fully checked".into(),
        },
        [target] => CallResolutionOutcome::Exact((*target).clone()),
        [] => return None,
        _ => CallResolutionOutcome::Ambiguous(candidates.into_iter().cloned().collect()),
    })
}

fn alias_receiver_matches(
    call: &CallReference,
    source: &ProjectSymbol,
    target: &ProjectSymbol,
) -> bool {
    let Some(nominal) = call.receiver_type_hint.as_deref() else {
        return true;
    };
    let (Some(origin), Some(signature)) = (call.receiver_type_span, source.signature.as_ref())
    else {
        return false;
    };
    signature.parameters.iter().any(|parameter| {
        crate::scopes::contains(parameter.span, origin)
            && parameter.type_spelling.as_deref().is_some_and(|spelling| {
                crate::receivers::matches_annotation(target, spelling, nominal)
            })
    })
}

// Closures inherit a method's Self type. Ordinary nested function items do not.
// The symbol index already carries these lexical owners; avoid guessing from
// the closure's immediate qualified-name prefix.
fn enclosing_method<'a>(
    source: &'a ProjectSymbol,
    symbols: &'a [ProjectSymbol],
    by_name: &BTreeMap<String, Vec<usize>>,
) -> Option<&'a ProjectSymbol> {
    let mut symbol = source;
    loop {
        let (parent, _) = symbol.id.qualified_name.rsplit_once("::")?;
        match symbol.id.kind {
            SymbolKind::Method => return Some(symbol),
            SymbolKind::Lambda => {
                let [index] = by_name.get(parent)?.as_slice() else {
                    return None;
                };
                symbol = &symbols[*index];
            }
            _ => return None,
        }
    }
}

// Build lexical and nominal candidate paths before evaluating target identity.
fn lookup_paths(
    call: &CallReference,
    source: &ProjectSymbol,
    context: &str,
    names: &crate::names::Lookup<'_>,
) -> Result<LookupPaths, &'static str> {
    if call.form == CallForm::Functor {
        return Err("Callable expression needs type information");
    }
    if call.form == CallForm::Member {
        return receiver_paths(call, source, names);
    }
    let inferred = false;
    if call.callee == "Self" || call.callee.starts_with("Self::") {
        return self_paths(call, source, names).map(|paths| LookupPaths { paths, inferred });
    }
    crate::names::paths(call, source, context, names.visible, names.bindings)
}

fn self_paths(
    call: &CallReference,
    source: &ProjectSymbol,
    names: &crate::names::Lookup<'_>,
) -> Result<Vec<LookupPath>, &'static str> {
    let visible = names.visible;
    let method = enclosing_method(source, visible.symbols, visible.by_name)
        .ok_or("Self has no enclosing written method owner")?;
    let (owner, _) = method
        .id
        .qualified_name
        .rsplit_once("::")
        .ok_or("Self has no enclosing written method owner")?;
    if visible.by_name.get(owner).is_some_and(|indices| {
        indices
            .iter()
            .any(|&i| visible.symbols[i].id.kind == SymbolKind::Trait)
    }) {
        return Err("Self depends on an unknown trait implementor");
    }
    let implementation = visible
        .implementation(method)
        .ok_or("Self requires enclosing implementation evidence")?;
    // Every Self form depends on the same unchanged implementation identity.
    if implementation.header_stable != Some(true) {
        return Err("Self lookup requires stable implementation identity");
    }
    let mut paths = Vec::new();
    if call.callee == "Self" {
        paths.push(self_constructor(call, method, implementation, names)?);
    } else if implementation.interface.is_some() {
        paths.extend(trait_self_paths(call, source, method, owner, names)?);
    } else {
        paths.push(LookupPath::Written(qualify(owner, &call.callee[6..])));
    }
    Ok(paths)
}

// Constructor identity follows the implementation header, independently of
// whether that implementation introduces an inherent or trait method.
fn self_constructor(
    call: &CallReference,
    method: &ProjectSymbol,
    implementation: &codegraide_core::TypeImplementation,
    names: &crate::names::Lookup<'_>,
) -> Result<LookupPath, &'static str> {
    let index = crate::method_candidates::local_type(names, method, implementation, call)?
        .ok_or("Self constructor requires checked nominal identity")?;
    let ty = &names.visible.symbols[index];
    if !matches!(ty.id.kind, SymbolKind::Struct | SymbolKind::Union) {
        return Err("Self constructor requires a written constructible type");
    }
    Ok(LookupPath::Written(ty.id.qualified_name.clone()))
}

// Associated Self paths search inherent methods before the current trait.
// Erased generic owner names alone cannot prove implementation applicability.
fn trait_self_paths(
    call: &CallReference,
    source: &ProjectSymbol,
    method_owner: &ProjectSymbol,
    owner: &str,
    names: &crate::names::Lookup<'_>,
) -> Result<Vec<LookupPath>, &'static str> {
    let visible = names.visible;
    let implementation = visible
        .implementation(method_owner)
        .filter(|implementation| crate::implementation_patterns::supported(implementation))
        .ok_or("Trait-context Self lookup requires supported nominal implementation evidence")?;
    if implementation.interface.is_none() {
        return Err("Trait-context Self owner does not match implementation evidence");
    }
    let index = crate::method_candidates::local_type(names, method_owner, implementation, call)?
        .ok_or("Trait-context Self type requires alias or type resolution")?;
    let ty = &visible.symbols[index];
    if !matches!(
        ty.id.kind,
        SymbolKind::Struct | SymbolKind::Enum | SymbolKind::Union
    ) {
        return Err("Trait-context Self type requires alias or type resolution");
    }
    let method = &call.callee[6..];
    let mut paths = (crate::method_candidates::Search {
        ty: ty.into(),
        source,
        call,
        names: *names,
        application: crate::implementation_patterns::Application::Implementation(implementation),
        traits: None,
    })
    .paths(method)?
    .into_iter()
    .map(LookupPath::Written)
    .collect::<Vec<_>>();
    paths.push(LookupPath::Written(qualify(owner, method)));
    Ok(paths)
}

/// Member dispatch must check receiver compatibility before associated-path priority.
fn receiver_paths(
    call: &CallReference,
    source: &ProjectSymbol,
    names: &crate::names::Lookup<'_>,
) -> Result<LookupPaths, &'static str> {
    let visible = names.visible;
    if call.receiver.as_deref() != Some("self") {
        return Err("Receiver type and trait dispatch are unknown");
    }
    let method = call
        .components
        .last()
        .map(String::as_str)
        .unwrap_or(&call.callee);
    let mut associated = call.clone();
    associated.callee = qualify("Self", method);
    let mut paths = self_paths(&associated, source, names)?;
    if paths.len() > 1 {
        paths = vec![receiver_precedence_path(&paths, source, call, visible)?];
    }
    Ok(LookupPaths {
        paths,
        inferred: true,
    })
}

fn receiver_precedence_path(
    paths: &[LookupPath],
    source: &ProjectSymbol,
    call: &CallReference,
    visible: &VisibleSymbols<'_>,
) -> Result<LookupPath, &'static str> {
    let [
        LookupPath::Written(inherent),
        LookupPath::Written(interface),
    ] = paths
    else {
        return Err("Receiver precedence requires two written candidate paths");
    };
    let inherent = visible.indices(inherent, source, call);
    let interface = visible.indices(interface, source, call);
    let ([inherent], [interface]) = (inherent.as_slice(), interface.as_slice()) else {
        return Err("Receiver precedence candidates are not unique");
    };
    let receiver_source = enclosing_method(source, visible.symbols, visible.by_name)
        .ok_or("Captured self has no unique enclosing method")?;
    let target = crate::receivers::select_target(
        receiver_source,
        &visible.symbols[*inherent],
        &visible.symbols[*interface],
    )
    .ok_or("Competing inherent and trait methods require receiver adjustment analysis")?;
    Ok(LookupPath::Written(target.id.qualified_name.clone()))
}
