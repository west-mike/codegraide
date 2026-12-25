#[path = "support/labeled.rs"]
mod labeled;
mod support;
use codegraide_analyzer_rust::{resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;

const SOURCE: &str = include_str!("fixtures/default_implementations.rs");

fn checked_source() -> String {
    SOURCE.replace("// @call unrelated", "// pending unrelated")
}

#[test]
fn checked_override_replaces_default_while_unmodeled_applicability_abstains() {
    let calls = labeled::check(&checked_source(), 3);
    {
        let owner = "corpus@bin::unrelated";
        let call = calls
            .resolutions
            .iter()
            .find(|call| {
                call.source.id.qualified_name == owner && call.reference.callee == "value.choose"
            })
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{owner}: {:?}",
            call.outcome
        );
    }
}

#[test]
#[should_panic(expected = "overridden")]
fn labeled_helper_rejects_inferred_when_exact_was_required() {
    labeled::check(
        &checked_source().replace(
            "overridden | value.choose | inferred",
            "overridden | value.choose | exact",
        ),
        2,
    );
}

#[test]
fn uncertain_override_cannot_suppress_default_uncertainty() {
    for case in ["implementation", "signature", "declaration"] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", SOURCE),
        ]);
        let file = &mut analysis.analyzers[0].files[0];
        let method = file
            .facts
            .symbols
            .iter()
            .find(|symbol| {
                symbol.qualified_name == "contracts::<crate::model::Overridden as Take>::choose"
            })
            .unwrap()
            .clone();
        match case {
            "implementation" => {
                file.facts
                    .type_implementations
                    .iter_mut()
                    .find(|implementation| implementation.target == "crate::model::Overridden")
                    .unwrap()
                    .complete = false
            }
            "signature" => {
                file.facts
                    .symbols
                    .iter_mut()
                    .find(|symbol| symbol.id == method.id)
                    .unwrap()
                    .callable_signature = None
            }
            "declaration" => file
                .facts
                .declaration_visibility
                .retain(|declaration| declaration.span != method.span),
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| {
                call.source.id.qualified_name == "corpus@bin::overridden"
                    && call.reference.callee == "value.choose"
            })
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn inherited_default_resolves_through_nested_implementation_aliases() {
    let source = checked_source().replace("impl Take for crate::model::Inherited {}", "mod nested { use super::Take; use crate::model::Inherited as Alias; impl Take for Alias {} }");
    labeled::check(&source, 3);
}

#[test]
fn incomplete_or_conflicting_inherited_evidence_does_not_create_a_target() {
    for case in [
        "missing",
        "partial-file",
        "incomplete",
        "members",
        "duplicate",
        "constraints",
        "method-constraints",
    ] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", SOURCE),
        ]);
        if case == "partial-file" {
            analysis.analyzers[0].files[0].status = codegraide_core::FileAnalysisStatus::Partial;
        }
        let facts = &mut analysis.analyzers[0].files[0].facts;
        let index = facts
            .type_implementations
            .iter()
            .position(|item| item.target == "crate::model::Inherited")
            .unwrap();
        match case {
            "missing" => {
                facts.type_implementations.remove(index);
            }
            "partial-file" => {}
            "incomplete" => facts.type_implementations[index].complete = false,
            "members" => facts.type_implementations[index].declared_methods = None,
            "duplicate" => facts
                .type_implementations
                .push(facts.type_implementations[index].clone()),
            "constraints" => {
                facts.type_implementations[index].constraints = Some("where Self: Unknown".into())
            }
            "method-constraints" => facts.generic_declarations.clear(),
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| {
                call.source.id.qualified_name == "corpus@bin::inherited"
                    && call.reference.callee == "value.choose"
            })
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn macro_member_inventory_cannot_be_treated_as_an_empty_implementation() {
    let source = SOURCE.replace("impl Take for crate::model::Inherited {}", "macro_rules! generated { () => { fn choose(self) -> u32 { 12 } }; } impl Take for crate::model::Inherited { generated!(); }")
        .replace("assert_eq!(inherited(model::Inherited), 9)", "assert_eq!(inherited(model::Inherited), 12)")
        .replace("// @call inherited", "// pending inherited").replace("// @call unrelated", "// pending unrelated");
    let calls = labeled::check(&source, 2);
    let call = calls
        .resolutions
        .iter()
        .find(|call| {
            call.source.id.qualified_name == "corpus@bin::inherited"
                && call.reference.callee == "value.choose"
        })
        .unwrap();
    assert!(matches!(call.outcome, CallResolutionOutcome::Unresolved(_)));
}

