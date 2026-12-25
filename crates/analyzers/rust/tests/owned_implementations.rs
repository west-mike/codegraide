#[path = "support/labeled.rs"]
mod labeled;
mod support;
use codegraide_analyzer_rust::{resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;

const SOURCE: &str = include_str!("fixtures/owned_implementations.rs");

#[test]
fn owned_receivers_check_trait_precedence_at_the_call_site() {
    let calls = labeled::check(SOURCE, 8);
    let defaulted = calls
        .resolutions
        .iter()
        .find(|c| {
            c.source.id.qualified_name == "corpus@bin::defaulted"
                && c.reference.callee == "value.choose"
        })
        .unwrap();
    assert!(
        matches!(defaulted.outcome, CallResolutionOutcome::Inferred { .. }),
        "{:?}",
        defaulted.outcome
    );
}

#[test]
fn uncertain_inherent_evidence_does_not_create_a_target() {
    for case in ["implementation", "declaration", "signature", "competing"] {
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
            .find(|s| s.qualified_name == "behavior::Borrow::read")
            .unwrap()
            .clone();
        match case {
            "implementation" => {
                file.facts
                    .type_implementations
                    .iter_mut()
                    .find(|i| i.target == "Borrow")
                    .unwrap()
                    .complete = false
            }
            "declaration" => file
                .facts
                .declaration_visibility
                .retain(|d| d.span != method.span),
            "signature" => {
                file.facts
                    .symbols
                    .iter_mut()
                    .find(|s| s.id == method.id)
                    .unwrap()
                    .callable_signature = None
            }
            "competing" => file.facts.symbols.push(method),
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|c| c.reference.callee == "value.read")
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}

#[test]
fn uncertain_earlier_trait_does_not_fall_through_to_borrowed_inherent_method() {
    for case in [
        "missing-implementation",
        "incomplete-implementation",
        "missing-declaration",
        "missing-signature",
    ] {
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
            .find(|s| s.qualified_name == "contracts::<crate::model::Priority as Consume>::choose")
            .unwrap()
            .clone();
        match case {
            "missing-implementation" => file
                .facts
                .type_implementations
                .retain(|i| i.target != "crate::model::Priority"),
            "incomplete-implementation" => {
                file.facts
                    .type_implementations
                    .iter_mut()
                    .find(|i| i.target == "crate::model::Priority")
                    .unwrap()
                    .complete = false
            }
            "missing-declaration" => file
                .facts
                .declaration_visibility
                .retain(|d| d.span != method.span),
            "missing-signature" => {
                file.facts
                    .symbols
                    .iter_mut()
                    .find(|s| s.id == method.id)
                    .unwrap()
                    .callable_signature = None
            }
            _ => unreachable!(),
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|c| {
                c.source.id.qualified_name == "corpus@bin::earlier"
                    && c.reference.callee == "value.choose"
            })
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}
