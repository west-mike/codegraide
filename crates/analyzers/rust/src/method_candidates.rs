//! Method candidates from owned implementation and visibility evidence.
use crate::implementation_patterns::{Applicability, Application};
use crate::paths::{expand_path, qualify};
use crate::scopes::VisibleSymbols;
use codegraide_core::{CallReference, ProjectSymbol};

pub(crate) struct Search<'a> {
    pub ty: crate::nominal::Nominal<'a>,
    pub source: &'a ProjectSymbol,
    pub call: &'a CallReference,
    pub names: crate::names::Lookup<'a>,
    pub application: Application<'a>,
    pub traits: Option<&'a crate::trait_visibility::TraitVisibility<'a>>,
}

impl Search<'_> {
    pub fn paths(&self, method: &str) -> Result<Vec<String>, &'static str> {
        let found = self.inherent(method)?;
        Ok(found
            .into_iter()
            .map(|index| self.names.visible.symbols[index].id.qualified_name.clone())
            .collect())
    }

    pub fn inherent(&self, method: &str) -> Result<Vec<usize>, &'static str> {
        let found = self.candidates(method, false)?;
        if found.len() > 1 {
            return Err("Multiple inherent methods require implementation applicability evidence");
        }
        Ok(found)
    }

    pub fn interfaces(&self, method: &str) -> Result<Vec<usize>, &'static str> {
        self.candidates(method, true)
    }

    fn matches_implementation(
        &self,
        target: &ProjectSymbol,
        implementation: &codegraide_core::TypeImplementation,
    ) -> Result<bool, &'static str> {
        match self.ty {
            crate::nominal::Nominal::Local(ty) => self.matches_local(target, implementation, ty),
            crate::nominal::Nominal::Standard(standard) => {
                self.matches_standard(target, implementation, standard)
            }
        }
    }

    fn matches_local(
        &self,
        target: &ProjectSymbol,
        implementation: &codegraide_core::TypeImplementation,
        ty: &ProjectSymbol,
    ) -> Result<bool, &'static str> {
        Ok(local_type(&self.names, target, implementation, self.call)?
            .is_some_and(|index| self.names.visible.symbols[index].id == ty.id))
    }

    fn matches_standard(
        &self,
        target: &ProjectSymbol,
        implementation: &codegraide_core::TypeImplementation,
        standard: crate::nominal::StandardType,
    ) -> Result<bool, &'static str> {
        let traits = self
            .traits
            .ok_or("External nominal matching requires name and trait evidence")?;
        let interface = traits
            .implemented_trait(target, self.call)
            .ok_or("External implementation trait identity is unknown")?;
        if !traits.available(interface, self.source, self.call) {
            return Ok(false);
        }
        let mut query = crate::names::query(&implementation.target, self.call);
        query.form = codegraide_core::CallForm::Qualified;
        query.span = implementation.span;
        let paths = self
            .names
            .expand_type(&query, target)
            .ok_or("External implementation type identity is unknown")?;
        for path in paths {
            if path.incomplete || path.unchecked || path.targets.len() > 1 {
                return Err("External implementation type identity is incomplete or competing");
            }
            for name in &path.targets {
                let local = self.names.visible.indices(name, target, &query);
                if !local.is_empty() {
                    return if local.iter().all(|&i| {
                        matches!(
                            self.names.visible.symbols[i].id.kind,
                            codegraide_core::SymbolKind::Struct
                                | codegraide_core::SymbolKind::Enum
                                | codegraide_core::SymbolKind::Union
                        )
                    }) {
                        Ok(false)
                    } else {
                        Err("External implementation needs type alias evidence")
                    };
                }
                if standard.paths().contains(&name.as_str()) {
                    return self.standard_context(target, implementation).map(|()| true);
                }
            }
        }
        Err("External implementation needs checked nominal identity")
    }

    fn standard_context(
        &self,
        target: &ProjectSymbol,
        implementation: &codegraide_core::TypeImplementation,
    ) -> Result<(), &'static str> {
        let mut sites = self.names.visible.implementations.sites().filter(|site| {
            site.path == target.path
                && site.implementation.span == implementation.span
                && Some(site.module.as_str()) == target.language_module.as_deref()
        });
        if !sites.next().is_some_and(|site| site.context_complete)
            || sites.next().is_some()
            || implementation.declared_methods.is_none()
            || !self.names.visible.unattributed_definition(target)
        {
            return Err("External implementation context or method inventory is incomplete");
        }
        Ok(())
    }

    fn validate_bound_exclusion(
        &self,
        target: &ProjectSymbol,
        implementation: &codegraide_core::TypeImplementation,
    ) -> Result<(), &'static str> {
        if implementation.declared_methods.is_none()
            || !self.names.visible.exclusion_evidence(target)
        {
            return Err("Implementation exclusion requires stable declaration evidence");
        }
        Ok(())
    }

    fn stable_trait_declaration(&self, target: &ProjectSymbol) -> bool {
        let Some((owner, _)) = target.id.qualified_name.rsplit_once("::") else {
            return false;
        };
        let Some(indices) = self.names.visible.by_name.get(owner) else {
            return false;
        };
        let mut owners = indices
            .iter()
            .map(|&index| &self.names.visible.symbols[index])
            .filter(|symbol| crate::namespaces::may_occupy_type_namespace(symbol.id.kind))
            .peekable();
        owners.peek().is_some()
            && owners.all(|symbol| {
                symbol.id.kind == codegraide_core::SymbolKind::Trait
                    && self.names.visible.exclusion_evidence(symbol)
            })
    }

    fn candidates(&self, method: &str, interface: bool) -> Result<Vec<usize>, &'static str> {
        let mut found = Vec::new();
        for &index in self.names.visible.method_indices(method) {
            let target = &self.names.visible.symbols[index];
            // Inherent implementations cannot be introduced in another crate.
            // Trait implementations may cross this boundary and are not filtered.
            if !interface
                && self.ty.local().is_some_and(|ty| {
                    self.names.visible.exclusion_evidence(ty)
                        && self.names.visible.distinct_compilation_units(ty, target)
                })
            {
                continue;
            }
            let Some(implementation) = self.names.visible.implementation(target) else {
                if !self.names.visible.scope_known(target) {
                    return Err("Potential method has conflicting or incomplete scope evidence");
                }
                // A trait declaration has no implementation by design. Any other
                // method with missing implementation facts may target an imported
                // alias or qualified type, so its spelling cannot prove exclusion.
                let declaration = self.stable_trait_declaration(target);
                if !declaration {
                    return Err("Potential method has no implementation evidence");
                }
                continue;
            };
            if implementation.interface.is_some() != interface
                || !self.matches_implementation(target, implementation)?
            {
                if implementation.header_stable != Some(true)
                    || !self.names.visible.scope_known(target)
                {
                    return Err("Implementation exclusion requires stable header evidence");
                }
                continue;
            }
            match self.application.applicability(
                implementation,
                self.ty
                    .local()
                    .and_then(|ty| self.names.visible.generic_declaration(ty)),
                |bound| {
                    self.traits.and_then(|traits| {
                        let mut declaration = self.call.clone();
                        declaration.span = implementation.span;
                        if traits.is_copy(bound, target, &declaration) {
                            Some(crate::type_applications::StandardBound::Copy)
                        } else if traits.is_write(bound, target, &declaration) {
                            Some(crate::type_applications::StandardBound::Write)
                        } else {
                            None
                        }
                    })
                },
            ) {
                Applicability::Applies => {}
                Applicability::Excluded => {
                    self.validate_bound_exclusion(target, implementation)?;
                    continue;
                }
                Applicability::Unknown => {
                    return Err(
                        "Method applicability needs generic, default or conditional evidence",
                    );
                }
            }
            if self.ty.local().is_some_and(|ty| {
                !declares_type(target, implementation, ty, self.call, self.names.visible)
            }) || !self
                .names
                .visible
                .indices(&target.id.qualified_name, self.source, self.call)
                .contains(&index)
            {
                continue;
            }
            found.push(index);
        }
        Ok(found)
    }
}

