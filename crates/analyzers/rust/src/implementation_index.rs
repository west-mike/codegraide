//! Contextual implementation evidence, including blocks with no method symbols.
use crate::modules::file_roots;
use crate::paths::qualify;
use codegraide_core::{
    FileAnalysis, LocalModule, SourceSpan, Symbol, SymbolCompleteness, SymbolKind,
    TypeImplementation,
};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) struct Site<'a> {
    pub path: &'a Path,
    pub module: String,
    pub implementation: &'a TypeImplementation,
    pub context_complete: bool,
}

pub(crate) struct ImplementationIndex<'a> {
    sites: BTreeMap<&'a Path, Vec<Site<'a>>>,
}

impl<'a> ImplementationIndex<'a> {
    pub fn new(
        files: impl IntoIterator<Item = &'a FileAnalysis>,
        catalog: &BTreeMap<String, LocalModule>,
    ) -> Self {
        let mut sites = BTreeMap::<&Path, Vec<Site<'a>>>::new();
        for file in files {
            for root in file_roots(catalog, &file.path) {
                for implementation in &file.facts.type_implementations {
                    let mut parents: Vec<_> = file
                        .facts
                        .symbols
                        .iter()
                        .filter(|symbol| contains(symbol.span, implementation.span))
                        .collect();
                    parents.sort_by_key(|symbol| {
                        (
                            symbol.span.start_byte,
                            std::cmp::Reverse(symbol.span.end_byte),
                        )
                    });
                    let module = parents
                        .last()
                        .map_or("", |symbol| symbol.qualified_name.as_str());
                    let context_complete = file.status
                        == codegraide_core::FileAnalysisStatus::Successful
                        && !root.starts_with("unlinked@")
                        && file.facts.file_attributes.is_empty()
                        && !file
                            .facts
                            .lexical_scopes
                            .iter()
                            .any(|scope| contains(*scope, implementation.span))
                        && checked_parent_chain(file, implementation.span, &parents);
                    sites.entry(file.path.as_path()).or_default().push(Site {
                        path: file.path.as_path(),
                        module: qualify(&root, module),
                        implementation,
                        context_complete,
                    });
                }
            }
        }
        Self { sites }
    }

    pub fn sites(&self) -> impl Iterator<Item = &Site<'a>> {
        self.sites.values().flatten()
    }
}

fn contains(outer: SourceSpan, inner: SourceSpan) -> bool {
    outer.start_byte <= inner.start_byte && inner.end_byte <= outer.end_byte
}

/// An omitted or conflicting parent cannot turn a nested implementation into a file-level one.
fn checked_parent_chain(
    file: &FileAnalysis,
    implementation: SourceSpan,
    parents: &[&Symbol],
) -> bool {
    let mut previous: Option<&Symbol> = None;
    for &parent in parents {
        if parent.kind != SymbolKind::Module
            || parent.completeness != SymbolCompleteness::Complete
            || !parent.decorators.is_empty()
            || parent.parent_id.as_ref() != previous.map(|symbol| &symbol.id)
            || previous.is_some_and(|outer| {
                outer.span == parent.span || !contains(outer.span, parent.span)
            })
            || !unique_complete_declaration(file, parent.span)
        {
            return false;
        }
        previous = Some(parent);
    }
    file.facts
        .declaration_visibility
        .iter()
        .filter(|declaration| contains(declaration.span, implementation))
        .all(|declaration| parents.iter().any(|parent| parent.span == declaration.span))
}

fn unique_complete_declaration(file: &FileAnalysis, span: SourceSpan) -> bool {
    let mut declarations = file
        .facts
        .declaration_visibility
        .iter()
        .filter(|declaration| declaration.span == span);
    declarations
        .next()
        .is_some_and(|declaration| declaration.complete)
        && declarations.next().is_none()
}
