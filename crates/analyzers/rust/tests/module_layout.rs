//! Module source layout checked against the Rust compiler.
#[path = "support/compiler.rs"]
mod compiler;
mod support;
use codegraide_analyzer_rust::resolve_rust_dependencies;
use support::project;

#[test]
fn custom_crate_root_filenames_use_root_module_search_paths() {
    for target in [
        "[lib]\n",
        "[[bin]]\nname='custom'\n",
        "[[test]]\nname='custom'\n",
    ] {
        let manifest = format!(
            "[package]\nname='roots'\nversion='0.1.0'\nedition='2024'\n{target}path='src/custom.rs'\n"
        );
        let (directory, analysis) = project(&[
            ("Cargo.toml", &manifest),
            (
                "src/custom.rs",
                "mod worker; pub fn entry() { worker::run(); } fn main() { entry(); }",
            ),
            (
                "src/worker.rs",
                "mod inner; pub fn run() { inner::leaf(); }",
            ),
            ("src/worker/inner.rs", "pub fn leaf() {}"),
            ("src/custom/worker.rs", "pub fn decoy() {}"),
        ]);
        compiler::check(directory.path(), "");
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
        for (callee, path) in [
            ("worker::run", "src/worker.rs"),
            ("inner::leaf", "src/worker/inner.rs"),
        ] {
            let call = calls
                .resolutions
                .iter()
                .find(|call| call.reference.callee == callee)
                .unwrap();
            assert!(
                matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new(path)),
                "{target}, {callee}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn path_loaded_modules_search_beside_their_source() {
    for filename in ["other.rs", "lib.rs", "main.rs", "mod.rs"] {
        let root = format!(
            "#[path=\"nested/{filename}\"] mod worker; pub fn entry() {{ worker::run(); }}"
        );
        let source = format!("src/nested/{filename}");
        let decoy = format!("src/nested/{}/inner.rs", filename.trim_end_matches(".rs"));
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='paths'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", &root),
            (&source, "mod inner; pub fn run() { inner::leaf(); }"),
            ("src/nested/inner.rs", "pub fn leaf() {}"),
            (&decoy, "pub fn leaf() { panic!(\"wrong module\"); }"),
        ]);
        compiler::check(directory.path(), "");
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "inner::leaf")
            .unwrap();
        assert!(
            matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new("src/nested/inner.rs")),
            "{filename}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn ordinary_nested_lib_and_main_files_keep_stem_directories() {
    for name in ["lib", "main"] {
        let root = format!("mod {name}; pub fn entry() {{ {name}::run(); }}");
        let source = format!("src/{name}.rs");
        let child = format!("src/{name}/inner.rs");
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='nested'\nversion='0.1.0'\nedition='2024'\nautobins=false\n[lib]\npath='src/root.rs'\n",
            ),
            ("src/root.rs", &root),
            (&source, "mod inner; pub fn run() { inner::leaf(); }"),
            (&child, "pub fn leaf() {}"),
            (
                "src/inner.rs",
                "pub fn leaf() { panic!(\"wrong module\"); }",
            ),
        ]);
        compiler::check(directory.path(), "");
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "inner::leaf")
            .unwrap();
        assert!(
            matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new(&child)),
            "{name}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn shared_root_and_child_files_keep_independent_search_directories() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='shared'\nversion='0.1.0'\nedition='2024'\n[lib]\npath='src/shared.rs'\n",
        ),
        (
            "src/shared.rs",
            "mod inner; pub fn run() { inner::leaf(); }",
        ),
        ("src/main.rs", "mod shared; fn main() { shared::run(); }"),
        ("src/inner.rs", "pub fn leaf() {}"),
        ("src/shared/inner.rs", "pub fn leaf() {}"),
    ]);
    compiler::check(directory.path(), "");
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
    let targets = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "inner::leaf")
        .map(|call| match &call.outcome {
            codegraide_core::CallResolutionOutcome::Exact(target) => target.path.clone(),
            other => panic!("expected exact contextual target: {other:?}"),
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        targets,
        [
            std::path::PathBuf::from("src/inner.rs"),
            std::path::PathBuf::from("src/shared/inner.rs")
        ]
        .into()
    );
}

