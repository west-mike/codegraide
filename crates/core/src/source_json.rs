//! Shared JSON source coordinates; independent of analysis and graph reports.
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct JsonSourceSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub start: JsonSourcePosition,
    pub end: JsonSourcePosition,
}

#[derive(Debug, Serialize)]
pub struct JsonSourcePosition {
    pub line: usize,
    pub column: usize,
}

impl JsonSourceSpan {
    pub(crate) fn from_span(span: crate::source_model::SourceSpan) -> Self {
        Self {
            start_byte: span.start_byte,
            end_byte: span.end_byte,
            start: JsonSourcePosition {
                line: span.start.line,
                column: span.start.column,
            },
            end: JsonSourcePosition {
                line: span.end.line,
                column: span.end.column,
            },
        }
    }
}