#[test]
fn shared_source_keeps_inherited_implementations_separate_per_cargo_target() {
    let (_directory, analysis) = support::project(&[
        (
            "Cargo.toml",
            "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n[lib]\npath='src/shared.rs'\n[[bin]]\nname='runner'\npath='src/shared.rs'\n",
        ),
        ("src/shared.rs", SOURCE),
    ]);
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut roots = std::collections::BTreeSet::new();
    for call in &calls.resolutions {
        if call.reference.callee != "value.choose" {
            continue;
        }
        let Some(root) = call.source.id.qualified_name.strip_suffix("::inherited") else {
            continue;
        };
        let CallResolutionOutcome::Inferred { target, .. } = &call.outcome else {
            panic!("{:?}", call.outcome)
        };
        assert_eq!(
            target.id.qualified_name,
            format!("{root}::contracts::Take::choose")
        );
        roots.insert(root.to_owned());
    }
    assert_eq!(roots.len(), 2);
}

#[test]
fn attributed_and_lexical_implementation_contexts_remain_unresolved() {
    let sources = [
        checked_source().replace("mod contracts {", "#[allow(dead_code)] mod contracts {"),
        checked_source().replace("impl Take for crate::model::Inherited {}", "")
            + "\nfn install() { use contracts::Take; impl Take for crate::model::Inherited {} }\n",
    ];
    for source in sources {
        let source = source.replace("// @call inherited", "// pending inherited");
        let calls = labeled::check(&source, 2);
        let call = calls
            .resolutions
            .iter()
            .find(|call| {
                call.source.id.qualified_name == "corpus@bin::inherited"
                    && call.reference.callee == "value.choose"
            })
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{:?}",
            call.outcome
        );
    }
}

#[test]
fn shadowed_sized_bound_does_not_claim_default_applicability() {
    let source = checked_source().replace("mod contracts {", "mod contracts { pub trait Sized: std::marker::Sized {} impl Sized for crate::model::Inherited {} impl Sized for crate::model::Overridden {} impl Sized for crate::model::Hidden {}")
        .replace("// @call inherited", "// pending inherited");
    let calls = labeled::check(&source, 2);
    let call = calls
        .resolutions
        .iter()
        .find(|call| {
            call.source.id.qualified_name == "corpus@bin::inherited"
                && call.reference.callee == "value.choose"
        })
        .unwrap();
    assert!(
        matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
        "{:?}",
        call.outcome
    );
}

#[test]
fn implementation_parent_inventory_must_be_complete_and_consistent() {
    let source = checked_source().replace("impl Take for crate::model::Inherited {}", "")
        + "\nmod installation { impl crate::contracts::Take for crate::model::Inherited {} }\n";
    labeled::check(&source, 3);
    for case in [
        "missing-symbol",
        "missing-visibility",
        "incomplete-visibility",
        "duplicate-visibility",
        "duplicate",
        "orphan",
    ] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", &source),
        ]);
        let facts = &mut analysis.analyzers[0].files[0].facts;
        let index = facts
            .symbols
            .iter()
            .position(|symbol| symbol.qualified_name == "installation")
            .unwrap();
        let parent = facts.symbols[index].clone();
        match case {
            "missing-symbol" => {
                facts.symbols.remove(index);
            }
            "missing-visibility" => facts
                .declaration_visibility
                .retain(|declaration| declaration.span != parent.span),
            "incomplete-visibility" => {
                facts
                    .declaration_visibility
                    .iter_mut()
                    .find(|declaration| declaration.span == parent.span)
                    .unwrap()
                    .complete = false
            }
            "duplicate-visibility" => {
                let declaration = facts
                    .declaration_visibility
                    .iter()
                    .find(|declaration| declaration.span == parent.span)
                    .unwrap()
                    .clone();
                facts.declaration_visibility.push(declaration);
            }
            "duplicate" => facts.symbols.push(parent),
            "orphan" => facts.symbols[index].parent_id = Some(parent.id),
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|call| {
                call.source.id.qualified_name == "corpus@bin::inherited"
                    && call.reference.callee == "value.choose"
            })
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn same_module_lookup_preserves_receiver_precedence() {
    let source = include_str!("fixtures/same_module_defaults.rs");
    labeled::check(source, 3);
    labeled::check(&source.replace("value.choose", "value.r#choose"), 3);
}

