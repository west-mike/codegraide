//! Access-aware lookup of written module exports. No parser or callable matching.
use crate::modules::{enclosing_module, file_roots};
use crate::paths::{expand_path, qualify};
use crate::project::files;
use codegraide_core::{
    DeclarationVisibility, FileAnalysis, ImportScope, ProjectDependencyResolution,
    RepositoryAnalysis, ResolvedProjectDependencies, SourceSpan, SymbolKind, WrittenVisibility,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct ExportIndex {
    modules: BTreeSet<String>,
    uncertain_modules: BTreeSet<String>,
    entries: BTreeMap<(String, String), Vec<Entry>>,
    globs: BTreeMap<String, Vec<Entry>>,
    non_parent_globs: BTreeSet<String>,
    possible_test_imports: BTreeSet<String>,
}
struct Entry {
    access: Option<DeclarationVisibility>,
    targets: BTreeSet<String>,
    complete: bool,
    imported: bool,
}
#[derive(Clone, Default)]
pub(crate) struct ExportPaths {
    pub targets: BTreeSet<String>,
    pub incomplete: bool,
}
type LookupKey = (String, String, String);

// Per-query state: complete answers are reusable; cycle/budget-dependent answers are not.
struct Traversal {
    active: BTreeSet<LookupKey>,
    complete: BTreeMap<LookupKey, ExportPaths>,
    remaining: usize,
}
impl Default for Traversal {
    fn default() -> Self {
        Self {
            active: BTreeSet::new(),
            complete: BTreeMap::new(),
            remaining: 4096,
        }
    }
}
impl Traversal {
    fn spend(&mut self) -> bool {
        let Some(remaining) = self.remaining.checked_sub(1) else {
            return false;
        };
        self.remaining = remaining;
        true
    }
}

impl ExportPaths {
    fn merge(&mut self, other: Self) {
        self.targets.extend(other.targets);
        self.incomplete |= other.incomplete;
    }
}
impl ExportIndex {
    pub fn new(
        analysis: &RepositoryAnalysis,
        dependencies: &ResolvedProjectDependencies,
        normalize: impl Fn(&ProjectDependencyResolution, bool) -> (BTreeSet<String>, bool),
    ) -> Self {
        let mut index = Self {
            modules: dependencies
                .local_units
                .iter()
                .map(|m| m.id.qualified_name().to_owned())
                .collect(),
            ..Self::default()
        };
        index.index_source_evidence(analysis, dependencies);
        index.index_imports(analysis, dependencies, normalize);
        index
    }

    fn index_source_evidence(
        &mut self,
        analysis: &RepositoryAnalysis,
        dependencies: &ResolvedProjectDependencies,
    ) {
        let catalog = dependencies
            .local_units
            .iter()
            .map(|m| (m.id.qualified_name().to_owned(), m.clone()))
            .collect();
        for module in &dependencies.local_units {
            if !files(analysis).any(|file| {
                file.path == module.path
                    && file.status == codegraide_core::FileAnalysisStatus::Successful
                    && !file
                        .facts
                        .calls
                        .iter()
                        .any(|call| module_namespace_uncertain(file, call))
            }) {
                self.uncertain_modules
                    .insert(module.id.qualified_name().to_owned());
            }
        }
        for file in files(analysis) {
            for root in file_roots(&catalog, &file.path) {
                for symbol in &file.facts.symbols {
                    if symbol.parent_id.as_ref().is_some_and(|id| {
                        !file
                            .facts
                            .symbols
                            .iter()
                            .any(|s| &s.id == id && s.kind == SymbolKind::Module)
                    }) {
                        continue;
                    }
                    let module = qualify(&root, &enclosing_module(file, symbol.parent_id.as_ref()));
                    self.entries
                        .entry((module, symbol.name.clone()))
                        .or_default()
                        .push(Entry {
                            access: visibility(file, symbol.span, true),
                            targets: [qualify(&root, &symbol.qualified_name)]
                                .into_iter()
                                .collect(),
                            complete: true,
                            imported: false,
                        });
                }
            }
        }
    }

    fn index_imports(
        &mut self,
        analysis: &RepositoryAnalysis,
        dependencies: &ResolvedProjectDependencies,
        normalize: impl Fn(&ProjectDependencyResolution, bool) -> (BTreeSet<String>, bool),
    ) {
        for resolution in &dependencies.resolutions {
            let Some(import) = resolution.reference.as_import() else {
                continue;
            };
            if import.context.scope == ImportScope::Callable {
                continue;
            }
            let Some(requested) = &import.module else {
                continue;
            };
            let head = requested.split("::").next().unwrap_or_default();
            let shadowed = self.entries.contains_key(&(
                resolution.source_module.qualified_name().to_owned(),
                head.to_owned(),
            ));
            let (targets, complete) = normalize(resolution, shadowed);
            let entry = Entry {
                access: files(analysis)
                    .find(|f| f.path == resolution.source_path)
                    .and_then(|f| visibility(f, import.span, false)),
                targets,
                complete: complete && !import.context.conditional,
                imported: true,
            };
            let module = resolution.source_module.qualified_name().to_owned();
            if import.wildcard {
                if requested != "super" {
                    self.non_parent_globs.insert(module.clone());
                }
                self.globs.entry(module).or_default().push(entry);
            } else {
                let name = import
                    .alias
                    .as_deref()
                    .unwrap_or_else(|| requested.rsplit("::").next().unwrap_or(requested));
                if crate::paths::may_name(name, "test") {
                    self.possible_test_imports.insert(module.clone());
                }
                self.entries
                    .entry((module, name.to_owned()))
                    .or_default()
                    .push(entry);
            }
        }
    }

    pub fn test_may_be_imported(&self, module: &str) -> bool {
        if !self.modules.contains(module)
            || self.uncertain_modules.contains(module)
            || self.possible_test_imports.contains(module)
        {
            return true;
        }
        if !self.globs.contains_key(module) {
            return false;
        }
        // A cfg(test) module makes even its own imports conditional. If
        // selected, super::* can still only introduce names from its parent.
        let module = if !self.non_parent_globs.contains(module) {
            let Some((parent, _)) = module.rsplit_once("::") else {
                return true;
            };
            if self.possible_test_imports.contains(parent) {
                return true;
            }
            parent
        } else {
            module
        };
        ["test", "r#test"].iter().any(|name| {
            let paths = self.lookup(module, name, module, &mut Traversal::default(), 0);
            paths.incomplete || !paths.targets.is_empty()
        })
    }

    pub fn named_paths(&self, path: &str) -> Option<ExportPaths> {
        let (module, name, tail) = self.split(path)?;
        if !tail.is_empty()
            || !self
                .entries
                .get(&(module.to_owned(), name.to_owned()))?
                .iter()
                .all(|entry| entry.imported)
        {
            return None;
        }
        Some(self.lookup(module, name, module, &mut Traversal::default(), 0))
    }

    // Existing explicit bindings own precedence. Only fill a missing module member.
    pub fn glob_paths(&self, path: &str) -> Option<ExportPaths> {
        let (module, name, tail) = self.split(path)?;
        if !self.globs.contains_key(module)
            || self
                .entries
                .contains_key(&(module.to_owned(), name.to_owned()))
        {
            return None;
        }
        let mut result = self.lookup(module, name, module, &mut Traversal::default(), 0);
        result.targets = result
            .targets
            .into_iter()
            .map(|p| qualify(&p, tail))
            .collect();
        Some(result)
    }
    fn split<'a>(&self, path: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
        let mut prefix = path;
        while let Some((parent, _)) = prefix.rsplit_once("::") {
            if self.modules.contains(parent) {
                let suffix = &path[parent.len() + 2..];
                let (name, tail) = suffix.split_once("::").unwrap_or((suffix, ""));
                return Some((parent, name, tail));
            }
            prefix = parent;
        }
        None
    }
    fn lookup(
        &self,
        module: &str,
        name: &str,
        viewer: &str,
        traversal: &mut Traversal,
        depth: usize,
    ) -> ExportPaths {
        let key = (module.to_owned(), name.to_owned(), viewer.to_owned());
        if depth > 32 || !traversal.spend() {
            return ExportPaths {
                incomplete: true,
                ..Default::default()
            };
        }
        if let Some(result) = traversal.complete.get(&key) {
            return result.clone();
        }
        if !traversal.active.insert(key.clone()) {
            return ExportPaths {
                incomplete: true,
                ..Default::default()
            };
        }
        let result = self.lookup_uncached(module, name, viewer, traversal, depth);
        traversal.active.remove(&key);
        if !result.incomplete {
            traversal.complete.insert(key, result.clone());
        }
        result
    }

    fn lookup_uncached(
        &self,
        module: &str,
        name: &str,
        viewer: &str,
        traversal: &mut Traversal,
        depth: usize,
    ) -> ExportPaths {
        let mut result = ExportPaths::default();
        match self.module_access(module, viewer) {
            Some(false) => {
                return result;
            }
            None => result.incomplete = true,
            Some(true) => {}
        }
        result.incomplete |= self.uncertain_modules.contains(module);
        if !self.modules.contains(module) {
            result.incomplete = true;
        } else if let Some(entries) = self.entries.get(&(module.to_owned(), name.to_owned())) {
            for entry in entries {
                if traversal.remaining == 0 {
                    result.incomplete = true;
                    break;
                }
                result.merge(self.entry(entry, module, viewer, None, traversal, depth));
            }
        } else if let Some(globs) = self.globs.get(module) {
            for glob in globs {
                if traversal.remaining == 0 {
                    result.incomplete = true;
                    break;
                }
                result.merge(self.entry(glob, module, viewer, Some(name), traversal, depth));
            }
        }
        result
    }
    fn module_access(&self, module: &str, viewer: &str) -> Option<bool> {
        let mut current = module;
        while let Some((parent, name)) = current.rsplit_once("::") {
            let entries = self.entries.get(&(parent.to_owned(), name.to_owned()))?;
            for entry in entries {
                if entry.imported {
                    return None;
                }
                if !accessible(entry.access.as_ref(), parent, viewer)? {
                    return Some(false);
                }
            }
            current = parent;
        }
        Some(true)
    }

    fn entry(
        &self,
        entry: &Entry,
        module: &str,
        viewer: &str,
        member: Option<&str>,
        traversal: &mut Traversal,
        depth: usize,
    ) -> ExportPaths {
        let mut result = ExportPaths::default();
        if !traversal.spend() {
            result.incomplete = true;
            return result;
        }
        match accessible(entry.access.as_ref(), module, viewer) {
            Some(false) => return result,
            None => {
                result.incomplete = true;
                return result;
            }
            Some(true) => {}
        }
        result.incomplete = !entry.complete || entry.targets.is_empty();
        for target in &entry.targets {
            if !traversal.spend() {
                result.incomplete = true;
                break;
            }
            if let Some(name) = member {
                result.merge(self.lookup(target, name, module, traversal, depth + 1));
            } else if entry.imported {
                if let Some((owner, name, tail)) = self.split(target) {
                    let mut resolved = self.lookup(owner, name, module, traversal, depth + 1);
                    resolved.targets = resolved
                        .targets
                        .into_iter()
                        .map(|p| qualify(&p, tail))
                        .collect();
                    result.merge(resolved);
                } else {
                    result.incomplete = true;
                }
            } else {
                result.targets.insert(target.clone());
            }
        }
        result
    }
}

