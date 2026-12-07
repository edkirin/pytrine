//! Test discovery.
//!
//! Static discovery parses Python files with tree-sitter and applies pytest's
//! naming conventions, without running Python. It is instant and good enough
//! for explorer and gutter markers; the authoritative list comes from pytest
//! itself when tests run.

mod config;

use std::path::Path;

use tree_sitter::{Node, Parser};

pub use config::{Matchers, PytestConfig, read_config, tests_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestKind {
    Class,
    Function,
}

/// A test class or function found by static analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticTest {
    pub kind: TestKind,
    /// Qualified name inside the module: `["TestCart", "test_total"]`.
    pub qualname: Vec<String>,
    /// Zero-based line of the `def` / `class` keyword (after decorators).
    pub line: usize,
    /// Zero-based first line of the definition, decorators included.
    pub start_line: usize,
    /// Zero-based last line of the definition (inclusive).
    pub end_line: usize,
}

impl StaticTest {
    pub fn name(&self) -> &str {
        self.qualname.last().map(String::as_str).unwrap_or_default()
    }

    /// The pytest node id suffix: `TestCart::test_total`.
    pub fn node_suffix(&self) -> String {
        self.qualname.join("::")
    }
}

/// Converts `path` (inside `root`) to a pytest node id path: relative, with
/// forward slashes.
pub fn node_path(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

fn node_text<'a>(node: Node, source: &'a [u8]) -> &'a str {
    node.utf8_text(source).unwrap_or_default()
}

/// Unwraps `decorated_definition` to its function/class definition.
fn definition(node: Node) -> Option<Node> {
    match node.kind() {
        "function_definition" | "class_definition" => Some(node),
        "decorated_definition" => node.child_by_field_name("definition"),
        _ => None,
    }
}

fn is_unittest_class(class: Node, source: &[u8]) -> bool {
    let Some(bases) = class.child_by_field_name("superclasses") else {
        return false;
    };
    let mut cursor = bases.walk();
    bases.named_children(&mut cursor).any(|base| {
        let text = node_text(base, source);
        let last = text.rsplit('.').next().unwrap_or(text);
        last.ends_with("TestCase")
    })
}

fn has_init(body: Node, source: &[u8]) -> bool {
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .filter_map(definition)
        .any(|def| {
            def.kind() == "function_definition"
                && def
                    .child_by_field_name("name")
                    .is_some_and(|n| node_text(n, source) == "__init__")
        })
}

fn collect(
    body: Node,
    source: &[u8],
    matchers: &Matchers,
    prefix: &[String],
    unittest: bool,
    out: &mut Vec<StaticTest>,
) {
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        let Some(def) = definition(child) else {
            continue;
        };
        let Some(name_node) = def.child_by_field_name("name") else {
            continue;
        };
        let name = node_text(name_node, source).to_string();
        let line = def.start_position().row;
        let start_line = child.start_position().row;
        let end_line = child.end_position().row;
        match def.kind() {
            "function_definition" => {
                let is_test = if unittest {
                    name.starts_with("test")
                } else {
                    matchers.is_test_function(&name)
                };
                if is_test {
                    let mut qualname = prefix.to_vec();
                    qualname.push(name);
                    out.push(StaticTest {
                        kind: TestKind::Function,
                        qualname,
                        line,
                        start_line,
                        end_line,
                    });
                }
            }
            "class_definition" => {
                let Some(class_body) = def.child_by_field_name("body") else {
                    continue;
                };
                let is_unittest = is_unittest_class(def, source);
                // unittest classes are collected regardless of name; nested
                // classes inside them are not.
                let is_test = if is_unittest {
                    !unittest
                } else {
                    !unittest && matchers.is_test_class(&name) && !has_init(class_body, source)
                };
                if !is_test {
                    continue;
                }
                let mut qualname = prefix.to_vec();
                qualname.push(name);
                let start = out.len();
                out.push(StaticTest {
                    kind: TestKind::Class,
                    qualname: qualname.clone(),
                    line,
                    start_line,
                    end_line,
                });
                collect(class_body, source, matchers, &qualname, is_unittest, out);
                // A class without any tests is not worth a marker.
                if out.len() == start + 1 {
                    out.pop();
                }
            }
            _ => {}
        }
    }
}

