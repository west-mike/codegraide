//! Compare written type-parameter relationships without discovery or parser access.
use crate::paths::{plain_identifier, plain_type_path};
use crate::type_applications::{ArgumentProperties, StandardBound};
use codegraide_core::{GenericDeclaration, GenericParameterKind, TypeImplementation};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) enum Applicability {
    Applies,
    Excluded,
    Unknown,
}

pub(crate) enum Application<'a> {
    Implementation(&'a TypeImplementation),
    /// Caller has established Sized and any supplied standard-trait properties.
    Arguments(&'a [ArgumentProperties]),
}

impl Application<'_> {
    pub fn applicability(
        &self,
        candidate: &TypeImplementation,
        declaration: Option<&GenericDeclaration>,
        resolve_bound: impl Fn(&str) -> Option<StandardBound>,
    ) -> Applicability {
        match self {
            Self::Implementation(source) => compare_arguments(source, candidate, declaration),
            Self::Arguments(arguments)
                if arguments.is_empty() && universal_lifetimes(candidate, declaration) =>
            {
                Applicability::Applies
            }
            Self::Arguments(arguments) => applied_arguments(arguments, candidate, resolve_bound),
        }
    }
}

// Each lifetime position is independently quantified, so no caller region needs
// to be guessed. Repeated, constrained and fixed lifetimes are not universal.
fn universal_lifetimes(
    candidate: &TypeImplementation,
    declaration: Option<&GenericDeclaration>,
) -> bool {
    let Some(declaration) = declaration else {
        return false;
    };
    if !candidate.complete
        || candidate.constraints.is_some()
        || !declaration.complete
        || declaration.constraints.is_some()
        || declaration.parameters.is_empty()
        || !declaration.parameters.iter().all(|parameter| {
            parameter.kind == GenericParameterKind::Lifetime
                && parameter.bounds.is_none()
                && parameter.default.is_none()
        })
    {
        return false;
    }
    let Some(parameters) = candidate
        .parameters
        .iter()
        .map(|parameter| lifetime_name(parameter))
        .collect::<Option<BTreeSet<_>>>()
    else {
        return false;
    };
    let Some(written) = written_arguments(&candidate.target) else {
        return false;
    };
    if parameters.len() != candidate.parameters.len()
        || written.len() != declaration.parameters.len()
    {
        return false;
    }
    let mut used = BTreeSet::new();
    for argument in written {
        if argument != "'_" && (!parameters.contains(argument) || !used.insert(argument)) {
            return false;
        }
    }
    used == parameters
}

fn lifetime_name(written: &str) -> Option<&str> {
    let written = written.trim();
    let name = written.strip_prefix('\'')?;
    (plain_identifier(name) && !matches!(name, "static" | "_")).then_some(written)
}

fn applied_arguments(
    arguments: &[ArgumentProperties],
    candidate: &TypeImplementation,
    resolve_bound: impl Fn(&str) -> Option<StandardBound>,
) -> Applicability {
    let Some(parameters) = application_parameters(candidate) else {
        return Applicability::Unknown;
    };
    let Some(written) = written_arguments(&candidate.target) else {
        return Applicability::Unknown;
    };
    if written.len() != arguments.len()
        || written.len() != parameters.len()
        || written.iter().copied().collect::<BTreeSet<_>>() != parameters.keys().copied().collect()
    {
        return Applicability::Unknown;
    }
    // A false conjunct excludes the candidate even when another bound is unknown.
    // Defer uncertainty until every independent written bound has been considered.
    let mut unknown = false;
    for (name, argument) in written.into_iter().zip(arguments) {
        if let Some(bound) = parameters[name] {
            match resolve_bound(bound).and_then(|bound| argument.satisfies(bound)) {
                Some(true) => {}
                Some(false) => return Applicability::Excluded,
                None => unknown = true,
            }
        }
    }
    if unknown {
        Applicability::Unknown
    } else {
        Applicability::Applies
    }
}

fn application_parameters(candidate: &TypeImplementation) -> Option<BTreeMap<&str, Option<&str>>> {
    if !candidate.complete || candidate.constraints.is_some() {
        return None;
    }
    let mut parameters = BTreeMap::new();
    for parameter in &candidate.parameters {
        let (name, bound) = parameter
            .split_once(':')
            .map_or((parameter.as_str(), None), |(name, bound)| {
                (name.trim(), Some(bound.trim()))
            });
        if !plain_identifier(name) || parameters.insert(name, bound).is_some() {
            return None;
        }
    }
    Some(parameters)
}