#[test]
fn conflicting_module_search_directories_do_not_choose_declaration_order() {
    for reverse in [false, true] {
        let mut declarations = [
            "#[cfg(feature=\"alternate\")] #[path=\"shared.rs\"] mod shared;",
            "#[cfg(not(feature=\"alternate\"))] mod shared;",
        ];
        if reverse {
            declarations.reverse();
        }
        let root = format!(
            "{}\n{}\npub fn entry() {{ shared::run(); }}",
            declarations[0], declarations[1]
        );
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='conflict'\nversion='0.1.0'\nedition='2024'\n[features]\nalternate=[]\n",
            ),
            ("src/lib.rs", &root),
            (
                "src/shared.rs",
                "mod inner; pub fn run() { inner::leaf(); }",
            ),
            ("src/inner.rs", "pub fn leaf() {}"),
            ("src/shared/inner.rs", "pub fn leaf() {}"),
        ]);
        for features in ["", "alternate"] {
            compiler::check(directory.path(), features);
        }
        let result = resolve_rust_dependencies(&analysis);
        assert!(
            result.is_err(),
            "conflicting written search directories must not select one context"
        );
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("search directories")
        );
    }
}

#[test]
fn inline_path_attributes_select_the_compiler_directory() {
    for (attribute, outer, declaration, filename) in [
        ("#[path=\"actual\"]", false, "mod inner;", "inner.rs"),
        ("#[path=r#\"actual\"#]", false, "mod inner;", "inner.rs"),
        ("#[path=\"act\\u{75}al\"]", false, "mod inner;", "inner.rs"),
        ("#[path=\"actual\"]", true, "mod inner;", "inner.rs"),
        (
            "#[path=\"actual\"]",
            false,
            "#[path=\"chosen.rs\"] mod inner;",
            "chosen.rs",
        ),
    ] {
        let wrapper = format!(
            "{attribute} mod wrapper {{ {declaration} pub fn run() {{ inner::leaf(); }} }} pub fn invoke() {{ wrapper::run(); }}"
        );
        let root = if outer {
            format!("mod outer {{ {wrapper} }}")
        } else {
            wrapper
        };
        let prefix = if outer { "src/outer" } else { "src" };
        let actual = format!("{prefix}/actual/{filename}");
        let decoy = format!("{prefix}/wrapper/{filename}");
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='inline_path'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", &root),
            (&actual, "pub fn leaf() {}"),
            (&decoy, "pub fn leaf() { panic!(\"decoy\"); }"),
        ]);
        compiler::check(directory.path(), "");
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "inner::leaf")
            .unwrap();
        assert!(
            matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new(&actual)),
            "{attribute}, {outer}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn conditional_inline_paths_do_not_select_an_unevaluated_directory() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='conditional_inline'\nversion='0.1.0'\nedition='2024'\n[features]\nalternate=[]\n",
        ),
        (
            "src/lib.rs",
            "#[cfg_attr(feature=\"alternate\", path=\"actual\")] mod wrapper { mod inner; pub fn run() { inner::leaf(); } } pub fn entry() { wrapper::run(); }",
        ),
        ("src/actual/inner.rs", "pub fn leaf() {}"),
        ("src/wrapper/inner.rs", "pub fn leaf() {}"),
    ]);
    for features in ["", "alternate"] {
        compiler::check(directory.path(), features);
    }
    let result = resolve_rust_dependencies(&analysis);
    assert!(
        result.is_err(),
        "written cfg alternatives cannot choose a directory"
    );
    assert!(result.unwrap_err().to_string().contains("cfg evaluation"));
}

