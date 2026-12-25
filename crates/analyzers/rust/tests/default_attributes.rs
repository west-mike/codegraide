#[path = "support/labeled.rs"]
mod labeled;
mod support;
use codegraide_analyzer_rust::{resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;
const SOURCE: &str = include_str!("fixtures/default_attributes.rs");
const MACRO: &str = include_str!("fixtures/default_attributes_macro.rs");

#[test]
fn procedural_attributes_cannot_prove_written_default_targets() {
    for case in ["method", "trait", "module"] {
        let source = match case {
            "method" => SOURCE.to_owned(),
            "trait" => SOURCE
                .replace("#[fixture_macros::rename]", "")
                .replace("pub trait Take", "#[fixture_macros::rename] pub trait Take"),
            "module" => SOURCE
                .replace("#[fixture_macros::rename]", "")
                .replace("mod contracts", "#[fixture_macros::rename] mod contracts"),
            _ => unreachable!(),
        };
        let (directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nfixture_macros={path='macros'}\n",
            ),
            ("src/main.rs", &source),
            (
                "macros/Cargo.toml",
                "[package]\nname='fixture_macros'\nversion='0.1.0'\nedition='2024'\n[lib]\nproc-macro=true\n",
            ),
            ("macros/src/lib.rs", MACRO),
        ]);
        let compiled = std::process::Command::new("cargo")
            .args(["run", "--offline", "--quiet"])
            .current_dir(directory.path())
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        // Match CLI dependency behavior: dependency implementation source is not the application population.
        analysis.analyzers[0]
            .files
            .retain(|file| file.path == std::path::Path::new("src/main.rs"));
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "value.choose")
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn missing_implementation_parent_cannot_erase_macro_uncertainty() {
    let source = r#"
struct Inherited;
struct Other;
mod behavior { impl crate::Inherited { pub fn choose(&self) -> u32 { 1 } } }
mod contracts { pub trait Take { fn choose(self) -> u32 where Self: Sized { 9 } } }
#[fixture_macros::redirect]
mod installation { impl crate::contracts::Take for crate::Inherited {} }
fn pick(value: Inherited) -> u32 {
    use contracts::Take;
    value.choose()
}
fn main() { assert_eq!(pick(Inherited), 1); }
"#;
    let macro_source = r#"
extern crate proc_macro;
#[proc_macro_attribute]
pub fn redirect(_: proc_macro::TokenStream, input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    input.to_string().replace("Inherited", "Other").parse().unwrap()
}
"#;
    let (directory, mut analysis) = support::project(&[
        (
            "Cargo.toml",
            "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nfixture_macros={path='macros'}\n",
        ),
        ("src/main.rs", source),
        (
            "macros/Cargo.toml",
            "[package]\nname='fixture_macros'\nversion='0.1.0'\nedition='2024'\n[lib]\nproc-macro=true\n",
        ),
        ("macros/src/lib.rs", macro_source),
    ]);
    let compiled = std::process::Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    analysis.analyzers[0]
        .files
        .retain(|file| file.path == std::path::Path::new("src/main.rs"));
    analysis.analyzers[0].files[0]
        .facts
        .symbols
        .retain(|symbol| symbol.qualified_name != "installation");
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let call = calls
        .resolutions
        .iter()
        .find(|call| call.reference.callee == "value.choose")
        .unwrap();
    assert!(
        matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
        "{:?}",
        call.outcome
    );
}

