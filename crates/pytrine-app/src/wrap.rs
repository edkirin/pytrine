//! Soft wrap for the monospace views (preview and output).
//!
//! Lines are split into visual rows of at most `columns` characters,
//! preferring to break after a space. Every row has the same height, so the
//! views keep using a virtualized `uniform_list`; a row maps back to its
//! line and byte range for highlights, selection and hit testing.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::*;

/// One visual row: a byte range of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

impl Row {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

/// Byte ranges of the rows of `text` at `columns` characters per row.
pub fn split_line(text: &str, columns: usize) -> Vec<Range<usize>> {
    let columns = columns.max(1);
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let mut limit = text.len();
        let mut after_space = None;
        for (count, (i, ch)) in text[start..].char_indices().enumerate() {
            if count == columns {
                limit = start + i;
                break;
            }
            if ch == ' ' {
                after_space = Some(start + i + 1);
            }
        }
        if limit == text.len() {
            out.push(start..text.len());
            return out;
        }
        let end = after_space.filter(|&e| e > start).unwrap_or(limit);
        out.push(start..end);
        start = end;
    }
}

/// Visual rows of a list of lines, updated incrementally as lines are
/// appended (the output of a running test).
#[derive(Default)]
pub struct Wrapped {
    rows: Vec<Row>,
    /// Index of the first row of each line.
    line_starts: Vec<usize>,
    columns: usize,
}

impl Wrapped {
    /// Brings the rows up to date with `count` lines. Lines before the last
    /// known one are assumed unchanged unless `columns` changed or the line
    /// count dropped (a different buffer).
    pub fn update<'a>(
        &mut self,
        count: usize,
        columns: usize,
        line: impl Fn(usize) -> &'a str,
        changed: bool,
    ) {
        let known = self.line_starts.len();
        let from = if changed || columns != self.columns || count < known {
            0
        } else {
            // The last known line may have grown (output arrives in chunks).
            known.saturating_sub(1)
        };
        if from < known {
            self.rows.truncate(self.line_starts[from]);
            self.line_starts.truncate(from);
        }
        self.columns = columns;
        for ix in from..count {
            self.line_starts.push(self.rows.len());
            for r in split_line(line(ix), columns) {
                self.rows.push(Row {
                    line: ix,
                    start: r.start,
                    end: r.end,
                });
            }
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn row(&self, ix: usize) -> Option<Row> {
        self.rows.get(ix).copied()
    }

    /// The row showing byte `col` of `line`.
    pub fn row_of(&self, line: usize, col: usize) -> usize {
        let Some(&first) = self.line_starts.get(line) else {
            return self.rows.len().saturating_sub(1);
        };
        let mut ix = first;
        while let Some(next) = self.rows.get(ix + 1) {
            if next.line != line || next.start > col {
                break;
            }
            ix += 1;
        }
        ix
    }
}

/// Clips `spans` to `segment` and shifts them to start at its beginning.
pub fn clip<T: Clone>(
    spans: &[(Range<usize>, T)],
    segment: &Range<usize>,
) -> Vec<(Range<usize>, T)> {
    spans
        .iter()
        .filter_map(|(r, v)| {
            let start = r.start.max(segment.start);
            let end = r.end.min(segment.end);
            (start < end).then(|| (start - segment.start..end - segment.start, v.clone()))
        })
        .collect()
}

/// Columns of monospace text that fit in `width`.
pub fn columns(width: Pixels, font_family: &SharedString, size: Pixels, window: &Window) -> usize {
    let text_system = window.text_system();
    let id = text_system.resolve_font(&font(font_family.clone()));
    let advance = text_system
        .advance(id, size, 'm')
        .map(|s| s.width)
        .unwrap_or(size * 0.6);
    if advance <= px(0.) {
        return 80;
    }
    ((width / advance).floor() as usize).max(8)
}

/// An invisible element filling its parent that records the parent's
/// width, and asks for a new frame when it changes (soft wrap depends on
/// it).
pub fn width_probe(width: Rc<Cell<Pixels>>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if (bounds.size.width - width.get()).abs() > px(0.5) {
                width.set(bounds.size.width);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{Wrapped, clip, split_line};

    #[test]
    fn splits_at_spaces_when_possible() {
        assert_eq!(split_line("", 5), vec![0..0]);
        assert_eq!(split_line("abc", 5), vec![0..3]);
        assert_eq!(split_line("aaa bbb ccc", 5), vec![0..4, 4..8, 8..11]);
        assert_eq!(split_line("abcdefghij", 4), vec![0..4, 4..8, 8..10]);
        assert_eq!(split_line("čćžšđ", 2), vec![0..4, 4..8, 8..10]);
    }

    #[test]
    fn incremental_update_matches_full_rebuild() {
        let lines = ["hello world here", "x", "a long line of output text"];
        let mut w = Wrapped::default();
        w.update(2, 6, |i| lines[i], false);
        w.update(3, 6, |i| lines[i], false);
        let mut full = Wrapped::default();
        full.update(3, 6, |i| lines[i], false);
        assert_eq!(w.rows, full.rows);
        assert_eq!(w.line_starts, full.line_starts);
        assert_eq!(w.row_of(0, 0), 0);
        assert_eq!(w.row_of(0, 13), 2);
        assert_eq!(w.row_of(1, 0), 3);
    }

    #[test]
    fn clips_and_shifts() {
        let spans = vec![(0..3, 'a'), (3..10, 'b')];
        assert_eq!(clip(&spans, &(2..6)), vec![(0..1, 'a'), (1..4, 'b')]);
    }
}
