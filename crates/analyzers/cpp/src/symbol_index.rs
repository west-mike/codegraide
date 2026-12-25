//! C++ occurrence linking and stable symbol indexing, independent of call ranking.
use codegraide_core::{
    CallableSignature, LanguageId, ModuleId, ProjectSymbol, ProjectSymbolId, ProjectSymbolLocation,
    RepositoryAnalysis, SymbolKind, SymbolLinkStatus,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Eq, Ord, PartialEq, PartialOrd)]
struct SymbolKey {
    qualified_name: String,
    kind: SymbolKind,
    signature_key: String,
}

#[derive(Debug, Clone)]
struct DefinitionOccurrence {
    path: PathBuf,
    span: codegraide_core::SourceSpan,
    syntax_id: String,
    signature: Option<CallableSignature>,
    language_module: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct IndexEntry {
    definitions: Vec<DefinitionOccurrence>,
    declarations: Vec<ProjectSymbolLocation>,
    signature: Option<CallableSignature>,
    language_module: Option<String>,
}

pub(crate) struct CallIndex {
    pub symbols: Vec<ProjectSymbol>,
    pub by_syntax_id: BTreeMap<(PathBuf, String), usize>,
    pub file_initializers: BTreeMap<PathBuf, usize>,
}

struct Occurrences {
    entries: BTreeMap<SymbolKey, IndexEntry>,
    module_by_path: BTreeMap<PathBuf, String>,
}

pub(crate) fn build(
    analysis: &RepositoryAnalysis,
    declaration_visibility: &BTreeMap<PathBuf, BTreeMap<PathBuf, u8>>,
) -> CallIndex {
    let Occurrences {
        entries,
        module_by_path,
    } = collect_occurrences(analysis);
    let entries = separate_definitions(entries, declaration_visibility);
    let mut index = CallIndex::from_entries(entries);
    index.add_file_initializers(analysis, &module_by_path);
    index.sort();
    index.attach_flows(analysis);
    index
}

fn collect_occurrences(analysis: &RepositoryAnalysis) -> Occurrences {
    let class_names = analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
        .flat_map(|run| run.files.iter())
        .flat_map(|file| file.facts.symbols.iter())
        .filter(|symbol| matches!(symbol.kind, SymbolKind::Class | SymbolKind::Struct))
        .map(|symbol| symbol.qualified_name.clone())
        .collect::<BTreeSet<_>>();

    let module_by_path = analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
        .flat_map(|run| run.files.iter())
        .filter_map(|file| {
            file.facts
                .modules
                .first()
                .map(|module| (file.path.clone(), module.name.clone()))
        })
        .collect::<BTreeMap<_, _>>();
    let exported_module_by_symbol = analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
        .flat_map(|run| run.files.iter())
        .filter_map(|file| {
            file.facts
                .modules
                .first()
                .map(|module| (module.name.clone(), &file.facts.module_exports))
        })
        .flat_map(|(module, exports)| {
            exports
                .iter()
                .filter(|export| export.complete)
                .map(move |export| (export.target.clone(), module.clone()))
        })
        .collect::<BTreeMap<_, _>>();

    let mut entries = BTreeMap::<SymbolKey, IndexEntry>::new();
    for run in analysis
        .analyzers
        .iter()
        .filter(|run| run.descriptor.language.as_str() == "cpp")
    {
        for file in &run.files {
            for symbol in &file.facts.symbols {
                let kind = canonical_kind(symbol.kind, &symbol.qualified_name, &class_names);
                let key = SymbolKey {
                    qualified_name: symbol.qualified_name.clone(),
                    kind,
                    signature_key: symbol
                        .callable_signature
                        .as_ref()
                        .map(|signature| signature.normalized_key.clone())
                        .unwrap_or_default(),
                };
                let entry = entries.entry(key).or_default();
                entry.signature = symbol.callable_signature.clone().or(entry.signature.take());
                entry.language_module = module_by_path
                    .get(&file.path)
                    .cloned()
                    .or_else(|| {
                        exported_module_by_symbol
                            .get(&symbol.qualified_name)
                            .cloned()
                    })
                    .or(entry.language_module.take());
                entry.definitions.push(DefinitionOccurrence {
                    path: file.path.clone(),
                    span: symbol.span,
                    syntax_id: symbol.id.as_str().to_owned(),
                    signature: symbol.callable_signature.clone(),
                    language_module: entry.language_module.clone(),
                });
                if symbol.kind == SymbolKind::Method {
                    entry.declarations.push(ProjectSymbolLocation {
                        path: file.path.clone(),
                        span: symbol.span,
                    });
                }
            }
            for declaration in &file.facts.declarations {
                let kind =
                    canonical_kind(declaration.kind, &declaration.qualified_name, &class_names);
                let key = SymbolKey {
                    qualified_name: declaration.qualified_name.clone(),
                    kind,
                    signature_key: declaration
                        .callable_signature
                        .as_ref()
                        .map(|signature| signature.normalized_key.clone())
                        .unwrap_or_default(),
                };
                let entry = entries.entry(key).or_default();
                entry.signature = declaration
                    .callable_signature
                    .clone()
                    .or(entry.signature.take());
                entry.language_module = module_by_path
                    .get(&file.path)
                    .cloned()
                    .or_else(|| {
                        exported_module_by_symbol
                            .get(&declaration.qualified_name)
                            .cloned()
                    })
                    .or(entry.language_module.take());
                entry.declarations.push(ProjectSymbolLocation {
                    path: file.path.clone(),
                    span: declaration.span,
                });
            }
        }
    }

    Occurrences {
        entries,
        module_by_path,
    }
}

fn separate_definitions(
    entries: BTreeMap<SymbolKey, IndexEntry>,
    declaration_visibility: &BTreeMap<PathBuf, BTreeMap<PathBuf, u8>>,
) -> Vec<(SymbolKey, IndexEntry)> {
    let mut separated_entries = Vec::new();
    for (key, mut entry) in entries {
        entry.definitions.sort_by(|left, right| {
            left.path
                .cmp(&right.path)
                .then(left.span.start_byte.cmp(&right.span.start_byte))
        });
        if entry.definitions.len() <= 1 {
            separated_entries.push((key, entry));
            continue;
        }
        // A matching signature is not evidence that two bodies are one function.
        // Shared visible declarations may link to multiple candidates; calls must resolve
        // those candidates independently instead of combining their outgoing evidence.
        let mut attached = BTreeSet::new();
        for definition in &entry.definitions {
            let declarations = entry
                .declarations
                .iter()
                .filter(|declaration| {
                    declaration.path == definition.path
                        || declaration_visibility
                            .get(&definition.path)
                            .is_some_and(|paths| paths.contains_key(&declaration.path))
                })
                .cloned()
                .collect::<Vec<_>>();
            attached.extend(declarations.iter().cloned());
            separated_entries.push((
                key.clone(),
                IndexEntry {
                    definitions: vec![definition.clone()],
                    declarations,
                    signature: definition.signature.clone(),
                    language_module: definition.language_module.clone(),
                },
            ));
        }
        let declarations = entry
            .declarations
            .into_iter()
            .filter(|declaration| !attached.contains(declaration))
            .collect::<Vec<_>>();
        if !declarations.is_empty() {
            separated_entries.push((
                key,
                IndexEntry {
                    definitions: Vec::new(),
                    declarations,
                    signature: entry.signature,
                    language_module: entry.language_module,
                },
            ));
        }
    }

    separated_entries
}

impl CallIndex {
    fn from_entries(separated_entries: Vec<(SymbolKey, IndexEntry)>) -> Self {
        let mut overload_counts = BTreeMap::<(String, SymbolKind), usize>::new();
        let mut symbols = Vec::new();
        let mut by_syntax_id = BTreeMap::<(PathBuf, String), usize>::new();
        for (key, mut entry) in separated_entries {
            entry.definitions.sort_by(|left, right| {
                left.path
                    .cmp(&right.path)
                    .then_with(|| left.span.start_byte.cmp(&right.span.start_byte))
            });
            entry.declarations.sort();
            entry.declarations.dedup();
            let ordinal = overload_counts
                .entry((key.qualified_name.clone(), key.kind))
                .or_default();
            *ordinal += 1;
            let primary = entry
                .definitions
                .first()
                .map(|definition| ProjectSymbolLocation {
                    path: definition.path.clone(),
                    span: definition.span,
                })
                .or_else(|| entry.declarations.first().cloned())
                .expect("indexed C++ symbol has an occurrence");
            let link_status = match (entry.declarations.is_empty(), entry.definitions.len()) {
                (false, 1) => SymbolLinkStatus::Linked,
                (false, 0) => SymbolLinkStatus::DeclarationOnly,
                (true, 1) => SymbolLinkStatus::DefinitionOnly,
                (_, count) if count > 1 => SymbolLinkStatus::Ambiguous,
                _ => SymbolLinkStatus::Unavailable,
            };
            let project = ProjectSymbol {
                call_flow: None,
                id: ProjectSymbolId {
                    qualification: codegraide_core::SymbolQualification::Project,
                    language: LanguageId::new("cpp"),
                    module: ModuleId::new(LanguageId::new("cpp"), "<project>"),
                    qualified_name: key.qualified_name,
                    kind: key.kind,
                    duplicate_ordinal: *ordinal,
                },
                path: primary.path.clone(),
                span: primary.span,
                signature: entry.signature,
                declarations: entry.declarations,
                definition: (entry.definitions.len() == 1).then(|| ProjectSymbolLocation {
                    path: entry.definitions[0].path.clone(),
                    span: entry.definitions[0].span,
                }),
                link_status,
                language_module: entry.language_module,
                architecture_groups: Vec::new(),
                primary_architecture_group: None,
            };
            let index = symbols.len();
            for definition in entry.definitions {
                by_syntax_id.insert((definition.path, definition.syntax_id), index);
            }
            symbols.push(project);
        }

        Self {
            symbols,
            by_syntax_id,
            file_initializers: BTreeMap::new(),
        }
    }
    fn add_file_initializers(
        &mut self,
        analysis: &RepositoryAnalysis,
        module_by_path: &BTreeMap<PathBuf, String>,
    ) {
        // Calls in global initializers, class initializers, and macro-generated test bodies do not
        // always have a callable syntax owner. Keep them visible under a stable per-file node.
        for run in analysis
            .analyzers
            .iter()
            .filter(|run| run.descriptor.language.as_str() == "cpp")
        {
            for file in &run.files {
                let Some(first_call) = file.facts.calls.first() else {
                    continue;
                };
                let qualified_name = format!(
                    "@file::{}::initialization",
                    file.path.to_string_lossy().replace(['\\', '/'], "::")
                );
                self.symbols.push(ProjectSymbol {
                    call_flow: None,
                    id: ProjectSymbolId {
                        qualification: codegraide_core::SymbolQualification::Project,
                        language: LanguageId::new("cpp"),
                        module: ModuleId::new(LanguageId::new("cpp"), "<project>"),
                        qualified_name,
                        kind: SymbolKind::Function,
                        duplicate_ordinal: 1,
                    },
                    path: file.path.clone(),
                    span: first_call.span,
                    signature: None,
                    declarations: Vec::new(),
                    definition: Some(ProjectSymbolLocation {
                        path: file.path.clone(),
                        span: first_call.span,
                    }),
                    link_status: SymbolLinkStatus::DefinitionOnly,
                    language_module: module_by_path.get(&file.path).cloned(),
                    architecture_groups: Vec::new(),
                    primary_architecture_group: None,
                });
            }
        }
    }
    fn sort(&mut self) {
        // Preserve the syntax-owner index through sorting instead of searching all symbols
        // again for every definition (quadratic on large repositories).
        let mut ordered = std::mem::take(&mut self.symbols)
            .into_iter()
            .enumerate()
            .collect::<Vec<_>>();
        ordered.sort_by(|left, right| left.1.cmp(&right.1));
        let mut remap = vec![0; ordered.len()];
        for (new_index, (old_index, _)) in ordered.iter().enumerate() {
            remap[*old_index] = new_index;
        }
        self.symbols = ordered
            .into_iter()
            .map(|(_, symbol)| symbol)
            .collect::<Vec<_>>();
        for index in self.by_syntax_id.values_mut() {
            *index = remap[*index];
        }

        for (index, symbol) in self.symbols.iter().enumerate() {
            if symbol.id.qualified_name.starts_with("@file::") {
                self.file_initializers.insert(symbol.path.clone(), index);
            }
        }
    }
    fn attach_flows(&mut self, analysis: &RepositoryAnalysis) {
        for run in analysis
            .analyzers
            .iter()
            .filter(|run| run.descriptor.language.as_str() == "cpp")
        {
            for file in &run.files {
                for (syntax_id, flow) in &file.facts.call_flows {
                    if let Some(index) = self
                        .by_syntax_id
                        .get(&(file.path.clone(), syntax_id.as_str().to_owned()))
                    {
                        self.symbols[*index].call_flow = Some(std::sync::Arc::new(flow.clone()));
                    }
                }
            }
        }
    }
}

fn canonical_kind(
    kind: SymbolKind,
    qualified_name: &str,
    class_names: &BTreeSet<String>,
) -> SymbolKind {
    if kind == SymbolKind::Function
        && qualified_name
            .rsplit_once("::")
            .is_some_and(|(owner, _)| class_names.contains(owner))
    {
        SymbolKind::Method
    } else {
        kind
    }
}
