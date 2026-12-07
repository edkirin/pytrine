//! Reading the parts of pytest's configuration that affect test discovery.

use std::path::{Path, PathBuf};

use globset::{Glob, GlobMatcher};

/// Discovery-related pytest options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PytestConfig {
    /// Config file the options came from, if any.
    pub source: Option<PathBuf>,
    pub python_files: Vec<String>,
    pub python_classes: Vec<String>,
    pub python_functions: Vec<String>,
    pub testpaths: Vec<String>,
}

impl Default for PytestConfig {
    fn default() -> Self {
        Self {
            source: None,
            python_files: vec!["test_*.py".into(), "*_test.py".into()],
            python_classes: vec!["Test".into()],
            python_functions: vec!["test".into()],
            testpaths: Vec::new(),
        }
    }
}

fn has_glob_chars(pattern: &str) -> bool {
    pattern.contains(['*', '?', '['])
}

/// pytest's "prefix or glob" name matching for classes and functions.
fn matches_name(patterns: &[String], name: &str) -> bool {
    patterns.iter().any(|p| {
        if has_glob_chars(p) {
            Glob::new(p).is_ok_and(|g| g.compile_matcher().is_match(name))
        } else {
            name.starts_with(p.as_str())
        }
    })
}

/// Compiled matchers for a [`PytestConfig`].
#[derive(Debug, Clone)]
pub struct Matchers {
    files: Vec<GlobMatcher>,
    classes: Vec<String>,
    functions: Vec<String>,
}

impl Matchers {
    pub fn new(config: &PytestConfig) -> Self {
        Self {
            files: config
                .python_files
                .iter()
                .filter_map(|p| Glob::new(p).ok().map(|g| g.compile_matcher()))
                .collect(),
            classes: config.python_classes.clone(),
            functions: config.python_functions.clone(),
        }
    }

    pub fn is_test_file(&self, path: &Path) -> bool {
        let Some(name) = path.file_name() else {
            return false;
        };
        self.files.iter().any(|m| m.is_match(name))
    }

    pub fn is_test_class(&self, name: &str) -> bool {
        matches_name(&self.classes, name)
    }

    pub fn is_test_function(&self, name: &str) -> bool {
        matches_name(&self.functions, name)
    }
}

impl Default for Matchers {
    fn default() -> Self {
        Self::new(&PytestConfig::default())
    }
}

