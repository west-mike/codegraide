//! Resolve written named import chains independently of callable lookup.
use crate::paths::{expand_path, qualify};
use codegraide_core::{
    DependencyResolutionOutcome, DependencyTarget, ImportScope, ProjectDependencyResolution,
    RepositoryAnalysis, ResolvedProjectDependencies, SymbolKind, UnresolvedDependencyReason,
    UsingReferenceKind,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct ImportIndex {
    bindings: BTreeMap<String, Binding>,
    namespaces: BTreeMap<(String, String), Binding>,
    aliases: AliasIndex,
    wildcard_scopes: BTreeSet<String>,
    exports: crate::exports::ExportIndex,
}

// Index declaration identity by file, offset and qualified name so queries can
// borrow all three keys from ProjectSymbol without allocating copies.
#[derive(Default)]
struct AliasIndex {
    files: BTreeMap<std::path::PathBuf, BTreeMap<usize, BTreeMap<String, AliasBinding>>>,
}

impl AliasIndex {
    fn get(&self, symbol: &codegraide_core::ProjectSymbol) -> Option<&AliasBinding> {
        self.files
            .get(symbol.path.as_path())?
            .get(&symbol.span.start_byte)?
            .get(symbol.id.qualified_name.as_str())
    }

    fn insert(&mut self, key: (String, std::path::PathBuf, usize), binding: AliasBinding) {
        let (name, path, offset) = key;
        self.files
            .entry(path)
            .or_default()
            .entry(offset)
            .or_default()
            .insert(name, binding);
    }
}

pub(crate) enum AliasBinding {
    Uncertain,
    Nominal { target: String, context: String },
    Applied(AppliedAlias),
}

pub(crate) struct AppliedAlias {
    pub application: crate::type_applications::TypeApplication,
    pub context: String,
}

#[derive(Clone, Copy)]
enum VisitState {
    Active,
    Complete,
}

#[derive(Default)]
struct Binding {
    inferred: bool,
    incomplete: bool,
    application_boundary: bool,
    targets: BTreeSet<String>,
    unchecked: bool,
}

#[derive(Clone, Default)]
pub(crate) struct ExpandedPaths {
    pub inferred: bool,
    // Missing alternatives prevent uniqueness; unchecked alone only lowers certainty.
    pub incomplete: bool,
    pub targets: BTreeSet<String>,
    pub unchecked: bool,
}

impl ImportIndex {
    pub fn alias(&self, symbol: &codegraide_core::ProjectSymbol) -> Option<&AliasBinding> {
        self.aliases.get(symbol)
    }

    pub fn names<'a>(&'a self, context: &'a str) -> impl Iterator<Item = &'a str> {
        self.bindings
            .range::<str, _>((
                std::ops::Bound::Included(context),
                std::ops::Bound::Unbounded,
            ))
            .take_while(move |(name, _)| name.starts_with(context))
            .filter_map(move |(name, _)| {
                let (parent, name) = name.rsplit_once("::")?;
                (parent == context).then_some(name)
            })
    }

    pub fn test_may_be_imported(&self, context: &str) -> bool {
        self.exports.test_may_be_imported(context)
    }

    pub fn has_wildcard(&self, context: &str) -> bool {
        self.wildcard_scopes.contains(context)
    }

    pub fn contains_binding(&self, name: &str) -> bool {
        self.bindings.contains_key(name)
    }

    pub fn new(dependencies: &ResolvedProjectDependencies) -> Self {
        let mut index = Self::default();
        for namespace in &dependencies.namespace_bindings {
            let binding = index
                .namespaces
                .entry((
                    namespace.source_module.qualified_name().to_owned(),
                    namespace.name.clone(),
                ))
                .or_default();
            match &namespace.outcome {
                DependencyResolutionOutcome::Exact(DependencyTarget::LocalModule(module)) => {
                    binding
                        .targets
                        .insert(module.id.qualified_name().to_owned());
                }
                _ => {
                    binding.unchecked = true;
                    binding.incomplete = true;
                }
            }
        }

        let modules = dependencies
            .local_units
            .iter()
            .map(|module| module.id.qualified_name())
            .collect::<BTreeSet<_>>();
        for resolution in &dependencies.resolutions {
            let Some(import) = resolution.reference.as_import() else {
                continue;
            };
            if import.context.scope == ImportScope::Callable {
                continue;
            }
            if import.wildcard {
                index
                    .wildcard_scopes
                    .insert(resolution.source_module.qualified_name().to_owned());
                continue;
            }
            let Some(requested) = &import.module else {
                continue;
            };
            let context = resolution.source_module.qualified_name();
            let spelling = requested.rsplit("::").next().unwrap_or(requested);
            let name = qualify(context, import.alias.as_deref().unwrap_or(spelling));
            let binding = index.bindings.entry(name).or_default();
            let expanded = import_paths(resolution, &modules);
            binding.targets.extend(expanded.targets);
            binding.unchecked |= expanded.unchecked;
            binding.incomplete |= expanded.incomplete;
        }
        index
    }

    pub fn add_exports(
        &mut self,
        analysis: &RepositoryAnalysis,
        dependencies: &ResolvedProjectDependencies,
    ) {
        let modules = dependencies
            .local_units
            .iter()
            .map(|m| m.id.qualified_name())
            .collect();
        self.exports =
            crate::exports::ExportIndex::new(analysis, dependencies, |resolution, shadowed| {
                let paths = import_paths(resolution, &modules);
                if paths.unchecked
                    && !paths.incomplete
                    && !resolution
                        .source_module
                        .qualified_name()
                        .starts_with("unlinked@")
                {
                    if let Some(import) = resolution.reference.as_import() {
                        if let Some(requested) = &import.module {
                            let context = resolution.source_module.qualified_name();
                            let expanded = expand_path(requested, context);
                            let rooted = if expanded == *requested && !requested.starts_with("::") {
                                qualify(context, requested)
                            } else {
                                expanded
                            };
                            if rooted
                                .rsplit_once("::")
                                .is_some_and(|(parent, _)| modules.contains(parent))
                            {
                                return ([rooted].into_iter().collect(), true);
                            }
                            if let Some((head, tail)) =
                                requested.split_once("::").filter(|_| !shadowed)
                            {
                                if let Some(target) =
                                    self.namespace_export_member(context, head, tail, &modules)
                                {
                                    return ([target].into_iter().collect(), true);
                                }
                            }
                        }
                    }
                }
                (paths.targets, !paths.incomplete && !paths.unchecked)
            });
        for (name, binding) in &mut self.bindings {
            if binding.unchecked && !binding.incomplete && !binding.application_boundary {
                if let Some(paths) = self.exports.named_paths(name) {
                    if !paths.incomplete && !paths.targets.is_empty() {
                        binding.targets = paths.targets;
                        binding.unchecked = false;
                        binding.inferred = true;
                    }
                }
            }
        }
    }

    fn namespace_export_member(
        &self,
        context: &str,
        head: &str,
        tail: &str,
        modules: &BTreeSet<&str>,
    ) -> Option<String> {
        let lexical = qualify(context, head);
        if modules.contains(lexical.as_str()) || self.contains_binding(&lexical) {
            return None;
        }
        let namespace = self
            .namespaces
            .get(&(context.to_owned(), head.to_owned()))?;
        if namespace.incomplete || namespace.unchecked || namespace.targets.len() != 1 {
            return None;
        }
        let target = qualify(namespace.targets.first()?, tail);
        target
            .rsplit_once("::")
            .is_some_and(|(parent, _)| modules.contains(parent))
            .then_some(target)
    }

    pub fn add_type_aliases(
        &mut self,
        analysis: &RepositoryAnalysis,
        dependencies: &ResolvedProjectDependencies,
    ) {
        let catalog = dependencies
            .local_units
            .iter()
            .map(|m| (m.id.qualified_name().to_owned(), m.clone()))
            .collect();
        let uncertain = uncertain_alias_locations(crate::project::files(analysis));
        for file in crate::project::files(analysis) {
            for root in crate::modules::file_roots(&catalog, &file.path) {
                for reference in &file.facts.using_references {
                    if reference.kind != UsingReferenceKind::Alias {
                        continue;
                    }
                    let Some(alias) = &reference.alias else {
                        continue;
                    };
                    let Some(symbol) = file
                        .facts
                        .symbols
                        .iter()
                        .find(|s| s.kind == SymbolKind::TypeAlias && s.span == reference.span)
                    else {
                        continue;
                    };
                    if uncertain.contains(&(file.path.as_path(), reference.span.start_byte)) {
                        self.reject_alias(file, symbol, &root, alias);
                        continue;
                    }
                    self.record_applied_alias(file, symbol, reference, &root, alias);
                    let target = reference
                        .complete
                        .then(|| nominal_alias_target(&reference.target))
                        .flatten();
                    if crate::scopes::enclosing_region(file, symbol.span).is_some() {
                        if let Some(target) = target {
                            self.aliases.insert(
                                (
                                    qualify(&root, alias),
                                    file.path.clone(),
                                    symbol.span.start_byte,
                                ),
                                AliasBinding::Nominal {
                                    target: target.to_owned(),
                                    context: qualify(
                                        &root,
                                        &crate::modules::enclosing_module(
                                            file,
                                            symbol.parent_id.as_ref(),
                                        ),
                                    ),
                                },
                            );
                        }
                        // Scoped entries are selected through symbol visibility, never
                        // through the module-wide string substitution table.
                        continue;
                    }
                    let binding = self.bindings.entry(qualify(&root, alias)).or_default();
                    binding.unchecked = true;
                    // Associated types and generic/reference/compound aliases need
                    // substitution or trait evidence, not a string-prefix guess.
                    let Some(target) = target.filter(|_| module_owned(file, symbol)) else {
                        continue;
                    };
                    let context = qualify(
                        &root,
                        &crate::modules::enclosing_module(file, symbol.parent_id.as_ref()),
                    );
                    let expanded = expand_path(target, &context);
                    if expanded == target && !target.starts_with("::") {
                        binding.targets.insert(qualify(&context, &expanded));
                    }
                    binding.targets.insert(expanded);
                }
            }
        }
    }

    fn reject_alias(
        &mut self,
        file: &codegraide_core::FileAnalysis,
        symbol: &codegraide_core::Symbol,
        root: &str,
        alias: &str,
    ) {
        let name = qualify(root, alias);
        if module_owned(file, symbol) {
            let binding = self.bindings.entry(name.clone()).or_default();
            binding.targets.clear();
            binding.unchecked = true;
        }
        self.aliases.insert(
            (name, file.path.clone(), symbol.span.start_byte),
            AliasBinding::Uncertain,
        );
    }

    fn record_applied_alias(
        &mut self,
        file: &codegraide_core::FileAnalysis,
        symbol: &codegraide_core::Symbol,
        reference: &codegraide_core::UsingReference,
        root: &str,
        alias: &str,
    ) {
        if !reference.complete
            || (crate::scopes::enclosing_region(file, symbol.span).is_none()
                && !module_owned(file, symbol))
        {
            return;
        }
        let Some(application) = crate::type_applications::type_application(&reference.target)
        else {
            return;
        };
        if module_owned(file, symbol) {
            self.bindings
                .entry(qualify(root, alias))
                .or_default()
                .application_boundary = true;
        }
        self.aliases.insert(
            (
                qualify(root, alias),
                file.path.clone(),
                symbol.span.start_byte,
            ),
            AliasBinding::Applied(AppliedAlias {
                application,
                context: qualify(
                    root,
                    &crate::modules::enclosing_module(file, symbol.parent_id.as_ref()),
                ),
            }),
        );
    }

    pub fn expand_namespace(
        &self,
        context: &str,
        path: &str,
        enabled: bool,
        standard_available: bool,
    ) -> ExpandedPaths {
        if !enabled {
            return ExpandedPaths {
                unchecked: true,
                ..Default::default()
            };
        }
        let path = path.trim_start_matches("::");
        let (head, tail) = path.split_once("::").unwrap_or((path, ""));
        if let Some(binding) = self.namespaces.get(&(context.to_owned(), head.to_owned())) {
            let mut result = ExpandedPaths {
                inferred: binding.inferred,
                unchecked: binding.unchecked,
                incomplete: binding.incomplete || binding.targets.is_empty(),
                ..Default::default()
            };
            for target in &binding.targets {
                let expanded = self.expand(&qualify(target, tail));
                result.targets.extend(expanded.targets);
                result.unchecked |= expanded.unchecked;
                result.incomplete |= expanded.incomplete;
                result.inferred |= expanded.inferred;
            }
            return result;
        }
        if standard_available {
            return self.expand(path);
        }
        ExpandedPaths {
            unchecked: true,
            ..Default::default()
        }
    }

    pub fn expand_candidates(&self, candidates: ExpandedPaths) -> ExpandedPaths {
        let mut result = ExpandedPaths {
            inferred: candidates.inferred,
            unchecked: candidates.unchecked,
            incomplete: candidates.incomplete,
            ..Default::default()
        };
        for path in candidates.targets {
            let expanded = self.expand(&path);
            result.targets.extend(expanded.targets);
            result.unchecked |= expanded.unchecked;
            result.incomplete |= expanded.incomplete;
            result.inferred |= expanded.inferred;
        }
        result
    }

    pub fn expand(&self, path: &str) -> ExpandedPaths {
        let mut result = ExpandedPaths::default();
        self.expand_into(path, &mut BTreeMap::new(), 0, &mut result);
        result
    }

    fn expand_into(
        &self,
        path: &str,
        visited: &mut BTreeMap<String, VisitState>,
        depth: usize,
        result: &mut ExpandedPaths,
    ) {
        if let Some(state) = visited.get(path) {
            if matches!(state, VisitState::Active) {
                result.unchecked = true;
                result.incomplete = true;
            }
            return;
        }
        if depth > 32 || visited.len() >= 4096 {
            result.unchecked = true;
            result.incomplete = true;
            return;
        }
        visited.insert(path.to_owned(), VisitState::Active);
        self.expand_unvisited(path, visited, depth, result);
        // The shared result already contains this path's targets and uncertainty.
        if let Some(state) = visited.get_mut(path) {
            *state = VisitState::Complete;
        }
    }

    fn expand_unvisited(
        &self,
        path: &str,
        visited: &mut BTreeMap<String, VisitState>,
        depth: usize,
        result: &mut ExpandedPaths,
    ) {
        let mut prefix = path;
        loop {
            if let Some(binding) = self.bindings.get(prefix) {
                result.inferred |= binding.inferred;
                result.unchecked |= binding.unchecked;
                result.incomplete |= binding.incomplete;
                // Preserve the written application for the caller's typed lookup.
                // Import expansion cannot substitute its generic arguments.
                if binding.application_boundary {
                    result.targets.insert(path.to_owned());
                    return;
                }
                result.incomplete |= binding.targets.is_empty();
                for target in &binding.targets {
                    self.expand_into(
                        &format!("{target}{}", &path[prefix.len()..]),
                        visited,
                        depth + 1,
                        result,
                    );
                }
                return;
            }
            let Some((parent, _)) = prefix.rsplit_once("::") else {
                break;
            };
            prefix = parent;
        }
        if let Some(exports) = self.exports.glob_paths(path) {
            result.inferred = true;
            result.incomplete |= exports.incomplete;
            for target in exports.targets {
                self.expand_into(&target, visited, depth + 1, result);
            }
            return;
        }
        result.targets.insert(path.to_owned());
    }
}

// Compare full written evidence before deriving nominal/application summaries.
// Identical repeats are harmless; any conflict or incompleteness is persistent.
fn uncertain_alias_locations<'a>(
    files: impl IntoIterator<Item = &'a codegraide_core::FileAnalysis>,
) -> BTreeSet<(&'a std::path::Path, usize)> {
    let mut observed = BTreeMap::new();
    let mut uncertain = BTreeSet::new();
    for file in files {
        for reference in &file.facts.using_references {
            if reference.kind != UsingReferenceKind::Alias {
                continue;
            }
            let location = (file.path.as_path(), reference.span.start_byte);
            if !reference.complete
                || observed
                    .insert(location, reference)
                    .is_some_and(|previous| previous != reference)
            {
                uncertain.insert(location);
            }
        }
    }
    uncertain
}

