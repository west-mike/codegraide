//! Inventory values without discovery, I/O, or report rendering.
use crate::source_model::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct LineCounts {
    pub files: usize,
    pub total: usize,
    pub source: usize,
    pub comment: usize,
    pub blank: usize,
}

impl LineCounts {
    pub(crate) fn add(&mut self, other: Self) {
        self.files += other.files;
        self.total += other.total;
        self.source += other.source;
        self.comment += other.comment;
        self.blank += other.blank;
    }
}

/// Caller-supplied identity of the lexical classification algorithm.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct LineCounterDefinition {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct RepositoryLineCounts {
    /// True after evaluating every inventoried file against the counter registry.
    pub evaluated: bool,
    /// Definitions for measured languages; None means the counter supplied none.
    pub counter_definitions: BTreeMap<LanguageId, Option<LineCounterDefinition>>,
    /// Relative paths skipped because the registry supplied no counter.
    pub uncounted_files: Vec<PathBuf>,
    pub total: LineCounts,
    pub by_language: BTreeMap<LanguageId, LineCounts>,
}

#[derive(Debug, Default)]
pub struct IgnoredInventory {
    pub files: Vec<PathBuf>,
    pub directories: Vec<PathBuf>,
    pub builtin_directories: Vec<PathBuf>,
    pub exact: bool,
}

impl IgnoredInventory {
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn directory_count(&self) -> usize {
        self.directories.len()
    }

    pub fn builtin_directory_count(&self) -> usize {
        self.builtin_directories.len()
    }
}

#[derive(Debug)]
pub struct RepositoryInventory {
    pub inventoried_files: usize,
    pub files_by_category: BTreeMap<FileCategory, Vec<PathBuf>>,
    pub files_by_language: BTreeMap<LanguageId, usize>,
    pub uncategorized_files_by_extension: BTreeMap<ExtensionId, usize>,
    pub line_counts: RepositoryLineCounts,
    pub ignored: IgnoredInventory,
    pub num_included_ignored_files: usize,
    pub diagnostics: Vec<InventoryDiagnostic>,
}

impl Default for RepositoryInventory {
    fn default() -> Self {
        let files_by_category = FileCategory::ALL
            .into_iter()
            .map(|category| (category, Vec::new()))
            .collect();

        Self {
            inventoried_files: 0,
            files_by_category,
            files_by_language: BTreeMap::new(),
            uncategorized_files_by_extension: BTreeMap::new(),
            line_counts: RepositoryLineCounts::default(),
            ignored: IgnoredInventory::default(),
            num_included_ignored_files: 0,
            diagnostics: Vec::new(),
        }
    }
}

impl RepositoryInventory {
    pub fn category_files(&self, category: FileCategory) -> &[PathBuf] {
        self.files_by_category
            .get(&category)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn category_count(&self, category: FileCategory) -> usize {
        self.category_files(category).len()
    }

    pub fn source_files(&self) -> usize {
        self.category_count(FileCategory::Source)
    }

    pub fn uncategorized_files(&self) -> usize {
        self.category_count(FileCategory::Uncategorized)
    }

    pub(crate) fn record_category_path(&mut self, category: FileCategory, path: PathBuf) {
        self.files_by_category
            .get_mut(&category)
            .expect("all fixed categories are initialized")
            .push(path);
    }

    pub(crate) fn validate_invariants(&self) {
        debug_assert_eq!(
            self.inventoried_files,
            self.files_by_category.values().map(Vec::len).sum::<usize>()
        );
        debug_assert_eq!(
            self.uncategorized_files(),
            self.uncategorized_files_by_extension
                .values()
                .sum::<usize>()
        );
        debug_assert_eq!(
            self.line_counts.total.source
                + self.line_counts.total.comment
                + self.line_counts.total.blank,
            self.line_counts.total.total
        );
        debug_assert_eq!(
            self.line_counts.total.files,
            self.line_counts
                .by_language
                .values()
                .map(|counts| counts.files)
                .sum::<usize>()
        );
        if self.line_counts.evaluated {
            debug_assert_eq!(
                self.line_counts.total.files + self.line_counts.uncounted_files.len(),
                self.inventoried_files
            );
        }
        debug_assert!(
            self.line_counts
                .counter_definitions
                .keys()
                .eq(self.line_counts.by_language.keys())
        );
        for counts in self.line_counts.by_language.values() {
            debug_assert_eq!(counts.source + counts.comment + counts.blank, counts.total);
        }
        for paths in self.files_by_category.values() {
            debug_assert!(paths.windows(2).all(|pair| pair[0] <= pair[1]));
            debug_assert!(paths.iter().all(|path| !path.is_absolute()));
        }
    }
}
