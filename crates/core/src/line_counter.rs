//! Language-independent physical-line accounting and explicit counter composition.
use std::collections::BTreeMap;
use std::path::Path;

use crate::classification::detect_language;
use crate::error::InventoryError;
use crate::inventory_model::{LineCounterDefinition, LineCounts};
use crate::source_model::LanguageId;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum LineKind {
    Source,
    Comment,
    Blank,
}

impl LineKind {
    /// Source takes precedence over comments on mixed lines.
    pub fn from_presence(source: bool, comment: bool) -> Self {
        match (source, comment) {
            (true, _) => Self::Source,
            (false, true) => Self::Comment,
            (false, false) => Self::Blank,
        }
    }
}

/// Calls a language-owned classifier once per physical line, including its newline.
/// The closure can retain lexical state across lines without exposing it to core.
pub fn count_physical_lines(
    bytes: &[u8],
    mut classify: impl FnMut(&[u8]) -> LineKind,
) -> LineCounts {
    let mut counts = LineCounts {
        files: 1,
        ..LineCounts::default()
    };
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        counts.total += 1;
        match classify(line) {
            LineKind::Source => counts.source += 1,
            LineKind::Comment => counts.comment += 1,
            LineKind::Blank => counts.blank += 1,
        }
    }
    counts
}

pub type FileLineCounter = fn(&[u8]) -> LineCounts;

#[derive(Debug, Clone)]
pub(crate) struct RegisteredCounter {
    pub count: FileLineCounter,
    pub definition: Option<LineCounterDefinition>,
}

/// No built-in syntax policies. Applications explicitly compose their counters.
#[derive(Debug, Clone, Default)]
pub struct LineCounterRegistry {
    counters: BTreeMap<LanguageId, RegisteredCounter>,
    extensions: BTreeMap<String, LanguageId>,
}

impl LineCounterRegistry {
    /// Install or replace a counter. Replacement is an explicit application choice.
    pub fn set_counter(&mut self, language: LanguageId, counter: FileLineCounter) {
        self.counters.insert(
            language,
            RegisteredCounter {
                count: counter,
                definition: None,
            },
        );
    }

    /// Install or replace a counter together with its caller-supplied definition.
    /// Metadata describes the supplied implementation; core does not certify it.
    pub fn set_defined_counter(
        &mut self,
        language: LanguageId,
        counter: FileLineCounter,
        definition: LineCounterDefinition,
    ) {
        self.counters.insert(
            language,
            RegisteredCounter {
                count: counter,
                definition: Some(definition),
            },
        );
    }

    /// Override recognition for a case-sensitive extension, including custom languages.
    pub fn set_extension(
        &mut self,
        extension: &str,
        language: LanguageId,
    ) -> Result<(), InventoryError> {
        if extension.is_empty() || extension.contains(['.', '/', '\\']) {
            return Err(InventoryError::invalid_input(format!(
                "invalid line-counter extension {extension:?}"
            )));
        }
        if !self.counters.contains_key(&language) {
            return Err(InventoryError::invalid_input(format!(
                "no line counter registered for {}",
                language.as_str()
            )));
        }
        self.extensions.insert(extension.to_owned(), language);
        Ok(())
    }

    pub(crate) fn counter_for_path(&self, path: &Path) -> Option<(LanguageId, &RegisteredCounter)> {
        let language = path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(|extension| self.extensions.get(extension))
            .cloned()
            .or_else(|| detect_language(path))?;
        self.counters
            .get(&language)
            .map(|counter| (language, counter))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_lines_preserve_state_and_empty_file_semantics() {
        assert_eq!(
            count_physical_lines(b"", |_| LineKind::Blank),
            LineCounts {
                files: 1,
                ..LineCounts::default()
            }
        );
        let mut lines = Vec::new();
        let counts = count_physical_lines(b"one\r\n\nlast", |line| {
            lines.push(line.to_vec());
            if line == b"\n" {
                LineKind::Blank
            } else {
                LineKind::Source
            }
        });
        assert_eq!(
            lines,
            [b"one\r\n".to_vec(), b"\n".to_vec(), b"last".to_vec()]
        );
        assert_eq!(
            (counts.files, counts.total, counts.source, counts.blank),
            (1, 3, 2, 1)
        );
    }

    #[test]
    fn unregistered_languages_have_no_implicit_syntax() {
        let mut registry = LineCounterRegistry::default();
        assert!(registry.counter_for_path(Path::new("main.rs")).is_none());
        assert!(
            registry
                .set_extension("odd", LanguageId::new("custom"))
                .is_err()
        );
        registry.set_counter(LanguageId::new("custom"), |bytes| {
            count_physical_lines(bytes, |_| LineKind::Comment)
        });
        registry
            .set_extension("odd", LanguageId::new("custom"))
            .unwrap();
        assert!(
            registry
                .set_extension(".bad", LanguageId::new("custom"))
                .is_err()
        );
        assert!(registry.counter_for_path(Path::new("main.ODD")).is_none());
        let (language, counter) = registry.counter_for_path(Path::new("main.odd")).unwrap();
        assert_eq!(language.as_str(), "custom");
        assert_eq!((counter.count)(b"anything\n").comment, 1);
    }
}