// Derive a lookup path while retaining the original target on UsingReference.
// This intentionally accepts only trailing lifetime arguments, never type/const
// substitution, references or associated-type expressions.
fn nominal_alias_target(target: &str) -> Option<&str> {
    crate::type_applications::nominal_application(target).map(|(path, _)| path)
}

fn normalized_import_path(
    requested: &str,
    context: &str,
    owner: &str,
    modules: &BTreeSet<&str>,
) -> String {
    let expanded = expand_path(requested, context);
    if expanded != requested && !requested.starts_with("::") {
        return expanded;
    }
    let first = expanded.split("::").next().unwrap_or_default();
    if !requested.starts_with("::") && modules.contains(qualify(context, first).as_str()) {
        return qualify(context, &expanded);
    }
    if modules.contains(first) {
        return expanded;
    }
    // Exact module resolution has already established the Cargo dependency root,
    // including renamed dependencies. Retain every segment after that root.
    qualify(
        owner.split("::").next().unwrap_or(owner),
        expanded.split_once("::").map_or("", |(_, tail)| tail),
    )
}

pub(crate) fn import_paths(
    resolution: &ProjectDependencyResolution,
    modules: &BTreeSet<&str>,
) -> ExpandedPaths {
    let mut binding = ExpandedPaths::default();
    let Some(import) = resolution.reference.as_import() else {
        return binding;
    };
    let Some(requested) = &import.module else {
        return binding;
    };
    let context = resolution.source_module.qualified_name();
    let spelling = requested.rsplit("::").next().unwrap_or(requested);
    match &resolution.outcome {
        DependencyResolutionOutcome::Exact(DependencyTarget::LocalModule(module)) => {
            let owner = module.id.qualified_name();
            let target = normalized_import_path(requested, context, owner, modules);
            if target == owner || target == qualify(owner, spelling) {
                binding.targets.insert(target);
            } else {
                // Preserve evidence if the written prefix cannot be normalized
                // against the resolved catalog; never infer identity from a label.
                binding.unchecked = true;
                binding.targets.insert(qualify(owner, spelling));
            }
        }
        DependencyResolutionOutcome::Exact(DependencyTarget::StandardLibrary(module)) => {
            binding.targets.insert(module.qualified_name().to_owned());
        }
        DependencyResolutionOutcome::Unresolved {
            reason: UnresolvedDependencyReason::ModuleNotFound,
            ..
        } if !import.context.conditional => {
            // Keep written candidates, without promoting unverified visibility,
            // reexports or external-package aliases to exact resolution.
            binding.unchecked = true;
            let expanded = expand_path(requested, context);
            if expanded == *requested && !requested.starts_with("::") {
                binding.targets.insert(qualify(context, &expanded));
            }
            binding.targets.insert(expanded);
        }
        _ => {
            // A conditional/ambiguous binding blocks fallback to an unrelated
            // name, even when its selected target cannot be established.
            binding.unchecked = true;
            binding.incomplete = true;
        }
    }
    binding
}