#[test]
fn lifetime_only_implementations_cover_independent_regions() {
    labeled::check(include_str!("fixtures/lifetime_implementations.rs"), 3);
}

#[test]
fn restricted_or_missing_lifetime_evidence_does_not_prove_universality() {
    let source = include_str!("fixtures/lifetime_implementations.rs");
    for case in [
        "fixed",
        "bound",
        "where",
        "repeated",
        "incomplete",
        "missing-declaration",
        "partial-declaration",
        "type-parameter",
    ] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", source),
        ]);
        let facts = &mut analysis.analyzers[0].files[0].facts;
        let name = if case == "repeated" { "Pair" } else { "Named" };
        let span = facts
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == name)
            .unwrap()
            .span;
        let implementation = facts
            .type_implementations
            .iter_mut()
            .find(|implementation| implementation.target.starts_with(name))
            .unwrap();
        match case {
            "fixed" => {
                implementation.target = "Named<'static>".into();
                implementation.parameters.clear();
            }
            "bound" => implementation.parameters = vec!["'a: 'static".into()],
            "where" => implementation.constraints = Some("where 'a: 'static".into()),
            "repeated" => {
                implementation.target = "Pair<'a, 'a>".into();
                implementation.parameters = vec!["'a".into()];
            }
            "incomplete" => implementation.complete = false,
            "missing-declaration" => facts
                .generic_declarations
                .retain(|declaration| declaration.span != span),
            "partial-declaration" => {
                facts
                    .generic_declarations
                    .iter_mut()
                    .find(|declaration| declaration.span == span)
                    .unwrap()
                    .complete = false
            }
            "type-parameter" => {
                facts
                    .generic_declarations
                    .iter_mut()
                    .find(|declaration| declaration.span == span)
                    .unwrap()
                    .parameters[0]
                    .kind = codegraide_core::GenericParameterKind::Type
            }
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let callee = if case == "repeated" {
            "pair.read"
        } else {
            "named.read"
        };
        let call = calls
            .resolutions
            .iter()
            .find(|call| call.reference.callee == callee)
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn mutable_bindings_enable_only_the_last_owned_receiver_step() {
    labeled::check(include_str!("fixtures/mutable_bindings.rs"), 3);
}

#[test]
fn missing_or_immutable_binding_evidence_cannot_enable_mutable_borrow() {
    let source = include_str!("fixtures/mutable_bindings.rs");
    for mutable in [None, Some(false)] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", source),
        ]);
        let facts = &mut analysis.analyzers[0].files[0].facts;
        for call in &mut facts.calls {
            if call.callee == "counter.bump" {
                assert_eq!(call.receiver_binding_mutable, Some(true));
                call.receiver_binding_mutable = mutable;
            }
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let checked: Vec<_> = calls
            .resolutions
            .iter()
            .filter(|call| call.reference.callee == "counter.bump")
            .collect();
        assert_eq!(checked.len(), 2);
        assert!(
            checked
                .iter()
                .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_))),
            "{mutable:?}: {checked:?}"
        );
    }
}

#[test]
fn binding_mutability_respects_shadowing_and_attributed_declarations() {
    let source = r#"
struct Value;
impl Value { fn read(&self) {} }
fn run(mut value: Value) {
    value.read();
    { let value = Value {}; value.read(); }
    value.read();
    #[allow(unused_mut)]
    // Attribute remains attached across comments.
    let mut attributed = Value {};
    attributed.read();
}
"#;
    let (_directory, analysis) = support::project(&[
        (
            "Cargo.toml",
            "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/lib.rs", source),
    ]);
    let calls = &analysis.analyzers[0].files[0].facts.calls;
    let flags: Vec<_> = calls
        .iter()
        .filter(|call| call.callee == "value.read")
        .map(|call| call.receiver_binding_mutable)
        .collect();
    assert_eq!(flags, vec![Some(true), Some(false), Some(true)]);
    let attributed = calls
        .iter()
        .find(|call| call.callee == "attributed.read")
        .unwrap();
    assert_eq!(attributed.receiver_binding_mutable, None);
}

