//! Lexical filesystem paths and Rust names, independent of project I/O.
use std::path::{Path, PathBuf};

pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                if matches!(
                    result.components().next_back(),
                    Some(std::path::Component::Normal(_))
                ) {
                    result.pop();
                } else if !result.has_root() {
                    result.push("..");
                }
            }
            std::path::Component::CurDir => {}
            _ => result.push(component),
        }
    }
    result
}

pub(crate) fn qualify(owner: &str, name: &str) -> String {
    if owner.is_empty() {
        name.into()
    } else if name.is_empty() {
        owner.into()
    } else {
        format!("{owner}::{name}")
    }
}

pub(crate) fn expand_path(path: &str, context: &str) -> String {
    let path = path.trim_start_matches("::");
    let mut parts = path.split("::");
    let first = parts.next().unwrap_or_default();
    let tail = parts.collect::<Vec<_>>().join("::");
    match first {
        "crate" => qualify(context.split("::").next().unwrap_or(context), &tail),
        "self" => qualify(context, &tail),
        "super" => expand_path(
            &if tail.starts_with("super::") {
                tail.clone()
            } else {
                format!("self::{tail}")
            },
            context.rsplit_once("::").map_or(context, |(p, _)| p),
        ),
        "std" | "core" | "alloc" => path.into(),
        _ => path.into(),
    }
}

/// Import leaves can retain comments or whitespace after the final separator.
/// Do not assume an uninterpreted name excludes the requested identifier.
pub(crate) fn may_name(name: &str, expected: &str) -> bool {
    let identifier = name.strip_prefix("r#").unwrap_or(name);
    identifier == expected || !plain_identifier(identifier)
}

pub(crate) fn plain_identifier(identifier: &str) -> bool {
    let mut chars = identifier.chars();
    chars.next().is_some_and(|c| c == '_' || c.is_alphabetic())
        && chars.all(|c| c == '_' || c.is_alphanumeric())
}

pub(crate) fn plain_type_path(path: &str) -> bool {
    !path.is_empty()
        && path
            .trim_start_matches("::")
            .split("::")
            .all(plain_identifier)
}