#[test]
fn external_module_paths_decode_literals_before_source_selection() {
    for (literal, actual, decoy) in [
        (
            r#""act\u{75}al.rs""#,
            "src/actual.rs",
            r"src/act\u{75}al.rs",
        ),
        (r#""act\x75al.rs""#, "src/actual.rs", r"src/act\x75al.rs"),
        (r##"r#"actual.rs"#"##, "src/actual.rs", "src/decoy.rs"),
        (
            r##"r#"act\u{75}al.rs"#"##,
            r"src/act\u{75}al.rs",
            "src/actual.rs",
        ),
    ] {
        let root = format!("#[path={literal}] mod inner; pub fn entry() {{ inner::leaf(); }}");
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='external_path'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", &root),
            (actual, "pub fn leaf() {}"),
            (decoy, "pub fn leaf() { panic!(\"decoy\"); }"),
        ]);
        compiler::check(directory.path(), "");
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "inner::leaf")
            .unwrap();
        assert!(
            matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new(actual)),
            "{literal}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn invalid_external_paths_do_not_fall_back_to_same_named_files() {
    for attribute in [
        "#[path=123]",
        "#[path=concat!(\"chosen.rs\")]",
        "#[path=\"chosen.rs\"] #[path=\"other.rs\"]",
    ] {
        let root = format!("{attribute} mod inner; pub fn entry() {{ inner::leaf(); }}");
        let (_directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='invalid_path'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", &root),
            ("src/inner.rs", "pub fn leaf() {}"),
            ("src/chosen.rs", "pub fn leaf() {}"),
            ("src/other.rs", "pub fn leaf() {}"),
        ]);
        assert!(
            analysis
                .analyzers
                .iter()
                .flat_map(|run| &run.files)
                .flat_map(|file| &file.diagnostics)
                .any(|diagnostic| diagnostic.code == "unsupported-module-path")
        );
        assert!(resolve_rust_dependencies(&analysis).is_err(), "{attribute}");
    }
}

#[test]
fn conditional_external_paths_require_feature_evaluation() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='conditional_external'\nversion='0.1.0'\nedition='2024'\n[features]\nalternate=[]\n",
        ),
        (
            "src/lib.rs",
            "#[cfg_attr(feature=\"alternate\", path=\"actual.rs\")] mod inner; pub fn entry() { inner::leaf(); }",
        ),
        ("src/actual.rs", "pub fn leaf() {}"),
        ("src/inner.rs", "pub fn leaf() {}"),
    ]);
    for features in ["", "alternate"] {
        compiler::check(directory.path(), features);
    }
    let result = resolve_rust_dependencies(&analysis);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("cfg evaluation"));
}

#[test]
fn raw_path_attribute_names_keep_builtin_meaning() {
    for inline in [false, true] {
        let root = if inline {
            "#[r#path=\"actual\"] mod wrapper { mod inner; pub fn run() { inner::leaf(); } } pub fn entry() { wrapper::run(); }"
        } else {
            "#[r#path=\"actual/inner.rs\"] mod inner; pub fn entry() { inner::leaf(); }"
        };
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='raw_attribute'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/lib.rs", root),
            ("src/actual/inner.rs", "pub fn leaf() {}"),
            ("src/inner.rs", "pub fn leaf() { panic!(\"decoy\"); }"),
            (
                "src/wrapper/inner.rs",
                "pub fn leaf() { panic!(\"decoy\"); }",
            ),
        ]);
        compiler::check(directory.path(), "");
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "inner::leaf")
            .unwrap();
        assert!(
            matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new("src/actual/inner.rs")),
            "{inline}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn raw_conditional_attributes_preserve_uncertainty() {
    for attribute in [
        "#[r#cfg_attr(feature=\"alternate\", path=\"actual.rs\")]",
        "#[cfg_attr(feature=\"alternate\", r#path=\"actual.rs\")]",
        "#[r#cfg_attr(feature=\"alternate\", r#path=\"actual.rs\")]",
    ] {
        let root = format!("{attribute} mod inner; pub fn entry() {{ inner::leaf(); }}");
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='raw_conditional'\nversion='0.1.0'\nedition='2024'\n[features]\nalternate=[]\n",
            ),
            ("src/lib.rs", &root),
            ("src/inner.rs", "pub fn leaf() {}"),
            ("src/actual.rs", "pub fn leaf() {}"),
        ]);
        for features in ["", "alternate"] {
            compiler::check(directory.path(), features);
        }
        assert!(
            analysis
                .analyzers
                .iter()
                .flat_map(|run| &run.files)
                .flat_map(|file| &file.facts.dependencies)
                .any(|reference| reference
                    .as_include()
                    .is_some_and(|include| include.conditional))
        );
        let result = resolve_rust_dependencies(&analysis);
        assert!(result.is_err(), "{attribute}");
        assert!(result.unwrap_err().to_string().contains("cfg evaluation"));
    }
}