#[test]
fn local_trait_methods_on_standard_types_precede_dereferenced_methods() {
    let original = include_str!("fixtures/external_trait_competition.rs");
    for import in [
        "use contracts::Trim;",
        "use contracts::Trim as Imported;",
        "use contracts::Trim as _;",
    ] {
        for (declaration, invocation) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut source = original.replace("use contracts::Trim;", import);
            if declaration {
                source = source.replace("fn trim", "fn r#trim");
            }
            if invocation {
                source = source.replace("value.trim", "value.r#trim");
            }
            let (directory, analysis) = support::project(&[
                (
                    "Cargo.toml",
                    "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
                ),
                ("src/main.rs", &source),
            ]);
            let run = std::process::Command::new("cargo")
                .args(["run", "--offline", "--quiet"])
                .current_dir(directory.path())
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let mutator = calls
                .resolutions
                .iter()
                .find(|call| call.reference.callee == "mutable.push_str")
                .unwrap();
            assert!(
                matches!(&mutator.outcome, CallResolutionOutcome::External(path) if path == "String::push_str")
            );
            let sites: Vec<_> = calls
                .resolutions
                .iter()
                .filter(|call| call.reference.callee.replace("r#", "") == "value.trim")
                .collect();
            assert_eq!(sites.len(), 3);
            for call in sites {
                if call.source.id.qualified_name == "corpus@bin::plain" {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::External(path) if path.replace("r#", "") == "String::trim")
                    );
                } else {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Inferred { target, .. } if target.id.qualified_name.replace("r#", "") == "corpus@bin::contracts::<String as Trim>::trim"),
                        "{:?}",
                        call.outcome
                    );
                }
            }
        }
    }
}

