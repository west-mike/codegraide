mod support;

use codegraide_analyzer_rust::{resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;

const MANIFEST: &str = "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n";

fn check(files: &[(&str, &str)], expected: &[Option<&str>], cargo: Option<&str>) {
    let (dir, analysis) = support::project(files);
    if let Some(command) = cargo {
        let output = std::process::Command::new("cargo")
            .args([command, "--offline", "--quiet", "-p", "app"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let deps = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &deps);
    let mut work: Vec<_> = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee.ends_with("work"))
        .collect();
    work.sort_by_key(|call| call.reference.span.start_byte);
    assert_eq!(work.len(), expected.len());
    for (call, target) in work.into_iter().zip(expected) {
        assert_eq!(
            call.reference.preprocessing_uncertain,
            target.is_none(),
            "{:?} {files:?}",
            call.source.id
        );
        match (&call.outcome, target) {
            (CallResolutionOutcome::Exact(found), Some(name)) => {
                assert_eq!(&found.id.qualified_name, name)
            }
            (CallResolutionOutcome::Unavailable(_), None) => {}
            _ => panic!("{:?}: {:?}", call.source.id, call.outcome),
        }
    }
}

#[test]
fn builtin_tests_keep_written_calls_including_closures() {
    let source = r#"
const SOURCE: &str = include_str!("lib.rs");
fn work() -> u8 { 1 }
#[test] fn plain() { let n = work(); assert_eq!(n, 1); assert!(!SOURCE.is_empty()); }
#[allow(unused)] #[ test ] fn nested() { let f = || work(); assert_eq!(f(), 1); }
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn local() { let n = super::work(); assert_eq!(n, 1); }
}
"#;
    check(
        &[("Cargo.toml", MANIFEST), ("src/lib.rs", source)],
        &[Some("app::work"); 3],
        Some("test"),
    );
}

#[test]
fn named_test_macro_can_replace_a_call_even_when_imported_later() {
    let manifest = format!("{MANIFEST}[dependencies]\nmacros={{path='macros'}}\n");
    let source = r#"
fn work() -> u8 { 1 }
fn hidden() -> u8 { 2 }
#[test] fn run() -> u8 { let f = || work(); f() }
use macros::{rewrite as r#test};
fn main() { assert_eq!(run(), 2); }
"#;
    check(
        &[
            ("Cargo.toml", &manifest),
            ("src/main.rs", source),
            (
                "macros/Cargo.toml",
                "[package]\nname='macros'\nversion='0.1.0'\nedition='2024'\n[lib]\nproc-macro=true\n",
            ),
            (
                "macros/src/lib.rs",
                r#"use proc_macro::TokenStream;
#[proc_macro_attribute] pub fn rewrite(_: TokenStream, item: TokenStream) -> TokenStream {
    item.to_string().replace("work", "hidden").parse().unwrap()
}"#,
            ),
        ],
        &[None],
        Some("run"),
    );
}

#[test]
fn uncertain_test_identity_or_other_rewrites_still_block_lookup() {
    let source = r#"
fn work() {}
mod named { use other::test; #[test] fn a(){ super::work(); } }
mod glob { use other::*; #[test] fn b(){ super::work(); } }
mod disabled { #![no_implicit_prelude] #[test] fn c(){ super::work(); } }
#[other::test] fn qualified(){ work(); }
#[test] #[other::rewrite] fn stacked(){ work(); }
#[test] fn inner(){ #[other::rewrite] { work(); } }
#[cfg_attr(any(), other::rewrite)] #[test] fn conditional(){ work(); }
#[test] fn separate(){ work(); }
"#;
    check(
        &[("Cargo.toml", MANIFEST), ("src/lib.rs", source)],
        &[None, None, None, None, None, None, None, Some("app::work")],
        None,
    );
}

#[test]
fn macro_imports_and_unknown_item_expansion_block_builtin_identity() {
    for prefix in [
        "#[macro_use] extern crate macros;",
        "use macros::test;",
        "use macros:: test;",
        "use macros::{test};",
        "use macros::rewrite as test;",
        "use macros::*;",
        "install_macros!();",
        "#![no_implicit_prelude]",
    ] {
        let source = format!("{prefix} fn work() {{}} #[test] fn run() {{ work(); }}");
        check(
            &[("Cargo.toml", MANIFEST), ("src/lib.rs", &source)],
            &[None],
            None,
        );
    }
}

#[test]
fn parent_glob_cannot_hide_an_imported_test_macro() {
    check(
        &[
            ("Cargo.toml", MANIFEST),
            (
                "src/lib.rs",
                "use macros::rewrite as test; fn work() {} #[cfg(test)] mod tests { use super::*; #[test] fn run() { super::work(); } }",
            ),
        ],
        &[None],
        None,
    );
}

#[test]
fn standalone_syntax_keeps_named_attribute_shadowing_local() {
    let source = r#"
fn work() {}
mod shadowed { #[test] fn a(){ super::work(); } use custom::run as test; }
mod ordinary { #[test] fn b(){ super::work(); } }
"#;
    let (_dir, analysis) = support::project(&[("src/lib.rs", source)]);
    let calls = &analysis.analyzers[0].files[0].facts.calls;
    assert_eq!(calls.len(), 2);
    assert!(calls[0].preprocessing_uncertain);
    assert!(!calls[1].preprocessing_uncertain);
}
