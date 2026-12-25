//! Rust namespace exclusions over owned symbol kinds, without name lookup.
use codegraide_core::SymbolKind;

/// Written callable values cannot identify types. Retain all other kinds as
/// candidates: this exclusion alone does not prove that a declaration is a trait.
pub(crate) fn may_occupy_type_namespace(kind: SymbolKind) -> bool {
    !kind.is_callable()
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum LookupNamespace {
    Any,
    Type,
}
