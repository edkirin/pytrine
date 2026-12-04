//! The live result tree of one test run, built from plugin events.
//!
//! Hierarchy: folder → module → class → test → parametrization. Every node
//! keeps aggregated counts and durations of the tests below it, updated
//! incrementally as results stream in.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::protocol::{Event, Outcome, TestReport};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TestStatus {
    NotRun,
    Running,
    Passed,
    Failed,
    Error,
    Skipped,
    XFailed,
    XPassed,
}

impl TestStatus {
    const ALL: [TestStatus; 8] = [
        TestStatus::NotRun,
        TestStatus::Running,
        TestStatus::Passed,
        TestStatus::Failed,
        TestStatus::Error,
        TestStatus::Skipped,
        TestStatus::XFailed,
        TestStatus::XPassed,
    ];

    fn index(self) -> usize {
        self as usize
    }

    pub fn is_failure(self) -> bool {
        matches!(self, TestStatus::Failed | TestStatus::Error)
    }

    pub fn is_finished(self) -> bool {
        !matches!(self, TestStatus::NotRun | TestStatus::Running)
    }
}

impl From<Outcome> for TestStatus {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Passed => TestStatus::Passed,
            Outcome::Failed => TestStatus::Failed,
            Outcome::Error => TestStatus::Error,
            Outcome::Skipped => TestStatus::Skipped,
            Outcome::Xfailed => TestStatus::XFailed,
            Outcome::Xpassed => TestStatus::XPassed,
        }
    }
}

/// Number of tests per status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts([u32; 8]);

impl Counts {
    pub fn get(&self, status: TestStatus) -> u32 {
        self.0[status.index()]
    }

    pub fn add(&mut self, status: TestStatus) {
        self.0[status.index()] += 1;
    }

    pub fn remove(&mut self, status: TestStatus) {
        let n = &mut self.0[status.index()];
        *n = n.saturating_sub(1);
    }

    pub fn total(&self) -> u32 {
        self.0.iter().sum()
    }

    pub fn finished(&self) -> u32 {
        TestStatus::ALL
            .iter()
            .filter(|s| s.is_finished())
            .map(|s| self.get(*s))
            .sum()
    }

    pub fn failures(&self) -> u32 {
        self.get(TestStatus::Failed) + self.get(TestStatus::Error)
    }

