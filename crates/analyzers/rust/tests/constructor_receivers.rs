#[path = "support/labeled.rs"]
mod labeled;
mod support;
use codegraide_analyzer_rust::{resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;
const SOURCE: &str = include_str!("fixtures/constructor_receivers.rs");

#[test]
fn constructed_receivers_preserve_reference_layers_and_trait_precedence() {
    let calls = labeled::check(SOURCE, 7);
    let nested = calls
        .resolutions
        .iter()
        .find(|c| {
            c.source.id.qualified_name == "corpus@bin::nested" && c.reference.callee == "local.read"
        })
        .unwrap();
    assert!(
        matches!(nested.outcome, CallResolutionOutcome::Unresolved(_)),
        "{:?}",
        nested.outcome
    );
    assert_eq!(
        nested.reference.receiver_type_spelling.as_deref(),
        Some("&&Value")
    );
}

#[test]
fn local_receiver_requires_spelling_and_origin_evidence() {
    for case in ["missing-spelling", "missing-origin", "mismatched-spelling"] {
        let (_directory, mut analysis) = support::project(&[
            (
                "Cargo.toml",
                "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
            ),
            ("src/main.rs", SOURCE),
        ]);
        let file = &mut analysis.analyzers[0].files[0];
        for call in &mut file.facts.calls {
            if SOURCE
                .lines()
                .nth(call.span.start.line - 1)
                .unwrap()
                .contains("@call plain |")
            {
                match case {
                    "missing-spelling" => call.receiver_type_spelling = None,
                    "missing-origin" => call.receiver_type_span = None,
                    "mismatched-spelling" => call.receiver_type_spelling = Some("Unrelated".into()),
                    _ => unreachable!(),
                }
            }
        }
        let dependencies = resolve_rust_dependencies(&analysis).unwrap();
        let calls = resolve_rust_calls(&analysis, &dependencies);
        let call = calls
            .resolutions
            .iter()
            .find(|c| {
                c.source.id.qualified_name == "corpus@bin::plain"
                    && c.reference.callee == "local.read"
            })
            .unwrap();
        assert!(
            matches!(call.outcome, CallResolutionOutcome::Unresolved(_)),
            "{case}: {:?}",
            call.outcome
        );
    }
}
