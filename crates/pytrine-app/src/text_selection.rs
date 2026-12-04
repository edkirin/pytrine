//! Text selection over a list of lines, in line/byte coordinates.
//!
//! Kept independent of rendering so it works with virtualized lists: lines
//! scrolled out of view are still part of the selection and of the copy.

use std::ops::Range;

gpui_kit::actions!(text_selection, [CopySelection, SelectAllText]);

/// Key context of views with selectable text (the output and the source
/// preview), for the copy / select all bindings.
pub const TEXT_CONTEXT: &str = "SelectableText";

/// A position: line index and byte offset within the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct TextPos {
    pub line: usize,
    pub col: usize,
}

impl TextPos {
    pub fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: TextPos,
    pub head: TextPos,
}

/// Clamps `col` into `text` on a char boundary.
fn clamp(text: &str, col: usize) -> usize {
    let mut col = col.min(text.len());
    while !text.is_char_boundary(col) {
        col -= 1;
    }
    col
}

impl Selection {
    pub fn caret(pos: TextPos) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn ordered(&self) -> (TextPos, TextPos) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Selected byte range within line `ix` of length `len`, if any.
    pub fn range_in_line(&self, ix: usize, text: &str) -> Option<Range<usize>> {
        let (start, end) = self.ordered();
        if self.is_empty() || ix < start.line || ix > end.line {
            return None;
        }
        let from = if ix == start.line {
            clamp(text, start.col)
        } else {
            0
        };
        let to = if ix == end.line {
            clamp(text, end.col)
        } else {
            text.len()
        };
        (from < to).then_some(from..to)
    }

    /// The selected text, lines joined with `\n`.
    pub fn text<'a>(&self, lines: impl Fn(usize) -> Option<&'a str>) -> String {
        let (start, end) = self.ordered();
        let mut out = String::new();
        for ix in start.line..=end.line {
            let Some(text) = lines(ix) else { break };
            let from = if ix == start.line {
                clamp(text, start.col)
            } else {
                0
            };
            let to = if ix == end.line {
                clamp(text, end.col)
            } else {
                text.len()
            };
            if from < to {
                out.push_str(&text[from..to]);
            }
            if ix != end.line {
                out.push('\n');
            }
        }
        out
    }

    /// Selects the word around `col` in line `ix`.
    pub fn word(ix: usize, text: &str, col: usize) -> Self {
        let col = clamp(text, col);
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let start = text[..col]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c))
            .last()
            .map_or(col, |(i, _)| i);
        let end = text[col..]
            .char_indices()
            .find(|(_, c)| !is_word(*c))
            .map_or(text.len(), |(i, _)| col + i);
        Self {
            anchor: TextPos::new(ix, start),
            head: TextPos::new(ix, end),
        }
    }

    /// Selects the whole line `ix`, including its line break.
    pub fn line(ix: usize) -> Self {
        Self {
            anchor: TextPos::new(ix, 0),
            head: TextPos::new(ix + 1, 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: [&str; 3] = ["hello world", "čšž ok", "end"];

    fn get(ix: usize) -> Option<&'static str> {
        LINES.get(ix).copied()
    }

    #[test]
    fn multi_line_text_and_ranges() {
        let sel = Selection {
            anchor: TextPos::new(2, 2),
            head: TextPos::new(0, 6),
        };
        assert_eq!(sel.text(get), "world\nčšž ok\nen");
        assert_eq!(sel.range_in_line(0, LINES[0]), Some(6..11));
        assert_eq!(sel.range_in_line(1, LINES[1]), Some(0..LINES[1].len()));
        assert_eq!(sel.range_in_line(2, LINES[2]), Some(0..2));
        assert_eq!(sel.range_in_line(3, ""), None);
    }

    #[test]
    fn clamps_inside_multibyte_chars() {
        let sel = Selection {
            anchor: TextPos::new(1, 1),
            head: TextPos::new(1, 4),
        };
        assert_eq!(sel.text(get), "čš");
    }

    #[test]
    fn word_and_line() {
        assert_eq!(Selection::word(0, LINES[0], 8).text(get), "world");
        assert_eq!(Selection::word(0, LINES[0], 0).text(get), "hello");
        assert_eq!(Selection::line(0).text(get), "hello world\n");
        assert!(Selection::caret(TextPos::new(0, 3)).is_empty());
    }
}
