//! Cargo metadata is read as data, never executed. Both disk and Git use this resolver.
use codegraide_core::{
    DependencyResolutionContextCoverage, DependencyResolutionOutcome, DependencyResolver,
    DependencyResolverDescriptor, DependencyResolverError, DependencyTarget, DependencyUnitKind,
    FileAnalysis, IncludeDelimiter, IncludeReference, LanguageId, LocalModule, ModuleId,
    ProjectDependencyResolution, RepositoryAnalysis, ResolvedProjectDependencies, SymbolId,
    SymbolKind, UnresolvedDependencyReason, git_snapshot,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct RustDependencyResolver {
    descriptor: DependencyResolverDescriptor,
}
impl Default for RustDependencyResolver {
    fn default() -> Self {
        Self::new()
    }
}
impl RustDependencyResolver {
    pub fn new() -> Self {
        Self { descriptor: DependencyResolverDescriptor {
        id: "rust-module-resolver".into(), language: LanguageId::new("rust"), version: "0.1.0".into(), definition_version: "rust-module-resolution-v1".into(), local_unit_kind: DependencyUnitKind::Module, hierarchy_behavior: "qualified-module-segments".into(),
        resolution_capabilities: vec!["cargo-targets".into(), "written-modules".into(), "nested-use-trees".into(), "path-dependencies".into(), "committed-manifests".into()],
        limitations: vec!["Cargo features, cfg, build scripts, generated modules, registry source, macro expansion and glob exports are not evaluated. Shared target modules can have multiple identities.".into()],
    } }
    }
}
impl DependencyResolver for RustDependencyResolver {
    fn descriptor(&self) -> &DependencyResolverDescriptor {
        &self.descriptor
    }
    fn resolve(
        &self,
        analysis: &RepositoryAnalysis,
    ) -> Result<ResolvedProjectDependencies, DependencyResolverError> {
        resolve_rust_dependencies(analysis)
    }
}
pub fn resolve_rust_dependencies(
    analysis: &RepositoryAnalysis,
) -> Result<ResolvedProjectDependencies, DependencyResolverError> {
    let mut manifests = BTreeMap::new();
    for path in manifest_paths(analysis) {
        match std::fs::read_to_string(analysis.selection.root.join(&path)) {
            Ok(source) => {
                manifests.insert(path, source);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(DependencyResolverError::new(format!(
                    "could not read {}: {e}",
                    path.display()
                )));
            }
        }
    }
    resolve(analysis, &manifests)
}
pub fn resolve_rust_snapshot_dependencies(
    analysis: &RepositoryAnalysis,
    git: &git_snapshot::GitSnapshot,
) -> Result<ResolvedProjectDependencies, DependencyResolverError> {
    let manifests = git
        .files
        .iter()
        .filter(|(p, _)| p.file_name().is_some_and(|n| n == "Cargo.toml"))
        .map(|(p, f)| (p.clone(), f.source.to_string()))
        .collect();
    resolve(analysis, &manifests)
}
fn manifest_paths(analysis: &RepositoryAnalysis) -> BTreeSet<PathBuf> {
    files(analysis)
        .flat_map(|f| f.path.ancestors().skip(1).map(|p| p.join("Cargo.toml")))
        .collect()
}
pub(crate) fn files(analysis: &RepositoryAnalysis) -> impl Iterator<Item = &FileAnalysis> {
    analysis
        .analyzers
        .iter()
        .filter(|r| r.descriptor.language.as_str() == "rust")
        .flat_map(|r| &r.files)
}
#[derive(Default)]
struct Package {
    name: String,
    directory: PathBuf,
    targets: Vec<(String, PathBuf)>,
    aliases: BTreeMap<String, String>,
}
fn packages(
    manifests: &BTreeMap<PathBuf, String>,
    paths: &BTreeSet<PathBuf>,
) -> Result<Vec<Package>, DependencyResolverError> {
    let mut result = vec![];
    for (path, source) in manifests {
        let value: toml::Value = toml::from_str(source).map_err(|e| {
            DependencyResolverError::new(format!("invalid {}: {e}", path.display()))
        })?;
        let Some(name) = value
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
        else {
            continue;
        };
        let directory = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let name = name.replace('-', "_");
        let mut package = Package {
            name: name.clone(),
            directory: directory.clone(),
            ..Default::default()
        };
        let lib_name = value
            .get("lib")
            .and_then(|v| v.get("name"))
            .and_then(toml::Value::as_str)
            .unwrap_or(&name)
            .replace('-', "_");
        let lib = directory.join(
            value
                .get("lib")
                .and_then(|v| v.get("path"))
                .and_then(toml::Value::as_str)
                .unwrap_or("src/lib.rs"),
        );
        if paths.contains(&lib) {
            package.targets.push((lib_name, lib));
        }
        let main = directory.join("src/main.rs");
        if paths.contains(&main) {
            package.targets.push((format!("{name}@bin"), main));
        }
        for category in ["bin", "test", "bench", "example"] {
            if let Some(targets) = value.get(category).and_then(toml::Value::as_array) {
                for target in targets {
                    if let Some(path) = target.get("path").and_then(toml::Value::as_str) {
                        let path = normalize(&directory.join(path));
                        let target_name = target
                            .get("name")
                            .and_then(toml::Value::as_str)
                            .unwrap_or(category);
                        package.targets.retain(|(_, p)| p != &path);
                        if paths.contains(&path) {
                            package
                                .targets
                                .push((format!("{name}@{category}:{target_name}"), path));
                        }
                    }
                }
            }
        }
        for path in paths {
            if let Ok(relative) = path.strip_prefix(&directory) {
                let components = relative
                    .iter()
                    .filter_map(|s| s.to_str())
                    .collect::<Vec<_>>();
                let category = match components.as_slice() {
                    ["tests", _] => Some("test"),
                    ["examples", _] => Some("example"),
                    ["benches", _] => Some("bench"),
                    ["src", "bin", _] => Some("bin"),
                    ["src", "bin", _, "main.rs"] => Some("bin"),
                    _ => None,
                };
                if let Some(category) = category {
                    if !package.targets.iter().any(|(_, p)| p == path) {
                        package.targets.push((
                            format!("{name}@{category}:{}", relative.to_string_lossy()),
                            path.clone(),
                        ));
                    }
                }
            }
        }
        for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
            if let Some(dependencies) = value.get(section).and_then(toml::Value::as_table) {
                for (alias, declared_spec) in dependencies {
                    let inherited = declared_spec
                        .get("workspace")
                        .and_then(toml::Value::as_bool)
                        == Some(true);
                    let workspace = manifests
                        .iter()
                        .filter(|(p, _)| directory.starts_with(p.parent().unwrap_or(Path::new(""))))
                        .filter_map(|(p, s)| {
                            let value = toml::from_str::<toml::Value>(s).ok()?;
                            let dependency = value
                                .get("workspace")?
                                .get("dependencies")?
                                .get(alias)?
                                .clone();
                            Some((
                                p.parent().unwrap_or(Path::new("")).to_path_buf(),
                                dependency,
                            ))
                        })
                        .max_by_key(|(p, _)| p.components().count());
                    let (dependency_directory, spec) = if inherited {
                        workspace
                            .as_ref()
                            .map(|(p, v)| (p.as_path(), v))
                            .unwrap_or((directory.as_path(), declared_spec))
                    } else {
                        (directory.as_path(), declared_spec)
                    };
                    // A path dependency is linked only to an actual package manifest below.
                    if let Some(path) = spec.get("path").and_then(toml::Value::as_str) {
                        package.aliases.insert(
                            alias.replace('-', "_"),
                            normalize(&dependency_directory.join(path))
                                .to_string_lossy()
                                .into(),
                        );
                    }
                }
            }
        }
        result.push(package);
    }
    let libraries = result
        .iter()
        .map(|p| {
            (
                p.directory.to_string_lossy().into_owned(),
                p.targets
                    .iter()
                    .find(|(n, _)| !n.contains('@'))
                    .map(|(n, _)| n.clone())
                    .unwrap_or_else(|| p.name.clone()),
            )
        })
        .collect::<BTreeMap<_, _>>();
    for package in &mut result {
        for target in package.aliases.values_mut() {
            *target = libraries.get(target).cloned().unwrap_or_default();
        }
    }
    Ok(result)
}
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                result.pop();
            }
            std::path::Component::CurDir => {}
            _ => result.push(component),
        }
    }
    result
}
pub(crate) fn module_directory(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or(Path::new(""));
    if matches!(
        path.file_name().and_then(|s| s.to_str()),
        Some("lib.rs" | "main.rs" | "mod.rs")
    ) {
        parent.into()
    } else {
        parent.join(path.file_stem().unwrap_or_default())
    }
}
fn resolve(
    analysis: &RepositoryAnalysis,
    manifests: &BTreeMap<PathBuf, String>,
) -> Result<ResolvedProjectDependencies, DependencyResolverError> {
    let file_map = files(analysis)
        .map(|f| (f.path.clone(), f))
        .collect::<BTreeMap<_, _>>();
    let paths = file_map.keys().cloned().collect::<BTreeSet<_>>();
    let packages = packages(manifests, &paths)?;
    let mut catalog = BTreeMap::<String, LocalModule>::new();
    let mut queue = std::collections::VecDeque::new();
    for p in &packages {
        for (name, path) in &p.targets {
            queue.push_back((name.clone(), path.clone()));
        }
    }
    if queue.is_empty() {
        for path in &paths {
            if matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("lib.rs" | "main.rs")
            ) {
                queue.push_back((format!("crate@{}", path.display()), path.clone()));
            }
        }
    }
    let mut visited = BTreeSet::new();
    while let Some((name, path)) = queue.pop_front() {
        if !visited.insert((name.clone(), path.clone())) {
            continue;
        }
        let Some(file) = file_map.get(&path) else {
            continue;
        };
        if catalog
            .get(&name)
            .is_some_and(|existing| existing.path != path)
        {
            return Err(DependencyResolverError::new(format!(
                "Rust module identity {name:?} has multiple source files; narrow the selected Cargo targets"
            )));
        }
        catalog.insert(
            name.clone(),
            LocalModule::new(ModuleId::new(LanguageId::new("rust"), &name), &path),
        );
        for symbol in &file.facts.symbols {
            if symbol.kind == SymbolKind::Module && symbol.body_span.is_some() {
                let id = crate::syntax::qualify(&name, &symbol.qualified_name);
                catalog.insert(
                    id.clone(),
                    LocalModule::new(ModuleId::new(LanguageId::new("rust"), id), &path),
                );
            }
        }
        for reference in &file.facts.dependencies {
            if let Some(include) = reference.as_include() {
                let owner = enclosing_module(file, include.enclosing_symbol.as_ref());
                let candidates = module_paths(&path, &owner, include);
                if candidates.iter().filter(|p| paths.contains(*p)).count() == 1 {
                    let target = candidates.into_iter().find(|p| paths.contains(p)).unwrap();
                    // A path module may point at an ancestor: keep traversal finite.
                    if path == target
                        || name.split("::").count() > 64
                        || visited.iter().any(|(ancestor, ancestor_path)| {
                            ancestor_path == &target && name.starts_with(&format!("{ancestor}::"))
                        })
                    {
                        continue;
                    }
                    let symbol = file.facts.symbols.iter().find(|s| s.span == include.span);
                    let module_name = symbol.map(|s| s.name.as_str()).unwrap_or(&include.target);
                    queue.push_back((
                        crate::syntax::qualify(&crate::syntax::qualify(&name, &owner), module_name),
                        target,
                    ));
                }
            }
        }
    }
    let mut diagnostics = vec!["Rust graph includes written cfg alternatives; no Cargo build, feature evaluation, macro expansion or type checking was run".into()];
    for path in &paths {
        if !catalog.values().any(|m| &m.path == path) {
            let name = format!("unlinked@{}", path.display());
            catalog.insert(
                name.clone(),
                LocalModule::new(ModuleId::new(LanguageId::new("rust"), name), path),
            );
            diagnostics.push(format!(
                "{}: no unique written Cargo/module context; retained as an unlinked file",
                path.display()
            ));
        }
    }
    let mut resolutions = vec![];
    for file in file_map.values() {
        let roots = file_roots(&catalog, &file.path);
        for reference in &file.facts.dependencies {
            for root in &roots {
                let owner = enclosing_module(file, reference.enclosing_symbol());
                let context = crate::syntax::qualify(root, &owner);
                let source_module = catalog
                    .get(&context)
                    .or_else(|| catalog.get(root))
                    .unwrap()
                    .id
                    .clone();
                let mut targets = BTreeSet::new();
                let requested;
                if let Some(include) = reference.as_include() {
                    requested = include.target.clone();
                    let module_name = file
                        .facts
                        .symbols
                        .iter()
                        .find(|symbol| symbol.span == include.span)
                        .map(|symbol| symbol.name.as_str())
                        .unwrap_or(&include.target);
                    let expected = crate::syntax::qualify(&context, module_name);
                    for candidate in module_paths(&file.path, &owner, include) {
                        for local in catalog.values().filter(|m| {
                            m.path == candidate
                                && (m.id.qualified_name() == expected
                                    || m.id.qualified_name().starts_with("unlinked@"))
                        }) {
                            targets.insert(DependencyTarget::LocalModule(local.clone()));
                        }
                    }
                } else if let Some(import) = reference.as_import() {
                    requested = import.module.clone().unwrap_or_default();
                    let package = packages
                        .iter()
                        .filter(|p| file.path.starts_with(&p.directory))
                        .max_by_key(|p| p.directory.components().count());
                    let expanded = expand_path(&requested, &context, package.map(|p| &p.aliases));
                    if matches!(expanded.split("::").next(), Some("std" | "core" | "alloc")) {
                        targets.insert(DependencyTarget::StandardLibrary(ModuleId::new(
                            LanguageId::new("rust"),
                            &expanded,
                        )));
                    } else if let Some(module) = longest_module(&catalog, &expanded).or_else(|| {
                        longest_module(&catalog, &crate::syntax::qualify(&context, &expanded))
                            .filter(|m| m.id.qualified_name() != context)
                    }) {
                        targets.insert(DependencyTarget::LocalModule(module.clone()));
                    }
                } else {
                    continue;
                }
                let conditional = reference.as_import().is_some_and(|r| r.context.conditional)
                    || reference.as_include().is_some_and(|r| r.conditional);
                let targets = targets.into_iter().collect::<Vec<_>>();
                let outcome = if conditional {
                    DependencyResolutionOutcome::ContextDependent {
                        requested,
                        candidates: targets,
                        unresolved_reasons: vec![
                            UnresolvedDependencyReason::BuildContextUnavailable,
                        ],
                    }
                } else {
                    match targets.as_slice() {
                        [target] => DependencyResolutionOutcome::Exact(target.clone()),
                        [] => DependencyResolutionOutcome::unresolved(
                            requested,
                            UnresolvedDependencyReason::ModuleNotFound,
                        ),
                        _ => DependencyResolutionOutcome::ambiguous(requested, targets),
                    }
                };
                resolutions.push(ProjectDependencyResolution {
                    source_module,
                    source_path: file.path.clone(),
                    reference: reference.clone(),
                    outcome,
                });
            }
        }
    }
    Ok(ResolvedProjectDependencies {
        local_units: catalog.into_values().collect(),
        resolutions,
        context_coverage: vec![DependencyResolutionContextCoverage {
            kind: "cargo-manifests".into(),
            selected: !manifests.is_empty(),
            total: manifests.len(),
            supported: manifests.len(),
            unsupported: 0,
        }],
        summary_lines: vec![format!(
            "Rust: {} Cargo packages; written module graph",
            packages.len()
        )],
        metadata: BTreeMap::new(),
        diagnostics,
    })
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
fn module_paths(path: &Path, owner: &str, include: &IncludeReference) -> Vec<PathBuf> {
    let mut directory = module_directory(path);
    for segment in owner.split("::").filter(|s| !s.is_empty()) {
        directory.push(segment);
    }
    if include.delimiter == IncludeDelimiter::Quote {
        let base = if owner.is_empty() {
            path.parent().unwrap_or(Path::new("")).to_path_buf()
        } else {
            directory
        };
        vec![normalize(&base.join(&include.target))]
    } else {
        vec![
            directory.join(format!("{}.rs", include.target)),
            directory.join(&include.target).join("mod.rs"),
        ]
    }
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
pub(crate) fn expand_path(
    path: &str,
    context: &str,
    aliases: Option<&BTreeMap<String, String>>,
) -> String {
    let path = path.trim_start_matches("::");
    let mut parts = path.split("::");
    let first = parts.next().unwrap_or_default();
    let tail = parts.collect::<Vec<_>>().join("::");
    match first {
        "crate" => crate::syntax::qualify(context.split("::").next().unwrap_or(context), &tail),
        "self" => crate::syntax::qualify(context, &tail),
        "super" => expand_path(
            &if tail.starts_with("super::") {
                tail.clone()
            } else {
                format!("self::{tail}")
            },
            context.rsplit_once("::").map_or(context, |(p, _)| p),
            aliases,
        ),
        _ if aliases.is_some_and(|a| a.contains_key(first)) => {
            crate::syntax::qualify(&aliases.unwrap()[first], &tail)
        }
        "std" | "core" | "alloc" => path.into(),
        _ => path.into(),
    }
}
fn longest_module<'a>(
    catalog: &'a BTreeMap<String, LocalModule>,
    path: &str,
) -> Option<&'a LocalModule> {
    let mut candidate = path;
    loop {
        if let Some(m) = catalog.get(candidate) {
            return Some(m);
        }
        candidate = candidate.rsplit_once("::")?.0;
    }
}
