//! Imported declaration evidence, independent of trait and method selection.
use crate::names::Lookup;
use codegraide_core::{CallReference, ProjectSymbol};

/// Resolve the first declaration group selected by type-namespace lookup. None means unknown evidence,
/// never an empty set of possible traits. Returned declarations borrow the index.
pub(crate) fn type_declarations<'a>(
    name: &str,
    lookup: &Lookup<'a>,
    source: &ProjectSymbol,
    call: &CallReference,
) -> Option<Vec<&'a ProjectSymbol>> {
    let query = crate::names::query(name, call);
    for path in lookup.expand_type(&query, source)? {
        if path.incomplete || path.unchecked || path.targets.len() > 1 {
            return None;
        }
        for name in path.targets {
            let indices = lookup.visible.indices(&name, source, &query);
            if indices.is_empty() {
                continue;
            }
            let items: Vec<_> = indices
                .into_iter()
                .map(|index| &lookup.visible.symbols[index])
                .collect();
            return items
                .iter()
                .all(|item| {
                    lookup.visible.scope_known(item)
                        && lookup.visible.declaration_complete(item)
                        && lookup.visible.unattributed_definition(item)
                })
                .then_some(items);
        }
    }
    None
}