#[test]
fn inline_paths_respect_the_parent_source_ownership() {
    for loaded in [false, true] {
        let base = if loaded { "src" } else { "src/worker" };
        for (prefix, suffix, actual, decoy) in [
            (
                "#[path=\"actual\"] mod wrapper {",
                "}",
                "src/actual".to_owned(),
                format!("{base}/actual"),
            ),
            (
                "mod outer { #[path=\"actual\"] mod wrapper {",
                "}}",
                format!("{base}/outer/actual"),
                "src/outer/actual".to_owned(),
            ),
            (
                "#[path=\"first\"] mod outer { #[path=\"actual\"] mod wrapper {",
                "}}",
                "src/first/actual".to_owned(),
                format!("{base}/first/actual"),
            ),
            (
                "mod wrapper {",
                "}",
                format!("{base}/wrapper"),
                "src/decoy".to_owned(),
            ),
            (
                "#[path=\"wrapper\"] mod wrapper {",
                "}",
                "src/wrapper".to_owned(),
                "src/worker/wrapper".to_owned(),
            ),
        ] {
            let root = if loaded {
                "#[path=\"chosen.rs\"] mod worker;"
            } else {
                "mod worker;"
            };
            let source_path = if loaded {
                "src/chosen.rs"
            } else {
                "src/worker.rs"
            };
            let source = format!("{prefix} mod inner; pub fn run() {{ inner::leaf(); }} {suffix}");
            let actual = format!("{actual}/inner.rs");
            let decoy = format!("{decoy}/inner.rs");
            let decoy = if decoy == actual {
                "src/unused/inner.rs".to_owned()
            } else {
                decoy
            };
            let (directory, analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='ownership'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/lib.rs", root),
                (source_path, &source),
                (&actual, "pub fn leaf() {}"),
                (&decoy, "pub fn leaf() { panic!(\"decoy\"); }"),
            ]);
            compiler::check(directory.path(), "");
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
            let call = calls
                .resolutions
                .iter()
                .find(|call| call.reference.callee == "inner::leaf")
                .unwrap();
            assert!(
                matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new(&actual)),
                "{loaded}, {prefix}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn explicit_and_default_inline_directories_remain_distinct_evidence() {
    for (nested, reverse) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut declarations = [
            "#[cfg(feature=\"alternate\")] #[path=\"wrapper\"] mod wrapper { mod inner; pub fn run() { inner::leaf(); } }",
            "#[cfg(not(feature=\"alternate\"))] mod wrapper { mod inner; pub fn run() { inner::leaf(); } }",
        ];
        if reverse {
            declarations.reverse();
        }
        let source = declarations.join("\n");
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='inline_evidence'\nversion='0.1.0'\nedition='2024'\n[features]\nalternate=[]\n",
            ),
            ("src/lib.rs", if nested { "mod worker;" } else { &source }),
            ("src/worker.rs", if nested { &source } else { "" }),
            ("src/wrapper/inner.rs", "pub fn leaf() {}"),
            ("src/worker/wrapper/inner.rs", "pub fn leaf() {}"),
        ]);
        for features in ["", "alternate"] {
            compiler::check(directory.path(), features);
        }
        let result = resolve_rust_dependencies(&analysis);
        if nested {
            assert!(result.is_err());
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("conflicting search directories")
            );
        } else {
            assert!(
                result.is_ok(),
                "identical effective directories should converge"
            );
        }
    }
}

