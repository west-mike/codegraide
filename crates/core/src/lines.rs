use std::fs;
use std::path::Path;

use crate::error::InventoryError;
use crate::inventory_model::RepositoryInventory;
use crate::line_counter::LineCounterRegistry;
use crate::source_model::FileCategory;

pub use crate::inventory_model::{LineCounts, RepositoryLineCounts};

impl RepositoryLineCounts {
    pub fn analyze(
        root: &Path,
        inventory: &RepositoryInventory,
        counters: &LineCounterRegistry,
    ) -> Result<Self, InventoryError> {
        let mut counts = Self::default();

        for category in FileCategory::ALL {
            for path in inventory.category_files(category) {
                let Some((language, counter)) = counters.counter_for_path(path) else {
                    counts.uncounted_files.push(path.clone());
                    continue;
                };

                let bytes = fs::read(root.join(path)).map_err(|error| {
                    InventoryError::io(
                        format!("could not read source file {}", path.display()),
                        error,
                    )
                })?;
                let file_counts = (counter.count)(&bytes);
                let physical_lines = bytes.split_inclusive(|byte| *byte == b'\n').count();
                let classified = file_counts
                    .source
                    .checked_add(file_counts.comment)
                    .and_then(|count| count.checked_add(file_counts.blank));
                if file_counts.files != 1
                    || file_counts.total != physical_lines
                    || classified != Some(file_counts.total)
                {
                    return Err(InventoryError::invalid_input(format!(
                        "line counter for {} returned inconsistent counts for {}",
                        language.as_str(),
                        path.display()
                    )));
                }

                counts
                    .counter_definitions
                    .entry(language.clone())
                    .or_insert_with(|| counter.definition.clone());
                counts.total.add(file_counts);
                counts
                    .by_language
                    .entry(language)
                    .or_default()
                    .add(file_counts);
            }
        }

        counts.uncounted_files.sort();
        counts.evaluated = true;
        Ok(counts)
    }
}