pub(crate) fn supported(implementation: &TypeImplementation) -> bool {
    parameter_pattern(implementation).is_some()
}

/// The caller must first establish that both records name the same nominal type.
/// Source parameters are rigid in a generic body, even if instantiated equally later.
fn compare_arguments(
    source: &TypeImplementation,
    candidate: &TypeImplementation,
    declaration: Option<&GenericDeclaration>,
) -> Applicability {
    let (Some(mut source), Some(mut candidate)) =
        (parameter_pattern(source), parameter_pattern(candidate))
    else {
        return Applicability::Unknown;
    };
    if source.len() != candidate.len() {
        // Defaults depend only on preceding arguments. An omitted position
        // cannot supply a source parameter independent of the written prefix.
        if source.len() > candidate.len() {
            let (supplied, omitted) = source.split_at(candidate.len());
            if omitted.iter().any(|argument| !supplied.contains(argument)) {
                return Applicability::Excluded;
            }
        }
        let Some(declaration) = declaration else {
            return Applicability::Unknown;
        };
        let (Some(expanded_source), Some(expanded_candidate)) = (
            apply_defaults(source, declaration),
            apply_defaults(candidate, declaration),
        ) else {
            return Applicability::Unknown;
        };
        source = expanded_source;
        candidate = expanded_candidate;
    }
    match_parameters(&source, &candidate)
}

fn match_parameters(source: &[&str], candidate: &[&str]) -> Applicability {
    let mut bindings = BTreeMap::new();
    for (&parameter, &argument) in candidate.iter().zip(source) {
        if parameter == "()" {
            if argument != "()" {
                return Applicability::Excluded;
            }
            continue;
        }
        if bindings
            .insert(parameter, argument)
            .is_some_and(|previous| previous != argument)
        {
            return Applicability::Excluded;
        }
    }
    Applicability::Applies
}

// Only preceding parameter references and the intrinsic unit type are evaluated.
// Named or compound defaults require separate identity/type evidence.
fn apply_defaults<'a>(
    mut arguments: Vec<&'a str>,
    declaration: &'a GenericDeclaration,
) -> Option<Vec<&'a str>> {
    if !declaration.complete
        || declaration.constraints.is_some()
        || arguments.len() > declaration.parameters.len()
    {
        return None;
    }
    let mut names = BTreeMap::new();
    for (index, parameter) in declaration.parameters.iter().enumerate() {
        if !bare_type_parameter(parameter) || names.contains_key(parameter.name.as_str()) {
            return None;
        }
        if index >= arguments.len() {
            let default = parameter.default.as_deref()?.trim();
            let argument = if default == "()" {
                "()"
            } else {
                arguments[*names.get(default)?]
            };
            arguments.push(argument);
        }
        names.insert(parameter.name.as_str(), index);
    }
    Some(arguments)
}

fn bare_type_parameter(parameter: &codegraide_core::GenericParameter) -> bool {
    parameter.kind == GenericParameterKind::Type
        && parameter.bounds.is_none()
        && parameter.type_spelling.is_none()
        && plain_identifier(&parameter.name)
}

// Bare parameters retain implicit Sized bounds. Bounds, concrete/compound
// arguments and lifetime/const parameters need stronger evidence.
fn parameter_pattern(implementation: &TypeImplementation) -> Option<Vec<&str>> {
    if !implementation.complete || implementation.constraints.is_some() {
        return None;
    }
    let parameters = implementation
        .parameters
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if parameters.len() != implementation.parameters.len()
        || !parameters
            .iter()
            .all(|parameter| plain_identifier(parameter))
    {
        return None;
    }
    let arguments = written_arguments(&implementation.target)?;
    (arguments.iter().copied().collect::<BTreeSet<_>>() == parameters).then_some(arguments)
}

fn written_arguments(target: &str) -> Option<Vec<&str>> {
    let Some((constructor, arguments)) = target.split_once('<') else {
        return plain_type_path(target).then(Vec::new);
    };
    if !plain_type_path(constructor.trim()) {
        return None;
    }
    let arguments = arguments.strip_suffix('>')?.trim();
    let arguments = arguments.strip_suffix(',').unwrap_or(arguments);
    Some(arguments.split(',').map(str::trim).collect())
}
