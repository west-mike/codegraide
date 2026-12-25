//! Checked inherited-default applicability, separate from implementation storage.
use crate::implementation_index::ImplementationIndex;
use crate::paths::{expand_path, plain_type_path, qualify};
use crate::trait_visibility::TraitVisibility;
use codegraide_core::{CallReference, ProjectSymbol, TypeImplementation};
/// Selection stays in associated lookup; this module returns validated default bodies.
pub(crate) struct RankedDefault {
    pub receiver_rank: usize,
    pub symbol_index: usize,
}

pub(crate) fn candidates(
    search: &crate::method_candidates::Search<'_>,
    method: &str,
    receiver: &crate::receivers::ReceiverSteps,
    inherent_rank: Option<usize>,
    traits: &TraitVisibility<'_>,
    origin: (&ProjectSymbol, &CallReference),
    overridden: &[crate::trait_visibility::TraitIdentity<'_>],
) -> Result<Vec<RankedDefault>, &'static str> {
    let method = method.strip_prefix("r#").unwrap_or(method);
    let mut found = Vec::new();
    for body in bodies(search.names.visible, method) {
        if !body.available(traits, origin, overridden) {
            continue;
        }
        let rank = receiver.rank(body.target);
        if crate::receivers::receiver_known(body.target)
            && !rank.is_some_and(|rank| inherent_rank.is_none_or(|inherent| rank < inherent))
        {
            continue;
        }
        body.validate(search, method, traits)?;
        let receiver_rank = rank.ok_or("Default method receiver is unavailable")?;
        check_constraints(body.target, traits, origin.1)?;
        found.push(RankedDefault {
            receiver_rank,
            symbol_index: body.symbol_index,
        });
    }
    Ok(found)
}

/// Borrow existing indexed definitions rather than constructing synthetic method symbols.
struct DefaultBody<'a> {
    symbol_index: usize,
    target: &'a ProjectSymbol,
    interface: &'a ProjectSymbol,
}

fn bodies<'a>(visible: &crate::scopes::VisibleSymbols<'a>, method: &str) -> Vec<DefaultBody<'a>> {
    let mut bodies = Vec::new();
    for &symbol_index in visible.method_indices(method) {
        let target = &visible.symbols[symbol_index];
        if target.definition.is_none() || visible.implementation(target).is_some() {
            continue;
        }
        let Some((owner, _)) = target.id.qualified_name.rsplit_once("::") else {
            continue;
        };
        for &interface_index in visible.by_name.get(owner).into_iter().flatten() {
            let interface = &visible.symbols[interface_index];
            if interface.id.kind == codegraide_core::SymbolKind::Trait {
                bodies.push(DefaultBody {
                    symbol_index,
                    target,
                    interface,
                });
            }
        }
    }
    bodies
}

impl DefaultBody<'_> {
    fn available(
        &self,
        traits: &TraitVisibility<'_>,
        origin: (&ProjectSymbol, &CallReference),
        overridden: &[crate::trait_visibility::TraitIdentity<'_>],
    ) -> bool {
        let identity = crate::trait_visibility::TraitIdentity::Local(self.interface);
        !overridden.iter().any(|other| other.same(identity))
            && traits.available(identity, origin.0, origin.1)
    }

    fn validate(
        &self,
        search: &crate::method_candidates::Search<'_>,
        method: &str,
        traits: &TraitVisibility<'_>,
    ) -> Result<(), &'static str> {
        if !traits.visible.unattributed_definition(self.target)
            || !traits.visible.unattributed_definition(self.interface)
        {
            return Err("Inherited default declaration requires attribute expansion evidence");
        }
        let ty = search
            .ty
            .local()
            .ok_or("Inherited defaults on external types require additional evidence")?;
        let implementation = implementation(
            &search.names.visible.implementations,
            ty,
            self.interface,
            method,
            search.names.bindings,
        )?;
        if !matches!(
            search.application.applicability(
                implementation,
                search.names.visible.generic_declaration(ty),
                |_| None
            ),
            crate::implementation_patterns::Applicability::Applies
        ) || !traits.visible.declaration_complete(self.target)
            || !traits.visible.scope_known(self.target)
            || !traits.visible.declaration_complete(self.interface)
            || !traits.visible.scope_known(self.interface)
        {
            return Err("Default method requires complete applicability and declaration evidence");
        }
        Ok(())
    }
}

/// A matching record is positive evidence; a missing record never proves absence.
fn implementation<'a>(
    index: &ImplementationIndex<'a>,
    ty: &codegraide_core::ProjectSymbol,
    interface: &codegraide_core::ProjectSymbol,
    method: &str,
    bindings: &crate::imports::ImportIndex,
) -> Result<&'a TypeImplementation, &'static str> {
    let mut found = None;
    for site in index.sites() {
        if site.module.split("::").next() != ty.id.qualified_name.split("::").next() {
            continue;
        }
        let Some(written_trait) = site.implementation.interface.as_deref() else {
            continue;
        };
        let trait_paths = paths(site, written_trait, bindings)?;
        if !trait_paths.contains(&interface.id.qualified_name) {
            continue;
        }
        let target_paths = paths(site, &site.implementation.target, bindings)?;
        if !target_paths.contains(&ty.id.qualified_name) {
            continue;
        }
        if !site.context_complete || !site.implementation.complete {
            return Err("Default implementation context is incomplete");
        }
        let methods = site
            .implementation
            .declared_methods
            .as_ref()
            .ok_or("Default implementation method inventory is unavailable")?;
        if methods
            .iter()
            .any(|name| name.strip_prefix("r#").unwrap_or(name) == method)
        {
            return Err("An explicit implementation method requires its own target evidence");
        }
        if found.replace(site).is_some() {
            return Err("Multiple implementation records require disambiguation");
        }
    }
    found
        .map(|site| site.implementation)
        .ok_or("No checked implementation record for the visible default")
}
fn paths(
    site: &crate::implementation_index::Site<'_>,
    written: &str,
    bindings: &crate::imports::ImportIndex,
) -> Result<std::collections::BTreeSet<String>, &'static str> {
    if !plain_type_path(written) {
        return Err("Default implementation needs checked type arguments");
    }
    let expanded = expand_path(written, &site.module);
    let path = if expanded == written && !written.starts_with("::") {
        qualify(&site.module, written)
    } else {
        expanded
    };
    let paths = bindings.expand(&path);
    if paths.incomplete || paths.unchecked || paths.targets.len() != 1 {
        return Err("Default implementation needs unique checked names");
    }
    Ok(paths.targets)
}
fn check_constraints(
    target: &ProjectSymbol,
    traits: &TraitVisibility<'_>,
    call: &CallReference,
) -> Result<(), &'static str> {
    let signature = target
        .signature
        .as_ref()
        .ok_or("Default method signature is unavailable")?;
    if signature.template_parameter_count > 0 {
        return Err("Generic default methods require additional applicability evidence");
    }
    if signature.display.contains("where") && traits.visible.generic_declaration(target).is_none() {
        return Err("Default method constraint evidence is unavailable");
    }
    if let Some(declaration) = traits.visible.generic_declaration(target) {
        if !declaration.parameters.is_empty() {
            return Err("Generic default methods require additional applicability evidence");
        }
        if let Some(constraints) = &declaration.constraints {
            let compact: String = constraints.split_whitespace().collect();
            let mut origin = call.clone();
            origin.span = target.span;
            if compact != "whereSelf:Sized" || !traits.is_sized("Sized", target, &origin) {
                return Err("Default method constraints require checked applicability");
            }
        }
    }
    Ok(())
}