/// Minimal INI reader: returns `key = value` pairs of `section`, joining
/// indented continuation lines with newlines.
fn ini_section(text: &str, section: &str) -> Option<Vec<(String, String)>> {
    let mut in_section = false;
    let mut found = false;
    let mut out: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_section = trimmed[1..trimmed.len() - 1].trim() == section;
            found |= in_section;
            continue;
        }
        if !in_section || trimmed.is_empty() {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        if indented && let Some((_, value)) = out.last_mut() {
            value.push('\n');
            value.push_str(trimmed);
            continue;
        }
        if let Some((key, value)) = trimmed.split_once(['=', ':']) {
            out.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    found.then_some(out)
}

fn split_args(value: &str) -> Vec<String> {
    value.split_whitespace().map(String::from).collect()
}

fn toml_list(value: &toml::Value) -> Vec<String> {
    match value {
        toml::Value::String(s) => split_args(s),
        toml::Value::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        _ => Vec::new(),
    }
}

fn apply(config: &mut PytestConfig, key: &str, values: Vec<String>) {
    match key {
        "python_files" => config.python_files = values,
        "python_classes" => config.python_classes = values,
        "python_functions" => config.python_functions = values,
        "testpaths" => config.testpaths = values,
        _ => {}
    }
}

fn from_ini(path: &Path, section: &str) -> Option<PytestConfig> {
    let text = std::fs::read_to_string(path).ok()?;
    let pairs = ini_section(&text, section)?;
    let mut config = PytestConfig {
        source: Some(path.to_path_buf()),
        ..Default::default()
    };
    for (key, value) in pairs {
        apply(&mut config, &key, split_args(&value));
    }
    Some(config)
}

fn from_pyproject(path: &Path) -> Option<PytestConfig> {
    let text = std::fs::read_to_string(path).ok()?;
    let doc: toml::Table = toml::from_str(&text).ok()?;
    let pytest = doc.get("tool")?.get("pytest")?;
    // `[tool.pytest.ini_options]` (classic) or native `[tool.pytest]` (pytest 9+).
    let table = pytest.get("ini_options").unwrap_or(pytest).as_table()?;
    let mut config = PytestConfig {
        source: Some(path.to_path_buf()),
        ..Default::default()
    };
    for (key, value) in table {
        apply(&mut config, key, toml_list(value));
    }
    Some(config)
}

/// Reads the pytest configuration in `root`, following pytest's precedence:
/// `pytest.ini`, `.pytest.ini`, `pyproject.toml`, `tox.ini`, `setup.cfg`.
pub fn read_config(root: &Path) -> PytestConfig {
    from_ini(&root.join("pytest.ini"), "pytest")
        .or_else(|| from_ini(&root.join(".pytest.ini"), "pytest"))
        .or_else(|| from_pyproject(&root.join("pyproject.toml")))
        .or_else(|| from_ini(&root.join("tox.ini"), "pytest"))
        .or_else(|| from_ini(&root.join("setup.cfg"), "tool:pytest"))
        .unwrap_or_default()
}

/// The project's tests folder (or file): the first `testpaths` entry that
/// holds tests, else a top-level `tests` or `test` folder that does, else the
/// only top-level folder that does. `top_level` lists the folders directly in
/// `root`; `has_tests` says whether a path holds tests.
pub fn tests_dir(
    root: &Path,
    testpaths: &[String],
    top_level: &[PathBuf],
    has_tests: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    // Globs in testpaths (pytest 7.2+) are skipped: they name several paths.
    let configured = testpaths
        .iter()
        .filter(|p| !has_glob_chars(p))
        .map(|p| root.join(p))
        .find(|p| has_tests(p));
    if configured.is_some() {
        return configured;
    }
    let with_tests: Vec<&PathBuf> = top_level.iter().filter(|p| has_tests(p)).collect();
    let named = with_tests.iter().find(|p| {
        p.file_name()
            .is_some_and(|name| name == "tests" || name == "test")
    });
    if let Some(dir) = named {
        return Some((*dir).clone());
    }
    match with_tests.as_slice() {
        [only] => Some((*only).clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_dir_prefers_testpaths_then_name_then_only_folder() {
        let root = Path::new("/p");
        let top = [root.join("src"), root.join("tests"), root.join("it")];
        let with =
            |dirs: &'static [&'static str]| move |p: &Path| dirs.iter().any(|d| p == root.join(d));
        // The first testpaths entry with tests wins, "./" and "/" included.
        assert_eq!(
            tests_dir(
                root,
                &["missing".into(), "./it/".into()],
                &top,
                with(&["it", "tests"])
            ),
            Some(root.join("it"))
        );
        // Globs are skipped; a top-level "tests" folder is next.
        assert_eq!(
            tests_dir(root, &["i*".into()], &top, with(&["it", "tests"])),
            Some(root.join("tests"))
        );
        // Otherwise the only top-level folder with tests.
        assert_eq!(
            tests_dir(root, &[], &top, with(&["src"])),
            Some(root.join("src"))
        );
        // Several candidates and none named tests: no guess.
        assert_eq!(tests_dir(root, &[], &top, with(&["src", "it"])), None);
        assert_eq!(tests_dir(root, &[], &top, with(&[])), None);
    }

    #[test]
    fn defaults_match_pytest() {
        let m = Matchers::default();
        assert!(m.is_test_file(Path::new("a/test_x.py")));
        assert!(m.is_test_file(Path::new("x_test.py")));
        assert!(!m.is_test_file(Path::new("x.py")));
        assert!(m.is_test_class("TestCart"));
        assert!(!m.is_test_class("Cart"));
        assert!(m.is_test_function("test_a"));
        assert!(m.is_test_function("tests"));
        assert!(!m.is_test_function("helper"));
    }

    #[test]
    fn reads_pyproject_and_ini() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("pyproject.toml"),
            "[tool.pytest.ini_options]\npython_files = \"check_*.py\"\ntestpaths = [\"tests\", \"it\"]\n",
        )
        .unwrap();
        let c = read_config(dir.path());
        assert_eq!(c.python_files, ["check_*.py"]);
        assert_eq!(c.testpaths, ["tests", "it"]);
        assert_eq!(c.python_functions, ["test"]);

        std::fs::write(
            dir.path().join("pytest.ini"),
            "[pytest]\npython_functions = check_* should_*\ntestpaths =\n    a\n    b\n",
        )
        .unwrap();
        let c = read_config(dir.path());
        assert_eq!(c.python_functions, ["check_*", "should_*"]);
        assert_eq!(c.testpaths, ["a", "b"]);
        let m = Matchers::new(&c);
        assert!(m.is_test_function("check_it"));
        assert!(!m.is_test_function("test_it"));
    }

    #[test]
    fn setup_cfg_needs_tool_section() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("setup.cfg"),
            "[pytest]\npython_files = x.py\n",
        )
        .unwrap();
        assert_eq!(read_config(dir.path()), PytestConfig::default());
        std::fs::write(
            dir.path().join("setup.cfg"),
            "[tool:pytest]\npython_files = x.py\n",
        )
        .unwrap();
        assert_eq!(read_config(dir.path()).python_files, ["x.py"]);
    }
}
