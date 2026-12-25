//! Completed repository results, separate from discovery and orchestration.
use crate::analysis_model::AnalyzerRun;
use crate::analyzer::AnalysisDiagnostic;
use crate::documentation_model::DocumentationCoverage;
use crate::review_model::ReviewEvaluation;
use crate::source_model::LanguageId;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum AnalysisTargetKind {
    Directory,
    File,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AnalysisSelection {
    pub root: PathBuf,
    pub target_kind: AnalysisTargetKind,
    pub match_patterns: Vec<String>,
    pub selected_files: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct RepositoryAnalysis {
    pub selection: AnalysisSelection,
    pub inventoried_files: usize,
    pub inventory_languages: BTreeMap<LanguageId, usize>,
    pub inventory_only_languages: BTreeMap<LanguageId, usize>,
    pub analyzers: Vec<AnalyzerRun>,
    pub diagnostics: Vec<AnalysisDiagnostic>,
    pub documentation_coverage: DocumentationCoverage,
    pub review: ReviewEvaluation,
}
