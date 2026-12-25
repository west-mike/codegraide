//! Project symbol identity and source lookup from normalized facts.
//! No import expansion, candidate selection, or parser access belongs here.
use crate::modules::{enclosing_module, file_roots};
use crate::paths::qualify;
use crate::project::files;
use codegraide_core::{
    LanguageId, LocalModule, ModuleId, ProjectSymbol, ProjectSymbolId, ProjectSymbolLocation,
    RepositoryAnalysis, SymbolId, SymbolLinkStatus, SymbolQualification,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(crate) struct SymbolIndex {
    pub symbols: Vec<ProjectSymbol>,
    pub by_name: BTreeMap<String, Vec<usize>>,
    syntax: BTreeMap<(PathBuf, String, SymbolId), usize>,
}

impl SymbolIndex {
    pub fn new(analysis: &RepositoryAnalysis, catalog: &BTreeMap<String, LocalModule>) -> Self {
        let mut symbols = vec![];
        let mut syntax = BTreeMap::new();
        let mut ordinals = BTreeMap::new();
        for file in files(analysis) {
            for root in file_roots(catalog, &file.path) {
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

        Self {
            symbols,
            by_name,
            syntax,
        }
    }

    /// Return the indexed definition and its lexical module together.
    pub fn source(&self, path: &Path, root: &str, id: &SymbolId) -> Option<(&ProjectSymbol, &str)> {
        let index = self
            .syntax
            .get(&(path.to_path_buf(), root.to_owned(), id.clone()))?;
        let source = self.symbols.get(*index)?;
        Some((source, source.language_module.as_deref()?))
    }
}