/// Finds test classes and functions in Python `source`.
pub fn parse_tests(source: &str, matchers: &Matchers) -> Vec<StaticTest> {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let Some(tree) = parser.parse(source, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect(
        tree.root_node(),
        source.as_bytes(),
        matchers,
        &[],
        false,
        &mut out,
    );
    out
}

/// The innermost test class or function whose definition contains the
/// zero-based `line` (decorators included).
pub fn test_at_line(tests: &[StaticTest], line: usize) -> Option<&StaticTest> {
    // Nested definitions follow their class, so the last match is innermost.
    tests
        .iter()
        .rfind(|t| (t.start_line..=t.end_line).contains(&line))
}

/// Reads and parses a file if it is a test file by name.
pub fn parse_file(path: &Path, matchers: &Matchers) -> Option<Vec<StaticTest>> {
    if !matchers.is_test_file(path) {
        return None;
    }
    let source = std::fs::read_to_string(path).ok()?;
    Some(parse_tests(&source, matchers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tests: &[StaticTest]) -> Vec<(String, TestKind, usize)> {
        tests
            .iter()
            .map(|t| (t.node_suffix(), t.kind, t.line))
            .collect()
    }

    #[test]
    fn finds_pytest_style_tests() {
        let src = r#"
import pytest

def helper(): pass

def test_a(): pass

@pytest.mark.parametrize("x", [1, 2])
def test_b(x): pass

async def test_async(): pass

class TestThing:
    def test_m(self): pass
    def helper(self): pass

    class TestNested:
        def test_n(self): pass

class TestWithInit:
    def __init__(self): pass
    def test_x(self): pass

class TestEmpty:
    pass

class Other:
    def test_y(self): pass
"#;
        let tests = parse_tests(src, &Matchers::default());
        use TestKind::*;
        assert_eq!(
            names(&tests),
            [
                ("test_a".to_string(), Function, 5),
                ("test_b".to_string(), Function, 8),
                ("test_async".to_string(), Function, 10),
                ("TestThing".to_string(), Class, 12),
                ("TestThing::test_m".to_string(), Function, 13),
                ("TestThing::TestNested".to_string(), Class, 16),
                ("TestThing::TestNested::test_n".to_string(), Function, 17),
            ]
        );
    }

    #[test]
    fn finds_unittest_classes() {
        let src = "import unittest\nclass MathChecks(unittest.TestCase):\n    def test_add(self): pass\n    def helper(self): pass\n";
        let tests = parse_tests(src, &Matchers::default());
        assert_eq!(
            names(&tests),
            [
                ("MathChecks".to_string(), TestKind::Class, 1),
                ("MathChecks::test_add".to_string(), TestKind::Function, 2),
            ]
        );
    }

    #[test]
    fn finds_the_test_at_a_line() {
        let src = "import pytest\n\n@pytest.mark.slow\ndef test_a():\n    pass\n\nX = 1\n\nclass TestK:\n    def test_m(self):\n        pass\n\n    def helper(self):\n        pass\n";
        let tests = parse_tests(src, &Matchers::default());
        let at = |line| test_at_line(&tests, line).map(StaticTest::node_suffix);
        assert_eq!(at(0), None);
        assert_eq!(at(2).as_deref(), Some("test_a")); // decorator
        assert_eq!(at(4).as_deref(), Some("test_a"));
        assert_eq!(at(6), None);
        assert_eq!(at(8).as_deref(), Some("TestK"));
        assert_eq!(at(10).as_deref(), Some("TestK::test_m"));
        assert_eq!(at(13).as_deref(), Some("TestK"));
    }

    #[test]
    fn node_paths_use_forward_slashes() {
        let root = Path::new("/p");
        assert_eq!(
            node_path(root, &root.join("tests").join("test_a.py")),
            "tests/test_a.py"
        );
    }
}
