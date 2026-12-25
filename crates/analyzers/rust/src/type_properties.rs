//! Proven properties of written applications, separate from method applicability.
use crate::names::Lookup;
use crate::type_applications::{ArgumentProperties, ReferenceKind, TypeApplication, TypeArgument};
use codegraide_core::{CallReference, ProjectSymbol};

pub(crate) fn arguments(
    application: &TypeApplication,
    names: &Lookup<'_>,
    source: &ProjectSymbol,
    call: &CallReference,
) -> Option<Vec<ArgumentProperties>> {
    application
        .arguments()
        .iter()
        .map(|argument| match argument {
            TypeArgument::Reference(kind) => Some(ArgumentProperties {
                copy: Some(*kind == ReferenceKind::Shared),
                write: None,
            }),
            TypeArgument::Named { path, lifetimes } => (lifetimes.len() == 1
                && names.matches_standard_type(path, &["std::io::StdoutLock"], source, call))
            .then_some(ArgumentProperties {
                copy: None,
                write: Some(true),
            }),
        })
        .collect()
}
