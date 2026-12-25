mod support;
use codegraide_analyzer_rust::{resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;

#[test]
fn trait_self_uses_checked_implementation_identity_and_inherent_precedence() {
    let template = "trait Touch { fn touch() -> u8; fn run() -> u8; }
impl<T> Touch for noise::Foreign<T> {
    fn touch() -> u8 { 3 }
    fn run() -> u8 { Self::touch() }
}
fn main() { assert_eq!(<noise::Foreign<u8> as Touch>::run(), 3); }";
    for case in [
        "qualified",
        "imported",
        "inherent",
        "shadowed",
        "closure",
        "alias",
    ] {
        let source = match case {
            "imported" => format!(
                "use noise::Foreign as Value;\n{}",
                template.replace("noise::Foreign", "Value")
            ),
            "inherent" => template.replace("::run(), 3", "::run(), 4"),
            "closure" => template.replace(
                "{ Self::touch() }",
                "{ let call = || Self::touch(); call() }",
            ),
            "shadowed" => format!("mod noise {{ pub struct Foreign<T>(pub T); }}\n{template}"),
            "alias" => format!(
                "type Value<T> = noise::Foreign<T>;\n{}",
                template.replace("noise::Foreign", "Value")
            ),
            _ => template.to_owned(),
        };
        let foreign = if matches!(case, "inherent" | "shadowed") {
            "pub struct Foreign<T>(pub T); impl<T> Foreign<T> { pub fn touch() -> u8 { 4 } }"
        } else {
            "pub struct Foreign<T>(pub T);"
        };
        let calls = checked_workspace(&source, foreign);
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "Self::touch")
            .unwrap();
        if case == "alias" {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{case}: {:?}",
                call.outcome
            );
            continue;
        }
        let CallResolutionOutcome::Exact(target) = &call.outcome else {
            panic!("{case}: {:?}", call.outcome);
        };
        let expected = if case == "inherent" {
            "noise::Foreign::touch"
        } else if case == "imported" {
            "app@bin::<Value as Touch>::touch"
        } else {
            "app@bin::<noise::Foreign as Touch>::touch"
        };
        assert_eq!(target.id.qualified_name, expected, "{case}");
    }
}

