//! Compile/execute a fixture and check every labeled target and certainty.
use crate::support;
use codegraide_analyzer_rust::{RustCallResolution, resolve_rust_calls, resolve_rust_dependencies};
use codegraide_core::CallResolutionOutcome;

pub fn check(source: &str, expected: usize) -> RustCallResolution {
    let (directory, analysis) = support::project(&[
        (
            "Cargo.toml",
            "[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n",
        ),
        ("src/main.rs", source),
    ]);
    let output = std::process::Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dependencies = resolve_rust_dependencies(&analysis).unwrap();
    let calls = resolve_rust_calls(&analysis, &dependencies);
    let mut checked = 0;
    for call in &calls.resolutions {
        let line = source
            .lines()
            .nth(call.reference.span.start.line - 1)
            .unwrap();
        let Some((_, label)) = line.split_once("// @call ") else {
            continue;
        };
        let fields: Vec<_> = label.split('|').map(str::trim).collect();
        if fields[1] != call.reference.callee {
            continue;
        }
        let target = match &call.outcome {
            CallResolutionOutcome::Inferred { target, .. } if fields[2] == "inferred" => {
                target.id.qualified_name.as_str()
            }
            CallResolutionOutcome::Exact(target) if fields[2] == "exact" => {
                target.id.qualified_name.as_str()
            }
            CallResolutionOutcome::External(path) if fields[2] == "external" => path.as_str(),
            outcome => panic!("{label}: {outcome:?}"),
        };
        assert_eq!(target, fields[3]);
        checked += 1;
    }
    assert_eq!(checked, expected);
    calls
}
