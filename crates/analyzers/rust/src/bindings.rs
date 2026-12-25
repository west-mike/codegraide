//! Written value bindings used to avoid inventing exact call targets.
//! These nodes are borrowed only during extraction; shared facts retain no AST.
use crate::nodes::{children, span, text};
use tree_sitter::Node;

fn pattern_binds(pattern: Node<'_>, name: &str, source: &[u8]) -> bool {
    match pattern.kind() {
        "identifier" | "shorthand_field_identifier" | "self" => text(pattern, source) == name,
        "field_pattern" => pattern
            .child_by_field_name("pattern")
            .or_else(|| pattern.child_by_field_name("name"))
            .is_some_and(|p| pattern_binds(p, name, source)),
        "scoped_identifier" | "type_identifier" | "field_identifier" => false,
        _ => {
            let ty = pattern.child_by_field_name("type");
            let condition = pattern.child_by_field_name("condition");
            children(pattern).into_iter().any(|child| {
                Some(child) != ty && Some(child) != condition && pattern_binds(child, name, source)
            })
        }
    }
}

fn binds(node: Node<'_>, name: &str, source: &[u8]) -> bool {
    node.child_by_field_name("pattern")
        .is_some_and(|p| pattern_binds(p, name, source))
}

fn condition_binding<'a>(
    condition: Node<'a>,
    before: usize,
    name: &str,
    source: &[u8],
) -> Option<Node<'a>> {
    if condition.kind() == "let_condition" {
        return (condition.end_byte() <= before && binds(condition, name, source))
            .then_some(condition);
    }
    if condition.kind() == "let_chain" {
        return children(condition)
            .into_iter()
            .rev()
            .find_map(|child| condition_binding(child, before, name, source));
    }
    None
}

pub(crate) fn local_binding<'a>(call: Node<'a>, name: &str, source: &[u8]) -> Option<Node<'a>> {
    let mut node = call;
    while let Some(parent) = node.parent() {
        match parent.kind() {
            "block" => {
                if let Some(binding) = children(parent).into_iter().rev().find(|n| {
                    n.end_byte() <= node.start_byte()
                        && n.kind() == "let_declaration"
                        && binds(*n, name, source)
                }) {
                    return Some(binding);
                }
            }
            "for_expression" if parent.child_by_field_name("body") == Some(node) => {
                if binds(parent, name, source) {
                    return Some(parent);
                }
            }
            "match_arm" => {
                if binds(parent, name, source) {
                    return Some(parent);
                }
            }
            "if_expression" | "while_expression" => {
                // Bindings apply to the successful branch and subsequent chain
                // operands, never the initializer itself or the else branch.
                if parent.child_by_field_name("alternative") != Some(node) {
                    if let Some(binding) = parent
                        .child_by_field_name("condition")
                        .and_then(|c| condition_binding(c, call.start_byte(), name, source))
                    {
                        return Some(binding);
                    }
                }
            }
            "function_item" | "closure_expression" => {
                if let Some(binding) =
                    parent
                        .child_by_field_name("parameters")
                        .and_then(|parameters| {
                            children(parameters).into_iter().find(|p| {
                                if p.kind() == "parameter" {
                                    binds(*p, name, source)
                                } else {
                                    pattern_binds(*p, name, source)
                                }
                            })
                        })
                {
                    return Some(binding);
                }
                // An outer value still prevents resolving to a same-named module
                // function when a nested fn illegally tries to capture it. Keep
                // that call dynamic; syntax analysis cannot certify capture legality.
            }
            _ => {}
        }
        node = parent;
    }
    None
}

pub(crate) struct BindingType {
    pub mutable: Option<bool>,
    pub nominal: String,
    pub spelling: String,
    pub span: codegraide_core::SourceSpan,
}

pub(crate) fn binding_type(call: Node<'_>, name: &str, source: &[u8]) -> Option<BindingType> {
    let binding = local_binding(call, name, source)?;
    let mut node = call;
    while let Some(parent) = node.parent() {
        if parent.kind() == "function_item" {
            if binding.start_byte() < parent.start_byte() {
                return None;
            }
            break;
        }
        node = parent;
    }
    if binding
        .child_by_field_name("pattern")
        .is_some_and(|p| text(p, source) == name)
    {
        let annotation = written_type(binding)?;
        let hint = nominal_type(annotation, source)?;
        let head = hint.split("::").next().unwrap_or_default();
        if generic_type_parameter(binding, head, source) {
            return None;
        }
        Some(BindingType {
            mutable: binding_mutable(binding),
            nominal: hint,
            spelling: binding_spelling(binding, annotation, source)?,
            span: span(annotation),
        })
    } else {
        None
    }
}

fn binding_spelling(binding: Node<'_>, annotation: Node<'_>, source: &[u8]) -> Option<String> {
    if binding.child_by_field_name("type").is_some() {
        return Some(text(annotation, source));
    }
    let value = binding.child_by_field_name("value")?;
    // written_type accepts only reference wrappers followed by a struct expression.
    // Preserve that prefix through the nominal name, without copying its fields.
    std::str::from_utf8(source.get(value.start_byte()..annotation.end_byte())?)
        .ok()
        .map(str::to_owned)
}

// An explicit annotation takes precedence over initializer evidence because it
// can express a coercion. Calls/factories are not assumed to return their owner.
fn written_type(binding: Node<'_>) -> Option<Node<'_>> {
    if let Some(annotation) = binding.child_by_field_name("type") {
        return Some(annotation);
    }
    let mut value = binding.child_by_field_name("value")?;
    while value.kind() == "reference_expression" {
        value = value.child_by_field_name("value")?;
    }
    (value.kind() == "struct_expression")
        .then(|| value.child_by_field_name("name"))
        .flatten()
}

fn nominal_type(mut ty: Node<'_>, source: &[u8]) -> Option<String> {
    while ty.kind() == "reference_type" {
        ty = ty.child_by_field_name("type")?;
    }
    if ty.kind() == "generic_type" {
        let arguments = children(ty.child_by_field_name("type_arguments")?);
        if arguments.is_empty()
            || arguments
                .iter()
                .any(|argument| argument.kind() != "lifetime")
        {
            // Type/const arguments can select different implementations. Keep
            // those unresolved until applicability/substitution is represented.
            return None;
        }
        ty = ty.child_by_field_name("type")?;
    }
    matches!(ty.kind(), "type_identifier" | "scoped_type_identifier").then(|| text(ty, source))
}

/// Generic parameters shadow concrete type names even in qualified calls.
pub(crate) fn generic_type_parameter(mut node: Node<'_>, head: &str, source: &[u8]) -> bool {
    loop {
        if node
            .child_by_field_name("type_parameters")
            .is_some_and(|parameters| {
                children(parameters).into_iter().any(|parameter| {
                    parameter
                        .child_by_field_name("name")
                        .is_some_and(|name| text(name, source) == head)
                })
            })
        {
            return true;
        }
        let Some(parent) = node.parent() else {
            return false;
        };
        node = parent;
    }
}

// Only simple bindings with a complete written modifier inventory supply evidence.
fn binding_mutable(binding: Node<'_>) -> Option<bool> {
    if binding.has_error() || !matches!(binding.kind(), "let_declaration" | "parameter") {
        return None;
    }
    let mut previous = binding.prev_named_sibling();
    while let Some(node) = previous {
        if node.kind() == "attribute_item" {
            return None;
        }
        if !node.kind().ends_with("comment") {
            break;
        }
        previous = node.prev_named_sibling();
    }
    Some(
        children(binding)
            .iter()
            .any(|node| node.kind() == "mutable_specifier"),
    )
}
