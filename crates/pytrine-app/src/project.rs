//! State of one open project, shared by its explorer, previews and run tabs:
//! the file tree, statically detected tests, interpreters and the latest
//! result of every test.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::*;
use pytrine_core::{ExplorerOptions, FsNode, FsNodeKind, scan_project};
use pytrine_discovery::{Matchers, StaticTest, node_path, parse_file, read_config};
use pytrine_python::Interpreter;
use pytrine_runner::{Counts, LeafResult, TestStatus, Workers};

/// What a run executes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTarget {
    /// Tab title, e.g. `tests/test_cart.py`.
    pub label: String,
    /// pytest arguments (node ids / paths, relative to the project root).
    pub args: Vec<String>,
}

/// Whether and how to run `uv sync` before tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UvSync {
    pub uv: PathBuf,
    /// The project environment does not exist yet; `uv sync` creates it.
    pub creates_venv: bool,
}

pub enum ProjectEvent {
    RunRequested(RunTarget),
}

/// Failure marker for a source line.
#[derive(Debug, Clone)]
pub struct LineFailure {
    /// Zero-based line.
    pub line: usize,
    pub message: String,
    /// Result key of the test that failed here.
    owner: String,
}

pub struct Project {
    root: PathBuf,
    tree: Option<Arc<FsNode>>,
    tree_revision: u64,
    scan_error: Option<String>,
    matchers: Matchers,
    /// Statically detected tests per test file.
    tests: HashMap<PathBuf, Arc<Vec<StaticTest>>>,
    dirs_with_tests: HashSet<PathBuf>,
    interpreters: Vec<Interpreter>,
    interpreter: Option<usize>,
    /// The interpreter was picked by the user (not auto-selected).
    interpreter_chosen: bool,
    /// Interpreter to pick once detection finishes (restored from the session).
    restore_interpreter: Option<PathBuf>,
    /// pytest-xdist workers, used when the interpreter has xdist.
    workers: Workers,
    /// `uv` executable, when the project is a uv project and uv is installed.
    uv: Option<PathBuf>,
    detecting_interpreters: bool,
    /// Latest status per test, keyed by `abs_path::qual::name[param]`.
    results: HashMap<String, TestStatus>,
    /// Aggregated counts keyed by absolute folder/file path and by
    /// `abs_path::Class` / `abs_path::Class::test` (parameters folded in).
    aggregates: HashMap<String, Counts>,
    /// Lines where tests last failed, per absolute file path.
    failures: HashMap<PathBuf, Vec<LineFailure>>,
}

impl EventEmitter<ProjectEvent> for Project {}

/// Splits a node id into its path and the `::`-joined rest.
fn split_path(nodeid: &str) -> (&str, Option<&str>) {
    match nodeid.find("::") {
        Some(i) => (&nodeid[..i], Some(&nodeid[i + 2..])),
        None => (nodeid, None),
    }
}

fn strip_param(name: &str) -> &str {
    match name.find('[') {
        Some(i) if name.ends_with(']') => &name[..i],
        _ => name,
    }
}

pub fn key(path: &Path, suffix: Option<&str>) -> String {
    match suffix {
        Some(s) => format!("{}::{s}", path.display()),
        None => path.display().to_string(),
    }
}