// Smallest containing declaration owns a use-tree leaf. Conflicting repeats stay unknown.
fn visibility(file: &FileAnalysis, span: SourceSpan, exact: bool) -> Option<DeclarationVisibility> {
    let mut candidates = file.facts.declaration_visibility.iter().filter(|d| {
        d.span.start_byte <= span.start_byte
            && d.span.end_byte >= span.end_byte
            && if exact {
                d.span == span
            } else {
                !file.facts.symbols.iter().any(|s| s.span == d.span)
            }
    });
    let nearest = candidates
        .clone()
        .min_by_key(|d| d.span.end_byte - d.span.start_byte)?;
    let width = nearest.span.end_byte - nearest.span.start_byte;
    candidates
        .all(|d| d.span.end_byte - d.span.start_byte != width || d == nearest)
        .then(|| nearest.clone())
}
fn descendant(module: &str, ancestor: &str) -> bool {
    module == ancestor
        || module
            .strip_prefix(ancestor)
            .is_some_and(|tail| tail.starts_with("::"))
}
fn accessible(access: Option<&DeclarationVisibility>, owner: &str, viewer: &str) -> Option<bool> {
    let access = access.filter(|a| a.complete)?;
    match &access.visibility {
        WrittenVisibility::Public => Some(true),
        WrittenVisibility::Inherited => Some(descendant(viewer, owner)),
        WrittenVisibility::Unknown => None,
        WrittenVisibility::Restricted(written) => {
            let compact = written.split_whitespace().collect::<String>();
            let restriction = compact.strip_prefix("pub(")?.strip_suffix(')')?;
            let path = restriction.strip_prefix("in").unwrap_or(restriction);
            let scope = expand_path(path, owner);
            // Restrictions must name an ancestor; unresolved paths never grant access.
            descendant(owner, &scope).then(|| descendant(viewer, &scope))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrictions_require_an_ancestor_and_respect_segment_boundaries() {
        let source = b"pub struct X;";
        let file = codegraide_core::LanguageAnalyzer::analyze(
            &mut crate::RustAnalyzer::new().unwrap(),
            codegraide_core::AnalysisInput {
                path: std::path::Path::new("lib.rs"),
                source,
            },
        );
        let mut record = file.facts.declaration_visibility[0].clone();
        for (written, viewer, expected) in [
            ("pub(crate)", "root::sibling", Some(true)),
            ("pub(crate)", "other::sibling", Some(false)),
            ("pub(super)", "root::sibling", Some(true)),
            ("pub(self)", "root::owner::child", Some(true)),
            ("pub(self)", "root::owner_extra", Some(false)),
            ("pub(in crate)", "root::sibling", Some(true)),
            ("pub(in crate::sibling)", "root::sibling", None),
            ("pub(in unresolved)", "root::sibling", None),
        ] {
            record.visibility = WrittenVisibility::Restricted(written.into());
            assert_eq!(
                accessible(Some(&record), "root::owner", viewer),
                expected,
                "{written}/{viewer}"
            );
        }
    }
}

#[cfg(test)]
mod traversal_tests {
    use super::*;

    fn entry(targets: &[&str], public: bool) -> Entry {
        let file = codegraide_core::LanguageAnalyzer::analyze(
            &mut crate::RustAnalyzer::new().unwrap(),
            codegraide_core::AnalysisInput {
                path: std::path::Path::new("lib.rs"),
                source: b"pub struct X;",
            },
        );
        let mut access = file.facts.declaration_visibility[0].clone();
        if !public {
            access.visibility = WrittenVisibility::Inherited;
        }
        Entry {
            access: Some(access),
            targets: targets.iter().map(|s| (*s).into()).collect(),
            complete: true,
            imported: false,
        }
    }

    #[test]
    fn converging_exports_reuse_complete_answers_within_the_budget() {
        let mut index = ExportIndex::default();
        index.modules.insert("leaf".into());
        index.entries.insert(
            ("leaf".into(), "Item".into()),
            vec![entry(&["definition"], true)],
        );
        let mut previous = vec!["leaf".to_owned()];
        for level in 0..20 {
            let next = vec![format!("left{level}"), format!("right{level}")];
            for name in &next {
                index.modules.insert(name.clone());
                index.globs.insert(
                    name.clone(),
                    vec![entry(
                        &previous.iter().map(String::as_str).collect::<Vec<_>>(),
                        true,
                    )],
                );
            }
            previous = next;
        }
        let mut traversal = Traversal::default();
        let result = index.lookup(&previous[0], "Item", &previous[0], &mut traversal, 0);
        assert!(!result.incomplete);
        assert_eq!(result.targets, ["definition".into()].into_iter().collect());
        assert!(traversal.remaining > 0);
    }

    #[test]
    fn budget_exhaustion_is_incomplete_and_never_cached_as_absence() {
        let mut index = ExportIndex::default();
        index.modules.insert("owner".into());
        index.entries.insert(
            ("owner".into(), "Item".into()),
            vec![entry(&["definition"], true)],
        );
        let mut traversal = Traversal {
            remaining: 2,
            ..Traversal::default()
        };
        let limited = index.lookup("owner", "Item", "owner", &mut traversal, 0);
        assert!(limited.incomplete);
        assert!(traversal.complete.is_empty());
        assert!(traversal.active.is_empty());
        traversal.remaining = 4096;
        let retried = index.lookup("owner", "Item", "owner", &mut traversal, 0);
        assert!(!retried.incomplete);
        assert_eq!(retried.targets, ["definition".into()].into_iter().collect());
    }

    #[test]
    fn exhaustion_keeps_known_targets_but_blocks_uniqueness() {
        let mut index = ExportIndex::default();
        index.modules.insert("owner".into());
        index.entries.insert(
            ("owner".into(), "Item".into()),
            vec![entry(&["first", "second"], true)],
        );
        let mut traversal = Traversal {
            remaining: 3,
            ..Traversal::default()
        };
        let result = index.lookup("owner", "Item", "owner", &mut traversal, 0);
        assert!(result.incomplete);
        assert_eq!(result.targets, ["first".into()].into_iter().collect());
        assert!(traversal.complete.is_empty());
    }

    #[test]
    fn cached_access_answers_keep_the_viewing_module() {
        let mut index = ExportIndex::default();
        index.modules.insert("owner".into());
        index.entries.insert(
            ("owner".into(), "Item".into()),
            vec![entry(&["definition"], false)],
        );
        for viewers in [["owner", "outside"], ["outside", "owner"]] {
            let mut traversal = Traversal::default();
            for viewer in viewers {
                let result = index.lookup("owner", "Item", viewer, &mut traversal, 0);
                assert!(!result.incomplete);
                assert_eq!(result.targets.is_empty(), viewer == "outside");
            }
        }
    }
}

// A member macro cannot add module exports when the implementation header is
// stable. Its callable inventory remains unknown independently of this check.
fn module_namespace_uncertain(file: &FileAnalysis, call: &codegraide_core::CallReference) -> bool {
    call.preprocessing_uncertain
        && call.enclosing_symbol.is_none()
        // An expression macro inside a constant or static initializer cannot
        // inject imports into the surrounding module. An inline module also
        // has a visibility span, so never treat that span as an initializer.
        && !file.facts.declaration_visibility.iter().any(|declaration| {
            declaration.complete
                && crate::scopes::contains(declaration.span, call.span)
                && !file.facts.symbols.iter().any(|symbol| {
                    symbol.kind == SymbolKind::Module && symbol.span == declaration.span
                })
        })
        && !file
            .facts
            .type_implementations
            .iter()
            .any(|implementation| {
                implementation.header_stable == Some(true)
                    && crate::scopes::contains(implementation.span, call.span)
            })
}