#[test]
fn external_nominal_dispatch_requires_complete_implementation_and_method_evidence() {
    for damage in [
        "implementation",
        "inventory",
        "missing",
        "signature",
        "constraint",
    ] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            (
                "src/main.rs",
                include_str!("fixtures/external_trait_competition.rs"),
            ),
        ]);
        let facts = &mut analysis.analyzers[0].files[0].facts;
        match damage {
            "implementation" | "inventory" => {
                let implementation = facts
                    .type_implementations
                    .iter_mut()
                    .find(|implementation| implementation.interface.as_deref() == Some("Trim"))
                    .unwrap();
                if damage == "implementation" {
                    implementation.complete = false;
                } else {
                    implementation.declared_methods = None;
                }
            }
            "missing" => facts
                .type_implementations
                .retain(|implementation| implementation.interface.as_deref() != Some("Trim")),
            "signature" | "constraint" => {
                let method = facts
                    .symbols
                    .iter_mut()
                    .find(|symbol| symbol.qualified_name == "contracts::<String as Trim>::trim")
                    .unwrap();
                if damage == "signature" {
                    method.callable_signature = None;
                } else {
                    method
                        .callable_signature
                        .as_mut()
                        .unwrap()
                        .display
                        .push_str(" where Self: Unknown");
                }
            }
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let selected: Vec<_> = calls
            .resolutions
            .iter()
            .filter(|call| {
                call.reference.callee == "value.trim"
                    && call.source.id.qualified_name != "corpus@bin::plain"
            })
            .collect();
        assert_eq!(selected.len(), 2);
        for call in selected {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{damage}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn owned_standard_members_preserve_the_selected_external_boundary() {
    let calls = labeled::check(include_str!("fixtures/owned_standard_boundaries.rs"), 4);
    let competing = calls
        .resolutions
        .iter()
        .find(|call| {
            call.source.id.qualified_name == "corpus@bin::competing"
                && call.reference.callee == "value.push"
        })
        .unwrap();
    assert!(
        matches!(&competing.outcome, CallResolutionOutcome::Unresolved(reason) if reason.contains("local trait method")),
        "{:?}",
        competing.outcome
    );
}

#[test]
fn unindexed_dependency_traits_cannot_be_reported_as_standard_methods() {
    let foreign = tempfile::tempdir().unwrap();
    std::fs::create_dir(foreign.path().join("src")).unwrap();
    std::fs::write(
        foreign.path().join("Cargo.toml"),
        "[package]\nname='foreign'\nversion='0.1.0'\nedition='2024'\n",
    )
    .unwrap();
    std::fs::write(foreign.path().join("src/lib.rs"), "pub trait Trim { fn trim(&self) -> &str; } impl Trim for String { fn trim(&self) -> &str { \"foreign\" } }").unwrap();
    for import in [
        "use foreign::Trim;",
        "use foreign::Trim as Renamed;",
        "use foreign::Trim as _;",
        "use foreign::*;",
    ] {
        for module_scope in [false, true] {
            let (outer, inner) = if module_scope {
                (import, "")
            } else {
                ("", import)
            };
            let source = format!(
                r#"
{outer}
fn borrowed(value: &String) -> &str {{ {inner} value.trim() }}
fn owned(value: String) -> String {{ {inner} value.trim().to_owned() }}
mod plain {{ pub fn run(value: &String) -> &str {{ value.trim() }} }}
fn main() {{
    assert_eq!(borrowed(&String::from("std")), "foreign");
    assert_eq!(owned(String::from("std")), "foreign");
    assert_eq!(plain::run(&String::from(" std ")), "std");
}}
"#
            );
            let manifest = format!(
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nforeign={{path={:?}}}\n",
                foreign.path()
            );
            let (directory, analysis) =
                support::project(&[("Cargo.toml", &manifest), ("src/main.rs", &source)]);
            let run = std::process::Command::new("cargo")
                .args(["run", "--offline", "--quiet"])
                .current_dir(directory.path())
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
            let dependencies = resolve_rust_dependencies(&analysis).unwrap();
            let calls = resolve_rust_calls(&analysis, &dependencies);
            let sites: Vec<_> = calls
                .resolutions
                .iter()
                .filter(|call| call.reference.callee == "value.trim")
                .collect();
            assert_eq!(sites.len(), 3);
            for call in sites {
                if call.source.id.qualified_name == "corpus@bin::plain::run" {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::External(path) if path == "String::trim")
                    );
                } else {
                    assert!(
                        matches!(&call.outcome, CallResolutionOutcome::Unresolved(_)),
                        "{import} {module_scope}: {:?}",
                        call.outcome
                    );
                }
            }
        }
    }
}

#[test]
fn macro_trait_members_cannot_be_treated_as_an_empty_trait() {
    let source = r#"
mod contracts {
    macro_rules! member { () => { fn trim(&self) -> &str; }; }
    pub trait Trim { member!(); }
    impl Trim for String { fn trim(&self) -> &str { "local" } }
    pub fn same(value: &String) -> &str { value.trim() }
}
fn imported(value: &String) -> &str { use contracts::Trim; value.trim() }
fn main() {
    assert_eq!(imported(&String::from("std")), "local");
    assert_eq!(contracts::same(&String::from("std")), "local");
}
"#;
    let calls = labeled::check(source, 0);
    let sites: Vec<_> = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "value.trim")
        .collect();
    assert_eq!(sites.len(), 2);
    for call in sites {
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{:?}",
            call.outcome
        );
    }
}

