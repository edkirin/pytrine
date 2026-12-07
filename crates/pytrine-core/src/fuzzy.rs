//! Small fuzzy matcher for quick open and the command palette.
//!
//! Every query character must appear in order in the candidate (ignoring
//! case). The score rewards consecutive matches, matches at word starts
//! (after `/`, `_`, `.`, `:`, `-`, space or a lower→upper case change) and
//! matches in the last path segment; shorter candidates win ties.

/// A match: score (higher is better) and matched byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i64,
    pub positions: Vec<usize>,
}

fn is_separator(c: char) -> bool {
    matches!(c, '/' | '\\' | '_' | '.' | ':' | '-' | ' ' | '[')
}

/// Matches `query` against `candidate`; `None` if not all characters match.
/// Whitespace in the query is ignored.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if query.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            positions: Vec::new(),
        });
    }
    let chars: Vec<(usize, char)> = candidate.char_indices().collect();
    let last_segment = candidate.rfind(['/', '\\']).map_or(0, |i| i + 1);

    // Greedy forward pass, preferring word starts: for each query char take
    // the earliest word-start match if one exists before the next plain match
    // would leave too few chars; a simple and predictable heuristic.
    let mut positions = Vec::with_capacity(query.len());
    let mut ci = 0;
    for (qi, &qc) in query.iter().enumerate() {
        let remaining = query.len() - qi - 1;
        let mut first = None;
        let mut boundary = None;
        let mut j = ci;
        while j < chars.len() {
            let (_, c) = chars[j];
            if c.to_lowercase().eq(std::iter::once(qc)) {
                if first.is_none() {
                    first = Some(j);
                }
                let at_boundary = j == 0 || {
                    let prev = chars[j - 1].1;
                    is_separator(prev) || (prev.is_lowercase() && c.is_uppercase())
                };
                if at_boundary && chars.len() - j > remaining {
                    boundary = Some(j);
                    break;
                }
                // Consecutive with the previous match: take it.
                if positions.last().is_some_and(|&p: &usize| p + 1 == j) {
                    break;
                }
            }
            j += 1;
        }
        let chosen = match (first, boundary) {
            (Some(f), _) if positions.last().is_some_and(|&p| p + 1 == f) => f,
            (_, Some(b)) => b,
            (Some(f), None) => f,
            (None, _) => return None,
        };
        positions.push(chosen);
        ci = chosen + 1;
    }

    let mut score: i64 = 0;
    for (k, &p) in positions.iter().enumerate() {
        let (byte, c) = chars[p];
        score += 1;
        if k > 0 && positions[k - 1] + 1 == p {
            score += 8;
        }
        if p == 0 || {
            let prev = chars[p - 1].1;
            is_separator(prev) || (prev.is_lowercase() && c.is_uppercase())
        } {
            score += 6;
        }
        if byte >= last_segment {
            score += 3;
        }
    }
    // Penalize spread and length a little.
    let spread = (positions.last().unwrap() - positions[0]) as i64;
    score -= spread / 4;
    score -= chars.len() as i64 / 16;
    Some(FuzzyMatch {
        score,
        positions: positions.into_iter().map(|p| chars[p].0).collect(),
    })
}

/// Matches `query` against all `candidates` and returns `(index, match)`
/// sorted best first, at most `limit` entries.
pub fn fuzzy_filter<'a>(
    query: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    limit: usize,
) -> Vec<(usize, FuzzyMatch)> {
    fuzzy_filter_tiered(query, candidates.into_iter().map(|c| (c, 0)), limit)
}

/// Like [`fuzzy_filter`], for `(candidate, tier)` pairs: every match of a
/// lower tier comes before any match of a higher one, whatever the scores.
pub fn fuzzy_filter_tiered<'a>(
    query: &str,
    candidates: impl IntoIterator<Item = (&'a str, u8)>,
    limit: usize,
) -> Vec<(usize, FuzzyMatch)> {
    let mut out: Vec<(usize, FuzzyMatch, usize, u8)> = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(i, (c, tier))| fuzzy_match(query, c).map(|m| (i, m, c.len(), tier)))
        .collect();
    out.sort_by(|a, b| {
        a.3.cmp(&b.3)
            .then(b.1.score.cmp(&a.1.score))
            .then(a.2.cmp(&b.2))
            .then(a.0.cmp(&b.0))
    });
    out.truncate(limit);
    out.into_iter().map(|(i, m, _, _)| (i, m)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_in_order_ignoring_case() {
        assert!(fuzzy_match("tmi", "tests/test_misc.py").is_some());
        assert!(fuzzy_match("TMI", "tests/test_misc.py").is_some());
        assert!(fuzzy_match("imt", "tests/test_misc.py").is_none());
        assert_eq!(fuzzy_match("", "x").unwrap().score, 0);
    }

    #[test]
    fn positions_are_byte_offsets() {
        let m = fuzzy_match("čb", "ač_b").unwrap();
        assert_eq!(m.positions, vec![1, 4]);
    }

    #[test]
    fn prefers_word_starts_and_file_names() {
        let candidates = [
            "src/app/misc_utils.py",
            "tests/test_misc.py",
            "tests/api/test_items.py",
        ];
        let ranked = fuzzy_filter("testmisc", candidates, 10);
        assert_eq!(ranked[0].0, 1);
        let ranked = fuzzy_filter("items", candidates, 10);
        assert_eq!(ranked[0].0, 2);
    }

    #[test]
    fn lower_tiers_come_first_whatever_the_score() {
        let candidates = [("src/misc.py", 1), ("tests/test_x_misc_y.py", 0)];
        let ranked = fuzzy_filter_tiered("misc", candidates, 10);
        assert_eq!(ranked.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 0]);
        // Within a tier the score decides.
        let candidates = [("tests/test_x_misc_y.py", 0), ("tests/misc.py", 0)];
        let ranked = fuzzy_filter_tiered("misc", candidates, 10);
        assert_eq!(ranked[0].0, 1);
    }

    #[test]
    fn camel_case_boundaries() {
        let ranked = fuzzy_filter("tc", ["TestCase", "attack"], 10);
        assert_eq!(ranked[0].0, 0);
    }
}
