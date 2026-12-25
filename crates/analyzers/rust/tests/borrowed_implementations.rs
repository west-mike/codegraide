#[path = "support/labeled.rs"]
mod labeled;
mod support;
use codegraide_analyzer_rust::{resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;

const SOURCE: &str = include_str!("fixtures/borrowed_implementations.rs");

#[test]
fn borrowed_methods_follow_type_and_initial_receiver_evidence() {
    let calls = labeled::check(SOURCE, 6);
    let adjusted = calls
        .resolutions
        .iter()
        .find(|c| c.reference.callee == "value.adjusted")
        .unwrap();
    assert!(
        matches!(adjusted.outcome, CallResolutionOutcome::Unresolved(_)),
        "{:?}",
        adjusted.outcome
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
            .find(|s| s.qualified_name == "behavior::Renamed::read")
            .unwrap()
            .clone();
        match case {
            "implementation" => {
                file.facts
                    .type_implementations
                    .iter_mut()
                    .find(|i| i.target == "Renamed")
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
