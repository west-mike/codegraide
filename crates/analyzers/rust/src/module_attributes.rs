//! Checked Rust module attributes; parser types never leave this boundary.
use syn::ext::IdentExt;
use syn::parse::Parser;
use syn::{Attribute, Expr, Lit, Meta, Token, punctuated::Punctuated};

pub(crate) fn module_path<'a>(
    attributes: impl Iterator<Item = &'a str>,
) -> Result<Option<String>, &'static str> {
    let mut path = None;
    for source in attributes {
        let attributes = Attribute::parse_outer
            .parse_str(source)
            .or_else(|_| Attribute::parse_inner.parse_str(source))
            .map_err(|_| "module attribute syntax could not be interpreted")?;
        for attribute in attributes {
            if attribute_name(attribute.path(), "path") {
                let Meta::NameValue(value) = attribute.meta else {
                    return Err("module path requires a string literal");
                };
                let Expr::Lit(value) = value.value else {
                    return Err("module path requires a string literal");
                };
                let Lit::Str(value) = value.lit else {
                    return Err("module path requires a string literal");
                };
                if path.replace(value.value()).is_some() {
                    return Err("multiple module path attributes require disambiguation");
                }
            } else if conditional_path(&attribute.meta, 0)? {
                return Err("conditional module path attributes require cfg evaluation");
            }
        }
    }
    Ok(path)
}

fn conditional_path(meta: &Meta, depth: usize) -> Result<bool, &'static str> {
    if depth > 32 {
        return Err("conditional module attribute nesting exceeds the analysis limit");
    }
    if attribute_name(meta.path(), "path") {
        return Ok(true);
    }
    if !attribute_name(meta.path(), "cfg_attr") {
        return Ok(false);
    }
    let Meta::List(list) = meta else {
        return Err("conditional module attribute syntax could not be interpreted");
    };
    let arguments = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map_err(|_| "conditional module attribute syntax could not be interpreted")?;
    for nested in arguments.iter().skip(1) {
        if conditional_path(nested, depth + 1)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn attribute_name(path: &syn::Path, expected: &str) -> bool {
    path.get_ident()
        .is_some_and(|name| name.unraw() == expected)
}

#[cfg(test)]
mod tests {
    use super::module_path;

    #[test]
    fn invalid_or_conditional_paths_never_become_directory_names() {
        for attributes in [
            vec!["#[path=123]"],
            vec!["#[path=concat!(\"actual\")]"],
            vec!["#[path(\"actual\")]"],
            vec!["#[path=\"actual\"]", "#[path=\"other\"]"],
            vec!["#[path ="],
            vec!["#[cfg_attr(feature=\"x\", path=\"actual\")]"],
            vec!["#[cfg_attr(feature=\"x\", cfg_attr(feature=\"y\", path=\"actual\"))]"],
        ] {
            assert!(
                module_path(attributes.iter().copied()).is_err(),
                "{attributes:?}"
            );
        }
        assert_eq!(
            module_path(
                [
                    "#[allow(dead_code)]",
                    "#[tool::path=\"actual\"]",
                    "#[cfg_attr(feature=\"x\", allow(unused))]"
                ]
                .into_iter()
            ),
            Ok(None)
        );
    }
}
