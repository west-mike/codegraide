use codegraide_core::*;
use std::path::PathBuf;

fn run(path: &str, language: &str, documentation: bool) -> AnalyzerRun {
    AnalyzerRun {
        descriptor: AnalyzerDescriptor {
            documentation: None,
            id: "application-analyzer".into(),
            language: LanguageId::new(language),
            version: "1".into(),
            level: AnalysisLevel::Syntax,
            capabilities: if documentation {
                [AnalyzerCapability::Documentation].into_iter().collect()
            } else {
                Default::default()
            },
            grammar: None,
            queries: vec![],
            measurements: vec![],
            limitations: vec![],
        },
        counts: LanguageAnalysisCounts {
            analyzed: 1,
            successful: 1,
            partial: 0,
            failed: 0,
        },
        files: vec![FileAnalysis {
            path: PathBuf::from(path),
            status: FileAnalysisStatus::Successful,
            diagnostics: vec![],
            facts: AnalysisFacts::default(),
        }],
    }
}

fn unsupported(paths: &[&str], runs: &[AnalyzerRun]) -> usize {
    let paths = paths.iter().map(PathBuf::from).collect::<Vec<_>>();
    evaluate_documentation_coverage(true, false, &paths, runs).unsupported_selected_files
}

#[test]
fn actual_capability_overrides_builtin_and_unknown_extensions() {
    for path in ["sample.py", "sample.toy"] {
        for supported in [false, true] {
            assert_eq!(
                unsupported(&[path], &[run(path, "application-language", supported)]),
                usize::from(!supported),
                "{path}, documentation={supported}"
            );
        }
    }
}

#[test]
fn capabilities_are_per_file_and_merge_without_order_dependence() {
    for reversed in [false, true] {
        let mut runs = vec![
            run("first.toy", "toy", true),
            run("second.toy", "toy", false),
        ];
        if reversed {
            runs.reverse();
        }
        assert_eq!(unsupported(&["first.toy", "second.toy"], &runs), 1);
        runs.push(run("second.toy", "toy", true));
        assert_eq!(unsupported(&["first.toy", "second.toy"], &runs), 0);
    }
}

#[test]
fn unanalyzed_files_keep_builtin_recognition_as_fallback() {
    assert_eq!(
        unsupported(&["sample.py", "sample.toy", "README.md"], &[]),
        1
    );
    assert_eq!(
        unsupported(&["sample.py"], &[run("other.py", "python", true)]),
        0
    );
    assert_eq!(
        unsupported(
            &["sample.py"],
            &[
                run("sample.py", "python", false),
                run("other.py", "python", true)
            ]
        ),
        1
    );
}
