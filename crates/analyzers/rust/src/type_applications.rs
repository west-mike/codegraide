//! Restricted written type applications; no name resolution or parser access.
use crate::paths::{plain_identifier, plain_type_path};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ReferenceKind {
    Shared,
    Mutable,
}

pub(crate) enum TypeArgument {
    Reference(ReferenceKind),
    Named {
        path: String,
        lifetimes: Vec<String>,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum StandardBound {
    Copy,
    Write,
}

/// Only constructed after Sized is established; None is an unknown property.
pub(crate) struct ArgumentProperties {
    pub copy: Option<bool>,
    pub write: Option<bool>,
}
impl ArgumentProperties {
    pub fn satisfies(&self, bound: StandardBound) -> Option<bool> {
        match bound {
            StandardBound::Copy => self.copy,
            StandardBound::Write => self.write,
        }
    }
}

pub(crate) struct TypeApplication {
    constructor: String,
    arguments: Vec<TypeArgument>,
}

impl TypeApplication {
    pub fn constructor(&self) -> &str {
        &self.constructor
    }
    pub fn arguments(&self) -> &[TypeArgument] {
        &self.arguments
    }
}

pub(crate) fn type_application(target: &str) -> Option<TypeApplication> {
    let (constructor, arguments) = target.trim().split_once('<')?;
    if !plain_type_path(constructor.trim()) {
        return None;
    }
    let arguments = arguments.strip_suffix('>')?.trim();
    let arguments = arguments.strip_suffix(',').unwrap_or(arguments);
    let arguments = split_arguments(arguments)?
        .into_iter()
        .map(type_argument)
        .collect::<Option<Vec<_>>>()?;
    Some(TypeApplication {
        constructor: constructor.trim().to_owned(),
        arguments,
    })
}

// References are Sized independently of their referent. Keep this spelling
// recognizer restricted to one reference layer and a plain nominal referent.
fn plain_reference(argument: &str) -> Option<ReferenceKind> {
    let referent = argument.trim().strip_prefix('&')?;
    let mut words = referent.split_whitespace();
    let mut word = words.next()?;
    if let Some(lifetime) = word.strip_prefix('\'') {
        if !plain_identifier(lifetime) {
            return None;
        }
        word = words.next()?;
    }
    let kind = if word == "mut" {
        word = words.next()?;
        ReferenceKind::Mutable
    } else {
        ReferenceKind::Shared
    };
    (plain_type_path(word) && words.next().is_none()).then_some(kind)
}

fn type_argument(argument: &str) -> Option<TypeArgument> {
    if argument.trim().starts_with('&') {
        return plain_reference(argument).map(TypeArgument::Reference);
    }
    let (path, lifetimes) = nominal_application(argument)?;
    Some(TypeArgument::Named {
        path: path.to_owned(),
        lifetimes: lifetimes.into_iter().map(str::to_owned).collect(),
    })
}

pub(crate) fn nominal_application(target: &str) -> Option<(&str, Vec<&str>)> {
    let target = target.trim();
    let Some((path, arguments)) = target.split_once('<') else {
        return plain_type_path(target).then_some((target, Vec::new()));
    };
    let arguments = arguments.strip_suffix('>')?.trim();
    let arguments = arguments.strip_suffix(',').unwrap_or(arguments);
    let lifetimes = arguments.split(',').map(str::trim).collect::<Vec<_>>();
    (plain_type_path(path.trim())
        && lifetimes
            .iter()
            .all(|argument| argument.strip_prefix('\'').is_some_and(plain_identifier)))
    .then_some((path.trim(), lifetimes))
}

fn split_arguments(arguments: &str) -> Option<Vec<&str>> {
    let mut depth = 0usize;
    let mut start = 0;
    let mut result = Vec::new();
    for (index, character) in arguments.char_indices() {
        match character {
            '<' => depth += 1,
            '>' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                result.push(&arguments[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    result.push(&arguments[start..]);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifetime_argument_commas_do_not_split_outer_arguments() {
        let application = type_application("Wrapper<Pair<'a, 'b>, &'c mut u8>").unwrap();
        assert_eq!(application.arguments().len(), 2);
        assert!(
            matches!(&application.arguments()[0], TypeArgument::Named { path, lifetimes } if path == "Pair" && lifetimes == &["'a", "'b"])
        );
        assert!(matches!(
            application.arguments()[1],
            TypeArgument::Reference(ReferenceKind::Mutable)
        ));
        for invalid in [
            "Wrapper<Pair<'a>>>",
            "Wrapper<Pair<'a>",
            "Wrapper<Vec<u8>>",
            "Wrapper<Thing<'a> junk>",
            "Wrapper<>",
        ] {
            assert!(type_application(invalid).is_none(), "{invalid}");
        }
    }
}
