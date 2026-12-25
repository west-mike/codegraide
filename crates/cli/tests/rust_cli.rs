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
        "#![no_std]\nmod helper; pub fn run(x: bool) { if x { helper::work(); } }\n",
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
    let root = report["analyzers"][0]["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "src/lib.rs")
        .unwrap();
    assert_eq!(root["file_attributes"][0]["expression"], "#![no_std]");
    let visibility = root["declaration_visibility"].as_array().unwrap();
    assert_eq!(visibility.len(), 2);
    assert_eq!(visibility[0]["kind"], "inherited");
    assert_eq!(visibility[1]["kind"], "public");
    assert!(visibility[1]["restriction"].is_null());
    assert_eq!(visibility[1]["complete"], true);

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
    assert_eq!(report["definitions"]["call_references"], "rust-calls-v10");
    assert_eq!(
        report["definitions"]["call_resolution"],
        "rust-call-resolution-v93"
    );
}

#[test]
fn receiver_annotation_origin_survives_both_json_reports() {
    let directory = fixture();
    let source = "struct Worker; impl Worker { fn value(&self) {} } fn inspect(value: &Worker) { value.value(); }";
    std::fs::write(directory.path().join("src/lib.rs"), source).unwrap();
    fn find_call(value: &Value) -> Option<&Value> {
        if value.get("callee").and_then(Value::as_str) == Some("value.value") {
            return Some(value);
        }
        match value {
            Value::Array(values) => values.iter().find_map(find_call),
            Value::Object(values) => values.values().find_map(find_call),
            _ => None,
        }
    }
    for command in ["analyze", "calls"] {
        let output = run(directory.path(), &[command, "--format", "json"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let call = find_call(&report).expect("written receiver call evidence");
        let start = source.find("&Worker").unwrap();
        assert_eq!(call["receiver_type_hint"], "Worker");
        assert_eq!(call["receiver_type_spelling"], "&Worker");
        assert_eq!(call["receiver_type_span"]["start_byte"], start);
        assert_eq!(
            call["receiver_type_span"]["end_byte"],
            start + "&Worker".len()
        );
    }
}

#[test]
fn implementation_evidence_survives_analysis_json() {
    let directory = fixture();
    std::fs::write(
        directory.path().join("src/lib.rs"),
        "struct Buffer<T>(T); trait Read {} impl<T: Copy> Read for Buffer<T> where T: Send {}",
    )
    .unwrap();
    let output = run(directory.path(), &["analyze", "--format", "json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let implementation = report["analyzers"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|analyzer| analyzer["files"].as_array().unwrap())
        .flat_map(|file| file["type_implementations"].as_array().unwrap())
        .next()
        .expect("written implementation");
    assert_eq!(implementation["target"], "Buffer<T>");
    assert_eq!(implementation["interface"], "Read");
    assert_eq!(implementation["parameters"], serde_json::json!(["T: Copy"]));
    assert_eq!(implementation["constraints"], "where T: Send");
    assert_eq!(implementation["complete"], true);
}

#[test]
fn generic_declarations_survive_analysis_json() {
    let directory = fixture();
    std::fs::write(
        directory.path().join("src/lib.rs"),
        "struct Buffer<T: Copy = u8, const N: usize = 4> where T: Send { values: [T; N] }",
    )
    .unwrap();
    let output = run(directory.path(), &["analyze", "--format", "json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let declaration = report["analyzers"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|analyzer| analyzer["files"].as_array().unwrap())
        .flat_map(|file| file["generic_declarations"].as_array().unwrap())
        .next()
        .expect("generic declaration");
    assert_eq!(declaration["parameters"][0]["kind"], "type");
    assert_eq!(declaration["parameters"][0]["name"], "T");
    assert_eq!(declaration["parameters"][0]["bounds"], ": Copy");
    assert_eq!(declaration["parameters"][0]["default"], "u8");
    assert_eq!(declaration["parameters"][1]["kind"], "value");
    assert_eq!(declaration["parameters"][1]["type_spelling"], "usize");
    assert_eq!(declaration["parameters"][1]["default"], "4");
    assert_eq!(declaration["constraints"], "where T: Send");
    assert_eq!(declaration["complete"], true);
    assert_eq!(declaration["span"]["start"]["line"], 1);
}

#[test]
fn syntax_json_preserves_empty_and_unavailable_implementation_methods() {
    let directory = fixture();
    std::fs::write(
        directory.path().join("src/lib.rs"),
        include_str!("../../analyzers/rust/tests/fixtures/implementation_members.rs"),
    )
    .unwrap();
    let output = run(directory.path(), &["analyze", "--format", "json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["report_schema_version"], "0.13.0");
    let implementations: std::collections::BTreeMap<_, _> = report["analyzers"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|analyzer| analyzer["files"].as_array().unwrap())
        .flat_map(|file| file["type_implementations"].as_array().unwrap())
        .map(|implementation| {
            assert_eq!(implementation["header_stable"], true);
            (
                implementation["target"].as_str().unwrap(),
                implementation["declared_methods"].clone(),
            )
        })
        .collect();
    assert_eq!(implementations["Empty"], serde_json::json!([]));
    assert_eq!(implementations["Explicit"], serde_json::json!(["choose"]));
    assert_eq!(implementations["Generated"], Value::Null);
}

#[test]
fn binding_mutability_survives_both_json_reports() {
    fn flags(value: &Value, result: &mut std::collections::BTreeMap<String, Value>) {
        if let Some(callee) = value.get("callee").and_then(Value::as_str) {
            if callee.ends_with(".read") {
                assert!(value.get("receiver_binding_mutable").is_some());
                result.insert(callee.into(), value["receiver_binding_mutable"].clone());
            }
        }
        match value {
            Value::Array(values) => {
                for value in values {
                    flags(value, result);
                }
            }
            Value::Object(values) => {
                for value in values.values() {
                    flags(value, result);
                }
            }
            _ => {}
        }
    }
    let directory = fixture();
    std::fs::write(
        directory.path().join("src/lib.rs"),
        r#"
struct Item;
impl Item { fn read(&self) {} }
fn inspect(mut mutable: Item, immutable: Item) {
    mutable.read(); immutable.read();
    #[allow(unused_mut)] let mut unknown = Item {};
    unknown.read();
}
"#,
    )
    .unwrap();
    for command in ["analyze", "calls"] {
        let output = run(directory.path(), &[command, "--format", "json"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let mut found = std::collections::BTreeMap::new();
        flags(&report, &mut found);
        assert_eq!(found.get("mutable.read"), Some(&Value::Bool(true)));
        assert_eq!(found.get("immutable.read"), Some(&Value::Bool(false)));
        assert_eq!(found.get("unknown.read"), Some(&Value::Null));
    }
}

#[test]
fn trait_member_json_distinguishes_empty_known_and_unknown_enumeration() {
    let directory = fixture();
    std::fs::write(directory.path().join("src/lib.rs"), "trait Empty {}\ntrait Known { fn read(&self); }\ntrait Generated { members!(); }\ntrait Inherited: Known {}\n").unwrap();
    let output = run(directory.path(), &["analyze", "--format", "json"]);
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let records: Vec<_> = report["analyzers"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|analyzer| analyzer["files"].as_array().unwrap())
        .flat_map(|file| file["callable_member_inventories"].as_array().unwrap())
        .map(|record| record["names"].clone())
        .collect();
    assert_eq!(
        records,
        vec![
            serde_json::json!([]),
            serde_json::json!(["read"]),
            Value::Null,
            Value::Null
        ]
    );
}
