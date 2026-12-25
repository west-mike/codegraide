//! Trait identity and caller availability over owned name/import evidence.
use crate::imports::ImportIndex;
use crate::local_imports::LocalImports;
use crate::prelude::PreludeIndex;
use crate::scopes::VisibleSymbols;
use codegraide_core::{CallReference, ProjectSymbol, SymbolKind};
use std::collections::BTreeSet;

pub(crate) struct TraitVisibility<'a> {
    pub visible: &'a VisibleSymbols<'a>,
    pub bindings: &'a ImportIndex,
    pub prelude: &'a PreludeIndex,
    pub local_imports: &'a LocalImports,
}

#[derive(Clone, Copy)]
pub(crate) enum TraitIdentity<'a> {
    Local(&'a ProjectSymbol),
    StandardDefault,
}
impl TraitIdentity<'_> {
    pub(crate) fn same(self, other: Self) -> bool {
        match (self, other) {
            (Self::Local(left), Self::Local(right)) => left.id == right.id,
            (Self::StandardDefault, Self::StandardDefault) => true,
            _ => false,
        }
    }
}

impl TraitVisibility<'_> {
    /// A visible local trait method blocks an unchecked external member boundary.
    /// Presence is evidence of a possible competitor, not proof of applicability.
    pub fn has_local_method(
        &self,
        method: &str,
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> bool {
        self.visible.method_indices(method).iter().any(|&index| {
            let method = &self.visible.symbols[index];
            let Some((owner, _)) = method.id.qualified_name.rsplit_once("::") else {
                return false;
            };
            self.visible
                .by_name
                .get(owner)
                .into_iter()
                .flatten()
                .any(|&index| {
                    let interface = &self.visible.symbols[index];
                    interface.id.kind == SymbolKind::Trait
                        && self.available(TraitIdentity::Local(interface), source, call)
                })
        })
    }

    /// Unknown imported item kinds and incomplete visible trait inventories cannot
    /// establish absence of a competing method.
    pub fn has_unknown_trait_evidence(&self, source: &ProjectSymbol, call: &CallReference) -> bool {
        let Some(context) = source.language_module.as_deref() else {
            return true;
        };
        if self.visible.symbols.iter().any(|symbol| {
            symbol.id.kind == SymbolKind::Trait
                && self.available(TraitIdentity::Local(symbol), source, call)
                && !self.members_known(symbol)
        }) {
            return true;
        }
        if self.bindings.has_wildcard(context) {
            return true;
        }
        self.bindings
            .names(context)
            .chain(self.local_imports.names(source, call))
            .any(|name| {
                crate::imported_items::type_declarations(name, &self.names(), source, call)
                    .is_none_or(|items| {
                        items.iter().any(|item| {
                            item.id.kind == SymbolKind::Trait && !self.members_known(item)
                        })
                    })
            })
    }

    fn members_known(&self, interface: &ProjectSymbol) -> bool {
        self.visible
            .callable_members(interface)
            .is_some_and(|names| {
                names.iter().all(|name| {
                    self.visible.method_indices(name).iter().any(|&index| {
                        self.visible.symbols[index]
                            .id
                            .qualified_name
                            .rsplit_once("::")
                            .is_some_and(|(owner, _)| owner == interface.id.qualified_name)
                    })
                })
            })
    }

    pub fn names(&self) -> crate::names::Lookup<'_> {
        crate::names::Lookup {
            visible: self.visible,
            bindings: self.bindings,
            prelude: self.prelude,
            local_imports: self.local_imports,
        }
    }

    pub fn is_write(&self, name: &str, source: &ProjectSymbol, call: &CallReference) -> bool {
        self.names()
            .matches_standard_type(name, &["std::io::Write"], source, call)
    }

    pub fn unique_trait(
        &self,
        name: &str,
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> Option<&ProjectSymbol> {
        let query = crate::names::query(name, call);
        self.select(self.names().expand_type(&query, source)?, source, &query)
    }

    fn select(
        &self,
        expanded: Vec<crate::imports::ExpandedPaths>,
        source: &ProjectSymbol,
        query: &CallReference,
    ) -> Option<&ProjectSymbol> {
        for paths in expanded {
            if paths.incomplete || paths.targets.len() > 1 {
                return None;
            }
            let candidates = paths
                .targets
                .iter()
                .flat_map(|path| self.visible.indices(path, source, query))
                // Written callable values do not occupy Rust's type namespace.
                // Keep other kinds so competing type declarations remain uncertain.
                .filter(|&index| {
                    crate::namespaces::may_occupy_type_namespace(
                        self.visible.symbols[index].id.kind,
                    )
                })
                .collect::<Vec<_>>();
            if candidates.is_empty() {
                continue;
            }
            let [index] = candidates.as_slice() else {
                return None;
            };
            let target = &self.visible.symbols[*index];
            return (target.id.kind == SymbolKind::Trait
                && self.visible.scope_known(target)
                && self.visible.declaration_complete(target))
            .then_some(target);
        }
        None
    }

    pub fn is_sized(&self, name: &str, source: &ProjectSymbol, call: &CallReference) -> bool {
        self.is_implicit_trait(name, "Sized", source, call)
            || self.names().matches_standard_type(
                name,
                &["std::marker::Sized", "core::marker::Sized"],
                source,
                call,
            )
    }

    pub fn is_copy(&self, name: &str, source: &ProjectSymbol, call: &CallReference) -> bool {
        self.is_implicit_trait(name, "Copy", source, call)
            || self.names().matches_standard_type(
                name,
                &["std::marker::Copy", "core::marker::Copy"],
                source,
                call,
            )
    }

    /// The prelude's Copy identity is valid only in the absence of shadowing.
    fn is_implicit_trait(
        &self,
        name: &str,
        expected: &str,
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> bool {
        let Some(context) = source.language_module.as_deref() else {
            return false;
        };
        if name != expected
            || self.visible.type_parameter_may_shadow(source, expected)
            || !self.prelude.implicit_names_enabled(context)
            || self.bindings.has_wildcard(context)
        {
            return false;
        }
        let query = crate::names::query(name, call);
        !self.names().type_name_may_exist(&query, source)
    }

    fn identity(
        &self,
        name: &str,
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> Option<TraitIdentity<'_>> {
        if self.is_implicit_trait(name, "Default", source, call)
            || self.names().matches_standard_type(
                name,
                &["std::default::Default", "core::default::Default"],
                source,
                call,
            )
        {
            Some(TraitIdentity::StandardDefault)
        } else {
            self.unique_trait(name, source, call)
                .map(TraitIdentity::Local)
        }
    }

    pub fn implemented_trait(
        &self,
        target: &ProjectSymbol,
        call: &CallReference,
    ) -> Option<TraitIdentity<'_>> {
        let implementation = self.visible.implementation(target)?;
        let mut declaration = call.clone();
        declaration.span = implementation.span;
        self.identity(implementation.interface.as_deref()?, target, &declaration)
    }

    pub fn available(
        &self,
        interface: TraitIdentity<'_>,
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> bool {
        let direct = match interface {
            TraitIdentity::Local(symbol) => symbol
                .id
                .qualified_name
                .rsplit("::")
                .next()
                .unwrap_or_default(),
            TraitIdentity::StandardDefault => "Default",
        };
        if self
            .identity(direct, source, call)
            .is_some_and(|target| target.same(interface))
        {
            return true;
        }
        let Some(context) = source.language_module.as_deref() else {
            return false;
        };
        let names = self
            .bindings
            .names(context)
            .chain(self.local_imports.names(source, call))
            .filter(|name| *name != direct)
            .collect::<BTreeSet<_>>();
        names.into_iter().any(|name| {
            self.identity(name, source, call)
                .is_some_and(|target| target.same(interface))
        })
    }
}
