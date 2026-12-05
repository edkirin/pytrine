//! State of one open project, shared by its explorer, previews and run tabs:
//! the file tree, statically detected tests, interpreters and the latest
//! result of every test.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use pytrine_core::{ExplorerOptions, FsNode, FsNodeKind, HiddenNames, Settings, scan_project};
use pytrine_discovery::{Matchers, StaticTest, node_path, parse_file, read_config};
use pytrine_python::Interpreter;
use pytrine_runner::{Counts, LeafResult, TestStatus, Workers};

use crate::settings_store::AppSettings;
use crate::watcher::{FsChange, FsWatcher, tree_dirs};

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
    /// Files changed on disk (after debouncing); hidden paths excluded.
    FilesChanged(Arc<Vec<PathBuf>>),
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

/// Widths (in logical pixels) and visibility of resizable panels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelWidths {
    /// The result tree in run tabs.
    pub run_tree: f32,
    /// The run list in the history tab.
    pub history_list: f32,
    /// The tests panel next to a test file preview.
    pub file_tests: f32,
    pub file_tests_visible: bool,
}

impl Default for PanelWidths {
    fn default() -> Self {
        Self {
            run_tree: 380.,
            history_list: 340.,
            file_tests: 260.,
            file_tests_visible: true,
        }
    }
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
    /// Panel widths shared by the run tabs and the history tab (saved
    /// with the project's layout).
    panel_widths: PanelWidths,
    /// `uv` executable, when the project is a uv project and uv is installed.
    uv: Option<PathBuf>,
    detecting_interpreters: bool,
    /// Incremented per detection; only the latest one's result is used.
    detect_generation: u64,
    /// Latest status per test, keyed by `abs_path::qual::name[param]`.
    results: HashMap<String, TestStatus>,
    /// Aggregated counts keyed by absolute folder/file path and by
    /// `abs_path::Class` / `abs_path::Class::test` (parameters folded in).
    aggregates: HashMap<String, Counts>,
    /// Lines where tests last failed, per absolute file path.
    failures: HashMap<PathBuf, Vec<LineFailure>>,
    /// The project layer `.pytrine/settings.toml`.
    overrides: toml::Table,
    /// Effective settings for this project.
    settings: Settings,
    watcher: Option<FsWatcher>,
    _subscriptions: Vec<Subscription>,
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
        let overrides = load_overrides(&root);
        let settings = Settings::resolve(AppSettings::table(cx), Some(&overrides));
        let (tx, rx) = async_channel::unbounded();
        let watcher = FsWatcher::new(tx)
            .map_err(|err| log::warn!("file watching is off: {err}"))
            .ok();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let Ok(debounce) = this.read_with(cx, |p, _| p.settings.runner.watch_debounce_ms)
                else {
                    break;
                };
                cx.background_executor()
                    .timer(Duration::from_millis(debounce.max(20)))
                    .await;
                let mut changes = vec![first];
                while let Ok(next) = rx.try_recv() {
                    changes.push(next);
                }
                if this
                    .update(cx, |p, cx| p.handle_fs_changes(changes, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let subscriptions = vec![cx.observe_global::<AppSettings>(|this, cx| {
            this.resolve_settings(cx);
        })];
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
            panel_widths: PanelWidths::default(),
            uv,
            detecting_interpreters: true,
            detect_generation: 0,
            results: HashMap::new(),
            aggregates: HashMap::new(),
            failures: HashMap::new(),
            overrides,
            settings,
            watcher,
            _subscriptions: subscriptions,
        };
        this.rescan(cx);
        this.detect_interpreters(cx);
        this
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }

    /// Effective settings (global, overlaid with this project's file).
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The project settings layer (`.pytrine/settings.toml`).
    pub fn overrides(&self) -> &toml::Table {
        &self.overrides
    }

    /// Replaces the project layer, saving it when `save`.
    pub fn set_overrides(&mut self, table: toml::Table, save: bool, cx: &mut Context<Self>) {
        if save && let Err(err) = Settings::save_table(&Settings::project_path(&self.root), &table)
        {
            log::warn!("cannot save project settings: {err:#}");
        }
        self.overrides = table;
        self.resolve_settings(cx);
    }

    fn resolve_settings(&mut self, cx: &mut Context<Self>) {
        let settings = Settings::resolve(AppSettings::table(cx), Some(&self.overrides));
        if settings == self.settings {
            return;
        }
        let old = std::mem::replace(&mut self.settings, settings);
        if old.explorer != self.settings.explorer {
            self.rescan(cx);
        }
        if old.python.interpreter != self.settings.python.interpreter {
            self.detect_interpreters(cx);
        }
        cx.notify();
    }

