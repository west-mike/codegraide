//! Cargo metadata is read as data, never executed. Both disk and Git use this resolver.
use crate::cargo::{Package, packages};
use crate::modules::{
    ModuleCatalog, build_module_catalog, enclosing_module, file_roots, module_directory,
    module_paths,
};
use crate::paths::expand_path;
use codegraide_core::{
    DependencyResolutionContextCoverage, DependencyResolutionOutcome, DependencyResolver,
    DependencyResolverDescriptor, DependencyResolverError, DependencyTarget, DependencyUnitKind,
    FileAnalysis, LanguageId, LocalModule, ModuleId, ProjectDependencyResolution,
    ProjectNamespaceBinding, RepositoryAnalysis, ResolvedProjectDependencies, SymbolKind,
    UnresolvedDependencyReason, git_snapshot,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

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
        id: "rust-module-resolver".into(), language: LanguageId::new("rust"), version: "0.23.0".into(), definition_version: "rust-module-resolution-v23".into(), local_unit_kind: DependencyUnitKind::Module, hierarchy_behavior: "qualified-module-segments".into(),
        resolution_capabilities: vec!["cargo-targets".into(), "written-modules".into(), "nested-use-trees".into(), "path-dependencies".into(), "committed-manifests".into()],
        limitations: vec!["Graph edges cover written module declarations and imports, not all qualified code references. Declaration containment, imports and reexports are retained as source evidence; cycles are not package or runtime cycles. Cargo features, cfg, build scripts, generated modules, registry source, macro expansion and glob exports are not evaluated. Shared target modules can have multiple identities.".into()],
    } }
    }
}
impl DependencyResolver for RustDependencyResolver {
    fn display_label(&self, name: &str) -> String {
        crate::modules::display_label(name)
    }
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

fn resolve(
    analysis: &RepositoryAnalysis,
    manifests: &BTreeMap<PathBuf, String>,
) -> Result<ResolvedProjectDependencies, DependencyResolverError> {
    let file_map = files(analysis)
        .map(|f| (f.path.clone(), f))
        .collect::<BTreeMap<_, _>>();
    let paths = file_map.keys().cloned().collect::<BTreeSet<_>>();
    let packages = packages(manifests, &paths)?;
    let ModuleCatalog {
        modules: catalog,
        module_directories,
        diagnostics: module_diagnostics,
    } = build_module_catalog(&file_map, &paths, module_roots(&packages, &paths))?;
    let mut diagnostics = vec!["Rust graph includes written cfg alternatives; no Cargo build, feature evaluation, macro expansion or type checking was run".into()];
    diagnostics.extend(
        packages
            .iter()
            .flat_map(|package| package.target_diagnostics.iter().cloned()),
    );
    diagnostics.extend(module_diagnostics);
    let mut resolutions = vec![];
    for file in file_map.values() {
        let roots = file_roots(&catalog, &file.path);
        for reference in &file.facts.dependencies {
            for root in &roots {
                let owner = enclosing_module(file, reference.enclosing_symbol());
                let context = crate::paths::qualify(root, &owner);
                let source_module = catalog
                    .get(&context)
                    .or_else(|| catalog.get(root))
                    .unwrap()
                    .id
                    .clone();
                let mut targets = BTreeSet::new();
                let requested;
                let mut manifest_conditional = false;
                let mut manifest_missing = false;
                if let Some(include) = reference.as_include() {
                    requested = include.target.clone();
                    let module_name = file
                        .facts
                        .symbols
                        .iter()
                        .find(|symbol| symbol.span == include.span)
                        .map(|symbol| symbol.name.as_str())
                        .unwrap_or(&include.target);
                    let expected = crate::paths::qualify(&context, module_name);
                    for candidate in module_paths(
                        file,
                        &owner,
                        include,
                        module_directories
                            .get(root)
                            .unwrap_or(&module_directory(&file.path)),
                    )? {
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
                    let (expanded_paths, conditional) = package
                        .and_then(|package| package.import_paths(&requested, &context))
                        .unwrap_or_else(|| (vec![expand_path(&requested, &context)], false));
                    manifest_conditional = conditional;
                    manifest_missing = expanded_paths.is_empty();
                    for expanded in expanded_paths {
                        if matches!(expanded.split("::").next(), Some("std" | "core" | "alloc")) {
                            targets.insert(DependencyTarget::StandardLibrary(ModuleId::new(
                                LanguageId::new("rust"),
                                &expanded,
                            )));
                        } else if let Some(module) =
                            known_import_module(&catalog, &file_map, &expanded).or_else(|| {
                                known_import_module(
                                    &catalog,
                                    &file_map,
                                    &crate::paths::qualify(&context, &expanded),
                                )
                                .filter(|m| m.id.qualified_name() != context)
                            })
                        {
                            targets.insert(DependencyTarget::LocalModule(module.clone()));
                        }
                    }
                } else {
                    continue;
                }
                let conditional = manifest_conditional
                    || reference.as_import().is_some_and(|r| r.context.conditional)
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
                            if manifest_missing {
                                UnresolvedDependencyReason::MissingPackageContext
                            } else {
                                UnresolvedDependencyReason::ModuleNotFound
                            },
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
    let namespace_bindings = namespace_bindings(&catalog, &packages);
    Ok(ResolvedProjectDependencies {
        namespace_bindings,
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
fn known_import_module<'a>(
    catalog: &'a BTreeMap<String, LocalModule>,
    files: &BTreeMap<std::path::PathBuf, &codegraide_core::FileAnalysis>,
    path: &str,
) -> Option<&'a LocalModule> {
    if path.starts_with("unlinked@") {
        return None;
    }
    if let Some(module) = catalog.get(path) {
        return Some(module);
    }
    let (owner, name) = path.rsplit_once("::")?;
    let module = catalog.get(owner)?;
    let file = files.get(&module.path)?;
    let root = file_roots(catalog, &module.path)
        .into_iter()
        .filter(|root| owner == root || owner.starts_with(&format!("{root}::")))
        .max_by_key(String::len)?;
    let relative_owner = owner.strip_prefix(&root)?.trim_start_matches("::");
    let relative_name = crate::paths::qualify(relative_owner, name);
    file.facts
        .symbols
        .iter()
        .any(|symbol| symbol.kind != SymbolKind::Module && symbol.qualified_name == relative_name)
        .then_some(module)
}

fn namespace_bindings(
    catalog: &BTreeMap<String, LocalModule>,
    packages: &[Package],
) -> Vec<ProjectNamespaceBinding> {
    let mut bindings = Vec::new();
    for module in catalog.values() {
        let root = module
            .id
            .qualified_name()
            .split("::")
            .next()
            .unwrap_or_default();
        let Some(package) = packages
            .iter()
            .find(|package| package.targets.iter().any(|(name, _)| name == root))
        else {
            continue;
        };
        for name in package.namespace_names(root) {
            let (paths, conditional) = package.import_paths(&name, root).unwrap_or_default();
            let targets = paths
                .iter()
                .filter_map(|path| catalog.get(path))
                .cloned()
                .map(DependencyTarget::LocalModule)
                .collect::<Vec<_>>();
            let outcome = if conditional {
                DependencyResolutionOutcome::ContextDependent {
                    requested: name.clone(),
                    candidates: targets,
                    unresolved_reasons: vec![UnresolvedDependencyReason::BuildContextUnavailable],
                }
            } else {
                match targets.as_slice() {
                    [target] => DependencyResolutionOutcome::Exact(target.clone()),
                    [] => DependencyResolutionOutcome::unresolved(
                        &name,
                        UnresolvedDependencyReason::MissingPackageContext,
                    ),
                    _ => DependencyResolutionOutcome::ambiguous(&name, targets),
                }
            };
            bindings.push(ProjectNamespaceBinding {
                source_module: module.id.clone(),
                name,
                outcome,
            });
        }
    }
    bindings
}

fn module_roots(packages: &[Package], paths: &BTreeSet<PathBuf>) -> Vec<(String, PathBuf)> {
    let mut queue = Vec::new();
    for p in packages {
        for (name, path) in &p.targets {
            queue.push((name.clone(), path.clone()));
        }
    }
    if queue.is_empty() && packages.is_empty() {
        for path in paths {
            if matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("lib.rs" | "main.rs")
            ) {
                queue.push((format!("crate@{}", path.display()), path.clone()));
            }
        }
    }
    queue
}
