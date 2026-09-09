//! Bounded written control flow; this is not a runtime execution trace.
use crate::syntax::{children, text};
use codegraide_core::{CallFlow, CallFlowKind as K};
use tree_sitter::Node;

pub(crate) fn extract(body: Node<'_>, source: &[u8]) -> CallFlow {
    Builder {
        source,
        remaining: 2000,
    }
    .walk(body, 0)
}
struct Builder<'a> {
    source: &'a [u8],
    remaining: usize,
}
impl Builder<'_> {
    fn item(
        &self,
        n: Node<'_>,
        kind: K,
        label: impl Into<String>,
        children: Vec<CallFlow>,
    ) -> CallFlow {
        CallFlow {
            kind,
            text: label.into(),
            line: n.start_position().row + 1,
            column: n.start_position().column + 1,
            children,
        }
    }
    fn walk(&mut self, n: Node<'_>, depth: usize) -> CallFlow {
        if depth > 60 || self.remaining == 0 {
            return self.item(n, K::Unsupported, "Structure limit reached", vec![]);
        }
        self.remaining -= 1;
        let label = text(n, self.source).chars().take(300).collect::<String>();
        if n.has_error()
            || matches!(
                n.kind(),
                "macro_invocation" | "macro_definition" | "closure_expression" | "function_item"
            )
        {
            return self.item(n, K::Unsupported, label, vec![]);
        }
        if n.kind() == "if_expression" {
            let mut sequence = vec![];
            if let Some(condition) = n.child_by_field_name("condition") {
                let flow = self.walk(condition, depth + 1);
                sequence.push(self.item(
                    condition,
                    K::Condition,
                    text(condition, self.source),
                    vec![flow],
                ));
            }
            let mut branches = vec![];
            for (field, name) in [("consequence", "Then"), ("alternative", "Else")] {
                if let Some(branch) = n.child_by_field_name(field) {
                    let flow = self.walk(branch, depth + 1);
                    branches.push(self.item(branch, K::Branch, name, vec![flow]));
                } else if field == "alternative" {
                    branches.push(self.item(n, K::Branch, "Otherwise continue", vec![]));
                }
            }
            sequence.push(self.item(n, K::Alternatives, "Choose a branch", branches));
            return self.item(n, K::Sequence, "If", sequence);
        }
        if n.kind() == "try_expression" {
            let evaluated = self.nested(n, depth);
            let alternatives = self.item(
                n,
                K::Alternatives,
                "? propagation",
                vec![
                    self.item(n, K::Branch, "Success: continue with value", vec![]),
                    self.item(
                        n,
                        K::Exit,
                        "Residual: return from enclosing callable or try block",
                        vec![],
                    ),
                ],
            );
            return self.item(
                n,
                K::Sequence,
                label,
                evaluated.into_iter().chain([alternatives]).collect(),
            );
        }
        if n.kind() == "binary_expression"
            && n.child_by_field_name("operator")
                .is_some_and(|op| matches!(text(op, self.source).as_str(), "&&" | "||"))
        {
            let mut sequence = vec![];
            if let Some(left) = n.child_by_field_name("left") {
                sequence.push(self.walk(left, depth + 1));
            }
            if let Some(right) = n.child_by_field_name("right") {
                let flow = self.walk(right, depth + 1);
                sequence.push(self.item(
                    right,
                    K::Alternatives,
                    "Short circuit: right operand evaluated only when needed",
                    vec![flow],
                ));
            }
            return self.item(n, K::Sequence, label, sequence);
        }
        let kind = match n.kind() {
            "block" | "expression_statement" | "else_clause" | "arguments" => K::Sequence,
            "match_expression" => K::Sequence,
            "match_block" => K::Alternatives,
            "match_arm" => K::Branch,
            "for_expression" | "while_expression" | "loop_expression" => K::Loop,
            "return_expression" | "break_expression" | "continue_expression" => K::Exit,
            "call_expression" | "struct_expression" => K::Call,
            "await_expression" => K::Unspecified,
            _ => K::Statement,
        };
        let children = self.nested(n, depth);
        self.item(
            n,
            kind,
            if n.kind() == "await_expression" {
                format!("Await: suspension and resumption are runtime-dependent · {label}")
            } else {
                label
            },
            children,
        )
    }
    fn nested(&mut self, n: Node<'_>, depth: usize) -> Vec<CallFlow> {
        let mut result = vec![];
        for child in children(n).into_iter().filter(|c| {
            !c.kind().ends_with("comment")
                && (c.named_child_count() > 0
                    || c.kind().ends_with("_expression")
                    || c.kind() == "block")
        }) {
            if self.remaining == 0 {
                result.push(self.item(child, K::Unsupported, "Structure limit reached", vec![]));
                break;
            }
            let mut flow = self.walk(child, depth + 1);
            if n.child_by_field_name("condition") == Some(child)
                || (n.kind() == "match_expression" && n.child_by_field_name("value") == Some(child))
            {
                flow.kind = K::Condition;
            }
            result.push(flow);
        }
        result
    }
}
