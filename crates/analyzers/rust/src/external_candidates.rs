//! Local trait selection before a checked standard dereference boundary.
use crate::implementation_patterns::Application;
use crate::method_candidates::Search;
use crate::nominal::Nominal;
use crate::receivers::ReceiverSteps;
use crate::standard_members::StandardMember;
use crate::trait_visibility::TraitVisibility;
use codegraide_core::{CallReference, ProjectSymbol};

pub(crate) fn select(
    member: StandardMember<'_>,
    receiver: &ReceiverSteps,
    traits: &TraitVisibility<'_>,
    source: &ProjectSymbol,
    call: &CallReference,
) -> Result<Vec<usize>, &'static str> {
    let search = Search {
        ty: Nominal::Standard(member.nominal),
        source,
        call,
        names: traits.names(),
        application: Application::Arguments(&[]),
        traits: Some(traits),
    };
    let mut ranked = Vec::new();
    let mut overridden = Vec::new();
    for index in search.interfaces(member.name)? {
        let target = &traits.visible.symbols[index];
        if !traits.visible.declaration_complete(target)
            || !traits.visible.scope_known(target)
            || !crate::receivers::receiver_known(target)
            || target.signature.as_ref().is_none_or(|signature| {
                signature.template_parameter_count > 0 || signature.display.contains("where")
            })
            || traits
                .visible
                .generic_declaration(target)
                .is_some_and(|declaration| {
                    !declaration.complete
                        || !declaration.parameters.is_empty()
                        || declaration.constraints.is_some()
                })
        {
            return Err("External receiver needs complete unconstrained local method evidence");
        }
        let interface = traits
            .implemented_trait(target, call)
            .ok_or("External receiver needs checked local trait identity")?;
        let crate::trait_visibility::TraitIdentity::Local(declaration) = interface else {
            return Err("External receiver requires a local trait declaration");
        };
        if !traits.visible.unattributed_definition(declaration)
            || !traits.visible.declaration_complete(declaration)
            || !traits.visible.scope_known(declaration)
        {
            return Err("External receiver trait declaration is incomplete or attributed");
        }
        overridden.push(interface);
        if let Some(rank) = receiver.rank(target) {
            ranked.push((rank, index));
        }
    }
    // An unvalidated inherited body may compete with the explicit implementations.
    crate::trait_defaults::candidates(
        &search,
        member.name,
        receiver,
        None,
        traits,
        (source, call),
        &overridden,
    )?;
    ranked.sort_unstable();
    let Some(&(best, _)) = ranked.first() else {
        return Ok(Vec::new());
    };
    Ok(ranked
        .into_iter()
        .filter(|&(rank, _)| rank == best)
        .map(|(_, index)| index)
        .collect())
}