#[test]
fn self_constructors_resolve_from_stable_enclosing_implementation_facts() {
    let template = "trait Make { fn make() -> Self; }
impl Make for noise::Foreign<u8> { fn make() -> Self { Self(3) } }
fn main() { assert_eq!(<noise::Foreign<u8> as Make>::make().0, 3); }";
    for case in [
        "qualified",
        "imported",
        "closure",
        "lint",
        "conditional",
        "alias",
    ] {
        let source = match case {
            "imported" => format!(
                "use noise::Foreign as Value;\n{}",
                template.replace("noise::Foreign", "Value")
            ),
            "closure" => template.replace("{ Self(3) }", "{ let build = || Self(3); build() }"),
            "lint" => template.replace("impl Make", "#[allow(dead_code)] impl Make"),
            "conditional" => template.replace("impl Make", "#[cfg_attr(any(), unused)] impl Make"),
            "alias" => format!(
                "type Value<T> = noise::Foreign<T>;\n{}",
                template.replace("noise::Foreign", "Value")
            ),
            _ => template.to_owned(),
        };
        let calls = checked_workspace(&source, "pub struct Foreign<T>(pub T);");
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == "Self")
            .unwrap();
        if case == "conditional" {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unavailable(_)),
                "{case}: {:?}",
                call.outcome
            );
        } else if case == "alias" {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{case}: {:?}",
                call.outcome
            );
        } else {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "noise::Foreign"),
                "{case}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn rewritten_implementation_cannot_prove_any_self_identity() {
    let sources = [
        "struct Other(u8); struct Value(u8); trait Make { fn make() -> Self; }
#[fixture_macros::rewrite] impl Make for Other { fn make() -> Self { Self(3) } }
fn main() { assert_eq!(Value::make().0, 3); }",
        "struct Other; struct Value;
#[fixture_macros::rewrite] impl Other { fn work() -> u8 { 3 } fn run() -> u8 { Self::work() } }
fn main() { assert_eq!(Value::run(), 3); }",
        "struct Other; struct Value;
#[fixture_macros::rewrite] impl Other { fn work() -> u8 { 3 } fn run() -> u8 { let call = || Self::work(); call() } }
fn main() { assert_eq!(Value::run(), 3); }",
        "struct Other; struct Value;
#[fixture_macros::rewrite] impl Other { fn work(&self) -> u8 { 3 } fn run(&self) -> u8 { self.work() } }
fn main() { assert_eq!(Value.run(), 3); }",
        "struct Other; struct Value; trait Work { fn work() -> u8; fn run() -> u8; }
#[fixture_macros::rewrite] impl Work for Other { fn work() -> u8 { 3 } fn run() -> u8 { Self::work() } }
fn main() { assert_eq!(Value::run(), 3); }",
        "enum Other { Number(u8) } enum Value { Number(u8) }
#[fixture_macros::rewrite] impl Other { fn run() -> Self { Self::Number(3) } }
fn main() { assert!(matches!(Value::run(), Value::Number(3))); }",
    ];
    for (case, source) in sources.iter().enumerate() {
        let calls = checked_macro(source);
        let affected: Vec<_> = calls
            .resolutions
            .iter()
            .filter(|call| {
                call.reference.callee == "Self"
                    || call.reference.callee.starts_with("Self::")
                    || call.reference.callee == "self.work"
            })
            .collect();
        assert_eq!(affected.len(), 1, "case {case}");
        assert!(
            matches!(affected[0].outcome, CallResolutionOutcome::Unavailable(_)),
            "case {case}: {:?}",
            affected[0].outcome
        );
    }
    let calls = checked_macro(
        "struct Other; #[allow(dead_code)] impl Other { fn work() -> u8 { 3 } fn run() -> u8 { Self::work() } } fn main() { assert_eq!(Other::run(), 3); }",
    );
    let call = calls
        .resolutions
        .iter()
        .find(|call| call.reference.callee == "Self::work")
        .unwrap();
    assert!(
        matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "app@bin::Other::work"),
        "{:?}",
        call.outcome
    );
}

