//! Borrowed grammar helpers; extraction owns the resulting normalized facts.
use codegraide_core::{SourcePosition, SourceSpan};
use tree_sitter::Node;

pub(crate) fn text(n: Node<'_>, source: &[u8]) -> String {
    String::from_utf8_lossy(&source[n.byte_range()]).into_owned()
}
pub(crate) fn span(n: Node<'_>) -> SourceSpan {
    SourceSpan {
        start_byte: n.start_byte(),
        end_byte: n.end_byte(),
        start: SourcePosition {
            line: n.start_position().row + 1,
            column: n.start_position().column + 1,
        },
        end: SourcePosition {
            line: n.end_position().row + 1,
            column: n.end_position().column + 1,
        },
    }
}
pub(crate) fn children(n: Node<'_>) -> Vec<Node<'_>> {
    n.named_children(&mut n.walk()).collect()
}
