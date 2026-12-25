//! Standalone lexical line classification; no parser initialization or compiler execution.
/// Definition of this language pack's standalone lexical counter.
pub const LINE_COUNTER_ID: &str = "rust-lexical-lines";
pub const LINE_COUNTER_VERSION: &str = "1";
use codegraide_core::{LineCounts, LineKind, count_physical_lines};

#[derive(Debug)]
enum StringState {
    Quoted(u8),
    Raw(Vec<u8>),
}

#[derive(Debug, Default)]
struct LineState {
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
    let mut state = LineState::default();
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
            if line[index..].starts_with(b"/*") {
                state.block_comment_depth += 1;
                index += 2;
            } else if line[index..].starts_with(b"*/") {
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

        if let Some((raw, consumed)) = raw_string_start(&line[index..]) {
            source = true;
            state.string = Some(StringState::Raw(raw));
            index += consumed;
            continue;
        }

        // Rust lifetimes and labels start with an apostrophe but do not open strings.
        if line[index] == b'\'' && !rust_character_literal(&line[index..]) {
            source = true;
            index += 1;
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

/// Recognize the closing quote of one Rust character, including escaped characters.
/// An apostrophe without that closing quote belongs to a lifetime or loop label.
fn rust_character_literal(bytes: &[u8]) -> bool {
    let Some(rest) = bytes.get(1..) else {
        return false;
    };
    let end = if rest.first() == Some(&b'\\') {
        match rest.get(1) {
            Some(b'x') => 4,
            Some(b'u') if rest.get(2) == Some(&b'{') => {
                let Some(close) = rest.iter().position(|byte| *byte == b'}') else {
                    return false;
                };
                close + 1
            }
            Some(_) => 2,
            None => return false,
        }
    } else {
        match rest.first() {
            Some(0..=127) => 1,
            Some(192..=223) => 2,
            Some(224..=239) => 3,
            Some(240..=247) => 4,
            _ => return false,
        }
    };
    rest.get(end) == Some(&b'\'')
}

fn raw_string_start(bytes: &[u8]) -> Option<(Vec<u8>, usize)> {
    if bytes.first() == Some(&b'r') {
        let quote_index = bytes.iter().position(|byte| *byte == b'"')?;
        let prefix = &bytes[..quote_index];
        if prefix[1..].iter().all(|byte| *byte == b'#') {
            let hashes = &prefix[1..];
            let mut terminator = Vec::with_capacity(hashes.len() + 1);
            terminator.push(b'"');
            terminator.extend_from_slice(hashes);
            return Some((terminator, quote_index + 1));
        }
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
    fn ignores_comment_markers_inside_strings() {
        let counts = count("const char* x = \"// not a comment\";\n", "rust");

        assert_eq!(counts.total, 1);
        assert_eq!(counts.source, 1);
        assert_eq!(counts.comment, 0);
        assert_eq!(counts.blank, 0);
    }

    #[test]
    fn handles_rust_raw_strings() {
        let counts = count("let x = r#\"// text\n/* text */\"#;\n", "rust");

        assert_eq!(counts.total, 2);
        assert_eq!(counts.source, 2);
        assert_eq!(counts.comment, 0);
    }

    #[test]
    fn rust_lifetimes_and_labels_do_not_consume_following_lines() {
        let counts = count(
            "pub fn value<'a>(x: &'a str) -> &'a str { x }\n// comment\n\n",
            "rust",
        );
        assert_eq!((counts.source, counts.comment, counts.blank), (1, 1, 1));
        let counts = count(
            "fn main() { 'outer: loop { break 'outer; } }\n// comment\n",
            "rust",
        );
        assert_eq!((counts.source, counts.comment), (1, 1));
    }

    #[test]
    fn rust_characters_keep_comment_markers_inside_literals() {
        for literal in [
            r"'a'",
            "'é'",
            r"'\n'",
            r"'\x2f'",
            r"'\u{2f}'",
            r"'\''",
            r"'\\'",
        ] {
            assert!(rust_character_literal(literal.as_bytes()), "{literal}");
            let counts = count(
                &format!("let x = {literal}; // trailing\n// comment\n"),
                "rust",
            );
            assert_eq!((counts.source, counts.comment), (1, 1), "{literal}");
        }
        for lifetime in ["'a", "'static", "'label:"] {
            assert!(!rust_character_literal(lifetime.as_bytes()));
        }
    }
    #[test]
    fn block_comments_nest() {
        let counts = count_lines(b"/* outer /* inner */\nstill comment */\npub fn value() {}\n");
        assert_eq!((counts.source, counts.comment), (1, 2));
    }
    #[test]
    fn long_raw_strings_retain_near_matches_and_resume_comment_scanning() {
        let source = format!(
            "{}{}\n{}\n// actual comment\n",
            "r###\"",
            "// /* near quote \" ".repeat(2048),
            "\"###"
        );
        let counts = count_lines(source.as_bytes());
        assert_eq!(
            (counts.total, counts.source, counts.comment, counts.blank),
            (3, 2, 1, 0)
        );
    }
}