#[test]
fn procedural_bounds_cannot_exclude_methods_but_lint_attributes_can() {
    let template = r#"
mod model {
    pub struct Value<T>(pub T);
    #[rewrite::lift]
    impl<T: Copy> Value<T> { pub fn read(&self) -> u8 { 1 } }
}
trait Read { fn read(&self) -> u8; }
impl<T> Read for model::Value<T> { fn read(&self) -> u8 { 2 } }
type Alias<'a> = model::Value<&'a mut u8>;
fn run(value: &Alias<'_>) -> u8 { value.read() }
fn main() { assert_eq!(run(&model::Value(&mut 1)), 1); }
"#;
    let macro_source = r#"
extern crate proc_macro;
#[proc_macro_attribute]
pub fn lift(_: proc_macro::TokenStream, item: proc_macro::TokenStream) -> proc_macro::TokenStream {
    item.to_string().replace(": Copy", "").parse().unwrap()
}
"#;
    for case in ["implementation", "ancestor", "lint"] {
        let source = match case {
            "implementation" => template.to_owned(),
            "ancestor" => template
                .replace("#[rewrite::lift]", "")
                .replace("mod model", "#[rewrite::lift] mod model"),
            _ => template
                .replace("#[rewrite::lift]", "#[allow(dead_code)]")
                .replace(")), 1);", ")), 2);"),
        };
        let (directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nrewrite={path='macros'}\n",
            ),
            ("src/main.rs", &source),
            (
                "macros/Cargo.toml",
                "[package]\nname='rewrite'\nversion='0.1.0'\nedition='2024'\n[lib]\nproc-macro=true\n",
            ),
            ("macros/src/lib.rs", macro_source),
        ]);
        let compiled = std::process::Command::new("cargo")
            .args(["run", "--offline", "--quiet"])
            .current_dir(directory.path())
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        analysis.analyzers[0]
            .files
            .retain(|file| file.path == std::path::Path::new("src/main.rs"));
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "value.read")
            .unwrap();
        if matches!(case, "lint" | "declaration-lint") {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name.ends_with("<model::Value as Read>::read")),
                "{:?}",
                call.outcome
            );
        } else {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{case}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn procedural_targets_and_trait_kinds_cannot_exclude_methods() {
    let template = r#"
struct Value<T>(T);
struct Other<T>(T);
trait Read { fn read(&self) -> u8; }
#[rewrite::redirect]
impl<T> Other<T> { fn read(&self) -> u8 { 1 } }
impl<T> Read for Value<T> { fn read(&self) -> u8 { 2 } }
type Alias<'a> = Value<&'a u8>;
fn run(value: &Alias<'_>) -> u8 { value.read() }
fn main() { assert_eq!(run(&Value(&1)), 1); }
"#;
    let macro_source = r#"
extern crate proc_macro;
#[proc_macro_attribute]
pub fn redirect(_: proc_macro::TokenStream, _: proc_macro::TokenStream) -> proc_macro::TokenStream {
    "impl<T> Value<T> { fn read(&self) -> u8 { 1 } }".parse().unwrap()
}
"#;
    for case in [
        "target",
        "missing-target",
        "trait",
        "declaration",
        "declaration-lint",
        "lint",
    ] {
        let source = match case {
            "target" | "missing-target" => template.to_owned(),
            "declaration-lint" => template
                .replace(
                    "impl<T> Other<T> { fn read(&self) -> u8 { 1 } }",
                    "trait Hidden { fn read(&self) -> u8; }",
                )
                .replace("#[rewrite::redirect]", "#[allow(dead_code)]")
                .replace(")), 1);", ")), 2);"),
            "declaration" => template.replace(
                "impl<T> Other<T> { fn read(&self) -> u8 { 1 } }",
                "trait Hidden { fn read(&self) -> u8; }",
            ),
            "trait" => template
                .replace(
                    "struct Other<T>(T);",
                    "mod contracts { pub trait Hidden { fn read(&self) -> u8; } }",
                )
                .replace("impl<T> Other<T>", "impl<T> contracts::Hidden for Value<T>"),
            _ => template
                .replace("#[rewrite::redirect]", "#[allow(dead_code)]")
                .replace(")), 1);", ")), 2);"),
        };
        let (directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nrewrite={path='macros'}\n",
            ),
            ("src/main.rs", &source),
            (
                "macros/Cargo.toml",
                "[package]\nname='rewrite'\nversion='0.1.0'\nedition='2024'\n[lib]\nproc-macro=true\n",
            ),
            ("macros/src/lib.rs", macro_source),
        ]);
        let compiled = std::process::Command::new("cargo")
            .args(["run", "--offline", "--quiet"])
            .current_dir(directory.path())
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        analysis.analyzers[0]
            .files
            .retain(|file| file.path == std::path::Path::new("src/main.rs"));
        if case == "missing-target" {
            analysis.analyzers[0].files[0]
                .facts
                .type_implementations
                .retain(|implementation| implementation.interface.is_some());
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "value.read")
            .unwrap();
        if matches!(case, "lint" | "declaration-lint") {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name.ends_with("<Value as Read>::read")),
                "{:?}",
                call.outcome
            );
        } else {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{case}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn diagnostic_method_attributes_preserve_bound_exclusion() {
    labeled::check(include_str!("fixtures/member_lints.rs"), 1);
}

#[test]
fn member_inventory_distinguishes_diagnostics_from_transformations() {
    for attribute in [
        "#[allow(dead_code)]",
        "#[expect(dead_code)]",
        "#[warn(dead_code)]",
        "#[deny(dead_code)]",
        "#[forbid(dead_code)]",
        "#[cfg(feature = \"extra\")]",
        "#[cfg_attr(feature = \"extra\", allow(dead_code))]",
        "#[rewrite::method]",
        "#[custom::allow(dead_code)]",
    ] {
        let source = format!(
            "struct Item; impl Item {{ {attribute} fn read(&self) {{}} }} trait Read {{ {attribute} fn read(&self); }}"
        );
        let (_directory, analysis) = support::project(&[("src/lib.rs", &source)]);
        let facts = &analysis.analyzers[0].files[0].facts;
        let expected = !attribute.contains("cfg") && !attribute.contains("::");
        assert_eq!(
            facts.type_implementations[0].declared_methods.as_deref(),
            expected.then_some(["read".to_owned()].as_slice()),
            "{attribute}"
        );
        assert_eq!(
            facts.callable_member_inventories[0].names.as_deref(),
            expected.then_some(["read".to_owned()].as_slice()),
            "{attribute}"
        );
    }
}

#[test]
fn conditional_identity_is_independent_of_presence_and_inventory() {
    let source = include_str!("fixtures/conditional_identity.rs");
    labeled::check(source, 1);
    for change in ["missing", "conflicting"] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", source),
        ]);
        let facts = &mut analysis.analyzers[0].files[0].facts;
        let implementation = &mut facts.type_implementations[0];
        assert_eq!(implementation.header_stable, Some(true));
        assert!(implementation.declared_methods.is_none());
        if change == "missing" {
            implementation.header_stable = None;
        } else {
            let mut conflicting = implementation.clone();
            conflicting.header_stable = Some(false);
            facts.type_implementations.push(conflicting);
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "value.read")
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{change}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn header_evidence_preserves_transforming_ancestor_and_file_attributes() {
    for (source, stable) in [
        ("#[cfg(all())] impl Item { fn read(&self) {} }", true),
        ("impl Item { members!(); }", true),
        ("impl Item { #[rewrite::method] fn read(&self) {} }", true),
        ("#[cfg_attr(all(), rewrite::item)] impl Item {}", false),
        ("#[rewrite::item] impl Item {}", false),
        ("#[rewrite::module] mod outer { impl Item {} }", false),
        ("mod outer { #![rewrite::module] impl Item {} }", false),
        ("#![rewrite::file] impl Item {}", false),
        ("#![cfg(all())] impl Item {}", true),
        ("impl make_type!() {}", false),
    ] {
        let (_directory, analysis) = support::project(&[("src/lib.rs", source)]);
        assert_eq!(
            analysis.analyzers[0].files[0].facts.type_implementations[0].header_stable,
            Some(stable),
            "{source}"
        );
    }
}

