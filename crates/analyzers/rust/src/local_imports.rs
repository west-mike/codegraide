//! Block import lookup over owned resolution and lexical-span evidence.
use crate::imports::{ExpandedPaths, import_paths};
use crate::scopes::{contains, enclosing_region};
use codegraide_core::{
    CallForm, CallReference, FileAnalysis, ImportScope, ProjectSymbol, ResolvedProjectDependencies,
    SourceSpan,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

struct LocalBinding {
    path: PathBuf,
    module: String,
    name: String,
    region: Option<SourceSpan>,
    scope_known: bool,
    wildcard: bool,
    paths: ExpandedPaths,
}

pub(crate) struct LocalImports {
    bindings: Vec<LocalBinding>,
}
pub(crate) struct LocalExpansion {
    pub width: usize,
    pub scope_known: bool,
    pub wildcard: bool,
    pub paths: ExpandedPaths,
}
impl LocalImports {
    pub fn names<'a>(
        &'a self,
        source: &'a ProjectSymbol,
        call: &'a CallReference,
    ) -> impl Iterator<Item = &'a str> {
        self.bindings
            .iter()
            .filter(move |binding| {
                binding.path == source.path
                    && source.language_module.as_deref() == Some(binding.module.as_str())
                    && binding
                        .region
                        .is_none_or(|region| contains(region, call.span))
            })
            .map(|binding| binding.name.as_str())
    }

    pub fn new<'a>(
        files: impl IntoIterator<Item = &'a FileAnalysis>,
        dependencies: &ResolvedProjectDependencies,
    ) -> Self {
        let files = files
            .into_iter()
            .map(|file| (&file.path, file))
            .collect::<BTreeMap<_, _>>();
        let modules = dependencies
            .local_units
            .iter()
            .map(|module| module.id.qualified_name())
            .collect::<BTreeSet<_>>();
        let mut bindings = Vec::new();
        for resolution in &dependencies.resolutions {
            let Some(import) = resolution.reference.as_import() else {
                continue;
            };
            if import.context.scope != ImportScope::Callable {
                continue;
            }
            let Some(file) = files.get(&resolution.source_path) else {
                continue;
            };
            let lexical_region = enclosing_region(file, import.span);
            let scope_known = lexical_region.is_some();
            let region = lexical_region.or_else(|| {
                import
                    .enclosing_symbol
                    .as_ref()
                    .and_then(|id| file.facts.symbols.iter().find(|symbol| &symbol.id == id))
                    .map(|owner| owner.body_span.unwrap_or(owner.span))
            });
            let name = import
                .alias
                .as_deref()
                .or_else(|| {
                    import
                        .module
                        .as_deref()
                        .and_then(|module| module.rsplit("::").next())
                })
                .unwrap_or_default();
            let paths = if import.wildcard || !scope_known {
                // Effective glob exports require visibility evidence not supplied here.
                ExpandedPaths {
                    unchecked: true,
                    ..Default::default()
                }
            } else {
                import_paths(resolution, &modules)
            };
            bindings.push(LocalBinding {
                path: file.path.clone(),
                module: resolution.source_module.qualified_name().to_owned(),
                name: name.into(),
                region,
                scope_known,
                wildcard: import.wildcard,
                paths,
            });
        }
        Self { bindings }
    }

    pub fn lookup_filtered(
        &self,
        call: &CallReference,
        source: &ProjectSymbol,
        module: &str,
        include: impl Fn(&ExpandedPaths) -> bool,
    ) -> Option<LocalExpansion> {
        if !matches!(
            call.form,
            CallForm::Free | CallForm::Qualified | CallForm::Constructor
        ) || call.callee.starts_with("::")
        {
            return None;
        }
        let (head, tail) = call.callee.split_once("::").unwrap_or((&call.callee, ""));
        if matches!(head, "self" | "super" | "crate" | "Self") {
            return None;
        }
        let mut selected: Option<LocalExpansion> = None;
        for binding in &self.bindings {
            if binding.path != source.path
                || binding.module != module
                || (!binding.wildcard && binding.name != head)
                || binding
                    .region
                    .is_some_and(|region| !contains(region, call.span))
            {
                continue;
            }
            if !binding.scope_known {
                // The owning callable is only an upper bound: unknown inner scope
                // cannot establish precedence against any other local name.
                return Some(LocalExpansion {
                    width: usize::MAX,
                    scope_known: false,
                    wildcard: binding.wildcard,
                    paths: ExpandedPaths {
                        unchecked: true,
                        ..Default::default()
                    },
                });
            }
            if !include(&binding.paths) {
                continue;
            }
            let region = binding.region?;
            let rank = (region.end_byte - region.start_byte, binding.wildcard);
            if selected
                .as_ref()
                .is_none_or(|selected| rank < (selected.width, selected.wildcard))
            {
                selected = Some(LocalExpansion {
                    width: rank.0,
                    scope_known: true,
                    wildcard: rank.1,
                    paths: ExpandedPaths::default(),
                });
            }
            if let Some(result) = selected
                .as_mut()
                .filter(|result| rank == (result.width, result.wildcard))
            {
                result.paths.unchecked |= binding.paths.unchecked;
                result.paths.incomplete |= binding.paths.incomplete;
                result.paths.targets.extend(
                    binding
                        .paths
                        .targets
                        .iter()
                        .map(|target| crate::paths::qualify(target, tail)),
                );
            }
        }
        selected
    }
}
