//! Static Cargo target discovery, independent of dependency binding and module lookup.
use crate::paths::normalize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct DiscoveredTargets {
    pub targets: Vec<(String, PathBuf)>,
    pub issues: Vec<TargetIssue>,
}

pub(crate) enum TargetIssue {
    DuplicateExplicitName {
        category: &'static str,
        name: String,
    },
    AutomaticConflict {
        category: &'static str,
        name: String,
    },
    MissingName {
        category: &'static str,
    },
}

struct Discovery<'a> {
    directory: &'a Path,
    package_name: &'a str,
    modern_edition: bool,
    result: DiscoveredTargets,
}

pub(crate) fn collect(
    value: &toml::Value,
    directory: &Path,
    package_name: &str,
    modern_edition: bool,
    paths: &BTreeSet<PathBuf>,
) -> DiscoveredTargets {
    let mut discovery = Discovery {
        directory,
        package_name,
        modern_edition,
        result: DiscoveredTargets::default(),
    };
    collect_targets(
        &mut discovery,
        value,
        &package_name.replace('-', "_"),
        paths,
    );
    discovery.result
}

fn collect_targets(
    discovery: &mut Discovery<'_>,
    value: &toml::Value,
    name: &str,
    paths: &BTreeSet<PathBuf>,
) {
    let directory = discovery.directory;
    let lib_name = value
        .get("lib")
        .and_then(|v| v.get("name"))
        .and_then(toml::Value::as_str)
        .unwrap_or(name)
        .replace('-', "_");
    let lib = directory.join(
        value
            .get("lib")
            .and_then(|v| v.get("path"))
            .and_then(toml::Value::as_str)
            .unwrap_or("src/lib.rs"),
    );
    if paths.contains(&lib)
        && (value.get("lib").is_some() || automatic_target(value, "lib", discovery.modern_edition))
    {
        discovery.result.targets.push((lib_name, lib));
    }
    collect_explicit_targets(discovery, value, name, paths);
    collect_automatic_targets(discovery, value, name, paths);

    let build = value.get("package").and_then(|p| p.get("build"));
    if build.and_then(toml::Value::as_bool) != Some(false) {
        let path =
            normalize(&directory.join(build.and_then(toml::Value::as_str).unwrap_or("build.rs")));
        if paths.contains(&path) {
            discovery
                .result
                .targets
                .push((format!("{name}@build"), path));
        }
    }
}

