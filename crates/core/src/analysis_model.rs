//! Shared analyzer results, independent of execution and policy evaluation.
use crate::analyzer::{AnalyzerDescriptor, FileAnalysis, FileAnalysisStatus};
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct LanguageAnalysisCounts {
    pub analyzed: usize,
    pub successful: usize,
    pub partial: usize,
    pub failed: usize,
}

impl LanguageAnalysisCounts {
    pub(crate) fn record(&mut self, status: FileAnalysisStatus) {
        self.analyzed += 1;
        match status {
            FileAnalysisStatus::Successful => self.successful += 1,
            FileAnalysisStatus::Partial => self.partial += 1,
            FileAnalysisStatus::Failed => self.failed += 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AnalyzerRun {
    pub descriptor: AnalyzerDescriptor,
    pub counts: LanguageAnalysisCounts,
    pub files: Vec<FileAnalysis>,
}
