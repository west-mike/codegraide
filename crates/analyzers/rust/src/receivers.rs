//! Receiver selection over written signatures, independent of candidate discovery.
use codegraide_core::{CallReference, CallableParameter, ProjectSymbol, SymbolKind};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Receiver {
    Value,
    Shared,
    Mutable,
    Absent,
}

/// Search supported receiver steps, giving inherent methods priority per step.
/// Owned self can borrow; reference receivers currently use their initial type.
/// Unknown signatures and arbitrary dereferencing require more evidence.
pub(crate) fn select_target<'a>(
    source: &ProjectSymbol,
    inherent: &'a ProjectSymbol,
    interface: &'a ProjectSymbol,
) -> Option<&'a ProjectSymbol> {
    let receivers = receiver_steps(source)?;
    let inherent_receiver = written_receiver(inherent)?;
    for receiver in receivers {
        if receiver == inherent_receiver {
            return Some(inherent);
        }
        if written_receiver(interface)? == receiver {
            return Some(interface);
        }
    }
    None
}

fn receiver_steps(source: &ProjectSymbol) -> Option<Vec<Receiver>> {
    let receiver = written_receiver(source)?;
    if receiver == Receiver::Absent {
        return None;
    }
    if receiver != Receiver::Value {
        return Some(vec![receiver]);
    }
    let mut steps = vec![Receiver::Value, Receiver::Shared];
    if source
        .signature
        .as_ref()?
        .parameters
        .first()?
        .type_spelling
        .as_deref()
        == Some("mut self")
    {
        steps.push(Receiver::Mutable);
    }
    Some(steps)
}

pub(crate) fn receiver_known(symbol: &ProjectSymbol) -> bool {
    written_receiver(symbol).is_some()
}

fn written_receiver(symbol: &ProjectSymbol) -> Option<Receiver> {
    if symbol.id.kind != SymbolKind::Method {
        return None;
    }
    match symbol.signature.as_ref()?.parameters.first() {
        Some(parameter) => parameter_receiver(parameter),
        None => Some(Receiver::Absent),
    }
}

fn parameter_receiver(parameter: &CallableParameter) -> Option<Receiver> {
    if !matches!(parameter.name.as_deref()?, "self" | "mut self") {
        return Some(Receiver::Absent);
    }
    match parameter.type_spelling.as_deref()? {
        "self" | "mut self" => Some(Receiver::Value),
        "&self" => Some(Receiver::Shared),
        "&mut self" => Some(Receiver::Mutable),
        _ => None,
    }
}

/// Check an annotation's initial reference layer without erasing nested references.
pub(crate) fn matches_annotation(target: &ProjectSymbol, spelling: &str, nominal: &str) -> bool {
    let Some((receiver, written_nominal)) = annotated_reference(spelling) else {
        return false;
    };
    written_nominal == nominal && written_receiver(target) == Some(receiver)
}

fn annotated_reference(spelling: &str) -> Option<(Receiver, &str)> {
    let mut rest = spelling.trim().strip_prefix('&')?.trim_start();
    if rest.starts_with('\'') {
        rest = rest.split_once(char::is_whitespace)?.1.trim_start();
    }
    let receiver = if let Some(after) = rest.strip_prefix("mut ") {
        rest = after.trim_start();
        Receiver::Mutable
    } else {
        Receiver::Shared
    };
    Some((receiver, rest.split('<').next()?.trim()))
}

/// Static associated calls have no implicit receiver argument.
pub(crate) fn is_static(symbol: &ProjectSymbol) -> bool {
    written_receiver(symbol) == Some(Receiver::Absent)
}

/// Supported receiver steps established by written parameter evidence.
/// References retain their initial step; owned parameters can borrow shared.
pub(crate) struct ReceiverSteps(Vec<Receiver>);

impl ReceiverSteps {
    pub fn parameter(source: &ProjectSymbol, call: &CallReference) -> Option<Self> {
        let origin = call.receiver_type_span?;
        let nominal = call.receiver_type_hint.as_deref()?;
        let parameter = source
            .signature
            .as_ref()?
            .parameters
            .iter()
            .find(|parameter| {
                parameter.span.start_byte <= origin.start_byte
                    && origin.end_byte <= parameter.span.end_byte
            })?;
        Self::from_spelling(
            parameter.type_spelling.as_deref()?,
            nominal,
            call.receiver_binding_mutable == Some(true),
        )
    }

    pub fn written(call: &CallReference) -> Option<Self> {
        call.receiver_type_span?;
        let nominal = call.receiver_type_hint.as_deref()?;
        Self::from_spelling(
            call.receiver_type_spelling.as_deref()?,
            nominal,
            call.receiver_binding_mutable == Some(true),
        )
    }

    fn from_spelling(spelling: &str, nominal: &str, mutable: bool) -> Option<Self> {
        let spelling = spelling.trim();
        if spelling == nominal {
            let mut steps = vec![Receiver::Value, Receiver::Shared];
            if mutable {
                steps.push(Receiver::Mutable);
            }
            return Some(Self(steps));
        }
        let (receiver, written) = annotated_reference(spelling)?;
        (written == nominal).then_some(Self(vec![receiver]))
    }

    pub fn self_parameter(source: &ProjectSymbol) -> Option<Self> {
        receiver_steps(source).map(Self)
    }

    pub fn rank(&self, target: &ProjectSymbol) -> Option<usize> {
        let receiver = written_receiver(target)?;
        self.0.iter().position(|step| *step == receiver)
    }

    pub fn begins_with(&self, receiver: Receiver) -> bool {
        self.0.first() == Some(&receiver)
    }

    pub fn is_owned(&self) -> bool {
        self.0.first() == Some(&Receiver::Value)
    }
}
