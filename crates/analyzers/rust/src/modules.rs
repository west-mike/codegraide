//! Written module identities and source layout, independent of Cargo and import resolution.
use crate::paths::normalize;
use codegraide_core::{
    DependencyResolverError, FileAnalysis, IncludeDelimiter, IncludeReference, LanguageId,
    LocalModule, ModuleId, SymbolId, SymbolKind,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub(crate) fn display_label(name: &str) -> String {
    // Written #[path] targets can be unresolved filenames rather than module names.
    if !name.contains('@') && name.ends_with(".rs") {
        return Path::new(name)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    // Cargo target identities can contain filenames; their extension is not a label.
    if name.contains("::") {
        return name.rsplit("::").next().unwrap_or(name).to_owned();
    }
    if name.contains('@') {
        return name.split_once(':').map_or_else(
            || name.to_owned(),
            |(_, path)| {
                Path::new(path).file_name().map_or_else(
                    || name.to_owned(),
                    |file| file.to_string_lossy().into_owned(),
                )
            },
        );
    }
    name.rsplit('.').next().unwrap_or(name).to_owned()
}

fn local_module(name: &str, path: &Path) -> LocalModule {
    let mut parents = name.split("::").map(str::to_owned).collect::<Vec<_>>();
    // Executable/test targets share the crate overview while retaining distinct IDs.
    if let Some((crate_name, _)) = parents[0].split_once('@') {
        parents[0] = crate_name.to_owned();
    }
    if parents.len() > 1 {
        parents.pop();
    }
    LocalModule::new(ModuleId::new(LanguageId::new("rust"), name), path)
        .with_parent_hierarchy(parents)
}

pub(crate) fn module_directory(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or(Path::new(""));
    if matches!(path.file_name().and_then(|s| s.to_str()), Some("mod.rs")) {
        parent.into()
    } else {
        parent.join(path.file_stem().unwrap_or_default())
    }
}
pub(crate) struct ModuleCatalog {
    pub modules: BTreeMap<String, LocalModule>,
    pub module_directories: BTreeMap<String, PathBuf>,
    pub diagnostics: Vec<String>,
}

pub(crate) fn build_module_catalog(
    file_map: &BTreeMap<PathBuf, &FileAnalysis>,
    paths: &BTreeSet<PathBuf>,
    roots: Vec<(String, PathBuf)>,
) -> Result<ModuleCatalog, DependencyResolverError> {
    let mut catalog = BTreeMap::<String, LocalModule>::new();
    let mut queue = roots
        .into_iter()
        .map(|(name, path)| ModuleSource {
            directory: path.parent().unwrap_or(Path::new("")).to_path_buf(),
            name,
            path,
        })
        .collect::<std::collections::VecDeque<_>>();
    let mut module_directories = BTreeMap::new();
    let mut visited = BTreeSet::new();
    while let Some(ModuleSource {
        name,
        path,
        directory,
    }) = queue.pop_front()
    {
        let Some(file) = file_map.get(&path) else {
            continue;
        };
        let directory = source_directory(file, &directory)?;
        if catalog
            .get(&name)
            .is_some_and(|existing| existing.path != path)
        {
            return Err(DependencyResolverError::new(format!(
                "Rust module identity {name:?} has multiple source files; narrow the selected Cargo targets"
            )));
        }
        if module_directories
            .get(&name)
            .is_some_and(|existing| existing != &directory)
        {
            return Err(DependencyResolverError::new(format!(
                "Rust module identity {name:?} has conflicting search directories; narrow the written module alternatives"
            )));
        }
        if !visited.insert((name.clone(), path.clone())) {
            continue;
        }
        module_directories.insert(name.clone(), directory.clone());
        catalog.insert(name.clone(), local_module(&name, &path));
        register_inline_modules(&mut catalog, file, &name);
        for child in child_sources(file, &name, &directory, paths)? {
            // A path module may point at an ancestor: keep traversal finite.
            if path == child.path
                || name.split("::").count() > 64
                || visited.iter().any(|(ancestor, ancestor_path)| {
                    ancestor_path == &child.path && name.starts_with(&format!("{ancestor}::"))
                })
            {
                continue;
            }
            queue.push_back(child);
        }
    }

    let mut diagnostics = Vec::new();
    for path in paths {
        if !catalog.values().any(|m| &m.path == path) {
            let name = format!("unlinked@{}", path.display());
            catalog.insert(name.clone(), local_module(&name, path));
            if let Some(file) = file_map.get(path) {
                register_inline_modules(&mut catalog, file, &name);
            }
            diagnostics.push(format!(
                "{}: no unique written Cargo/module context; retained as an unlinked file",
                path.display()
            ));
        }
    }
    Ok(ModuleCatalog {
        modules: catalog,
        module_directories,
        diagnostics,
    })
}

// Inline ownership is written source evidence, independent of Cargo linkage.
fn register_inline_modules(
    catalog: &mut BTreeMap<String, LocalModule>,
    file: &FileAnalysis,
    root: &str,
) {
    for symbol in &file.facts.symbols {
        if symbol.kind == SymbolKind::Module && symbol.body_span.is_some() {
            let id = crate::paths::qualify(root, &symbol.qualified_name);
            catalog.insert(id.clone(), local_module(&id, &file.path));
        }
    }
}

struct ModuleSource {
    name: String,
    path: PathBuf,
    directory: PathBuf,
}

// Directory and identity follow the written declaration, independently of traversal.
fn child_sources(
    file: &FileAnalysis,
    root: &str,
    directory: &Path,
    paths: &BTreeSet<PathBuf>,
) -> Result<Vec<ModuleSource>, DependencyResolverError> {
    let mut children = Vec::new();
    for include in file
        .facts
        .dependencies
        .iter()
        .filter_map(|reference| reference.as_include())
    {
        let owner = enclosing_module(file, include.enclosing_symbol.as_ref());
        let candidates = module_paths(file, &owner, include, directory)?;
        let mut known = candidates.into_iter().filter(|path| paths.contains(path));
        let Some(path) = known.next() else { continue };
        if known.next().is_some() {
            continue;
        }
        let symbol = file
            .facts
            .symbols
            .iter()
            .find(|symbol| symbol.span == include.span);
        let name = symbol
            .map(|symbol| symbol.name.as_str())
            .unwrap_or(&include.target);
        let directory = if include.delimiter == IncludeDelimiter::Quote {
            path.parent().unwrap_or(Path::new("")).to_path_buf()
        } else {
            module_directory(&path)
        };
        children.push(ModuleSource {
            name: crate::paths::qualify(&crate::paths::qualify(root, &owner), name),
            path,
            directory,
        });
    }
    Ok(children)
}

pub(crate) fn enclosing_module(file: &FileAnalysis, id: Option<&SymbolId>) -> String {
    let mut id = id.cloned();
    while let Some(current) = id {
        let Some(s) = file.facts.symbols.iter().find(|s| s.id == current) else {
            break;
        };
        if s.kind == SymbolKind::Module {
            return s.qualified_name.clone();
        }
        id = s.parent_id.clone();
    }
    String::new()
}
pub(crate) fn module_paths(
    file: &FileAnalysis,
    owner: &str,
    include: &IncludeReference,
    module_directory: &Path,
) -> Result<Vec<PathBuf>, DependencyResolverError> {
    let path = &file.path;
    for symbol in file
        .facts
        .symbols
        .iter()
        .filter(|symbol| symbol.span == include.span)
    {
        crate::module_attributes::module_path(
            symbol
                .decorators
                .iter()
                .map(|attribute| attribute.expression.as_str()),
        )
        .map_err(|reason| {
            DependencyResolverError::new(format!(
                "{}: module {:?}: {reason}",
                path.display(),
                symbol.qualified_name
            ))
        })?;
    }
    let mut directory = source_directory(file, module_directory)?;
    let mut qualified = String::new();
    for (index, segment) in owner.split("::").filter(|s| !s.is_empty()).enumerate() {
        qualified = crate::paths::qualify(&qualified, segment);
        directory = inline_directory(file, &qualified, segment, &directory, index == 0)?;
    }
    let directory = normalize(&directory);
    if include.delimiter == IncludeDelimiter::Quote {
        let base = if owner.is_empty() {
            path.parent().unwrap_or(Path::new("")).to_path_buf()
        } else {
            directory
        };
        Ok(vec![normalize(&base.join(&include.target))])
    } else {
        Ok(vec![
            directory.join(format!("{}.rs", include.target)),
            directory.join(&include.target).join("mod.rs"),
        ])
    }
}

fn inline_directory(
    file: &FileAnalysis,
    owner: &str,
    default: &str,
    base: &Path,
    first: bool,
) -> Result<PathBuf, DependencyResolverError> {
    let mut directories = BTreeSet::new();
    for symbol in file.facts.symbols.iter().filter(|symbol| {
        symbol.kind == SymbolKind::Module
            && symbol.body_span.is_some()
            && symbol.qualified_name == owner
    }) {
        let directory = crate::module_attributes::module_path(
            symbol
                .decorators
                .iter()
                .map(|attribute| attribute.expression.as_str()),
        )
        .map_err(|reason| {
            DependencyResolverError::new(format!(
                "{}: inline module {owner:?}: {reason}",
                file.path.display()
            ))
        })?;
        let directory = match directory {
            // First inline overrides replace a source file's implicit stem directory.
            Some(path) if first => file.path.parent().unwrap_or(Path::new("")).join(path),
            Some(path) => base.join(path),
            None => base.join(default),
        };
        directories.insert(normalize(&directory));
    }
    if directories.len() > 1 {
        return Err(DependencyResolverError::new(format!(
            "{}: inline module {owner:?} has conflicting search directories",
            file.path.display()
        )));
    }
    Ok(directories
        .into_iter()
        .next()
        .unwrap_or_else(|| normalize(&base.join(default))))
}
pub(crate) fn file_roots(catalog: &BTreeMap<String, LocalModule>, path: &Path) -> Vec<String> {
    let names = catalog
        .iter()
        .filter(|(_, m)| m.path == path)
        .map(|(n, _)| n.clone())
        .collect::<Vec<_>>();
    names
        .iter()
        .filter(|name| {
            !names
                .iter()
                .any(|other| *name != other && name.starts_with(&format!("{other}::")))
        })
        .cloned()
        .collect()
}

// An inner path attribute is discovered after the source has already been loaded.
// It establishes parent-directory ownership without selecting a different file.
fn source_directory(
    file: &FileAnalysis,
    default: &Path,
) -> Result<PathBuf, DependencyResolverError> {
    let path = crate::module_attributes::module_path(
        file.facts
            .file_attributes
            .iter()
            .map(|attribute| attribute.expression.as_str()),
    )
    .map_err(|reason| {
        DependencyResolverError::new(format!(
            "{}: file module attributes: {reason}",
            file.path.display()
        ))
    })?;
    Ok(if path.is_some() {
        file.path.parent().unwrap_or(Path::new("")).to_path_buf()
    } else {
        default.to_path_buf()
    })
}

#[cfg(test)]
mod hierarchy_tests {
    use super::*;
    #[test]
    fn rust_target_labels_preserve_filename_and_module_names() {
        assert_eq!(display_label("demo@test:tests/analyzer.rs"), "analyzer.rs");
        assert_eq!(display_label("demo@test:tests/analyzer.rs::tests"), "tests");
        assert_eq!(display_label("demo::output"), "output");
        assert_eq!(display_label("demo@bin"), "demo@bin");
        assert_eq!(display_label("alternate.rs"), "alternate.rs");
    }

    #[test]
    fn crate_roots_modules_and_target_labels_supply_parents() {
        for (name, expected) in [
            ("demo", vec!["demo"]),
            ("demo::output", vec!["demo"]),
            ("demo@test:tests/output.rs", vec!["demo"]),
            ("demo::a::b", vec!["demo", "a"]),
        ] {
            assert_eq!(
                local_module(name, Path::new("src/lib.rs")).parent_hierarchy,
                Some(expected.into_iter().map(str::to_owned).collect())
            );
        }
    }
}
