//! Documentation coverage data and pure arithmetic, independent of evaluation.
use crate::analyzer::{DocumentationAudience, DocumentationStatus, FileAnalysisStatus, SymbolKind};
use crate::source_model::{LanguageId, SourceSpan};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const DOCUMENTATION_COVERAGE_DEFINITION_VERSION: &str = "documentation-coverage-v1";

pub use crate::analyzer::{DocumentationDefinition, DocumentationEligibility};

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum DocumentationCoverageStatus {
    Disabled,
    NotApplicable,
    Complete,
    Partial,
}

impl DocumentationCoverageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::NotApplicable => "not-applicable",
            Self::Complete => "complete",
            Self::Partial => "partial",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct DocumentationCounts {
    pub eligible: usize,
    pub documented: usize,
    pub missing: usize,
    pub unavailable: usize,
}

impl DocumentationCounts {
    pub fn measured(self) -> usize {
        self.documented + self.missing
    }

    pub fn coverage_basis_points(self) -> Option<u16> {
        let measured = self.measured();
        (measured > 0).then(|| ((self.documented * 10_000) / measured) as u16)
    }

    pub(crate) fn record(&mut self, status: DocumentationStatus) {
        self.eligible += 1;
        match status {
            DocumentationStatus::Documented => self.documented += 1,
            DocumentationStatus::Missing => self.missing += 1,
            DocumentationStatus::Unavailable => self.unavailable += 1,
        }
    }

    pub(crate) fn add(&mut self, other: Self) {
        self.eligible += other.eligible;
        self.documented += other.documented;
        self.missing += other.missing;
        self.unavailable += other.unavailable;
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DocumentationSymbol {
    pub path: PathBuf,
    pub symbol_id: String,
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub span: SourceSpan,
    pub docstring_span: Option<SourceSpan>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DocumentationFileCoverage {
    pub path: PathBuf,
    pub status: FileAnalysisStatus,
    pub counts: DocumentationCounts,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DocumentationCoverage {
    pub definition: Option<DocumentationDefinition>,
    pub language: Option<LanguageId>,
    pub definition_version: &'static str,
    pub status: DocumentationCoverageStatus,
    pub applicable_files: usize,
    pub skipped_test_files: usize,
    pub unsupported_selected_files: usize,
    pub counts: DocumentationCounts,
    pub by_audience: BTreeMap<DocumentationAudience, DocumentationCounts>,
    pub by_kind: BTreeMap<SymbolKind, DocumentationCounts>,
    pub files: Vec<DocumentationFileCoverage>,
    pub missing_symbols: Vec<DocumentationSymbol>,
    pub unavailable_symbols: Vec<DocumentationSymbol>,
}

impl DocumentationCoverage {
    pub fn disabled(_selected_files: &[PathBuf]) -> Self {
        Self {
            definition: None,
            language: None,
            definition_version: DOCUMENTATION_COVERAGE_DEFINITION_VERSION,
            status: DocumentationCoverageStatus::Disabled,
            applicable_files: 0,
            skipped_test_files: 0,
            unsupported_selected_files: 0,
            counts: DocumentationCounts::default(),
            by_kind: BTreeMap::new(),
            by_audience: BTreeMap::new(),
            files: Vec::new(),
            missing_symbols: Vec::new(),
            unavailable_symbols: Vec::new(),
        }
    }

    pub fn threshold_is_met(&self, threshold_percent: u8) -> Option<bool> {
        if self.status != DocumentationCoverageStatus::Complete
            || self.counts.measured() == 0
            || self.counts.unavailable > 0
        {
            return None;
        }
        Some(
            self.counts.documented * 100 >= usize::from(threshold_percent) * self.counts.measured(),
        )
    }
}
