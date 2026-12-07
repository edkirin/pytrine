//! Run tabs saved on exit and restored on the next start: the result tree
//! with every test report (captured output included), the process output
//! and the state of the tree in the UI.
//!
//! Each tab is a JSON file in the platform data directory
//! (`~/.local/share/pytrine/tabs/<project>-<hash>/<name>.json`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::history::{Comparison, project_key};
use crate::model::{RunModel, RunState, StatusFilter, TestStatus, TreeSort};
use crate::protocol::{CollectedItem, Event, TestReport};

/// The result tree as the events that rebuild it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelSnapshot {
    pub rootdir: Option<PathBuf>,
    pub exit_code: Option<i32>,
    /// Every leaf in tree order, with its location; run or not.
    pub collected: Vec<CollectedItem>,
    /// `(node id, error)`; an empty node id is a session-level error.
    pub collect_errors: Vec<(String, String)>,
    pub reports: Vec<TestReport>,
}

impl ModelSnapshot {
    pub fn of(model: &RunModel) -> Self {
        let collected = model
            .leaves()
            .map(|ix| {
                let node = model.node(ix);
                let (path, line) = match &node.location {
                    Some((path, line)) => (path.clone(), Some(*line)),
                    None => (String::new(), None),
                };
                CollectedItem {
                    nodeid: node.nodeid.clone(),
                    path,
                    line,
                }
            })
            .collect();
        let collect_errors = (0..model.len())
            .filter_map(|ix| {
                let node = model.node(ix);
                let error = node.collect_error.clone()?;
                let nodeid = if ix == RunModel::ROOT {
                    String::new()
                } else {
                    node.nodeid.clone()
                };
                Some((nodeid, error))
            })
            .collect();
        let reports = model
            .leaves()
            .filter_map(|ix| model.node(ix).report.as_deref().cloned())
            .collect();
        let exit_code = match model.state {
            RunState::Finished { exit_code } => exit_code,
            _ => None,
        };
        Self {
            rootdir: model.rootdir.clone(),
            exit_code,
            collected,
            collect_errors,
            reports,
        }
    }

    /// The tree as it was; a run still going when it was saved is finished.
    pub fn to_model(&self) -> RunModel {
        let mut model = RunModel::new();
        model.rootdir = self.rootdir.clone();
        model.apply(Event::Collected {
            items: self.collected.clone(),
        });
        for (nodeid, longrepr) in &self.collect_errors {
            model.apply(Event::CollectError {
                nodeid: nodeid.clone(),
                longrepr: longrepr.clone(),
            });
        }
        for report in &self.reports {
            model.apply(Event::TestFinished(Box::new(report.clone())));
        }
        model.finish(self.exit_code);
        model
    }
}

/// State of the result tree in the UI, by node id so that it survives
/// rebuilding the tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeUiState {
    pub collapsed: Vec<String>,
    pub selected: Option<String>,
    /// Read from tabs saved before [`Self::status_filter`] existed, when
    /// "show passed" hid passed and xfailed tests.
    #[serde(skip_serializing)]
    pub show_passed: bool,
    /// Outcomes shown in the tree; `None` in tabs saved before it existed.
    pub status_filter: Option<StatusFilter>,
    pub sort: TreeSort,
    pub filter: String,
    pub watch: bool,
}

impl Default for TreeUiState {
    fn default() -> Self {
        Self {
            collapsed: Vec::new(),
            selected: None,
            show_passed: true,
            status_filter: None,
            sort: TreeSort::Natural,
            filter: String::new(),
            watch: false,
        }
    }
}

