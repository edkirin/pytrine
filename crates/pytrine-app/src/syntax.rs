//! Python syntax highlighting with tree-sitter.
//!
//! The output is UI-agnostic: a list of lines, each with byte ranges tagged
//! with a [`Token`]. The theme maps tokens to colors at render time, so a
//! theme switch does not require re-highlighting.

use std::ops::Range;
use std::sync::LazyLock;

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

/// Semantic syntax categories, mapped to [`crate::theme::SyntaxColors`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Keyword,
    String,
    Escape,
    Number,
    Comment,
    Function,
    FunctionBuiltin,
    Type,
    Constant,
    VariableBuiltin,
    Property,
    Decorator,
    Operator,
    Punctuation,
}

/// Capture names we recognise, in the order matching [`token_for`].
const CAPTURE_NAMES: &[&str] = &[
    "keyword",
    "string",
    "escape",
    "number",
    "comment",
    "function",
    "function.method",
    "function.builtin",
    "constructor",
    "type",
    "type.builtin",
    "constant",
    "constant.builtin",
    "variable.builtin",
    "property",
    "attribute",
    "operator",
    "punctuation",
    "embedded",
];

fn token_for(capture_ix: usize) -> Option<Token> {
    Some(match CAPTURE_NAMES[capture_ix] {
        "keyword" => Token::Keyword,
        "string" => Token::String,
        "escape" => Token::Escape,
        "number" => Token::Number,
        "comment" => Token::Comment,
        "function" | "function.method" => Token::Function,
        "function.builtin" => Token::FunctionBuiltin,
        "constructor" | "type" | "type.builtin" => Token::Type,
        "constant" | "constant.builtin" => Token::Constant,
        "variable.builtin" => Token::VariableBuiltin,
        "property" => Token::Property,
        "attribute" => Token::Decorator,
        "operator" => Token::Operator,
        "punctuation" => Token::Punctuation,
        _ => return None,
    })
}

static PYTHON: LazyLock<HighlightConfiguration> = LazyLock::new(|| {
    let mut config = HighlightConfiguration::new(
        tree_sitter_python::LANGUAGE.into(),
        "python",
        tree_sitter_python::HIGHLIGHTS_QUERY,
        "",
        "",
    )
    .expect("bundled python highlight query is valid");
    config.configure(CAPTURE_NAMES);
    config
});

/// A line of source text with highlighted byte ranges (relative to the line).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HighlightedLine {
    pub text: String,
    pub spans: Vec<(Range<usize>, Token)>,
}

/// Splits `source` into lines, expanding tabs and dropping `\r`.
fn normalize(source: &str, tab_width: usize) -> String {
    let spaces = " ".repeat(tab_width);
    source
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', &spaces)
}

/// Returns `source` split into lines without any highlighting.
pub fn plain_lines(source: &str) -> Vec<HighlightedLine> {
    normalize(source, 4)
        .split('\n')
        .map(|line| HighlightedLine {
            text: line.to_string(),
            spans: Vec::new(),
        })
        .collect()
}

/// Highlights Python `source`. Falls back to plain lines if parsing fails.
pub fn highlight_python(source: &str) -> Vec<HighlightedLine> {
    let text = normalize(source, 4);
    let mut lines = plain_lines(&text);

    // Byte offset at which each line starts.
    let mut line_starts = Vec::with_capacity(lines.len());
    let mut offset = 0;
    for line in &lines {
        line_starts.push(offset);
        offset += line.text.len() + 1;
    }

    let mut highlighter = Highlighter::new();
    let Ok(events) = highlighter.highlight(&PYTHON, text.as_bytes(), None, |_| None) else {
        return lines;
    };

    let mut stack: Vec<Option<Token>> = Vec::new();
    for event in events {
        let Ok(event) = event else { return lines };
        match event {
            HighlightEvent::HighlightStart(h) => stack.push(token_for(h.0)),
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                let Some(token) = stack.iter().rev().find_map(|t| *t) else {
                    continue;
                };
                let mut line_ix = line_starts
                    .partition_point(|&s| s <= start)
                    .saturating_sub(1);
                let mut pos = start;
                while pos < end && line_ix < lines.len() {
                    let line_start = line_starts[line_ix];
                    let line_end = line_start + lines[line_ix].text.len();
                    let span_end = end.min(line_end);
                    if span_end > pos {
                        lines[line_ix]
                            .spans
                            .push((pos - line_start..span_end - line_start, token));
                    }
                    line_ix += 1;
                    pos = line_starts.get(line_ix).copied().unwrap_or(end);
                }
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens_of(line: &HighlightedLine) -> Vec<(&str, Token)> {
        line.spans
            .iter()
            .map(|(r, t)| (&line.text[r.clone()], *t))
            .collect()
    }

    #[test]
    fn highlights_keywords_strings_and_comments() {
        let lines = highlight_python("def test_x():\n    assert f(\"a\")  # c\n");
        assert_eq!(lines.len(), 3);
        let first = tokens_of(&lines[0]);
        assert!(first.contains(&("def", Token::Keyword)), "{first:?}");
        assert!(first.contains(&("test_x", Token::Function)), "{first:?}");
        let second = tokens_of(&lines[1]);
        assert!(second.contains(&("assert", Token::Keyword)), "{second:?}");
        assert!(second.contains(&("\"a\"", Token::String)), "{second:?}");
        assert!(second.contains(&("# c", Token::Comment)), "{second:?}");
    }

    #[test]
    fn multiline_string_is_split_per_line() {
        let lines = highlight_python("x = \"\"\"a\nb\"\"\"\n");
        assert!(tokens_of(&lines[0]).contains(&("\"\"\"a", Token::String)));
        assert_eq!(tokens_of(&lines[1]), [("b\"\"\"", Token::String)]);
    }

    #[test]
    fn tabs_and_crlf_are_normalized() {
        let lines = highlight_python("if x:\r\n\tpass\r\n");
        assert_eq!(lines[1].text, "    pass");
        assert_eq!(tokens_of(&lines[1]), [("pass", Token::Keyword)]);
    }
}
