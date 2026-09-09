use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};
fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codegraide"))
        .arg(args[0])
        .arg(root)
        .args(&args[1..])
        .output()
        .unwrap()
}
fn fixture() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("src")).unwrap();
    std::fs::write(
        d.path().join("Cargo.toml"),
        "[package]\nname='demo'\nversion='0.1.0'\n",
    )
    .unwrap();
    std::fs::write(
        d.path().join("src/lib.rs"),
        "mod helper; pub fn run(x: bool) { if x { helper::work(); } }\n",
    )
    .unwrap();
    std::fs::write(d.path().join("src/helper.rs"), "pub fn work() {}\n").unwrap();
    d
}
#[test]
fn rust_gates_docs_and_all_graph_formats_share_analysis() {
    let d = fixture();
    let output = run(
        d.path(),
        &[
            "analyze",
            "--format",
            "json",
            "--gate",
            "--complexity-review-at",
            "2",
            "--complexity-block-at",
            "2",
        ],
    );
    assert_eq!(output.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report.to_string().contains("rust-cyclomatic-complexity-v1"));
    let output = run(
        d.path(),
        &[
            "comments",
            "--format",
            "json",
            "--gate",
            "--documentation-review-below",
            "100",
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for command in ["calls", "dependencies"] {
        for format in ["json", "mermaid", "dot", "terminal"] {
            let output = run(
                d.path(),
                &[command, "--language", "rust", "--format", format],
            );
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(!output.stdout.is_empty());
        }
        let destination = d.path().join(format!("{command}-graph"));
        let output = run(
            d.path(),
            &[
                command,
                "--language",
                "rust",
                "--format",
                "html",
                "--output",
                destination.to_str().unwrap(),
            ],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(if command == "calls" {
            destination.is_file()
        } else {
            destination.join("index.html").exists()
        });
    }
    let architecture = d.path().join("architecture.json");
    std::fs::write(&architecture, r#"{"architecture_schema_version":"0.1.0","groups":[{"id":"domain","name":"Domain","path_globs":["src/**"]}]}"#).unwrap();
    let output = run(
        d.path(),
        &[
            "calls",
            "--language",
            "rust",
            "--architecture",
            architecture.to_str().unwrap(),
            "--format",
            "json",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        report["architecture_groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "domain")
    );
    assert_eq!(
        report["definitions"]["call_resolution"],
        "rust-call-resolution-v1"
    );
}