impl Project {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let uv = root
            .join("uv.lock")
            .is_file()
            .then(|| pytrine_python::find_on_path("uv"))
            .flatten();
        let matchers = Matchers::new(&read_config(&root));
        let mut this = Self {
            root,
            tree: None,
            tree_revision: 0,
            scan_error: None,
            matchers,
            tests: HashMap::new(),
            dirs_with_tests: HashSet::new(),
            interpreters: Vec::new(),
            interpreter: None,
            interpreter_chosen: false,
            restore_interpreter: None,
            workers: Workers::default(),
            uv,
            detecting_interpreters: true,
            results: HashMap::new(),
            aggregates: HashMap::new(),
            failures: HashMap::new(),
        };
        this.rescan(cx);
        this.detect_interpreters(cx);
        this
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }

    pub fn tree(&self) -> Option<&Arc<FsNode>> {
        self.tree.as_ref()
    }

    pub fn tree_revision(&self) -> u64 {
        self.tree_revision
    }

    pub fn scan_error(&self) -> Option<&str> {
        self.scan_error.as_deref()
    }

    pub fn file_count(&self) -> Option<usize> {
        fn count(node: &FsNode) -> usize {
            match &node.kind {
                FsNodeKind::File => 1,
                FsNodeKind::Dir { children } => children.iter().map(count).sum(),
            }
        }
        self.tree.as_deref().map(count)
    }

    pub fn test_count(&self) -> usize {
        self.tests
            .values()
            .flat_map(|t| t.iter())
            .filter(|t| t.kind == pytrine_discovery::TestKind::Function)
            .count()
    }

    pub fn interpreters(&self) -> &[Interpreter] {
        &self.interpreters
    }

    pub fn interpreter(&self) -> Option<&Interpreter> {
        self.interpreter.and_then(|ix| self.interpreters.get(ix))
    }

    pub fn interpreter_index(&self) -> Option<usize> {
        self.interpreter
    }

    pub fn is_detecting_interpreters(&self) -> bool {
        self.detecting_interpreters
    }

    pub fn is_uv_project(&self) -> bool {
        self.uv.is_some()
    }

    /// The environment `uv sync` manages: `$UV_PROJECT_ENVIRONMENT` or `.venv`.
    fn uv_environment(&self) -> PathBuf {
        match std::env::var_os("UV_PROJECT_ENVIRONMENT") {
            Some(dir) => self.root.join(dir),
            None => self.root.join(".venv"),
        }
    }

    /// `uv sync` is run before tests in uv projects when it would update the
    /// environment the tests use: the selected interpreter lives in the uv
    /// project environment, or that environment does not exist yet.
    pub fn uv_sync_plan(&self) -> Option<UvSync> {
        let uv = self.uv.clone()?;
        let env = self.uv_environment();
        if !env.exists() {
            return Some(UvSync {
                uv,
                creates_venv: true,
            });
        }
        let env = env.canonicalize().unwrap_or(env);
        let uses_env = self
            .interpreter()
            .and_then(|i| i.env_dir.as_ref())
            .is_some_and(|dir| dir.canonicalize().unwrap_or_else(|_| dir.clone()) == env);
        uses_env.then_some(UvSync {
            uv,
            creates_venv: false,
        })
    }

    pub fn select_interpreter(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.interpreters.len() {
            self.interpreter = Some(ix);
            self.interpreter_chosen = true;
            cx.notify();
        }
    }

    /// Interpreter the user picked, if any (auto-detected ones are not
    /// remembered, so a new `.venv` is picked up).
    pub fn chosen_interpreter(&self) -> Option<&PathBuf> {
        self.interpreter()
            .filter(|_| self.interpreter_chosen)
            .map(|i| &i.path)
            .or(self.restore_interpreter.as_ref())
    }

    /// Selects `path` when interpreter detection finishes, if it is found.
    pub fn restore_interpreter(&mut self, path: PathBuf) {
        self.restore_interpreter = Some(path);
    }

    pub fn workers(&self) -> Workers {
        self.workers
    }

    pub fn set_workers(&mut self, workers: Workers, cx: &mut Context<Self>) {
        if workers != self.workers {
            self.workers = workers;
            cx.notify();
        }
    }

    /// Extra pytest arguments for running in parallel, when the selected
    /// interpreter has pytest-xdist.
    pub fn parallel_args(&self) -> Vec<String> {
        if self.interpreter().is_some_and(|i| i.has_xdist()) {
            self.workers.args().into()
        } else {
            Vec::new()
        }
    }

    pub fn detect_interpreters(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        self.detecting_interpreters = true;
        let task = cx.background_spawn(async move { pytrine_python::detect(&root) });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |this, cx| {
                // Keep an interpreter the user picked, if it is still there.
                let previous = this
                    .interpreter()
                    .filter(|_| this.interpreter_chosen)
                    .map(|i| i.path.clone())
                    .or_else(|| this.restore_interpreter.take());
                let kept = previous.and_then(|path| found.iter().position(|i| i.path == path));
                this.interpreter_chosen = kept.is_some();
                this.interpreter = kept.or_else(|| pytrine_python::preferred(&found));
                this.interpreters = found;
                this.detecting_interpreters = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Rescans the file tree and statically detects tests.
    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let matchers = self.matchers.clone();
        let task = cx.background_spawn(async move {
            let tree = scan_project(&root, &ExplorerOptions::default())?;
            let mut files = Vec::new();
            collect_files(&tree, &mut files);
            let tests = parse_all(&files, &matchers);
            anyhow::Ok((tree, tests))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok((tree, tests)) => {
                        this.tree = Some(Arc::new(tree));
                        this.tree_revision += 1;
                        this.scan_error = None;
                        this.set_tests(tests);
                    }
                    Err(err) => this.scan_error = Some(format!("{err:#}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Re-parses known test files (they may have changed on disk).
    pub fn refresh_tests(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        let matchers = self.matchers.clone();
        let task = cx.background_spawn(async move {
            let mut files = Vec::new();
            collect_files(&tree, &mut files);
            parse_all(&files, &matchers)
        });
        cx.spawn(async move |this, cx| {
            let tests = task.await;
            this.update(cx, |this, cx| {
                this.set_tests(tests);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_tests(&mut self, tests: HashMap<PathBuf, Arc<Vec<StaticTest>>>) {
        self.dirs_with_tests.clear();
        for (path, file_tests) in &tests {
            if file_tests.is_empty() {
                continue;
            }
            for dir in path.ancestors().skip(1) {
                if !dir.starts_with(&self.root) || !self.dirs_with_tests.insert(dir.to_path_buf()) {
                    break;
                }
            }
        }
        self.tests = tests;
    }

    pub fn tests_in(&self, path: &Path) -> Option<&Arc<Vec<StaticTest>>> {
        self.tests.get(path).filter(|t| !t.is_empty())
    }

    pub fn has_tests(&self, path: &Path) -> bool {
        self.tests_in(path).is_some() || self.dirs_with_tests.contains(path)
    }

    /// Node id (relative path) of a file or folder.
    pub fn node_id(&self, path: &Path) -> String {
        let id = node_path(&self.root, path);
        if id.is_empty() { ".".into() } else { id }
    }

    pub fn test_node_id(&self, path: &Path, test: &StaticTest) -> String {
        format!("{}::{}", self.node_id(path), test.node_suffix())
    }

    // -- results -----------------------------------------------------------

    /// Aggregated status of a file or folder.
    pub fn path_status(&self, path: &Path) -> Option<TestStatus> {
        self.aggregates.get(&key(path, None)).map(Counts::aggregate)
    }

    /// Aggregated status of a statically detected test in `path`.
    pub fn test_status(&self, path: &Path, test: &StaticTest) -> Option<TestStatus> {
        self.aggregates
            .get(&key(path, Some(&test.node_suffix())))
            .map(Counts::aggregate)
    }

    pub fn failures_in(&self, path: &Path) -> &[LineFailure] {
        self.failures
            .get(path)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Records results streamed from a run whose pytest rootdir is `rootdir`.
    pub fn record_results(
        &mut self,
        rootdir: &Path,
        results: Vec<LeafResult>,
        cx: &mut Context<Self>,
    ) {
        if results.is_empty() {
            return;
        }
        for result in results {
            let (rel, rest) = split_path(&result.nodeid);
            let abs = rootdir.join(rel);
            let k = key(&abs, rest);
            // Replace this test's previous failure markers.
            for list in self.failures.values_mut() {
                list.retain(|f| f.owner != k);
            }
            if let Some((path, line, message)) = result.crash
                && result.status.is_failure()
            {
                let file = PathBuf::from(path);
                let file = file.canonicalize().unwrap_or(file);
                self.failures.entry(file).or_default().push(LineFailure {
                    line: line.saturating_sub(1),
                    message,
                    owner: k.clone(),
                });
            }
            self.results.insert(k, result.status);
        }
        self.rebuild_aggregates();
        cx.notify();
    }

    fn rebuild_aggregates(&mut self) {
        self.aggregates = aggregate(&self.root, &self.results);
    }

    /// Asks the project view to run `target`.
    pub fn request_run(&mut self, target: RunTarget, cx: &mut Context<Self>) {
        cx.emit(ProjectEvent::RunRequested(target));
    }

    pub fn run_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        let id = self.node_id(path);
        let label = if id == "." {
            "all tests".into()
        } else {
            id.clone()
        };
        self.request_run(
            RunTarget {
                label,
                args: vec![id],
            },
            cx,
        );
    }

    pub fn run_test(&mut self, path: &Path, test: &StaticTest, cx: &mut Context<Self>) {
        let id = self.test_node_id(path, test);
        self.request_run(
            RunTarget {
                label: test.node_suffix(),
                args: vec![id],
            },
            cx,
        );
    }
}

/// Aggregates leaf results (keyed `abs_path::qual::name[param]`) into counts
/// per folder, file, class and test function (parameters folded in).
fn aggregate(root: &Path, results: &HashMap<String, TestStatus>) -> HashMap<String, Counts> {
    let mut aggregates: HashMap<String, Counts> = HashMap::new();
    for (k, status) in results {
        let (path, rest) = split_path(k);
        let path = Path::new(path);
        for dir in path.ancestors() {
            aggregates
                .entry(dir.display().to_string())
                .or_default()
                .add(*status);
            if dir == root || !dir.starts_with(root) {
                break;
            }
        }
        if let Some(rest) = rest {
            let mut prefix = String::new();
            // Parameters may contain `::`; drop them before splitting.
            for part in strip_param(rest).split("::") {
                if !prefix.is_empty() {
                    prefix.push_str("::");
                }
                prefix.push_str(part);
                aggregates
                    .entry(key(path, Some(&prefix)))
                    .or_default()
                    .add(*status);
            }
        }
    }
    aggregates
}

fn collect_files(node: &FsNode, out: &mut Vec<PathBuf>) {
    match &node.kind {
        FsNodeKind::File => out.push(node.path.clone()),
        FsNodeKind::Dir { children } => children.iter().for_each(|c| collect_files(c, out)),
    }
}

fn parse_all(files: &[PathBuf], matchers: &Matchers) -> HashMap<PathBuf, Arc<Vec<StaticTest>>> {
    files
        .iter()
        .filter_map(|f| parse_file(f, matchers).map(|t| (f.clone(), Arc::new(t))))
        .collect()
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that glob brings in gpui's `test` macro.
    use super::{Counts, HashMap, Path, TestStatus, aggregate, key, split_path, strip_param};

    #[test]
    fn aggregates_results_up_the_tree() {
        let root = Path::new("/p");
        let file = root.join("tests/test_a.py");
        let mut results = HashMap::new();
        results.insert(
            key(&file, Some("TestX::test_p[1-a::b]")),
            TestStatus::Passed,
        );
        results.insert(key(&file, Some("TestX::test_p[2]")), TestStatus::Failed);
        results.insert(key(&file, Some("test_ok")), TestStatus::Passed);
        let agg = aggregate(root, &results);

        let status = |k: String| agg.get(&k).map(Counts::aggregate);
        assert_eq!(
            status(key(&file, Some("TestX::test_p"))),
            Some(TestStatus::Failed)
        );
        assert_eq!(status(key(&file, Some("TestX"))), Some(TestStatus::Failed));
        assert_eq!(
            status(key(&file, Some("test_ok"))),
            Some(TestStatus::Passed)
        );
        assert_eq!(status(key(&file, None)), Some(TestStatus::Failed));
        assert_eq!(
            status(key(&root.join("tests"), None)),
            Some(TestStatus::Failed)
        );
        assert_eq!(agg.get(&key(root, None)).unwrap().total(), 3);
        // Nothing above the project root.
        assert!(!agg.contains_key("/"));
    }

    #[test]
    fn splits_node_ids() {
        assert_eq!(split_path("a/b.py::C::t[x]"), ("a/b.py", Some("C::t[x]")));
        assert_eq!(split_path("a/b.py"), ("a/b.py", None));
        assert_eq!(strip_param("t[1-2]"), "t");
        assert_eq!(strip_param("t"), "t");
    }
}