#[test]
fn selected_targets_need_identity_evidence_after_every_lookup_route() {
    let template = "struct Value;
impl Value { #[fixture_macros::rename] fn work() -> u8 { 1 } fn run() -> u8 { Self::work() } }
trait Work { fn work() -> u8 { 2 } } impl Work for Value {}
fn main() { assert_eq!(Value::run(), 2); }";
    for case in ["self", "qualified", "receiver", "free", "lint"] {
        let source = match case {
            "qualified" => template.replace("Self::work()", "Value::work()"),
            "receiver" => "struct Value; impl Value { #[fixture_macros::rename] fn work(&self) -> u8 { 1 } } trait Work { fn work(&self) -> u8 { 2 } } impl Work for Value {} fn run(value: &Value) -> u8 { value.work() } fn main() { assert_eq!(run(&Value), 2); }".to_owned(),
            "free" => "mod upstream { pub fn work() -> u8 { 2 } } use upstream::*; #[fixture_macros::rename] fn work() -> u8 { 1 } fn run() -> u8 { work() } fn main() { assert_eq!(run(), 2); }".to_owned(),
            "lint" => template.replace("#[fixture_macros::rename]", "#[allow(dead_code)]").replace("::run(), 2", "::run(), 1"),
            _ => template.to_owned(),
        };
        let calls = checked_macro(&source);
        let callee = match case {
            "qualified" => "Value::work",
            "receiver" => "value.work",
            "free" => "work",
            _ => "Self::work",
        };
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == callee)
            .unwrap_or_else(|| panic!("{case}: missing {callee}"));
        if case == "lint" {
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "app@bin::Value::work"),
                "{case}: {:?}",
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
fn derive_can_add_items_without_replacing_the_selected_constructor() {
    let calls = checked_macro(
        "#[derive(fixture_macros::Append)] struct Record(u8); fn build() -> Record { Record(3) } fn main() { assert_eq!(build().0, 3); assert_eq!(generated(), 7); }",
    );
    let call = calls
        .resolutions
        .iter()
        .find(|call| call.reference.callee == "Record")
        .unwrap();
    assert!(
        matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "app@bin::Record"),
        "{:?}",
        call.outcome
    );
}

#[test]
fn rewritten_call_bodies_are_unavailable_before_target_lookup() {
    for (case, body, expected) in [
        (
            "function",
            "#[fixture_macros::rename] fn run() -> u8 { work() }",
            2,
        ),
        (
            "closure",
            "#[fixture_macros::rename] fn run() -> u8 { let f = || work(); f() }",
            2,
        ),
        (
            "module",
            "#[fixture_macros::rename] mod caller { pub fn run() -> u8 { super::work() } } use caller::run;",
            2,
        ),
        (
            "implementation",
            "struct Value; #[fixture_macros::rename] impl Value { fn run() -> u8 { work() } } fn run() -> u8 { Value::run() }",
            2,
        ),
        ("lint", "#[allow(dead_code)] fn run() -> u8 { work() }", 1),
    ] {
        let source = format!(
            "fn work() -> u8 {{ 1 }} fn hidden() -> u8 {{ 2 }} {body} fn main() {{ assert_eq!(run(), {expected}); }}"
        );
        let calls = checked_macro(&source);
        let call = calls
            .resolutions
            .iter()
            .find(|call| matches!(call.reference.callee.as_str(), "work" | "super::work"))
            .unwrap();
        if case == "lint" {
            assert!(!call.reference.preprocessing_uncertain);
            assert!(
                matches!(&call.outcome, CallResolutionOutcome::Exact(target) if target.id.qualified_name == "app@bin::work")
            );
        } else {
            assert!(call.reference.preprocessing_uncertain, "{case}");
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unavailable(_)),
                "{case}: {:?}",
                call.outcome
            );
        }
    }
}

fn checked_macro(source: &str) -> codegraide_analyzer_rust::RustCallResolution {
    checked_project(&[
        (
            "Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nfixture_macros={path='macros'}\n",
        ),
        ("src/main.rs", source),
        (
            "macros/Cargo.toml",
            "[package]\nname='fixture_macros'\nversion='0.1.0'\nedition='2024'\n[lib]\nproc-macro=true\n",
        ),
        (
            "macros/src/lib.rs",
            "use proc_macro::TokenStream; #[proc_macro_attribute] pub fn rewrite(_: TokenStream, item: TokenStream) -> TokenStream { item.to_string().replace(\"Other\", \"Value\").parse().unwrap() } #[proc_macro_attribute] pub fn rename(_: TokenStream, item: TokenStream) -> TokenStream { item.to_string().replace(\"work\", \"hidden\").parse().unwrap() } #[proc_macro_derive(Append)] pub fn append(_: TokenStream) -> TokenStream { \"fn generated() -> u8 { 7 }\".parse().unwrap() }",
        ),
    ])
}

fn checked_workspace(source: &str, foreign: &str) -> codegraide_analyzer_rust::RustCallResolution {
    checked_project(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers=['app','noise']\nresolver='2'\n",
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
        ("noise/src/lib.rs", foreign),
    ])
}

fn checked_project(files: &[(&str, &str)]) -> codegraide_analyzer_rust::RustCallResolution {
    let (directory, analysis) = support::project(files);
    let output = std::process::Command::new("cargo")
        .args(["run", "--offline", "--quiet", "-p", "app"])
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    resolve_rust_calls(&analysis, &dependencies)
}
