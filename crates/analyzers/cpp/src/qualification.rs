//! C++ written-name ranking, independent of index assembly and target selection.
use codegraide_core::{CallForm, CallReference, UsingReference, UsingReferenceKind};

pub(crate) fn rank(
    call: &CallReference,
    source_name: &str,
    candidate_name: &str,
    using_references: &[UsingReference],
) -> Option<u8> {
    let normalized_callee = call.callee.replace("->", "::").replace('.', "::");
    if let Some(rank) = written_rank(
        &normalized_callee,
        candidate_name,
        call.form == CallForm::Constructor,
    ) {
        return Some(rank);
    }
    let active_using = using_references
        .iter()
        .filter(|reference| reference.span.start_byte < call.span.start_byte)
        .collect::<Vec<_>>();
    if let Some(rank) = using_rank(&normalized_callee, candidate_name, &active_using) {
        return Some(rank);
    }
    Some(
        if matches!(
            call.form,
            CallForm::Member | CallForm::PointerMember | CallForm::Functor
        ) {
            receiver_rank(call, source_name, candidate_name, &active_using)
        } else {
            lexical_rank(source_name, candidate_name)
        },
    )
}

fn written_rank(normalized_callee: &str, candidate_name: &str, constructor: bool) -> Option<u8> {
    if constructor {
        if let Some((owner, constructor)) = candidate_name.rsplit_once("::") {
            if terminal_name(owner) == terminal_name(normalized_callee)
                && constructor == terminal_name(owner)
            {
                return Some(u8::from(!owner.ends_with(normalized_callee)));
            }
        }
    }
    if normalized_callee.contains("::")
        && (candidate_name == normalized_callee
            || candidate_name.ends_with(&format!("::{normalized_callee}")))
    {
        return Some(0);
    }
    None
}

fn using_rank(
    normalized_callee: &str,
    candidate_name: &str,
    active_using: &[&UsingReference],
) -> Option<u8> {
    for reference in active_using {
        let rank = u8::from(!reference.complete);
        match reference.kind {
            UsingReferenceKind::Declaration
                if terminal_name(&reference.target) == terminal_name(normalized_callee)
                    && (candidate_name == reference.target
                        || candidate_name.ends_with(&format!("::{}", reference.target))) =>
            {
                return Some(rank);
            }
            UsingReferenceKind::Namespace
                if candidate_name.starts_with(&format!("{}::", reference.target)) =>
            {
                return Some(rank);
            }
            UsingReferenceKind::Alias
                if reference.alias.as_deref().is_some_and(|alias| {
                    normalized_callee == alias
                        || normalized_callee.starts_with(&format!("{alias}::"))
                }) && candidate_name.starts_with(&reference.target) =>
            {
                return Some(rank);
            }
            _ => {}
        }
    }
    None
}

fn receiver_rank(
    call: &CallReference,
    source_name: &str,
    candidate_name: &str,
    active_using: &[&UsingReference],
) -> u8 {
    let owner = candidate_name.rsplit_once("::").map(|(owner, _)| owner);
    if let Some(receiver_type) = call.receiver_type_hint.as_deref() {
        if owner.is_some_and(|owner| {
            owner == receiver_type || terminal_name(owner) == terminal_name(receiver_type)
        }) {
            return 0;
        }
    }
    if let Some(receiver_type) = call.receiver_type_hint.as_deref() {
        if active_using.iter().any(|reference| {
            reference.kind == UsingReferenceKind::Alias
                && reference.alias.as_deref() == Some(receiver_type)
                && owner.is_some_and(|owner| owner == reference.target)
        }) {
            return 0;
        }
    }
    if call.receiver.as_deref() == Some("this")
        && source_name
            .rsplit_once("::")
            .is_some_and(|(source_owner, _)| owner == Some(source_owner))
    {
        return 0;
    }
    2
}

fn lexical_rank(source_name: &str, candidate_name: &str) -> u8 {
    let mut scope = source_name.rsplit_once("::").map(|(scope, _)| scope);
    if scope.is_none() && !candidate_name.contains("::") {
        return 0;
    }
    while let Some(current) = scope {
        if candidate_name == format!("{current}::{}", terminal_name(candidate_name)) {
            return 0;
        }
        scope = current.rsplit_once("::").map(|(parent, _)| parent);
    }
    2
}

fn terminal_name(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}