fn collect_explicit_targets(
    discovery: &mut Discovery<'_>,
    value: &toml::Value,
    name: &str,
    paths: &BTreeSet<PathBuf>,
) {
    for category in ["bin", "test", "bench", "example"] {
        if let Some(targets) = value.get(category).and_then(toml::Value::as_array) {
            let mut declarations = BTreeMap::new();
            for target in targets {
                let Some(target_name) = target
                    .get("name")
                    .and_then(toml::Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                else {
                    discovery
                        .result
                        .issues
                        .push(TargetIssue::MissingName { category });
                    continue;
                };
                declarations
                    .entry(target_name)
                    .and_modify(|declaration| *declaration = None)
                    .or_insert(Some(target));
            }
            for (target_name, declaration) in declarations {
                let Some(target) = declaration else {
                    discovery
                        .result
                        .issues
                        .push(TargetIssue::DuplicateExplicitName {
                            category,
                            name: target_name.to_owned(),
                        });
                    continue;
                };
                if let Some(path) = explicit_target_path(discovery, category, target, paths) {
                    if paths.contains(&path) {
                        discovery
                            .result
                            .targets
                            .push((format!("{name}@{category}:{target_name}"), path));
                    }
                }
            }
        }
    }
}

/// A name is sufficient only when its conventional source is unique.
fn explicit_target_path(
    discovery: &Discovery<'_>,
    category: &str,
    target: &toml::Value,
    paths: &BTreeSet<PathBuf>,
) -> Option<PathBuf> {
    if let Some(path) = target.get("path").and_then(toml::Value::as_str) {
        return Some(normalize(&discovery.directory.join(path)));
    }
    let name = target.get("name")?.as_str()?;
    let directory = match category {
        "bin" => "src/bin",
        "test" => "tests",
        "bench" => "benches",
        "example" => "examples",
        _ => return None,
    };
    let mut candidates = vec![
        discovery
            .directory
            .join(directory)
            .join(format!("{name}.rs")),
        discovery
            .directory
            .join(directory)
            .join(name)
            .join("main.rs"),
    ];
    if category == "bin" && name == discovery.package_name {
        candidates.push(discovery.directory.join("src/main.rs"));
    }
    let mut candidates = candidates.into_iter().filter(|path| paths.contains(path));
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}

/// Explicit target tables remain effective even when automatic discovery is off.
fn automatic_target(value: &toml::Value, category: &str, modern_edition: bool) -> bool {
    let key = match category {
        "lib" => "autolib",
        "bin" => "autobins",
        "test" => "autotests",
        "bench" => "autobenches",
        "example" => "autoexamples",
        _ => return false,
    };
    value
        .get("package")
        .and_then(|package| package.get(key))
        .and_then(toml::Value::as_bool)
        .unwrap_or_else(|| {
            // Legacy defaults are per target category, not package-wide.
            modern_edition
                || value
                    .get(category)
                    .and_then(toml::Value::as_array)
                    .is_none_or(Vec::is_empty)
        })
}

fn collect_automatic_targets(
    discovery: &mut Discovery<'_>,
    value: &toml::Value,
    name: &str,
    paths: &BTreeSet<PathBuf>,
) {
    let mut candidates = BTreeMap::new();
    for path in paths {
        let Ok(relative) = path.strip_prefix(discovery.directory) else {
            continue;
        };
        let identity = if relative == Path::new("src/main.rs") {
            Some(("bin", discovery.package_name))
        } else {
            automatic_target_identity(relative)
        };
        let Some((category, target_name)) = identity else {
            continue;
        };
        if !automatic_target(value, category, discovery.modern_edition)
            || declares_target(value, category, target_name)
            || declares_target_path(value, category, discovery.directory, path)
        {
            continue;
        }
        // A second source invalidates this identity; later candidates cannot restore it.
        candidates
            .entry((category, target_name))
            .and_modify(|candidate| *candidate = None)
            .or_insert(Some((relative, path)));
    }
    let mut targets = Vec::new();
    for ((category, target_name), candidate) in candidates {
        let Some((relative, path)) = candidate else {
            discovery
                .result
                .issues
                .push(TargetIssue::AutomaticConflict {
                    category,
                    name: target_name.to_owned(),
                });
            continue;
        };
        let identity = if relative == Path::new("src/main.rs") {
            format!("{name}@bin")
        } else {
            format!("{name}@{category}:{}", relative.to_string_lossy())
        };
        targets.push((identity, path.clone()));
    }
    discovery.result.targets.extend(targets);
}

/// Explicit target names reserve their category even if their path is unavailable.
fn declares_target(value: &toml::Value, category: &str, name: &str) -> bool {
    value
        .get(category)
        .and_then(toml::Value::as_array)
        .is_some_and(|targets| {
            targets
                .iter()
                .any(|target| target.get("name").and_then(toml::Value::as_str) == Some(name))
        })
}

/// A written path suppresses discovery only in its declared target category.
fn declares_target_path(
    value: &toml::Value,
    category: &str,
    directory: &Path,
    path: &Path,
) -> bool {
    value
        .get(category)
        .and_then(toml::Value::as_array)
        .is_some_and(|targets| {
            targets
                .iter()
                .filter_map(|target| target.get("path").and_then(toml::Value::as_str))
                .any(|declared| normalize(&directory.join(declared)) == path)
        })
}

fn automatic_target_identity(path: &Path) -> Option<(&'static str, &str)> {
    let components = path
        .iter()
        .map(|part| part.to_str())
        .collect::<Option<Vec<_>>>()?;
    let (folder, name) = match components.as_slice() {
        ["src", "bin", file] => ("src/bin", file.strip_suffix(".rs")?),
        ["src", "bin", name, "main.rs"] => ("src/bin", *name),
        [folder, file] => (*folder, file.strip_suffix(".rs")?),
        [folder, name, "main.rs"] => (*folder, *name),
        _ => return None,
    };
    let category = match folder {
        "src/bin" => "bin",
        "tests" => "test",
        "benches" => "bench",
        "examples" => "example",
        _ => return None,
    };
    Some((category, name))
}
