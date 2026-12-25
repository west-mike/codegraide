//! Cargo target semantics checked against offline Cargo metadata.
mod support;
use codegraide_analyzer_rust::resolve_rust_dependencies;
use support::project;

#[test]
fn cargo_automatic_target_flags_match_metadata_and_preserve_explicit_targets() {
    for case in [
        "legacy",
        "legacy-inferred",
        "omitted-edition",
        "inherited-legacy",
        "inherited-modern",
        "legacy-explicit",
        "legacy-enabled",
        "default",
        "disabled",
        "explicit",
        "autolib",
        "autobins",
        "autotests",
        "autobenches",
        "autoexamples",
    ] {
        let flags = match case {
            "default" | "legacy" | "legacy-inferred" | "omitted-edition" | "inherited-legacy" | "inherited-modern" | "legacy-explicit" => String::new(),
            "legacy-enabled" => "autobins=true\nautotests=true\nautobenches=true\nautoexamples=true\n".to_owned(),
            "disabled" | "explicit" => "autolib=false\nautobins=false\nautotests=false\nautobenches=false\nautoexamples=false\n".to_owned(),
            flag => format!("{flag}=false\n"),
        };
        let explicit = if matches!(case, "explicit" | "legacy-explicit") {
            "[lib]\npath='src/lib.rs'\n[[bin]]\nname='manual-main'\npath='src/main.rs'\n[[test]]\nname='manual-test'\npath='tests/check.rs'\n[[bench]]\nname='manual-bench'\npath='benches/check.rs'\n[[example]]\nname='manual-example'\npath='examples/check.rs'\n"
        } else {
            ""
        };
        let edition = match case {
            "legacy" | "legacy-inferred" | "legacy-explicit" | "legacy-enabled" => {
                "edition='2015'\n"
            }
            "omitted-edition" => "",
            "inherited-legacy" | "inherited-modern" => "edition.workspace=true\n",
            _ => "edition='2024'\n",
        };
        let workspace = match case {
            "inherited-legacy" => "[workspace.package]\nedition='2015'\n",
            "inherited-modern" => "[workspace.package]\nedition='2024'\n",
            _ => "",
        };
        let anchor = if case == "legacy-inferred" {
            ""
        } else {
            "[[bin]]\nname='anchor'\npath='anchor.rs'\n"
        };
        let manifest = format!(
            "[package]\nname='targets'\nversion='0.1.0'\n{edition}{flags}{anchor}{explicit}{workspace}"
        );
        let (directory, analysis) = project(&[
            ("Cargo.toml", &manifest),
            ("anchor.rs", "fn main() {}"),
            ("src/lib.rs", "pub fn value() {}"),
            ("src/main.rs", "fn main() {}"),
            ("src/bin/extra.rs", "fn main() {}"),
            ("tests/extra.rs", "fn main() {}"),
            ("benches/extra.rs", "fn main() {}"),
            ("examples/extra.rs", "fn main() {}"),
            ("tests/check.rs", "fn main() {}"),
            ("benches/check.rs", "fn main() {}"),
            ("examples/check.rs", "fn main() {}"),
        ]);
        let expected = cargo_target_paths(directory.path());
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let actual = dependencies
            .local_units
            .iter()
            .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
            .map(|unit| unit.path.clone())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(actual, expected, "{case}");
    }
}

fn cargo_target_paths(
    directory: &std::path::Path,
) -> std::collections::BTreeSet<std::path::PathBuf> {
    let metadata = std::process::Command::new("cargo")
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        metadata.status.success(),
        "{}",
        String::from_utf8_lossy(&metadata.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
    metadata["packages"][0]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|target| {
            std::path::PathBuf::from(target["src_path"].as_str().unwrap())
                .strip_prefix(directory.canonicalize().unwrap())
                .unwrap()
                .to_path_buf()
        })
        .collect::<std::collections::BTreeSet<_>>()
}

#[test]
fn explicit_cargo_target_paths_are_inferred_without_automatic_discovery() {
    for layout in ["flat", "directory"] {
        let manifest = "[package]\nname='targets'\nversion='0.1.0'\nedition='2024'\nautobins=false\nautotests=false\nautobenches=false\nautoexamples=false\n[[bin]]\nname='targets'\n[[bin]]\nname='tool'\n[[test]]\nname='check'\n[[bench]]\nname='measure'\n[[example]]\nname='demo'\n";
        let flat = [
            "src/bin/tool.rs",
            "tests/check.rs",
            "benches/measure.rs",
            "examples/demo.rs",
        ];
        let nested = [
            "src/bin/tool/main.rs",
            "tests/check/main.rs",
            "benches/measure/main.rs",
            "examples/demo/main.rs",
        ];
        let paths = if layout == "flat" { flat } else { nested };
        let mut inputs = vec![("Cargo.toml", manifest), ("src/main.rs", "fn main() {}")];
        inputs.extend(paths.into_iter().map(|path| (path, "fn main() {}")));
        let (directory, analysis) = project(&inputs);
        let expected = cargo_target_paths(directory.path());
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let actual = dependencies
            .local_units
            .iter()
            .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
            .map(|unit| unit.path.clone())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(actual, expected, "{layout}");
    }
}