    /// The status shown for a group of tests.
    pub fn aggregate(&self) -> TestStatus {
        use TestStatus::*;
        if self.get(Failed) > 0 {
            Failed
        } else if self.get(Error) > 0 {
            Error
        } else if self.get(Running) > 0 {
            Running
        } else if self.get(Passed) + self.get(XFailed) + self.get(XPassed) > 0 {
            Passed
        } else if self.get(Skipped) > 0 {
            Skipped
        } else {
            NotRun
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Root,
    Dir,
    Module,
    Class,
    Function,
    Param,
}

#[derive(Debug, Clone)]
pub struct ResultNode {
    pub name: String,
    pub kind: NodeKind,
    /// Node id that runs exactly this node (a path for folders/modules).
    pub nodeid: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// Status of a leaf; groups use [`Self::counts`].
    pub status: TestStatus,
    pub counts: Counts,
    /// Seconds; summed over finished leaves.
    pub duration: f64,
    /// Path (relative to rootdir) and zero-based line of the definition.
    pub location: Option<(String, usize)>,
    pub report: Option<Box<TestReport>>,
    /// Text of a collection error reported for this node.
    pub collect_error: Option<String>,
    /// Whether this node is currently counted as a leaf in the aggregates.
    counted: bool,
}

impl ResultNode {
    pub fn is_leaf(&self) -> bool {
        self.children.is_empty() && self.kind != NodeKind::Root
    }

    /// Status shown for this node.
    pub fn display_status(&self) -> TestStatus {
        if self.is_leaf() {
            self.status
        } else {
            self.counts.aggregate()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Starting,
    Running,
    Finished { exit_code: Option<i32> },
}

/// One finished leaf test, as reported upward to aggregated indexes.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafResult {
    pub nodeid: String,
    pub status: TestStatus,
    /// Where a failing test raised: absolute path, one-based line, message.
    pub crash: Option<(String, usize, String)>,
}

#[derive(Debug)]
pub struct RunModel {
    pub rootdir: Option<PathBuf>,
    pub pytest_version: Option<String>,
    pub state: RunState,
    pub exitstatus: Option<i32>,
    nodes: Vec<ResultNode>,
    by_nodeid: HashMap<String, usize>,
    /// Tests currently running (several with pytest-xdist).
    running: Vec<usize>,
    /// Leaves whose status changed since the last [`Self::take_changes`].
    changes: Vec<LeafResult>,
    /// Bumped on every change, for cheap change detection in views.
    pub revision: u64,
}

impl Default for RunModel {
    fn default() -> Self {
        Self::new()
    }
}

/// Splits a node id into its structural parts and an optional `[param]`
/// suffix. Parameters may contain `::` and `/`, so they are split off first.
fn split_nodeid(nodeid: &str) -> (Vec<&str>, Vec<&str>, Option<&str>) {
    let (base, param) = match nodeid.find('[') {
        Some(i) if nodeid.ends_with(']') => (&nodeid[..i], Some(&nodeid[i..])),
        _ => (nodeid, None),
    };
    let mut parts = base.split("::");
    let path = parts.next().unwrap_or_default();
    let path_parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    (path_parts, parts.collect(), param)
}

impl RunModel {
    pub fn new() -> Self {
        let root = ResultNode {
            name: "Test Results".into(),
            kind: NodeKind::Root,
            nodeid: String::new(),
            parent: None,
            children: Vec::new(),
            status: TestStatus::NotRun,
            counts: Counts::default(),
            duration: 0.0,
            location: None,
            report: None,
            collect_error: None,
            counted: false,
        };
        Self {
            rootdir: None,
            pytest_version: None,
            state: RunState::Starting,
            exitstatus: None,
            nodes: vec![root],
            by_nodeid: HashMap::new(),
            running: Vec::new(),
            changes: Vec::new(),
            revision: 0,
        }
    }

    pub const ROOT: usize = 0;

    pub fn node(&self, ix: usize) -> &ResultNode {
        &self.nodes[ix]
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    pub fn find(&self, nodeid: &str) -> Option<usize> {
        self.by_nodeid.get(nodeid).copied()
    }

    pub fn counts(&self) -> Counts {
        self.nodes[Self::ROOT].counts
    }

    pub fn duration(&self) -> f64 {
        self.nodes[Self::ROOT].duration
    }

    pub fn running_nodes(&self) -> &[usize] {
        &self.running
    }

    pub fn is_running(&self) -> bool {
        !matches!(self.state, RunState::Finished { .. })
    }

    /// Leaves in tree order.
    pub fn leaves(&self) -> impl Iterator<Item = usize> + '_ {
        let mut stack = vec![Self::ROOT];
        std::iter::from_fn(move || {
            while let Some(ix) = stack.pop() {
                let node = &self.nodes[ix];
                stack.extend(node.children.iter().rev());
                if node.is_leaf() {
                    return Some(ix);
                }
            }
            None
        })
    }

    /// Node ids of failed and errored leaves (collection errors excluded).
    pub fn failed_nodeids(&self) -> Vec<String> {
        self.leaves()
            .filter(|&ix| {
                self.nodes[ix].status.is_failure() && self.nodes[ix].collect_error.is_none()
            })
            .map(|ix| self.nodes[ix].nodeid.clone())
            .collect()
    }

    /// Leaf status changes since the last call.
    pub fn take_changes(&mut self) -> Vec<LeafResult> {
        std::mem::take(&mut self.changes)
    }

    fn child(&mut self, parent: usize, nodeid: String, name: &str, kind: NodeKind) -> usize {
        if let Some(&ix) = self.by_nodeid.get(&nodeid) {
            return ix;
        }
        let ix = self.nodes.len();
        self.nodes.push(ResultNode {
            name: name.to_string(),
            kind,
            nodeid: nodeid.clone(),
            parent: Some(parent),
            children: Vec::new(),
            status: TestStatus::NotRun,
            counts: Counts::default(),
            duration: 0.0,
            location: None,
            report: None,
            collect_error: None,
            counted: false,
        });
        self.by_nodeid.insert(nodeid, ix);
        // A leaf that gains children stops being counted as a test.
        if self.nodes[parent].counted {
            self.nodes[parent].counted = false;
            let old = self.nodes[parent].status;
            self.update_ancestors(parent, Some(old), None, 0.0);
        }
        self.nodes[parent].children.push(ix);
        ix
    }

    /// Creates the chain of nodes for `nodeid` and returns the deepest one.
    fn ensure(&mut self, nodeid: &str) -> usize {
        if let Some(&ix) = self.by_nodeid.get(nodeid) {
            return ix;
        }
        let (path_parts, names, param) = split_nodeid(nodeid);
        let mut parent = Self::ROOT;
        let mut id = String::new();
        let module_ix = path_parts.len().saturating_sub(1);
        for (i, part) in path_parts.iter().enumerate() {
            if !id.is_empty() {
                id.push('/');
            }
            id.push_str(part);
            let is_module = i == module_ix && (part.ends_with(".py") || !names.is_empty());
            let kind = if is_module {
                NodeKind::Module
            } else {
                NodeKind::Dir
            };
            let name = if is_module {
                part.strip_suffix(".py").unwrap_or(part)
            } else {
                part
            };
            parent = self.child(parent, id.clone(), name, kind);
        }
        for (i, name) in names.iter().enumerate() {
            id.push_str("::");
            id.push_str(name);
            let is_last = i + 1 == names.len();
            let kind = if is_last {
                NodeKind::Function
            } else {
                NodeKind::Class
            };
            parent = self.child(parent, id.clone(), name, kind);
        }
        if let Some(param) = param {
            id.push_str(param);
            parent = self.child(parent, id, param, NodeKind::Param);
        }
        parent
    }

    /// Ensures `nodeid` exists as a leaf counted as not run.
    fn ensure_leaf(&mut self, nodeid: &str) -> usize {
        let ix = self.ensure(nodeid);
        if !self.nodes[ix].counted && self.nodes[ix].is_leaf() {
            self.nodes[ix].counted = true;
            let status = self.nodes[ix].status;
            self.update_ancestors(ix, None, Some(status), 0.0);
        }
        ix
    }

    /// Moves a leaf from `old` to `new` status in every ancestor's counts
    /// (including the node itself).
    fn update_ancestors(
        &mut self,
        ix: usize,
        old: Option<TestStatus>,
        new: Option<TestStatus>,
        duration: f64,
    ) {
        let mut cur = Some(ix);
        while let Some(i) = cur {
            let node = &mut self.nodes[i];
            if let Some(old) = old {
                node.counts.remove(old);
            }
            if let Some(new) = new {
                node.counts.add(new);
            }
            node.duration += duration;
            cur = node.parent;
        }
    }

    fn set_status(&mut self, ix: usize, status: TestStatus, duration: f64) {
        let old = self.nodes[ix].status;
        self.nodes[ix].status = status;
        if self.nodes[ix].counted {
            self.update_ancestors(ix, Some(old), Some(status), duration);
        }
        if status.is_finished() {
            let crash = self.nodes[ix].report.as_ref().and_then(|r| {
                Some((
                    r.crash_path.clone()?,
                    r.crash_line?,
                    r.message.clone().unwrap_or_default(),
                ))
            });
            self.changes.push(LeafResult {
                nodeid: self.nodes[ix].nodeid.clone(),
                status,
                crash,
            });
        }
    }

    pub fn apply(&mut self, event: Event) {
        self.revision += 1;
        match event {
            Event::SessionStarted {
                rootdir,
                pytest_version,
                ..
            } => {
                self.rootdir = Some(rootdir);
                self.pytest_version = Some(pytest_version);
                self.state = RunState::Running;
            }
            Event::CollectError { nodeid, longrepr } => {
                let ix = if nodeid.is_empty() {
                    Self::ROOT
                } else {
                    self.ensure_leaf(&nodeid)
                };
                self.nodes[ix].collect_error = Some(longrepr);
                if self.nodes[ix].is_leaf() {
                    self.set_status(ix, TestStatus::Error, 0.0);
                }
            }
            Event::Collected { items } => {
                for item in items {
                    let ix = self.ensure_leaf(&item.nodeid);
                    if let Some(line) = item.line {
                        self.nodes[ix].location = Some((item.path, line));
                    }
                }
            }
            Event::TestStarted { nodeid } => {
                let ix = self.ensure_leaf(&nodeid);
                self.set_status(ix, TestStatus::Running, 0.0);
                if !self.running.contains(&ix) {
                    self.running.push(ix);
                }
            }
            Event::TestFinished(report) => {
                let ix = self.ensure_leaf(&report.nodeid);
                if self.nodes[ix].location.is_none()
                    && let Some(line) = report.line
                {
                    self.nodes[ix].location = Some((report.path.clone(), line));
                }
                let status = report.outcome.into();
                let duration = report.duration;
                self.nodes[ix].report = Some(report);
                self.set_status(ix, status, duration);
                self.running.retain(|&r| r != ix);
            }
            Event::SessionFinished { exitstatus } => {
                self.exitstatus = Some(exitstatus);
            }
        }
    }

    /// Marks the run finished; tests still running are reset to not run.
    pub fn finish(&mut self, exit_code: Option<i32>) {
        self.revision += 1;
        self.state = RunState::Finished { exit_code };
        for ix in std::mem::take(&mut self.running) {
            if self.nodes[ix].status == TestStatus::Running {
                self.set_status(ix, TestStatus::NotRun, 0.0);
            }
        }
    }

    /// Visible rows (node index, depth) in tree order, skipping children of
    /// collapsed nodes and nodes rejected by `filter`. The root is included.
    pub fn visible_rows(
        &self,
        is_collapsed: impl Fn(usize) -> bool,
        filter: impl Fn(usize, &ResultNode) -> bool,
    ) -> Vec<(usize, usize)> {
        let mut rows = Vec::new();
        let mut stack = vec![(Self::ROOT, 0usize)];
        while let Some((ix, depth)) = stack.pop() {
            let node = &self.nodes[ix];
            if ix != Self::ROOT && !filter(ix, node) {
                continue;
            }
            rows.push((ix, depth));
            if !is_collapsed(ix) {
                stack.extend(node.children.iter().rev().map(|&c| (c, depth + 1)));
            }
        }
        rows
    }

    /// Nodes to keep when filtering the tree: those matching `is_match`,
    /// everything below them, and their ancestors. Indexed by node.
    pub fn filter_matches(&self, is_match: impl Fn(&ResultNode) -> bool) -> Vec<bool> {
        let mut keep = vec![false; self.nodes.len()];
        // Pre-order with a flag for "an ancestor matched".
        let mut stack = vec![(Self::ROOT, false)];
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some((ix, inherited)) = stack.pop() {
            let node = &self.nodes[ix];
            let matched = inherited || (ix != Self::ROOT && is_match(node));
            keep[ix] = matched;
            order.push(ix);
            stack.extend(node.children.iter().map(|&c| (c, matched)));
        }
        // Children come after their parent in pre-order, so walking it
        // backwards propagates matches up to the ancestors.
        for &ix in order.iter().rev() {
            if keep[ix]
                && let Some(parent) = self.nodes[ix].parent
            {
                keep[parent] = true;
            }
        }
        keep
    }

    /// The failed leaf after (or before) `from` in tree order, wrapping
    /// around; `from` itself is returned only if it is the sole failure.
    pub fn next_failure(&self, from: usize, forward: bool) -> Option<usize> {
        let mut stack = vec![Self::ROOT];
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(ix) = stack.pop() {
            order.push(ix);
            stack.extend(self.nodes[ix].children.iter().rev());
        }
        let is_failure = |ix: usize| {
            let node = &self.nodes[ix];
            node.is_leaf() && node.status.is_failure()
        };
        let start = order.iter().position(|&ix| ix == from).unwrap_or(0);
        let n = order.len();
        (1..=n)
            .map(|step| {
                if forward {
                    order[(start + step) % n]
                } else {
                    order[(start + n - step % n) % n]
                }
            })
            .find(|&ix| is_failure(ix))
    }
}

/// Formats seconds the way PyCharm does: `40 ms`, `9 sec 809 ms`, `2 min 5 sec`.
/// Compact duration: `812ms`, `9.81s`, `2m05s`.
pub fn format_duration_short(seconds: f64) -> String {
    let ms = (seconds * 1000.0).round() as u64;
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.2}s", ms as f64 / 1000.0)
    } else {
        let s = ms / 1000;
        format!("{}m{:02}s", s / 60, s % 60)
    }
}

pub fn format_duration(seconds: f64) -> String {
    let ms = (seconds * 1000.0).round() as u64;
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{} sec {} ms", ms / 1000, ms % 1000)
    } else {
        let s = ms / 1000;
        format!("{} min {} sec", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::CollectedItem;

    fn report(nodeid: &str, outcome: Outcome, duration: f64) -> Event {
        Event::TestFinished(Box::new(TestReport {
            nodeid: nodeid.into(),
            outcome,
            duration,
            path: nodeid.split("::").next().unwrap().into(),
            line: Some(1),
            stdout: String::new(),
            stderr: String::new(),
            log: String::new(),
            longrepr: String::new(),
            crash_path: None,
            crash_line: None,
            message: None,
        }))
    }

    fn collected(ids: &[&str]) -> Event {
        Event::Collected {
            items: ids
                .iter()
                .map(|id| CollectedItem {
                    nodeid: id.to_string(),
                    path: "x".into(),
                    line: Some(0),
                })
                .collect(),
        }
    }

    #[test]
    fn filter_keeps_ancestors_and_subtrees() {
        let mut m = RunModel::new();
        m.apply(collected(&[
            "tests/api/test_a.py::TestX::test_one",
            "tests/api/test_a.py::test_login",
            "tests/test_b.py::test_two",
        ]));
        let keep = m.filter_matches(|n| n.name.contains("login"));
        let kept = |id: &str| keep[m.find(id).unwrap()];
        assert!(kept("tests/api/test_a.py::test_login"));
        assert!(kept("tests/api/test_a.py"));
        assert!(kept("tests"));
        assert!(!kept("tests/api/test_a.py::TestX::test_one"));
        assert!(!kept("tests/test_b.py"));

        let keep = m.filter_matches(|n| n.name == "TestX");
        assert!(keep[m.find("tests/api/test_a.py::TestX::test_one").unwrap()]);
    }

    #[test]
    fn next_failure_wraps_in_tree_order() {
        let mut m = RunModel::new();
        let ids = ["t/a.py::test_1", "t/a.py::test_2", "t/b.py::test_3"];
        m.apply(collected(&ids));
        m.apply(report(ids[0], Outcome::Failed, 0.1));
        m.apply(report(ids[1], Outcome::Passed, 0.1));
        m.apply(report(ids[2], Outcome::Failed, 0.1));
        let (f1, f3) = (m.find(ids[0]).unwrap(), m.find(ids[2]).unwrap());
        assert_eq!(m.next_failure(RunModel::ROOT, true), Some(f1));
        assert_eq!(m.next_failure(f1, true), Some(f3));
        assert_eq!(m.next_failure(f3, true), Some(f1));
        assert_eq!(m.next_failure(f1, false), Some(f3));
        assert_eq!(m.next_failure(RunModel::ROOT, false), Some(f3));
    }

    #[test]
    fn builds_hierarchy_and_aggregates() {
        let mut m = RunModel::new();
        m.apply(collected(&[
            "tests/api/test_a.py::TestX::test_one",
            "tests/api/test_a.py::test_p[1-a/b::c]",
            "tests/api/test_a.py::test_p[2]",
            "tests/test_b.py::test_two",
        ]));
        assert_eq!(m.counts().total(), 4);
        assert_eq!(m.counts().get(TestStatus::NotRun), 4);

        let module = m.find("tests/api/test_a.py").unwrap();
        assert_eq!(m.node(module).kind, NodeKind::Module);
        assert_eq!(m.node(module).name, "test_a");
        let param = m.find("tests/api/test_a.py::test_p[1-a/b::c]").unwrap();
        assert_eq!(m.node(param).kind, NodeKind::Param);
        assert_eq!(
            m.node(m.node(param).parent.unwrap()).nodeid,
            "tests/api/test_a.py::test_p"
        );
        assert_eq!(m.node(m.find("tests").unwrap()).kind, NodeKind::Dir);

        m.apply(Event::TestStarted {
            nodeid: "tests/test_b.py::test_two".into(),
        });
        assert_eq!(
            m.node(m.find("tests").unwrap()).display_status(),
            TestStatus::Running
        );
        m.apply(report("tests/test_b.py::test_two", Outcome::Passed, 0.5));
        m.apply(report(
            "tests/api/test_a.py::test_p[2]",
            Outcome::Failed,
            0.25,
        ));

        let tests = m.node(m.find("tests").unwrap());
        assert_eq!(tests.display_status(), TestStatus::Failed);
        assert_eq!(tests.counts.finished(), 2);
        assert!((m.duration() - 0.75).abs() < 1e-9);
        assert_eq!(m.failed_nodeids(), ["tests/api/test_a.py::test_p[2]"]);
        assert_eq!(m.take_changes().len(), 2);
        assert!(m.take_changes().is_empty());
    }

    #[test]
    fn collect_error_becomes_error_leaf() {
        let mut m = RunModel::new();
        m.apply(Event::CollectError {
            nodeid: "tests/test_bad.py".into(),
            longrepr: "boom".into(),
        });
        let ix = m.find("tests/test_bad.py").unwrap();
        assert_eq!(m.node(ix).status, TestStatus::Error);
        assert_eq!(m.counts().failures(), 1);
        assert!(m.failed_nodeids().is_empty());
    }

    #[test]
    fn visible_rows_respect_collapse() {
        let mut m = RunModel::new();
        m.apply(collected(&["a/test_x.py::test_1", "a/test_x.py::test_2"]));
        assert_eq!(m.visible_rows(|_| false, |_, _| true).len(), 5);
        let module = m.find("a/test_x.py").unwrap();
        assert_eq!(m.visible_rows(|ix| ix == module, |_, _| true).len(), 3);
        let only_failed = m.visible_rows(|_| false, |_, n| n.display_status().is_failure());
        assert_eq!(only_failed.len(), 1);
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(0.04), "40 ms");
        assert_eq!(format_duration(9.809), "9 sec 809 ms");
        assert_eq!(format_duration(125.0), "2 min 5 sec");
    }
}
