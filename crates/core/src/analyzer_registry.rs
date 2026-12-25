//! Analyzer composition and file dispatch, independent of normalized facts.
use crate::analyzer::{AnalysisInput, AnalyzerDescriptor, FileAnalysis, LanguageAnalyzer};
use crate::source_model::LanguageId;
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
pub struct AnalyzerRegistry {
    extensions: BTreeMap<String, LanguageId>,
    analyzers: BTreeMap<LanguageId, Box<dyn LanguageAnalyzer>>,
}

impl AnalyzerRegistry {
    pub fn new() -> Self {
        Self {
            analyzers: BTreeMap::new(),
            extensions: BTreeMap::new(),
        }
    }

    pub fn register(
        &mut self,
        analyzer: Box<dyn LanguageAnalyzer>,
    ) -> Result<(), AnalyzerRegistryError> {
        let language = analyzer.descriptor().language.clone();
        if self.analyzers.contains_key(&language) {
            return Err(AnalyzerRegistryError::DuplicateLanguage(language));
        }

        self.analyzers.insert(language, analyzer);
        Ok(())
    }

    /// Associate a case-sensitive extension with a registered analyzer. This
    /// supports application-defined languages without editing core recognition.
    pub fn register_extension(
        &mut self,
        extension: &str,
        language: LanguageId,
    ) -> Result<(), AnalyzerRegistryError> {
        if extension.is_empty() || extension.contains(['.', '/', '\\']) {
            return Err(AnalyzerRegistryError::InvalidExtension(extension.into()));
        }
        if !self.analyzers.contains_key(&language) {
            return Err(AnalyzerRegistryError::UnavailableLanguage(language));
        }
        if self.extensions.contains_key(extension) {
            return Err(AnalyzerRegistryError::DuplicateExtension(extension.into()));
        }
        self.extensions.insert(extension.into(), language);
        Ok(())
    }

    pub fn language_for_path(&self, path: &Path) -> Option<LanguageId> {
        path.extension()
            .and_then(|extension| extension.to_str())
            .and_then(|extension| self.extensions.get(extension))
            .cloned()
            .or_else(|| crate::classification::detect_language(path))
    }

    pub fn analyzer_for(&self, language: &LanguageId) -> bool {
        self.analyzers.contains_key(language)
    }

    pub fn descriptor_for(&self, language: &LanguageId) -> Option<&AnalyzerDescriptor> {
        self.analyzers
            .get(language)
            .map(|analyzer| analyzer.descriptor())
    }

    pub fn analyze(
        &mut self,
        language: &LanguageId,
        input: AnalysisInput<'_>,
    ) -> Option<FileAnalysis> {
        self.analyzers
            .get_mut(language)
            .map(|analyzer| analyzer.analyze(input))
    }

    pub fn repository_diagnostics(
        &self,
        language: &LanguageId,
        files: &[FileAnalysis],
    ) -> Vec<crate::analyzer::AnalysisDiagnostic> {
        self.analyzers
            .get(language)
            .map_or_else(Vec::new, |analyzer| analyzer.repository_diagnostics(files))
    }

    pub fn descriptors(&self) -> impl Iterator<Item = &AnalyzerDescriptor> {
        self.analyzers
            .values()
            .map(|analyzer| analyzer.descriptor())
    }
}

impl Default for AnalyzerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum AnalyzerRegistryError {
    DuplicateLanguage(LanguageId),
    UnavailableLanguage(LanguageId),
    InvalidExtension(String),
    DuplicateExtension(String),
}

impl fmt::Display for AnalyzerRegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnavailableLanguage(language) => write!(
                formatter,
                "no analyzer registered for {}",
                language.as_str()
            ),
            Self::InvalidExtension(extension) => write!(
                formatter,
                "invalid file extension {extension:?}; use the extension without a dot"
            ),
            Self::DuplicateExtension(extension) => {
                write!(formatter, "extension {extension:?} is already registered")
            }
            Self::DuplicateLanguage(language) => {
                write!(
                    formatter,
                    "analyzer already registered for {}",
                    language.as_str()
                )
            }
        }
    }
}

impl std::error::Error for AnalyzerRegistryError {}
