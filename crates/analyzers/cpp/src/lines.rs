//! Standalone lexical line classification; no parser initialization or compiler execution.
pub const C_LINE_COUNTER_ID: &str = "c-lexical-lines";
pub const C_LINE_COUNTER_VERSION: &str = "1";
/// Definition of this language pack's standalone lexical counter.
pub const LINE_COUNTER_ID: &str = "cpp-lexical-lines";
pub const LINE_COUNTER_VERSION: &str = "1";
use codegraide_core::{LineCounts, LineKind, count_physical_lines};

#[derive(Debug)]
enum StringState {
    Quoted(u8),
    Raw(Vec<u8>),
}

#[derive(Debug, Default)]
struct LineState {
    raw_strings: bool,
    block_comment_depth: usize,
    string: Option<StringState>,
    escaped: bool,
}

impl LineState {
    /// Borrow the active terminator; release that borrow before clearing closed state.
    fn consume_string(&mut self, bytes: &[u8]) -> Option<usize> {
        let byte = *bytes.first()?;
        let (consumed, closed) = match self.string.as_ref()? {
            StringState::Quoted(quote) => {
                let closed = byte == *quote && !self.escaped;
                self.escaped = byte == b'\\' && !self.escaped;
                (1, closed)
            }
            StringState::Raw(terminator) => {
                let closed = bytes.starts_with(terminator);
                (if closed { terminator.len() } else { 1 }, closed)
            }
        };
        if closed {
            self.string = None;
        }
        Some(consumed)
    }
}

pub fn count_lines(bytes: &[u8]) -> LineCounts {
    count_with_raw_strings(bytes, true)
}
pub fn count_c_lines(bytes: &[u8]) -> LineCounts {
    count_with_raw_strings(bytes, false)
}
fn count_with_raw_strings(bytes: &[u8], raw_strings: bool) -> LineCounts {
    let mut state = LineState {
        raw_strings,
        ..LineState::default()
    };
    count_physical_lines(bytes, |line| classify_line(line, &mut state))
}

fn classify_line(line: &[u8], state: &mut LineState) -> LineKind {
    let mut source = state.string.is_some();
    let mut comment = state.block_comment_depth > 0;
    let mut index = 0;

    while index < line.len() {
        if let Some(consumed) = state.consume_string(&line[index..]) {
            source = true;
            index += consumed;
            continue;
        }

        if state.block_comment_depth > 0 {
            comment = true;
            if line[index..].starts_with(b"*/") {
                state.block_comment_depth -= 1;
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }

        if line[index].is_ascii_whitespace() {
            index += 1;
            continue;
        }

        if line[index..].starts_with(b"//") {
            comment = true;
            break;
        }

        if line[index..].starts_with(b"/*") {
            comment = true;
            state.block_comment_depth = 1;
            index += 2;
            continue;
        }

        if let Some((raw, consumed)) = raw_string_start(&line[index..], state.raw_strings) {
            source = true;
            state.string = Some(StringState::Raw(raw));
            index += consumed;
            continue;
        }

        if line[index] == b'"' || line[index] == b'\'' {
            source = true;
            state.string = Some(StringState::Quoted(line[index]));
            state.escaped = false;
            index += 1;
            continue;
        }

        source = true;
        index += 1;
    }

    LineKind::from_presence(source, comment)
}

fn raw_string_start(bytes: &[u8], enabled: bool) -> Option<(Vec<u8>, usize)> {
    if enabled && bytes.starts_with(b"R\"") {
        let open_paren = bytes[2..].iter().position(|byte| *byte == b'(')? + 2;
        let delimiter = &bytes[2..open_paren];
        if delimiter.len() > 16
            || !delimiter
                .iter()
                .all(|byte| !byte.is_ascii_whitespace() && *byte != b'(' && *byte != b')')
        {
            return None;
        }

        let mut terminator = Vec::with_capacity(delimiter.len() + 2);
        terminator.push(b')');
        terminator.extend_from_slice(delimiter);
        terminator.push(b'"');
        return Some((terminator, open_paren + 1));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn count(source: &str, _: &str) -> LineCounts {
        count_lines(source.as_bytes())
    }
    #[test]
    fn counts_c_like_block_comments_and_mixed_lines() {
        let counts = count("/* start\n\nend */\nint x = 1; // note\n", "cpp");

        assert_eq!(counts.total, 4);
        assert_eq!(counts.source, 1);
        assert_eq!(counts.comment, 3);
        assert_eq!(counts.blank, 0);
    }

    #[test]
    fn handles_cpp_raw_strings_with_delimiters() {
        let counts = count("auto x = R\"tag(// text\n/* text */)tag\";\n", "cpp");

        assert_eq!(counts.total, 2);
        assert_eq!(counts.source, 2);
        assert_eq!(counts.comment, 0);
    }

    #[test]
    fn block_comments_do_not_nest() {
        for counter in [count_lines, count_c_lines] {
            let counts = counter(b"/* outer /* inner */\nint main() { return 0; }\n");
            assert_eq!((counts.source, counts.comment), (1, 1));
        }
    }
    #[test]
    fn long_raw_strings_retain_near_matches_and_resume_comment_scanning() {
        let source = format!(
            "{}{}\n{}\n// actual comment\n",
            "R\"tag(",
            "// /* near quote \" ".repeat(2048),
            ")tag\""
        );
        let counts = count_lines(source.as_bytes());
        assert_eq!(
            (counts.total, counts.source, counts.comment, counts.blank),
            (3, 2, 1, 0)
        );
    }
}
