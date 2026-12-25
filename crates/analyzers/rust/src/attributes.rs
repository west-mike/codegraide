//! Conservative attribute effects, independent of parsing and name resolution.

/// A candidate only. Project lookup must still rule out an imported attribute.
pub(crate) fn bare_test(expression: &str) -> bool {
    expression
        .strip_prefix("#[")
        .and_then(|body| body.strip_suffix(']'))
        .is_some_and(|name| name.trim() == "test")
}

/// Built-in lint attributes change diagnostics, not the written implementation.
/// Qualified, conditional and unrecognized attributes require expansion evidence.
/// https://doc.rust-lang.org/reference/attributes/diagnostics.html
pub(crate) fn is_lint(expression: &str) -> bool {
    let text = expression.trim();
    let Some(inner) = text
        .strip_prefix("#[")
        .or_else(|| text.strip_prefix("#!["))
        .and_then(|text| text.strip_suffix(']'))
    else {
        return false;
    };
    let Some((name, arguments)) = inner.trim().split_once('(') else {
        return false;
    };
    matches!(name.trim(), "allow" | "expect" | "warn" | "deny" | "forbid")
        && arguments.trim_end().ends_with(')')
}

/// Derive output appends items; it cannot replace the input declaration.
/// This is weaker than evidence for absence of additional generated members.
/// https://doc.rust-lang.org/reference/procedural-macros.html#macro.proc.derive.output
pub(crate) fn preserves_definition(expression: &str) -> bool {
    if is_lint(expression) || is_prelude_control(expression) {
        return true;
    }
    let Some(inner) = expression
        .trim()
        .strip_prefix("#[")
        .or_else(|| expression.trim().strip_prefix("#!["))
        .and_then(|text| text.strip_suffix(']'))
    else {
        return false;
    };
    inner
        .trim()
        .split_once('(')
        .is_some_and(|(name, arguments)| {
            name.trim() == "derive" && arguments.trim_end().ends_with(')')
        })
}

/// Prelude controls affect name lookup rather than rewriting written items.
/// https://doc.rust-lang.org/reference/names/preludes.html
pub(crate) fn is_prelude_control(expression: &str) -> bool {
    let text = expression.trim();
    text.strip_prefix("#[")
        .or_else(|| text.strip_prefix("#!["))
        .and_then(|text| text.strip_suffix(']'))
        .is_some_and(|inner| matches!(inner.trim(), "no_std" | "no_implicit_prelude"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lint_identity_does_not_accept_qualified_or_conditional_attributes() {
        for text in [
            "#[allow(dead_code)]",
            "#![warn(unused)]",
            "#[deny (unused)]",
            "#[forbid(unsafe_code)]",
            "#[expect(unused, reason = \"intentional\")]",
        ] {
            assert!(is_lint(text), "{text}");
        }
        assert!(preserves_definition("#[derive(fixture::Append)]"));
        assert!(preserves_definition("#![no_std]"));
        assert!(preserves_definition("#[no_implicit_prelude]"));
        assert!(!preserves_definition("#[tool::no_std]"));
        assert!(!preserves_definition("#[tool::derive(Clone)]"));
        assert!(!preserves_definition("#[cfg_attr(test, derive(Clone))]"));
        for text in [
            "#[tool::allow(dead_code)]",
            "#[cfg_attr(test, allow(dead_code))]",
            "#[allow_extra(unused)]",
            "#[derive(Clone)]",
            "#[allow]",
            "#[rewrite::lift]",
        ] {
            assert!(!is_lint(text), "{text}");
        }
    }
}