// Prove module ownership before using a module-wide alias entry. Missing or
// cyclic parent evidence must not turn an unscoped local alias into a target.
fn module_owned(file: &codegraide_core::FileAnalysis, symbol: &codegraide_core::Symbol) -> bool {
    let mut parent = symbol.parent_id.as_ref();
    for _ in 0..=file.facts.symbols.len() {
        let Some(id) = parent else {
            return true;
        };
        let Some(owner) = file.facts.symbols.iter().find(|owner| &owner.id == id) else {
            return false;
        };
        if owner.kind != SymbolKind::Module {
            return false;
        }
        parent = owner.parent_id.as_ref();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converging_paths_are_complete_but_cycles_preserve_missing_alternatives() {
        for cyclic in [false, true] {
            let mut index = ImportIndex::default();
            for (name, targets) in [
                ("entry", vec!["left", "right"]),
                ("left", vec!["destination"]),
                (
                    "right",
                    if cyclic {
                        vec!["entry", "destination"]
                    } else {
                        vec!["destination"]
                    },
                ),
            ] {
                index.bindings.insert(
                    name.into(),
                    Binding {
                        targets: targets.into_iter().map(str::to_owned).collect(),
                        ..Default::default()
                    },
                );
            }
            let expanded = index.expand("entry::run");
            assert_eq!(
                expanded.targets,
                BTreeSet::from(["destination::run".into()])
            );
            assert_eq!(expanded.incomplete, cyclic);
            assert_eq!(expanded.unchecked, cyclic);
        }
    }
}