#[test]
fn inner_path_attributes_on_loaded_files_reset_the_stem_directory() {
    for loaded in [false, true] {
        for attribute in ["#![path=\"unused\"]", "#![r#path=r#\"unused\"#]"] {
            let root = if loaded {
                "#[path=\"chosen.rs\"] mod worker;"
            } else {
                "mod worker;"
            };
            let source_path = if loaded {
                "src/chosen.rs"
            } else {
                "src/worker.rs"
            };
            let source = format!("{attribute} mod inner; pub fn run() {{ inner::leaf(); }}");
            let (directory, analysis) = project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='inner_file_path'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/lib.rs", root),
                (source_path, &source),
                ("src/inner.rs", "pub fn leaf() {}"),
                (
                    "src/worker/inner.rs",
                    "pub fn leaf() { panic!(\"decoy\"); }",
                ),
                (
                    "src/unused/inner.rs",
                    "pub fn leaf() { panic!(\"decoy\"); }",
                ),
            ]);
            compiler::check(directory.path(), "");
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
            let call = calls
                .resolutions
                .iter()
                .find(|call| call.reference.callee == "inner::leaf")
                .unwrap();
            assert!(
                matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new("src/inner.rs")),
                "{loaded}, {attribute}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn inner_path_ownership_converges_across_external_declarations() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='inner_convergence'\nversion='0.1.0'\nedition='2024'\n[features]\nalternate=[]\n",
        ),
        (
            "src/lib.rs",
            "#[cfg(feature=\"alternate\")] #[path=\"shared.rs\"] mod shared; #[cfg(not(feature=\"alternate\"))] mod shared;",
        ),
        (
            "src/shared.rs",
            "#![path=\"unused\"] mod inner; pub fn run() { inner::leaf(); }",
        ),
        ("src/inner.rs", "pub fn leaf() {}"),
        ("src/shared/inner.rs", "pub fn leaf() {}"),
    ]);
    for features in ["", "alternate"] {
        compiler::check(directory.path(), features);
    }
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
    let call = calls
        .resolutions
        .iter()
        .find(|call| call.reference.callee == "inner::leaf")
        .unwrap();
    assert!(
        matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == std::path::Path::new("src/inner.rs")),
        "{:?}",
        call.outcome
    );
}

#[test]
fn conditional_inner_file_paths_require_feature_evaluation() {
    let (directory, analysis) = project(&[
        (
            "Cargo.toml",
            "[package]\nname='inner_conditional'\nversion='0.1.0'\nedition='2024'\n[features]\nalternate=[]\n",
        ),
        ("src/lib.rs", "mod worker;"),
        (
            "src/worker.rs",
            "#![cfg_attr(feature=\"alternate\", path=\"unused\")] mod inner; pub fn run() { inner::leaf(); }",
        ),
        ("src/inner.rs", "pub fn leaf() {}"),
        ("src/worker/inner.rs", "pub fn leaf() {}"),
    ]);
    for features in ["", "alternate"] {
        compiler::check(directory.path(), features);
    }
    let result = resolve_rust_dependencies(&analysis);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("cfg evaluation"));
}

#[test]
fn resolved_module_targets_match_executed_source_identity() {
    for (source, actual, decoy) in [
        (
            r#"#[path="act\u{75}al.rs"] mod inner; pub fn run() { inner::leaf(); }"#,
            "src/actual.rs",
            r"src/act\u{75}al.rs",
        ),
        (
            "#[path=\"actual\"] mod wrapper { mod inner; pub fn run() { inner::leaf(); } } pub fn run() { wrapper::run(); }",
            "src/actual/inner.rs",
            "src/worker/actual/inner.rs",
        ),
        (
            "#![path=\"unused\"] mod inner; pub fn run() { inner::leaf(); }",
            "src/inner.rs",
            "src/worker/inner.rs",
        ),
        (
            "#[r#path=\"actual.rs\"] mod inner; pub fn run() { inner::leaf(); }",
            "src/actual.rs",
            "src/worker/inner.rs",
        ),
    ] {
        let (directory, analysis) = project(&[
            (
                "Cargo.toml",
                "[package]\nname='runtime_layout'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", "mod worker; fn main() { worker::run(); }"),
            ("src/worker.rs", source),
            (actual, "pub fn leaf() { println!(\"{}\", file!()); }"),
            (decoy, "pub fn leaf() { println!(\"{}\", file!()); }"),
        ]);
        let observed = compiler::run(directory.path(), "");
        let observed = std::path::Path::new(observed.trim());
        assert_eq!(observed, std::path::Path::new(actual));
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = codegraide_analyzer_rust::resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "inner::leaf")
            .unwrap();
        assert!(
            matches!(&call.outcome, codegraide_core::CallResolutionOutcome::Exact(target) if target.path == observed),
            "runtime={observed:?}, analyzer={:?}",
            call.outcome
        );
    }
}