#[test]
fn competing_inferred_target_paths_do_not_choose_a_cargo_root() {
    for (category, folder) in [
        ("bin", "src/bin"),
        ("test", "tests"),
        ("bench", "benches"),
        ("example", "examples"),
    ] {
        for automatic in [false, true] {
            for explicit in [false, true] {
                let mut manifest = format!(
                    "[package]\nname='targets'\nversion='0.1.0'\nedition='2024'\nautobins=false\nautotests=false\nautobenches=false\nautoexamples=false\n[[bin]]\nname='anchor'\npath='anchor.rs'\n[[{category}]]\nname='choice'\n"
                );
                if automatic {
                    manifest = manifest.replace(
                        "autobins=false\nautotests=false\nautobenches=false\nautoexamples=false\n",
                        "",
                    );
                }
                let flat = format!("{folder}/choice.rs");
                let nested = format!("{folder}/choice/main.rs");
                if explicit {
                    manifest.push_str(&format!("path='{flat}'\n"));
                }
                let (directory, analysis) = project(&[
                    ("Cargo.toml", &manifest),
                    ("anchor.rs", "fn main() {}"),
                    (&flat, "fn main() {}"),
                    (&nested, "fn main() {}"),
                ]);
                let metadata = std::process::Command::new("cargo")
                    .args([
                        "metadata",
                        "--no-deps",
                        "--offline",
                        "--format-version",
                        "1",
                    ])
                    .current_dir(directory.path())
                    .output()
                    .unwrap();
                if explicit || category != "bin" {
                    assert!(
                        metadata.status.success(),
                        "{}",
                        String::from_utf8_lossy(&metadata.stderr)
                    );
                } else {
                    assert!(!metadata.status.success());
                    assert!(
                        String::from_utf8_lossy(&metadata.stderr).contains("multiple target files")
                    );
                }
                let dependencies = resolve_rust_dependencies(&analysis).unwrap();
                let roots = dependencies
                    .local_units
                    .iter()
                    .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
                    .map(|unit| unit.path.clone())
                    .collect::<std::collections::BTreeSet<_>>();
                let mut expected =
                    std::collections::BTreeSet::from([std::path::PathBuf::from("anchor.rs")]);
                if explicit {
                    expected.insert(std::path::PathBuf::from(&flat));
                }
                if metadata.status.success() {
                    assert_eq!(cargo_target_paths(directory.path()), expected);
                }
                assert_eq!(roots, expected, "{category}, explicit={explicit}");
            }
        }
    }
}

#[test]
fn explicit_target_names_override_automatic_paths_within_their_category() {
    for (category, folder) in [
        ("bin", "src/bin"),
        ("bin", "src"),
        ("test", "tests"),
        ("bench", "benches"),
        ("example", "examples"),
    ] {
        for layout in ["flat", "directory"] {
            if folder == "src" && layout == "directory" {
                continue;
            }
            let target_name = if folder == "src" { "targets" } else { "choice" };
            let manifest = format!(
                "[package]\nname='targets'\nversion='0.1.0'\nedition='2024'\n[[bin]]\nname='anchor'\npath='anchor.rs'\n[[{category}]]\nname='{target_name}'\npath='custom.rs'\n"
            );
            let displaced = if folder == "src" {
                "src/main.rs".to_owned()
            } else if layout == "flat" {
                format!("{folder}/choice.rs")
            } else {
                format!("{folder}/choice/main.rs")
            };
            let retained = if folder == "src" {
                "src/bin/keep.rs".to_owned()
            } else if layout == "flat" {
                format!("{folder}/keep.rs")
            } else {
                format!("{folder}/keep/main.rs")
            };
            let other = if category == "test" {
                "examples/choice.rs"
            } else {
                "tests/choice.rs"
            };
            let (directory, analysis) = project(&[
                ("Cargo.toml", &manifest),
                ("anchor.rs", "fn main() {}"),
                ("custom.rs", "fn main() {}"),
                (other, "fn main() {}"),
                (&displaced, "fn main() {}"),
                (&retained, "fn main() {}"),
            ]);
            let expected = cargo_target_paths(directory.path());
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let actual = dependencies
                .local_units
                .iter()
                .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
                .map(|unit| unit.path.clone())
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(actual, expected, "{category}");
        }
    }
}