    /// Handles debounced file system changes: rescans after structural
    /// changes, re-parses changed files otherwise, reloads the project
    /// settings file, and tells views about the changed paths.
    fn handle_fs_changes(&mut self, changes: Vec<FsChange>, cx: &mut Context<Self>) {
        let hidden = HiddenNames::new(&self.settings.explorer.hidden).ok();
        let junk = |p: &Path| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.ends_with(".pyc")
                || name.ends_with(".swp")
                || name.ends_with('~')
                || name.starts_with(".#")
                || name == "4913"
        };
        let settings_file = Settings::project_path(&self.root);
        let mut structural = false;
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut settings_changed = false;
        for change in changes {
            for path in change.paths {
                if path == settings_file {
                    settings_changed = true;
                    continue;
                }
                if junk(&path) || hidden.as_ref().is_some_and(|h| h.hides(&self.root, &path)) {
                    continue;
                }
                structural |= change.structural;
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        // A new `.pytrine/` is only watched after the rescan, so check the
        // file on structural changes too.
        if settings_changed || structural {
            let table = load_overrides(&self.root);
            if table != self.overrides {
                log::info!("project settings changed; reloading");
                self.set_overrides(table, false, cx);
            }
        }
        if paths.is_empty() {
            return;
        }
        log::info!(
            "{} file(s) changed{}",
            paths.len(),
            if structural { " (structure)" } else { "" }
        );
        if structural {
            self.rescan(cx);
        } else {
            self.reparse(&paths, cx);
        }
        cx.emit(ProjectEvent::FilesChanged(Arc::new(paths)));
    }

    /// Re-parses the tests of `paths` only.
    fn reparse(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let mut tests = self.tests.clone();
        for path in paths {
            match parse_file(path, &self.matchers) {
                Some(t) => {
                    tests.insert(path.clone(), Arc::new(t));
                }
                None => {
                    tests.remove(path);
                }
            }
        }
        self.set_tests(tests);
        cx.notify();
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
        if !self.settings.python.uv_sync {
            return None;
        }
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

    /// Switches to the interpreter at `path` (e.g. given on the command
    /// line), detecting interpreters again so it is listed even when it is
    /// outside the usual places. Runs wait for the detection.
    pub fn use_interpreter(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.restore_interpreter = Some(path);
        self.interpreter_chosen = false;
        self.detect_interpreters(cx);
    }

    pub fn workers(&self) -> Workers {
        self.workers
    }

    pub fn panel_widths(&self) -> PanelWidths {
        self.panel_widths
    }

    pub fn set_panel_widths(&mut self, widths: PanelWidths, cx: &mut Context<Self>) {
        if widths != self.panel_widths {
            self.panel_widths = widths;
            cx.notify();
        }
    }

    /// Shows or hides the tests panel of test file previews.
    pub fn toggle_file_tests(&mut self, cx: &mut Context<Self>) {
        let mut widths = self.panel_widths;
        widths.file_tests_visible = !widths.file_tests_visible;
        self.set_panel_widths(widths, cx);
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
            self.workers.args()
        } else {
            Vec::new()
        }
    }

    pub fn detect_interpreters(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        self.detecting_interpreters = true;
        self.detect_generation += 1;
        let generation = self.detect_generation;
        // An interpreter to restore (e.g. from the command line) is listed
        // even when it is not in a usual place.
        let configured: Vec<PathBuf> = self
            .restore_interpreter
            .iter()
            .cloned()
            .chain(
                Some(self.settings.python.interpreter.trim())
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from),
            )
            .collect();
        let task =
            cx.background_spawn(async move { pytrine_python::detect_with(&root, &configured) });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |this, cx| {
                if this.detect_generation != generation {
                    return; // A newer detection is running.
                }
                // Keep an interpreter the user picked, if it is still there.
                let previous = this
                    .interpreter()
                    .filter(|_| this.interpreter_chosen)
                    .map(|i| i.path.clone())
                    .or_else(|| this.restore_interpreter.take());
                let kept = previous.and_then(|path| found.iter().position(|i| i.path == path));
                this.interpreter_chosen = kept.is_some();
                // Else the configured default interpreter, else the best guess.
                let configured = Some(this.settings.python.interpreter.trim())
                    .filter(|p| !p.is_empty())
                    .map(|p| this.root.join(p))
                    .and_then(|path| {
                        found.iter().position(|i| i.path == path).or_else(|| {
                            let canonical = path.canonicalize().ok()?;
                            found
                                .iter()
                                .position(|i| i.path.canonicalize().ok() == Some(canonical.clone()))
                        })
                    });
                this.interpreter = kept
                    .or(configured)
                    .or_else(|| pytrine_python::preferred(&found));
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
        let options = ExplorerOptions {
            hidden_patterns: self.settings.explorer.hidden.clone(),
            respect_gitignore: self.settings.explorer.respect_gitignore,
        };
        let task = cx.background_spawn(async move {
            let tree = scan_project(&root, &options)?;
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
                        if let Some(watcher) = &mut this.watcher {
                            let mut dirs = HashSet::new();
                            tree_dirs(&tree, &mut dirs);
                            let pytrine_dir = this.root.join(".pytrine");
                            if pytrine_dir.is_dir() {
                                dirs.insert(pytrine_dir);
                            }
                            watcher.set_dirs(dirs);
                        }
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

fn load_overrides(root: &Path) -> toml::Table {
    Settings::load_table(&Settings::project_path(root)).unwrap_or_else(|err| {
        log::warn!("{err:#}");
        toml::Table::new()
    })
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