// Resolve the type at the implementation declaration, before call-site visibility.
fn declares_type(
    target: &ProjectSymbol,
    implementation: &codegraide_core::TypeImplementation,
    ty: &ProjectSymbol,
    call: &CallReference,
    visible: &VisibleSymbols<'_>,
) -> bool {
    let mut declaration = call.clone();
    declaration.span = implementation.span;
    visible
        .indices(&ty.id.qualified_name, target, &declaration)
        .iter()
        .any(|index| visible.symbols[*index].id == ty.id)
}

fn implementation_path(
    target: &ProjectSymbol,
    implementation: &codegraide_core::TypeImplementation,
) -> Option<String> {
    let nominal = implementation.target.split('<').next()?.trim();
    let context = implementation_context(target, implementation)?;
    let expanded = expand_path(nominal, context);
    Some(if expanded == nominal && !nominal.starts_with("::") {
        qualify(context, nominal)
    } else {
        expanded
    })
}

fn implementation_context<'a>(
    target: &'a ProjectSymbol,
    implementation: &codegraide_core::TypeImplementation,
) -> Option<&'a str> {
    let (owner, _) = target.id.qualified_name.rsplit_once("::")?;
    let nominal = implementation.target.split('<').next()?.trim();
    if implementation.interface.is_some() {
        owner.rsplit_once("::<").map(|(context, _)| context)
    } else {
        owner.strip_suffix(nominal)?.strip_suffix("::")
    }
}

