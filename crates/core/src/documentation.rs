use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::analysis_model::AnalyzerRun;
use crate::analyzer::{AnalyzerCapability, DocumentationStatus, FileAnalysisStatus};
use crate::classification::detect_language;

pub use crate::documentation_model::{
    DOCUMENTATION_COVERAGE_DEFINITION_VERSION, DocumentationCounts, DocumentationCoverage,
    DocumentationCoverageStatus, DocumentationDefinition, DocumentationEligibility,
    DocumentationFileCoverage, DocumentationSymbol,
};

pub fn evaluate_documentation_coverage(
    enabled: bool,
    include_tests: bool,
    selected_files: &[PathBuf],
    analyzers: &[AnalyzerRun],
) -> DocumentationCoverage {
    if !enabled {
        return DocumentationCoverage::disabled(selected_files);
    }

    let definitions = analyzers
        .iter()
        .filter(|run| !run.files.is_empty())
        .filter(|run| {
            run.descriptor
                .capabilities
                .contains(&AnalyzerCapability::Documentation)
        })
        .filter_map(|run| {
            run.descriptor
                .documentation
                .map(|definition| (definition, run.descriptor.language.clone()))
        })
        .collect::<Vec<_>>();
    let sole_definition = (definitions.len() == 1).then(|| definitions[0].clone());
    let mut coverage = DocumentationCoverage {
        definition: sole_definition.as_ref().map(|(definition, _)| *definition),
        language: sole_definition
            .as_ref()
            .map(|(_, language)| language.clone()),
        definition_version: sole_definition.as_ref().map_or(
            DOCUMENTATION_COVERAGE_DEFINITION_VERSION,
            |(definition, _)| definition.version,
        ),
        status: DocumentationCoverageStatus::NotApplicable,
        applicable_files: 0,
        skipped_test_files: 0,
        unsupported_selected_files: unsupported_documentation_files(selected_files, analyzers),
        counts: DocumentationCounts::default(),
        by_kind: BTreeMap::new(),
        by_audience: BTreeMap::new(),
        files: Vec::new(),
        missing_symbols: Vec::new(),
        unavailable_symbols: Vec::new(),
    };
    let mut incomplete = definitions.len() != 1;

    for run in analyzers.iter().filter(|run| {
        run.descriptor
            .capabilities
            .contains(&AnalyzerCapability::Documentation)
    }) {
        for file in &run.files {
            let Some(eligibility) = &file.facts.documentation_eligibility else {
                coverage.applicable_files += 1;
                incomplete = true;
                continue;
            };
            for symbol in file
                .facts
                .symbols
                .iter()
                .filter(|symbol| eligibility.symbols.contains(&symbol.id))
            {
                let audience = eligibility
                    .audiences
                    .get(&symbol.id)
                    .copied()
                    .unwrap_or(crate::analyzer::DocumentationAudience::Unclassified);
                coverage.by_audience.entry(audience).or_default().record(
                    symbol
                        .documentation
                        .as_ref()
                        .map_or(DocumentationStatus::Unavailable, |doc| doc.status),
                );
            }
            if !include_tests && eligibility.is_test {
                coverage.skipped_test_files += 1;
                continue;
            }
            coverage.applicable_files += 1;
            incomplete |= file.status != FileAnalysisStatus::Successful;
            let mut file_counts = DocumentationCounts::default();
            for symbol in file
                .facts
                .symbols
                .iter()
                .filter(|symbol| eligibility.symbols.contains(&symbol.id))
            {
                if !include_tests
                    && eligibility.audiences.get(&symbol.id)
                        == Some(&crate::analyzer::DocumentationAudience::Test)
                {
                    continue;
                }
                let documentation = symbol.documentation.as_ref();
                let status = documentation
                    .map(|documentation| documentation.status)
                    .unwrap_or(DocumentationStatus::Unavailable);
                file_counts.record(status);
                coverage
                    .by_kind
                    .entry(symbol.kind)
                    .or_default()
                    .record(status);
                let evidence = DocumentationSymbol {
                    path: file.path.clone(),
                    symbol_id: symbol.id.as_str().to_owned(),
                    qualified_name: symbol.qualified_name.clone(),
                    kind: symbol.kind,
                    span: symbol.span,
                    docstring_span: documentation.and_then(|documentation| documentation.span),
                    reason: documentation
                        .and_then(|documentation| documentation.reason.clone())
                        .or_else(|| {
                            documentation
                                .is_none()
                                .then(|| "documentation fact is unavailable".to_owned())
                        }),
                };
                match status {
                    DocumentationStatus::Missing => coverage.missing_symbols.push(evidence),
                    DocumentationStatus::Unavailable => {
                        incomplete = true;
                        coverage.unavailable_symbols.push(evidence);
                    }
                    DocumentationStatus::Documented => {}
                }
            }
            // An invalid eligibility ID must never make an incomplete metric pass.
            let expected = eligibility
                .symbols
                .iter()
                .filter(|id| {
                    include_tests
                        || eligibility.audiences.get(*id)
                            != Some(&crate::analyzer::DocumentationAudience::Test)
                })
                .count();
            incomplete |= file_counts.eligible != expected;
            coverage.counts.add(file_counts);
            coverage.files.push(DocumentationFileCoverage {
                path: file.path.clone(),
                status: file.status,
                counts: file_counts,
            });
        }
    }

    coverage.status = if coverage.applicable_files == 0 {
        DocumentationCoverageStatus::NotApplicable
    } else if incomplete {
        DocumentationCoverageStatus::Partial
    } else {
        DocumentationCoverageStatus::Complete
    };
    coverage
        .files
        .sort_by(|left, right| left.path.cmp(&right.path));
    coverage.missing_symbols.sort_by(documentation_symbol_order);
    coverage
        .unavailable_symbols
        .sort_by(documentation_symbol_order);
    coverage
}

// Analyzer evidence is authoritative for a file, including application-defined
// languages and extension overrides. Recognition is only a fallback without facts.
fn unsupported_documentation_files(selected_files: &[PathBuf], analyzers: &[AnalyzerRun]) -> usize {
    let mut file_support = BTreeMap::new();
    let mut documentation_languages = BTreeSet::new();
    for run in analyzers {
        let supported = run
            .descriptor
            .capabilities
            .contains(&AnalyzerCapability::Documentation);
        if supported {
            documentation_languages.insert(&run.descriptor.language);
        }
        for file in &run.files {
            file_support
                .entry(file.path.as_path())
                .and_modify(|available| *available |= supported)
                .or_insert(supported);
        }
    }
    selected_files
        .iter()
        .filter(|path| {
            file_support.get(path.as_path()).map_or_else(
                || {
                    detect_language(path)
                        .is_some_and(|language| !documentation_languages.contains(&language))
                },
                |supported| !supported,
            )
        })
        .count()
}

fn documentation_symbol_order(
    left: &DocumentationSymbol,
    right: &DocumentationSymbol,
) -> std::cmp::Ordering {
    left.path
        .cmp(&right.path)
        .then_with(|| left.span.start_byte.cmp(&right.span.start_byte))
        .then_with(|| left.symbol_id.cmp(&right.symbol_id))
}
