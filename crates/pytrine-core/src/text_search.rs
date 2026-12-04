//! Plain-text search used by the preview, the output and the result tree.
//!
//! Matching is *smart case*: a query with an uppercase letter matches case
//! sensitively, an all-lowercase one ignores case.

use std::ops::Range;

/// Whether `query` should match case sensitively.
pub fn is_case_sensitive(query: &str) -> bool {
    query.chars().any(char::is_uppercase)
}

/// Byte ranges of the non-overlapping occurrences of `query` in `haystack`.
pub fn find_all(haystack: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    if is_case_sensitive(query) {
        return haystack
            .match_indices(query)
            .map(|(i, m)| i..i + m.len())
            .collect();
    }
    let mut out = Vec::new();
    let mut from = 0;
    while from < haystack.len() {
        let Some(len) = match_len_ignore_case(&haystack[from..], query) else {
            from += haystack[from..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        out.push(from..from + len);
        from += len.max(1);
    }
    out
}

/// Whether `haystack` contains `query` (smart case).
pub fn contains(haystack: &str, query: &str) -> bool {
    if query.is_empty() || is_case_sensitive(query) {
        haystack.contains(query)
    } else {
        haystack
            .char_indices()
            .any(|(i, _)| match_len_ignore_case(&haystack[i..], query).is_some())
    }
}

/// Byte length of the prefix of `text` that equals `query` ignoring case.
fn match_len_ignore_case(text: &str, query: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    let mut end = 0;
    for q in query.chars() {
        let (i, c) = chars.next()?;
        if !c.to_lowercase().eq(q.to_lowercase()) {
            return None;
        }
        end = i + c.len_utf8();
    }
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_case_for_lowercase_query() {
        assert_eq!(find_all("Foo foo FOO", "foo"), vec![0..3, 4..7, 8..11]);
    }

    #[test]
    fn uppercase_query_is_case_sensitive() {
        assert_eq!(find_all("Foo foo FOO", "Foo"), vec![0..3]);
    }

    #[test]
    fn non_overlapping_and_unicode() {
        assert_eq!(find_all("aaaa", "aa"), vec![0..2, 2..4]);
        assert_eq!(find_all("čČč x", "čč"), vec![0..4]);
        assert_eq!(find_all("žaba", "aba"), vec![2..5]);
    }

    #[test]
    fn empty_query_matches_nothing() {
        assert!(find_all("abc", "").is_empty());
        assert!(contains("abc", ""));
    }

    #[test]
    fn contains_smart_case() {
        assert!(contains("test_Login", "login"));
        assert!(!contains("test_login", "Login"));
    }
}
