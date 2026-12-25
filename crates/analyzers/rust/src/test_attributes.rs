//! A bare #[test] can also be a procedural attribute imported as `test`.
//! Decide once per lexical module and Cargo root, including closure bodies.
use codegraide_core::{AnalysisFacts, ImportScope, SourceSpan, SymbolId, SymbolKind};
use std::collections::{BTreeMap, BTreeSet};

/// Named imports apply throughout the module, even before the use statement.
/// Preserve this evidence in standalone syntax reports as well as call graphs.
pub(crate) fn mark_named_imports(facts: &mut AnalysisFacts) {
    let shadowed: BTreeSet<_> = facts
        .dependencies
        .iter()
        .filter_map(|dep| dep.as_import())
        .filter(|import| !import.wildcard && import.context.scope == ImportScope::Module)
        .filter(|import| {
            let name = import
                .alias
                .as_deref()
                .or_else(|| import.module.as_deref()?.rsplit("::").next());
            name.is_none_or(|name| crate::paths::may_name(name, "test"))
        })
        .map(|import| import.enclosing_symbol.as_ref())
        .collect();
    if shadowed.is_empty() {
        return;
    }
    let blocked = uncertain_bodies(facts, |parent| shadowed.contains(&parent));
    for call in &mut facts.calls {
        call.preprocessing_uncertain |= blocked
            .iter()
            .any(|span| crate::scopes::contains(*span, call.span));
    }
}

pub(crate) fn uncertain_bodies(
    facts: &AnalysisFacts,
    blocked: impl Fn(Option<&SymbolId>) -> bool,
) -> Vec<SourceSpan> {
    let mut modules = BTreeMap::new();
    let mut uncertain = Vec::new();
    for symbol in &facts.symbols {
        if symbol.kind != SymbolKind::Function
            || !symbol
                .decorators
                .iter()
                .any(|a| crate::attributes::bare_test(&a.expression))
        {
            continue;
        }
        let parent = symbol.parent_id.as_ref();
        if *modules.entry(parent).or_insert_with(|| blocked(parent)) {
            uncertain.push(symbol.span);
        }
    }
    uncertain
}
