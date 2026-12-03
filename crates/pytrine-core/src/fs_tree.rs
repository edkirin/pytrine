//! Scanning of a project directory into an in-memory tree for the explorer.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;

/// Options controlling which files the explorer shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerOptions {
    /// Glob patterns matched against a file or folder *name*; matches are hidden.
    pub hidden_patterns: Vec<String>,
    /// Honour `.gitignore`, `.git/info/exclude` and global git excludes.
    pub respect_gitignore: bool,
}

impl Default for ExplorerOptions {
    fn default() -> Self {
        Self {
            hidden_patterns: [
                "__pycache__",
                ".venv",
                ".git",
                ".pytest_cache",
                "*.egg-info",
                "node_modules",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            respect_gitignore: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsNodeKind {
    Dir { children: Vec<FsNode> },
    File,
}

/// A file or folder in the project tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsNode {
    pub name: String,
    /// Absolute path.
    pub path: PathBuf,
    pub kind: FsNodeKind,
}

impl FsNode {
    pub fn is_dir(&self) -> bool {
        matches!(self.kind, FsNodeKind::Dir { .. })
    }

    pub fn children(&self) -> &[FsNode] {
        match &self.kind {
            FsNodeKind::Dir { children } => children,
            FsNodeKind::File => &[],
        }
    }

    pub fn is_python(&self) -> bool {
        !self.is_dir()
            && self
                .path
                .extension()
                .is_some_and(|e| e == "py" || e == "pyi")
    }
}

/// Matches file and folder names against the explorer's hidden patterns.
#[derive(Debug, Clone)]
pub struct HiddenNames(GlobSet);

impl HiddenNames {
    pub fn new(patterns: &[String]) -> Result<Self> {
        build_globset(patterns).map(Self)
    }

    pub fn is_hidden(&self, name: &std::ffi::OsStr) -> bool {
        self.0.is_match(name)
    }

    /// Whether any component of `path` below `root` is hidden.
    pub fn hides(&self, root: &Path, path: &Path) -> bool {
        path.strip_prefix(root)
            .unwrap_or(path)
            .components()
            .any(|c| self.is_hidden(c.as_os_str()))
    }
}

fn build_globset(patterns: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(pattern).with_context(|| format!("invalid pattern {pattern:?}"))?);
    }
    Ok(builder.build()?)
}

/// Walks `root` and returns its tree. Folders come first, then files, both
/// sorted case-insensitively. The returned node is the root folder itself.
pub fn scan_project(root: &Path, options: &ExplorerOptions) -> Result<FsNode> {
    let root = root
        .canonicalize()
        .with_context(|| format!("cannot open {}", root.display()))?;
    let hidden = build_globset(&options.hidden_patterns)?;

    let mut walker = WalkBuilder::new(&root);
    walker
        .hidden(false)
        .parents(options.respect_gitignore)
        .git_ignore(options.respect_gitignore)
        .git_global(options.respect_gitignore)
        .git_exclude(options.respect_gitignore)
        .ignore(false)
        // Honour .gitignore even when the project is not (yet) a git repository.
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |entry| entry.depth() == 0 || !hidden.is_match(entry.file_name()));

    // Children per directory, filled while walking.
    let mut dirs: HashMap<PathBuf, Vec<(String, PathBuf, bool)>> = HashMap::new();
    for entry in walker.build() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                log::warn!("skipping entry: {err}");
                continue;
            }
        };
        if entry.depth() == 0 {
            continue;
        }
        let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
        let path = entry.path().to_path_buf();
        let Some(parent) = path.parent() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        dirs.entry(parent.to_path_buf())
            .or_default()
            .push((name, path, is_dir));
    }

    fn assemble(
        name: String,
        path: PathBuf,
        dirs: &mut HashMap<PathBuf, Vec<(String, PathBuf, bool)>>,
    ) -> FsNode {
        let entries = dirs.remove(&path).unwrap_or_default();
        let mut children: Vec<FsNode> = entries
            .into_iter()
            .map(|(name, path, is_dir)| {
                if is_dir {
                    assemble(name, path, dirs)
                } else {
                    FsNode {
                        name,
                        path,
                        kind: FsNodeKind::File,
                    }
                }
            })
            .collect();
        children.sort_by(|a, b| {
            b.is_dir()
                .cmp(&a.is_dir())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });
        FsNode {
            name,
            path,
            kind: FsNodeKind::Dir { children },
        }
    }

    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    Ok(assemble(name, root, &mut dirs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn names(node: &FsNode) -> Vec<&str> {
        node.children().iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn sorts_dirs_first_and_hides_patterns() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("tests/__pycache__")).unwrap();
        fs::create_dir_all(root.join(".venv/lib")).unwrap();
        fs::create_dir_all(root.join("src/pkg.egg-info")).unwrap();
        fs::write(root.join("tests/test_a.py"), "def test_a(): pass\n").unwrap();
        fs::write(root.join("tests/__pycache__/x.pyc"), "").unwrap();
        fs::write(root.join("b.py"), "").unwrap();
        fs::write(root.join("A.txt"), "").unwrap();

        let tree = scan_project(root, &ExplorerOptions::default()).unwrap();
        assert_eq!(names(&tree), ["src", "tests", "A.txt", "b.py"]);
        let tests = &tree.children()[1];
        assert_eq!(names(tests), ["test_a.py"]);
        assert!(tests.children()[0].is_python());
        assert!(tree.children()[0].children().is_empty());
    }

    #[test]
    fn respects_gitignore_without_git_repo() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(".gitignore"), "build/\n*.log\n").unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        fs::write(root.join("build/out.py"), "").unwrap();
        fs::write(root.join("debug.log"), "").unwrap();
        fs::write(root.join("main.py"), "").unwrap();

        let tree = scan_project(root, &ExplorerOptions::default()).unwrap();
        assert_eq!(names(&tree), [".gitignore", "main.py"]);

        let opts = ExplorerOptions {
            respect_gitignore: false,
            ..Default::default()
        };
        let tree = scan_project(root, &opts).unwrap();
        assert_eq!(
            names(&tree),
            ["build", ".gitignore", "debug.log", "main.py"]
        );
    }
}