#[test]
fn trait_member_inventory_requires_matching_complete_records_and_symbols() {
    for damage in ["missing", "unknown", "conflicting", "span", "method"] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            (
                "src/main.rs",
                include_str!("fixtures/external_trait_competition.rs"),
            ),
        ]);
        let facts = &mut analysis.analyzers[0].files[0].facts;
        let index = facts
            .callable_member_inventories
            .iter()
            .position(|record| {
                record
                    .names
                    .as_ref()
                    .is_some_and(|names| names == &["trim"])
            })
            .unwrap();
        match damage {
            "missing" => {
                facts.callable_member_inventories.remove(index);
            }
            "unknown" => facts.callable_member_inventories[index].names = None,
            "conflicting" => {
                let mut duplicate = facts.callable_member_inventories[index].clone();
                duplicate.names = Some(Vec::new());
                facts.callable_member_inventories.push(duplicate);
            }
            "span" => facts.callable_member_inventories[index].span.end_byte -= 1,
            "method" => {
                facts
                    .symbols
                    .retain(|symbol| symbol.qualified_name != "contracts::Trim::trim");
                facts
                    .declarations
                    .retain(|symbol| symbol.qualified_name != "contracts::Trim::trim");
            }
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let sites: Vec<_> = calls
            .resolutions
            .iter()
            .filter(|call| {
                call.reference.callee == "value.trim"
                    && call.source.id.qualified_name != "corpus@bin::plain"
            })
            .collect();
        assert_eq!(sites.len(), 2);
        for call in sites {
            assert!(
                matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
                "{damage}: {:?}",
                call.outcome
            );
        }
    }
}

#[test]
fn trait_identity_is_independent_of_same_named_callable_values() {
    let original = include_str!("fixtures/trait_value_namespaces.rs");
    labeled::check(original, 2);
    for alias in ["Renamed", "r#Renamed"] {
        let source = original
            .replace(
                "use contracts::Trim;",
                &format!("use contracts::Trim as {alias};"),
            )
            .replace(
                "    Trim() // @call value | Trim |",
                &format!("    {alias}() // @call value | {alias} |"),
            );
        labeled::check(&source, 2);
    }
}

#[test]
fn type_lookup_passes_nearer_callable_values_and_parameters() {
    labeled::check(include_str!("fixtures/lexical_trait_namespaces.rs"), 5);
}

#[test]
fn standard_type_aliases_pass_callable_values_but_keep_type_shadows() {
    let source = include_str!("fixtures/standard_type_values.rs").replace(
        "// @call shadowed-std-copy-limit",
        "// pending shadowed-std-copy-limit",
    );
    let calls = labeled::check(&source, 5);
    let shadowed = calls
        .resolutions
        .iter()
        .find(|call| {
            call.source.id.qualified_name == "corpus@bin::shadow::run"
                && call.reference.callee == "value.read"
        })
        .unwrap();
    assert!(matches!(
        shadowed.outcome,
        CallResolutionOutcome::Unresolved(_)
    ));
}

#[test]
fn implicit_prelude_traits_pass_proven_callable_values() {
    labeled::check(include_str!("fixtures/implicit_trait_values.rs"), 4);
}

#[test]
fn attributed_values_remain_possible_implicit_trait_shadows() {
    let source = include_str!("fixtures/implicit_trait_values.rs")
        .replace("fn Copy()", "#[allow(non_snake_case)] fn Copy()")
        .replace(
            "pub #[allow(non_snake_case)]",
            "#[allow(non_snake_case)] pub",
        )
        .replace("// @call", "// pending");
    let calls = labeled::check(&source, 0);
    let reads: Vec<_> = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "value.read")
        .collect();
    assert_eq!(reads.len(), 2);
    assert!(
        reads
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}

#[test]
fn implementation_type_identity_passes_same_named_callable_values() {
    labeled::check(include_str!("fixtures/nominal_type_values.rs"), 2);
}

#[test]
fn receiver_type_paths_pass_same_named_callable_values() {
    labeled::check(include_str!("fixtures/receiver_type_values.rs"), 2);
}

#[test]
fn a_false_bound_excludes_regardless_of_unknown_bound_order() {
    labeled::check(include_str!("fixtures/bound_conjunction.rs"), 2);
}

#[test]
fn unknown_bounds_without_a_false_conjunct_remain_unknown() {
    let source = include_str!("fixtures/bound_conjunction.rs")
        .replace("&'a mut u8", "&'a u8")
        .replace("// @call", "// pending");
    let calls = labeled::check(&source, 0);
    let reads: Vec<_> = calls
        .resolutions
        .iter()
        .filter(|call| call.reference.callee == "value.read")
        .collect();
    assert_eq!(reads.len(), 2);
    assert!(
        reads
            .iter()
            .all(|call| matches!(call.outcome, CallResolutionOutcome::Unresolved(_)))
    );
}
