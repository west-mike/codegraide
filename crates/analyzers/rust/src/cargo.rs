//! Interpret Cargo manifests as data, independently of module and call lookup.
use crate::paths::normalize;
use codegraide_core::DependencyResolverError;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Package {
    pub directory: PathBuf,
    package_name: String,
    pub targets: Vec<(String, PathBuf)>,
    pub target_diagnostics: Vec<String>,
    modern_edition: bool,
    dependencies: BTreeMap<String, Vec<DependencyBinding>>,
}

struct DependencyBinding {
    target: Option<PathBuf>,
    package_name: String,
    library: Option<String>,
    kind: DependencyKind,
    conditional: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum DependencyKind {
    Normal,
    Development,
    Build,
}

impl Package {
    pub fn namespace_names(&self, context: &str) -> Vec<String> {
        if !self.modern_edition {
            return vec![];
        }
        let mut names = self.dependencies.keys().cloned().collect::<Vec<_>>();
        if !context.ends_with("@build") {
            if let Some((name, _)) = self.targets.iter().find(|(name, _)| !name.contains('@')) {
                if name != context {
                    names.push(name.clone());
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }

    /// None means no manifest binding; Some(empty) deliberately blocks unrelated lookup.
    pub fn import_paths(&self, requested: &str, context: &str) -> Option<(Vec<String>, bool)> {
        let path = requested.trim_start_matches("::");
        let (head, tail) = path.split_once("::").unwrap_or((path, ""));
        if matches!(head, "self" | "super" | "crate") {
            return None;
        }
        let Some(bindings) = self.dependencies.get(head) else {
            let root = context.split("::").next().unwrap_or(context);
            return (!root.ends_with("@build"))
                .then(|| {
                    self.targets
                        .iter()
                        .find(|(name, _)| name == head && !name.contains('@'))
                })
                .flatten()
                .map(|(name, _)| (vec![crate::paths::qualify(name, tail)], false));
        };
        let root = context.split("::").next().unwrap_or(context);
        let build = root.ends_with("@build");
        let development = ["@test:", "@bench:", "@example:"]
            .iter()
            .any(|kind| root.contains(kind));
        let mut paths = BTreeSet::new();
        let mut conditional = false;
        for binding in bindings {
            if (binding.kind == DependencyKind::Build) != build {
                continue;
            }
            conditional |= binding.conditional
                || (binding.kind == DependencyKind::Development && !development);
            if let Some(library) = &binding.library {
                paths.insert(crate::paths::qualify(library, tail));
            }
        }
        Some((paths.into_iter().collect(), conditional))
    }
}

pub(crate) fn packages(
    manifests: &BTreeMap<PathBuf, String>,
    paths: &BTreeSet<PathBuf>,
) -> Result<Vec<Package>, DependencyResolverError> {
    let values = manifests
        .iter()
        .map(|(path, source)| {
            toml::from_str::<toml::Value>(source)
                .map(|value| (path.clone(), value))
                .map_err(|error| {
                    DependencyResolverError::new(format!("invalid {}: {error}", path.display()))
                })
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let mut packages = Vec::new();
    for (path, value) in &values {
        let Some(name) = value
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
        else {
            continue;
        };
        let mut package = Package {
            package_name: name.to_owned(),
            directory: path.parent().unwrap_or(Path::new("")).to_path_buf(),
            modern_edition: modern_edition(value, path.parent().unwrap_or(Path::new("")), &values),
            ..Default::default()
        };
        let discovered = crate::cargo_targets::collect(
            value,
            &package.directory,
            &package.package_name,
            package.modern_edition,
            paths,
        );
        package.targets = discovered.targets;
        package.target_diagnostics = discovered
            .issues
            .into_iter()
            .map(|issue| target_diagnostic(path, issue))
            .collect();
        collect_dependencies(&mut package, value, false, &values);
        if let Some(targets) = value.get("target").and_then(toml::Value::as_table) {
            for target in targets.values() {
                collect_dependencies(&mut package, target, true, &values);
            }
        }
        packages.push(package);
    }
    let libraries = packages
        .iter()
        .filter_map(|package| {
            package
                .targets
                .iter()
                .find(|(name, _)| !name.contains('@'))
                .map(|(name, _)| {
                    (
                        package.directory.clone(),
                        (package.package_name.clone(), name.clone()),
                    )
                })
        })
        .collect::<BTreeMap<_, _>>();
    for package in &mut packages {
        for binding in package.dependencies.values_mut().flatten() {
            binding.library = binding
                .target
                .as_ref()
                .and_then(|path| libraries.get(path))
                .filter(|(name, _)| name == &binding.package_name)
                .map(|(_, library)| library.clone());
        }
    }
    Ok(packages)
}

fn target_diagnostic(manifest: &Path, issue: crate::cargo_targets::TargetIssue) -> String {
    let detail = match issue {
        crate::cargo_targets::TargetIssue::DuplicateExplicitName { category, name } => format!(
            "explicit {category} target {name:?} is declared more than once; give each [[{category}]] declaration a unique name. No root was registered for this target"
        ),
        crate::cargo_targets::TargetIssue::AutomaticConflict { category, name } => format!(
            "automatic {category} target {name:?} has multiple source files; define an explicit path to select one. No root was registered for this target"
        ),
        crate::cargo_targets::TargetIssue::MissingName { category } => format!(
            "explicit {category} target requires a nonempty string name; set name in [[{category}]]. No root was registered for this target"
        ),
    };
    format!("{}: {detail}", manifest.display())
}

fn workspace_spec<'a>(
    values: &'a BTreeMap<PathBuf, toml::Value>,
    directory: &Path,
    alias: &str,
) -> Option<(&'a Path, &'a toml::Value)> {
    values
        .iter()
        .filter_map(|(path, value)| {
            let root = path.parent()?;
            if !directory.starts_with(root) {
                return None;
            }
            Some((
                root,
                value.get("workspace")?.get("dependencies")?.get(alias)?,
            ))
        })
        .max_by_key(|(root, _)| root.components().count())
}

fn collect_dependencies(
    package: &mut Package,
    table: &toml::Value,
    platform: bool,
    values: &BTreeMap<PathBuf, toml::Value>,
) {
    for (section, kind) in [
        ("dependencies", DependencyKind::Normal),
        ("dev-dependencies", DependencyKind::Development),
        ("build-dependencies", DependencyKind::Build),
    ] {
        let Some(dependencies) = table.get(section).and_then(toml::Value::as_table) else {
            continue;
        };
        for (alias, declared) in dependencies {
            let inherited = declared.get("workspace").and_then(toml::Value::as_bool) == Some(true);
            let resolved = if inherited {
                workspace_spec(values, &package.directory, alias)
            } else {
                Some((package.directory.as_path(), declared))
            };
            let target = resolved.and_then(|(directory, spec)| {
                spec.get("path")
                    .and_then(toml::Value::as_str)
                    .map(|path| normalize(&directory.join(path)))
            });
            let optional = declared.get("optional").and_then(toml::Value::as_bool) == Some(true);
            package
                .dependencies
                .entry(alias.replace('-', "_"))
                .or_default()
                .push(DependencyBinding {
                    package_name: resolved
                        .and_then(|(_, spec)| spec.get("package"))
                        .and_then(toml::Value::as_str)
                        .unwrap_or(alias)
                        .to_owned(),
                    target,
                    library: None,
                    kind,
                    conditional: platform || optional || resolved.is_none(),
                });
        }
    }
}

fn modern_edition(
    package: &toml::Value,
    directory: &Path,
    values: &BTreeMap<PathBuf, toml::Value>,
) -> bool {
    let declared = package.get("package").and_then(|p| p.get("edition"));
    let edition = if declared
        .and_then(|v| v.get("workspace"))
        .and_then(toml::Value::as_bool)
        == Some(true)
    {
        values
            .iter()
            .filter_map(|(path, value)| {
                let root = path.parent()?;
                directory.starts_with(root).then_some((
                    root,
                    value.get("workspace")?.get("package")?.get("edition")?,
                ))
            })
            .max_by_key(|(root, _)| root.components().count())
            .map(|(_, value)| value)
    } else {
        declared
    };
    edition
        .and_then(toml::Value::as_str)
        .is_some_and(|edition| matches!(edition, "2018" | "2021" | "2024"))
}
