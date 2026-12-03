//! Detection of `file:line` references in tracebacks.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// A clickable source reference inside a line of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLink {
    /// Byte range of the link text in the line.
    pub range: Range<usize>,
    /// Path as written (absolute or relative).
    pub path: String,
    /// One-based line number.
    pub line: usize,
}

static PYTEST_STYLE: LazyLock<Regex> = LazyLock::new(|| {
    // `tests/test_x.py:12: AssertionError`, `/abs/x.py:3: in f`
    Regex::new(r"(?:^|[\s(])((?:[A-Za-z]:)?[^\s:()]*\.py):(\d+)\b").unwrap()
});

static PYTHON_STYLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"File "([^"]+)", line (\d+)"#).unwrap());

/// Finds source references in `text`.
pub fn find_links(text: &str) -> Vec<SourceLink> {
    let mut out = Vec::new();
    for caps in PYTHON_STYLE.captures_iter(text) {
        let whole = caps.get(0).unwrap();
        if let Ok(line) = caps[2].parse() {
            out.push(SourceLink {
                range: whole.range(),
                path: caps[1].to_string(),
                line,
            });
        }
    }
    for caps in PYTEST_STYLE.captures_iter(text) {
        let path = caps.get(1).unwrap();
        let num = caps.get(2).unwrap();
        let range = path.start()..num.end();
        if out
            .iter()
            .any(|l| l.range.start < range.end && range.start < l.range.end)
        {
            continue;
        }
        if let Ok(line) = num.as_str().parse() {
            out.push(SourceLink {
                range,
                path: path.as_str().to_string(),
                line,
            });
        }
    }
    out.sort_by_key(|l| l.range.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_pytest_and_python_references() {
        let links = find_links("tests/test_a.py:12: AssertionError");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].path, "tests/test_a.py");
        assert_eq!(links[0].line, 12);
        assert_eq!(links[0].range, 0..18);

        let text = r#"  File "/usr/lib/python3/x.py", line 7, in f"#;
        let links = find_links(text);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].path, "/usr/lib/python3/x.py");
        assert_eq!(links[0].line, 7);
        assert_eq!(
            &text[links[0].range.clone()],
            r#"File "/usr/lib/python3/x.py", line 7"#
        );

        assert!(find_links("nothing here: 12").is_empty());
        assert_eq!(find_links(r"C:\p\t.py:3: in x")[0].path, r"C:\p\t.py");
    }
}