#[test]
fn unrelated_cargo_units_do_not_block_inherent_methods() {
    let source = "struct Value<T>(T); impl<T> Value<T> { fn read(&self) -> u8 { 2 } } type Alias<'a> = Value<&'a u8>; fn run(value: &Alias<'_>) -> u8 { value.read() } type ForeignAlias<'a> = noise::Foreign<&'a u8>; fn foreign(value: &ForeignAlias<'_>) -> u8 { value.touch() } fn main() { assert_eq!(run(&Value(&1)), 2); assert_eq!(foreign(&noise::Foreign(&1)), 3); }";
    let (directory, analysis) = support::project(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers=['app','noise']\nresolver='3'\n",
        ),
        (
            "app/Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnoise={path='../noise'}\n",
        ),
        ("app/src/main.rs", source),
        (
            "noise/Cargo.toml",
            "[package]\nname='noise'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "noise/src/lib.rs",
            "#[cfg_attr(any(), nonexistent)] pub trait Hidden { fn read(&self) -> u8; } pub struct Foreign<T>(pub T); impl<T> Foreign<T> { pub fn touch(&self) -> u8 { 3 } }",
        ),
    ]);
    for args in [
        vec!["check", "--workspace", "--offline", "--quiet"],
        vec!["run", "-p", "app", "--offline", "--quiet"],
    ] {
        let compiled = std::process::Command::new("cargo")
            .args(args)
            .current_dir(directory.path())
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
    }
    for known in [true, false] {
        if !known {
            std::fs::remove_file(directory.path().join("noise/Cargo.toml")).unwrap();
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "value.read")
            .unwrap();
        if known {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "app@bin::Value::read"),
                "{:?}",
                call.outcome
            );
            let foreign = calls
                .resolutions
                .iter()
                .find(|call| call.reference.callee == "value.touch")
                .unwrap();
            assert!(
                matches!(&foreign.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name == "noise::Foreign::touch"),
                "{:?}",
                foreign.outcome
            );
        } else {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn implementation_targets_follow_type_namespace_and_shadowing() {
    let template = r#"
trait Touch { fn touch(&self) -> u8; }
impl<T> Touch for noise::Foreign<T> { fn touch(&self) -> u8 { 3 } }
type Alias<'a> = ::noise::Foreign<&'a u8>;
fn run(value: &Alias<'_>) -> u8 { value.touch() }
fn main() { assert_eq!(run(&::noise::Foreign(&1)), 3); }
"#;
    for case in ["qualified", "imported", "alias", "shadowed"] {
        let source = match case {
            "alias" => "struct Value<T>(T); type Local<T> = Value<T>; impl<T> Local<T> { fn touch(&self) -> u8 { 1 } } trait Other { fn touch(&self) -> u8; } impl<T> Other for Value<T> { fn touch(&self) -> u8 { 2 } } type Alias<'a> = Value<&'a u8>; fn run(value: &Alias<'_>) -> u8 { value.touch() } fn main() { assert_eq!(run(&Value(&1)), 1); }".to_owned(),
            "imported" => format!(
                "use noise::Foreign;\n{}",
                template.replace("Touch for noise::Foreign", "Touch for Foreign")
            ),
            "shadowed" => format!(
                "mod noise {{ pub struct Foreign<T>(pub T); }}\ntrait Other {{ fn touch(&self) -> u8; }}\nimpl<T> Other for ::noise::Foreign<T> {{ fn touch(&self) -> u8 {{ 4 }} }}\n{}",
                template.replace(")), 3);", ")), 4);")
            ),
            _ => template.to_owned(),
        };
        let (directory, analysis) = support::project(&[
            (
                "Cargo.toml",
                "[workspace]\nmembers=['app','noise']\nresolver='3'\n",
            ),
            (
                "app/Cargo.toml",
                "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnoise={path='../noise'}\n",
            ),
            ("app/src/main.rs", &source),
            (
                "noise/Cargo.toml",
                "[package]\nname='noise'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("noise/src/lib.rs", "pub struct Foreign<T>(pub T);"),
        ]);
        let compiled = std::process::Command::new("cargo")
            .args(["run", "-p", "app", "--offline", "--quiet"])
            .current_dir(directory.path())
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "value.touch")
            .unwrap();
        if case == "alias" {
            // Generic alias substitution is still unavailable. Do not exclude
            // its inherent method and falsely select the Other fallback.
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{:?}",
                call.outcome
            );
            continue;
        }
        let expected = if case == "shadowed" {
            "as Other>::touch"
        } else {
            "as Touch>::touch"
        };
        assert!(
            matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name.ends_with(expected)),
            "{case}: {:?}",
            call.outcome
        );
    }
}
