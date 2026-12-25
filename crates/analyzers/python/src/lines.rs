//! Standalone lexical line classification; no parser initialization or compiler execution.
/// Definition of this language pack's standalone lexical counter.
pub const LINE_COUNTER_ID: &str = "python-lexical-lines";
pub const LINE_COUNTER_VERSION: &str = "1";
use codegraide_core::{LineCounts, LineKind, count_physical_lines};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum PythonString {
    Single(u8),
    Triple(u8),
}

#[derive(Debug, Default)]
struct PythonState {
    string: Option<PythonString>,
    escaped: bool,
}

pub fn count_lines(bytes: &[u8]) -> LineCounts {
    let mut state = PythonState::default();
    count_physical_lines(bytes, |line| classify_python_line(line, &mut state))
}

fn classify_python_line(line: &[u8], state: &mut PythonState) -> LineKind {
    let mut source = state.string.is_some();
    let mut comment = false;
    let mut index = 0;

    while index < line.len() {
        if let Some(string) = state.string {
            source = true;
            match string {
                PythonString::Triple(quote) => {
                    if line[index..].starts_with(&[quote, quote, quote]) && !state.escaped {
                        state.string = None;
                        state.escaped = false;
                        index += 3;
                    } else {
                        state.escaped = line[index] == b'\\' && !state.escaped;
                        if line[index] != b'\\' {
                            state.escaped = false;
                        }
                        index += 1;
                    }
                }
                PythonString::Single(quote) => {
                    if line[index] == quote && !state.escaped {
                        state.string = None;
                    }
                    state.escaped = line[index] == b'\\' && !state.escaped;
                    if line[index] != b'\\' {
                        state.escaped = false;
                    }
                    index += 1;
                }
            }
            continue;
        }

        if line[index].is_ascii_whitespace() {
            index += 1;
            continue;
        }

        if line[index] == b'#' {
            comment = true;
            break;
        }

        if line[index] == b'\'' || line[index] == b'"' {
            let quote = line[index];
            if line[index..].starts_with(&[quote, quote, quote]) {
                state.string = Some(PythonString::Triple(quote));
                source = true;
                index += 3;
            } else {
                state.string = Some(PythonString::Single(quote));
                source = true;
                index += 1;
            }
            continue;
        }

        source = true;
        index += 1;
    }

    LineKind::from_presence(source, comment)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn count(source: &str, _: &str) -> LineCounts {
        count_lines(source.as_bytes())
    }
    #[test]
    fn counts_python_code_comments_and_blank_lines() {
        let counts = count("# comment\n\nvalue = 1 # trailing\n", "python");

        assert_eq!(counts.total, 3);
        assert_eq!(counts.source, 1);
        assert_eq!(counts.comment, 1);
        assert_eq!(counts.blank, 1);
    }

    #[test]
    fn treats_python_strings_and_docstrings_as_source() {
        let counts = count("\"\"\"doc\n# text\n\"\"\"\n", "python");

        assert_eq!(counts.total, 3);
        assert_eq!(counts.source, 3);
        assert_eq!(counts.comment, 0);
        assert_eq!(counts.blank, 0);
    }

    #[test]
    fn an_empty_file_has_no_physical_lines() {
        assert_eq!(count("", "python").total, 0);
    }
}