#[test]
fn shared_target_paths_preserve_independent_cargo_categories() {
    for explicit in ["bin", "test", "bench", "example"] {
        for (automatic, folder) in [
            ("bin", "src/bin"),
            ("test", "tests"),
            ("bench", "benches"),
            ("example", "examples"),
        ] {
            let source = format!("{folder}/shared.rs");
            let manifest = format!(
                "[package]\nname='targets'\nversion='0.1.0'\nedition='2024'\n[[{explicit}]]\nname='renamed'\npath='{source}'\n"
            );
            let (directory, analysis) =
                project(&[("Cargo.toml", &manifest), (&source, "fn main() {}")]);
            let output = std::process::Command::new("cargo")
                .args([
                    "metadata",
                    "--no-deps",
                    "--offline",
                    "--format-version",
                    "1",
                ])
                .current_dir(directory.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            let expected = metadata["packages"][0]["targets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|target| {
                    (
                        target["kind"][0].as_str().unwrap().to_owned(),
                        std::path::PathBuf::from(target["src_path"].as_str().unwrap())
                            .strip_prefix(directory.path().canonicalize().unwrap())
                            .unwrap()
                            .to_path_buf(),
                    )
                })
                .collect::<std::collections::BTreeSet<_>>();
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let actual = dependencies
                .local_units
                .iter()
                .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
                .map(|unit| {
                    (
                        unit.id
                            .qualified_name()
                            .split_once('@')
                            .unwrap()
                            .1
                            .split(':')
                            .next()
                            .unwrap()
                            .to_owned(),
                        unit.path.clone(),
                    )
                })
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(
                actual, expected,
                "explicit={explicit}, automatic={automatic}"
            );
        }
    }
}

#[test]
fn duplicate_automatic_target_names_do_not_create_competing_roots() {
    for (category, folder) in [
        ("bin", "src/bin"),
        ("bin", "src"),
        ("test", "tests"),
        ("bench", "benches"),
        ("example", "examples"),
    ] {
        for isolated in [false, true] {
            let manifest = "[package]\nname='targets'\nversion='0.1.0'\nedition='2024'\n[[bin]]\nname='anchor'\npath='anchor.rs'\n";
            let manifest = if isolated {
                manifest.replace("[[bin]]\nname='anchor'\npath='anchor.rs'\n", "")
            } else {
                manifest.to_owned()
            };
            let flat = if folder == "src" {
                "src/main.rs".to_owned()
            } else {
                format!("{folder}/choice.rs")
            };
            let nested = if folder == "src" {
                "src/bin/targets.rs".to_owned()
            } else {
                format!("{folder}/choice/main.rs")
            };
            let keep = if folder == "src" {
                "src/bin/keep.rs".to_owned()
            } else {
                format!("{folder}/keep.rs")
            };
            let mut inputs = vec![
                ("Cargo.toml", manifest.as_str()),
                (&flat, "fn main() {}"),
                (&nested, "fn main() {}"),
            ];
            if !isolated {
                inputs.extend([
                    ("anchor.rs", "fn main() {}"),
                    (keep.as_str(), "fn main() {}"),
                ]);
            }
            if folder == "src" {
                inputs.push(("src/bin/targets/main.rs", "fn main() {}"));
            }
            let (directory, analysis) = project(&inputs);
            let output = std::process::Command::new("cargo")
                .args([
                    "metadata",
                    "--no-deps",
                    "--offline",
                    "--format-version",
                    "1",
                ])
                .current_dir(directory.path())
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("duplicate"));
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let conflicts = dependencies
                .diagnostics
                .iter()
                .filter(|message| message.contains("multiple source files"))
                .collect::<Vec<_>>();
            assert_eq!(
                conflicts.len(),
                1,
                "{category}, {folder}: {:?}",
                dependencies.diagnostics
            );
            assert!(conflicts[0].contains("Cargo.toml"));
            assert!(conflicts[0].contains(&format!("automatic {category} target")));
            assert!(conflicts[0].contains("explicit path"));

            let roots = dependencies
                .local_units
                .iter()
                .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
                .map(|unit| unit.path.clone())
                .collect::<std::collections::BTreeSet<_>>();
            let expected = if isolated {
                std::collections::BTreeSet::new()
            } else {
                [
                    std::path::PathBuf::from("anchor.rs"),
                    std::path::PathBuf::from(&keep),
                ]
                .into_iter()
                .collect()
            };
            assert_eq!(roots, expected, "{category}, {folder}, isolated={isolated}");
        }
    }
}