/// Resolve implementation identity independently of method and trait policy.
pub(crate) fn local_type(
    names: &crate::names::Lookup<'_>,
    target: &ProjectSymbol,
    implementation: &codegraide_core::TypeImplementation,
    call: &CallReference,
) -> Result<Option<usize>, &'static str> {
    let nominal = implementation
        .target
        .split('<')
        .next()
        .unwrap_or_default()
        .trim();
    let mut query = crate::names::query(nominal, call);
    query.form = codegraide_core::CallForm::Qualified;
    query.span = implementation.span;
    // A written local declaration takes precedence over wildcard imports.
    if let Some(path) = implementation_path(target, implementation) {
        if let Some(index) = local_identity(names.visible, &path, target, &query)? {
            return Ok(Some(index));
        }
    }
    let paths = names
        .expand_type_from(
            &query,
            target,
            implementation_context(target, implementation)
                .ok_or("Implementation target needs its enclosing scope")?,
        )
        .ok_or("Implementation target needs type namespace evidence")?;
    for path in paths {
        if path.incomplete || path.unchecked || path.targets.len() > 1 {
            return Err("Implementation target has incomplete or competing identity evidence");
        }
        for name in &path.targets {
            if let Some(index) = local_identity(names.visible, name, target, &query)? {
                return Ok(Some(index));
            }
        }
    }
    Ok(None)
}

fn local_identity(
    visible: &VisibleSymbols<'_>,
    name: &str,
    source: &ProjectSymbol,
    query: &CallReference,
) -> Result<Option<usize>, &'static str> {
    let indices: Vec<_> = visible
        .indices(name, source, query)
        .into_iter()
        .filter(|&index| {
            let symbol = &visible.symbols[index];
            crate::namespaces::may_occupy_type_namespace(symbol.id.kind)
                || !visible.exclusion_evidence(symbol)
        })
        .collect();
    match indices.as_slice() {
        [] => Ok(None),
        [index] if visible.symbols[*index].id.kind == codegraide_core::SymbolKind::TypeAlias => {
            Ok(None)
        }
        [index] => Ok(Some(*index)),
        _ => Err("Implementation target has competing declarations"),
    }
}