impl TreeUiState {
    /// The outcomes to show, from the filter or the older "show passed".
    pub fn status_filter(&self) -> StatusFilter {
        self.status_filter.unwrap_or_else(|| {
            let mut filter = StatusFilter::default();
            filter.set(TestStatus::Passed, self.show_passed);
            filter.set(TestStatus::XFailed, self.show_passed);
            filter
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunTabSnapshot {
    /// The run's id (start time in ms).
    pub id: u64,
    /// The tab's target.
    pub label: String,
    pub args: Vec<String>,
    /// Arguments of the last run in the tab (failed tests, changed files).
    pub run_args: Vec<String>,
    pub interrupted: bool,
    /// Opened from the history rather than run.
    pub from_history: bool,
    pub model: ModelSnapshot,
    /// Process output with ANSI codes.
    pub output: String,
    pub comparison: Option<Comparison>,
    #[serde(default)]
    pub ui: TreeUiState,
}

/// The saved run tabs of one project.
pub struct TabStore {
    dir: PathBuf,
}

impl TabStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn for_project(root: &Path) -> Option<Self> {
        let base = directories::ProjectDirs::from("", "", "pytrine")?
            .data_local_dir()
            .join("tabs");
        Some(Self::new(base.join(project_key(root))))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.json"))
    }

    pub fn save(&self, name: &str, snapshot: &RunTabSnapshot) -> Result<()> {
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("cannot create {}", self.dir.display()))?;
        let path = self.path(name);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(snapshot)?)
            .with_context(|| format!("cannot write {}", tmp.display()))?;
        std::fs::rename(&tmp, &path).with_context(|| format!("cannot write {}", path.display()))
    }

    pub fn load(&self, name: &str) -> Result<RunTabSnapshot> {
        let path = self.path(name);
        let bytes =
            std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        serde_json::from_slice(&bytes).with_context(|| format!("invalid {}", path.display()))
    }

    /// Deletes saved tabs other than `keep`.
    pub fn retain(&self, keep: &[String]) {
        let keep: HashSet<&str> = keep.iter().map(String::as_str).collect();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.filter_map(|e| e.ok()) {
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str() else {
                continue;
            };
            let name = file_name
                .strip_suffix(".json")
                .or_else(|| file_name.strip_suffix(".json.tmp"));
            if name.is_some_and(|n| !keep.contains(n) || file_name.ends_with(".tmp")) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TestStatus;
    use crate::protocol::Outcome;

    fn report(nodeid: &str, outcome: Outcome, stdout: &str) -> TestReport {
        TestReport {
            nodeid: nodeid.into(),
            outcome,
            duration: 0.5,
            path: nodeid.split("::").next().unwrap().into(),
            line: Some(3),
            stdout: stdout.into(),
            stderr: String::new(),
            log: String::new(),
            longrepr: "assert 1 == 2".into(),
            crash_path: None,
            crash_line: None,
            message: Some("boom".into()),
        }
    }

    fn sample() -> RunModel {
        let ids = ["t/a.py::test_1", "t/a.py::test_2", "t/b.py::test_3"];
        let mut m = RunModel::new();
        m.rootdir = Some("/proj".into());
        m.apply(Event::Collected {
            items: ids
                .iter()
                .enumerate()
                .map(|(i, id)| CollectedItem {
                    nodeid: id.to_string(),
                    path: id.split("::").next().unwrap().into(),
                    line: Some(i),
                })
                .collect(),
        });
        m.apply(Event::CollectError {
            nodeid: "t/c.py".into(),
            longrepr: "ImportError".into(),
        });
        m.apply(Event::TestFinished(Box::new(report(
            ids[0],
            Outcome::Failed,
            "out",
        ))));
        m.apply(Event::TestFinished(Box::new(report(
            ids[1],
            Outcome::Passed,
            "",
        ))));
        m
    }

    #[test]
    fn model_round_trip_keeps_tree_and_reports() {
        let model = sample();
        let restored = ModelSnapshot::of(&model).to_model();
        assert_eq!(restored.len(), model.len());
        for ix in 0..model.len() {
            let (a, b) = (model.node(ix), restored.node(ix));
            assert_eq!(a.nodeid, b.nodeid);
            assert_eq!(a.location, b.location);
            assert_eq!(a.collect_error, b.collect_error);
            assert_eq!(a.report, b.report);
        }
        // Not run yet when saved: still in the tree, not run.
        let pending = restored.find("t/b.py::test_3").unwrap();
        assert_eq!(restored.node(pending).status, TestStatus::NotRun);
        assert_eq!(restored.counts(), {
            let mut m = model;
            m.finish(None);
            m.counts()
        });
    }

    #[test]
    fn store_saves_loads_and_prunes() {
        let dir = tempfile::tempdir().unwrap();
        let store = TabStore::new(dir.path().join("tabs"));
        let snapshot = RunTabSnapshot {
            id: 1,
            label: "tests".into(),
            args: vec!["tests".into()],
            run_args: vec!["tests".into()],
            interrupted: false,
            from_history: false,
            model: ModelSnapshot::of(&sample()),
            output: "\x1b[31mred\x1b[0m".into(),
            comparison: Some(Comparison::default()),
            ui: TreeUiState {
                collapsed: vec!["t/a.py".into()],
                selected: Some("t/a.py::test_1".into()),
                status_filter: Some(StatusFilter {
                    skipped: false,
                    ..Default::default()
                }),
                sort: TreeSort::Duration,
                ..Default::default()
            },
        };
        store.save("a", &snapshot).unwrap();
        store.save("b", &snapshot).unwrap();
        assert_eq!(store.load("a").unwrap(), snapshot);
        store.retain(&["a".to_string()]);
        assert!(store.load("a").is_ok());
        assert!(store.load("b").is_err());
    }

    #[test]
    fn old_show_passed_becomes_status_filter() {
        let ui: TreeUiState = serde_json::from_str(r#"{"show_passed": false}"#).unwrap();
        let filter = ui.status_filter();
        assert!(!filter.shows(TestStatus::Passed));
        assert!(!filter.shows(TestStatus::XFailed));
        assert!(filter.shows(TestStatus::Failed));
        assert_eq!(ui.sort, TreeSort::Natural);

        let ui = TreeUiState {
            show_passed: false,
            status_filter: Some(StatusFilter::default()),
            ..Default::default()
        };
        assert!(ui.status_filter().shows_all());
        let json = serde_json::to_string(&ui).unwrap();
        assert!(!json.contains("show_passed"));
    }
}