#[test]
fn explicit_cargo_targets_require_a_nonempty_name() {
    for category in ["bin", "test", "bench", "example"] {
        for (case, declaration) in [
            ("missing", ""),
            ("empty", "name=''\n"),
            ("whitespace", "name=' '\n"),
            ("wrong-type", "name=1\n"),
            ("valid", "name='chosen'\n"),
        ] {
            let manifest = format!(
                "[package]\nname='targets'\nversion='0.1.0'\nedition='2024'\n[[bin]]\nname='anchor'\npath='anchor.rs'\n[[{category}]]\n{declaration}path='custom.rs'\n"
            );
            let (directory, analysis) = project(&[
                ("Cargo.toml", &manifest),
                ("anchor.rs", "fn main() {}"),
                ("custom.rs", "fn main() {}"),
            ]);
            let metadata = std::process::Command::new("cargo")
                .args([
                    "metadata",
                    "--no-deps",
                    "--offline",
                    "--format-version",
                    "1",
                ])
                .current_dir(directory.path())
                .output()
                .unwrap();
            assert_eq!(
                metadata.status.success(),
                case == "valid",
                "{category}, {case}: {}",
                String::from_utf8_lossy(&metadata.stderr)
            );
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let roots = dependencies
                .local_units
                .iter()
                .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
                .map(|unit| unit.path.clone())
                .collect::<std::collections::BTreeSet<_>>();
            let mut expected =
                std::collections::BTreeSet::from([std::path::PathBuf::from("anchor.rs")]);
            if case == "valid" {
                expected.insert(std::path::PathBuf::from("custom.rs"));
            }
            assert_eq!(roots, expected, "{category}, {case}");
            let messages = dependencies
                .diagnostics
                .iter()
                .filter(|message| message.contains("requires a nonempty string name"))
                .collect::<Vec<_>>();
            assert_eq!(messages.len(), usize::from(case != "valid"));
            if let Some(message) = messages.first() {
                assert!(
                    message.contains("Cargo.toml") && message.contains(&format!("[[{category}]]"))
                );
            }
        }
    }
}

#[test]
fn duplicate_explicit_target_names_are_reported_without_order_dependent_roots() {
    for category in ["bin", "test", "bench", "example"] {
        for source_case in ["same", "different", "missing"] {
            for reverse in [false, true] {
                let other = match source_case {
                    "same" => "first.rs",
                    "different" => "second.rs",
                    _ => "missing.rs",
                };
                let mut declarations = [
                    format!("[[{category}]]\nname='duplicate'\npath='first.rs'\n"),
                    format!("[[{category}]]\nname='duplicate'\npath='{other}'\n"),
                ];
                if reverse {
                    declarations.reverse();
                }
                let manifest = format!(
                    "[package]\nname='targets'\nversion='0.1.0'\nedition='2024'\n[[bin]]\nname='anchor'\npath='anchor.rs'\n{}{}",
                    declarations[0], declarations[1]
                );
                let (directory, analysis) = project(&[
                    ("Cargo.toml", &manifest),
                    ("anchor.rs", "fn main() {}"),
                    ("first.rs", "fn main() {}"),
                    ("second.rs", "fn main() {}"),
                ]);
                let output = std::process::Command::new("cargo")
                    .args([
                        "metadata",
                        "--no-deps",
                        "--offline",
                        "--format-version",
                        "1",
                    ])
                    .current_dir(directory.path())
                    .output()
                    .unwrap();
                assert!(!output.status.success());
                assert!(String::from_utf8_lossy(&output.stderr).contains("duplicate"));
                let dependencies = resolve_rust_dependencies(&analysis).unwrap();
                let roots = dependencies
                    .local_units
                    .iter()
                    .filter(|unit| !unit.id.qualified_name().starts_with("unlinked@"))
                    .map(|unit| unit.path.clone())
                    .collect::<std::collections::BTreeSet<_>>();
                assert_eq!(
                    roots,
                    [std::path::PathBuf::from("anchor.rs")]
                        .into_iter()
                        .collect(),
                    "{category}, source_case={source_case}, reverse={reverse}"
                );
                let issues = dependencies
                    .diagnostics
                    .iter()
                    .filter(|message| message.contains("is declared more than once"))
                    .collect::<Vec<_>>();
                assert_eq!(issues.len(), 1);
                assert!(
                    issues[0].contains("Cargo.toml")
                        && issues[0].contains(&format!("[[{category}]]"))
                );
            }
        }
    }
}
