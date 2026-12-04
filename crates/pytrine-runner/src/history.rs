//! Run history: every finished run is saved as JSON in the platform's local
//! data directory (`~/.local/share/pytrine/history/<project>/` on Linux), so
//! projects stay clean. Captured output is not kept; tracebacks are capped.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::model::{Counts, RunModel, TestStatus};
use crate::protocol::{Event, TestReport};

/// Longest traceback kept per test.
const MAX_LONGREPR: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    /// Unique, sortable: start time in milliseconds since the Unix epoch.
    pub id: u64,
    /// Display label of the run target.
    pub label: String,
    /// Target arguments (identifies "the same run").
    pub args: Vec<String>,
    /// Seconds.
    pub duration: f64,
    pub exit_code: Option<i32>,
    pub interrupted: bool,
    pub rootdir: Option<PathBuf>,
    pub tests: Vec<TestReport>,
}

/// What [`RunRecord`] lists show, without the per-test details.
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub id: u64,
    pub label: String,
    pub args: Vec<String>,
    pub duration: f64,
    pub interrupted: bool,
    pub counts: Counts,
}

impl RunRecord {
    /// Builds a record from a finished run.
    pub fn from_model(
        id: u64,
        label: String,
        args: Vec<String>,
        interrupted: bool,
        model: &RunModel,
    ) -> Self {
        let tests = model
            .leaves()
            .filter_map(|ix| model.node(ix).report.as_deref())
            .map(|r| {
                let mut r = r.clone();
                r.stdout.clear();
                r.stderr.clear();
                r.log.clear();
                truncate(&mut r.longrepr, MAX_LONGREPR);
                r
            })
            .collect();
        let exit_code = match model.state {
            crate::RunState::Finished { exit_code } => exit_code,
            _ => None,
        };
        Self {
            id,
            label,
            args,
            duration: model.duration(),
            exit_code,
            interrupted,
            rootdir: model.rootdir.clone(),
            tests,
        }
    }

    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for t in &self.tests {
            counts.add(t.outcome.into());
        }
        counts
    }

    pub fn summary(&self) -> RunSummary {
        RunSummary {
            id: self.id,
            label: self.label.clone(),
            args: self.args.clone(),
            duration: self.duration,
            interrupted: self.interrupted,
            counts: self.counts(),
        }
    }

    /// The result tree of this run, as it looked when it finished.
    pub fn to_model(&self) -> RunModel {
        let mut model = RunModel::new();
        model.rootdir = self.rootdir.clone();
        for t in &self.tests {
            model.apply(Event::TestFinished(Box::new(t.clone())));
        }
        model.finish(self.exit_code);
        model
    }

    /// The `n` slowest tests, slowest first.
    pub fn slowest(&self, n: usize) -> Vec<&TestReport> {
        let mut tests: Vec<&TestReport> = self.tests.iter().collect();
        tests.sort_by(|a, b| b.duration.total_cmp(&a.duration));
        tests.truncate(n);
        tests
    }

    fn status_by_nodeid(&self) -> HashMap<&str, TestStatus> {
        self.tests
            .iter()
            .map(|t| (t.nodeid.as_str(), t.outcome.into()))
            .collect()
    }
}

fn truncate(s: &mut String, max: usize) {
    if s.len() > max {
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
        s.push_str("\n… (truncated)");
    }
}

/// Differences between an older and a newer run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// Failing now, passing (or absent) before.
    pub newly_failed: Vec<String>,
    /// Failing before, passing now.
    pub fixed: Vec<String>,
    /// Failing in both.
    pub still_failing: Vec<String>,
    /// Only in the newer run.
    pub added: Vec<String>,
    /// Only in the older run.
    pub removed: Vec<String>,
}

impl Comparison {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Compares `old` with `new`. Tests only in `old` are "removed" only when
/// both runs had the same target (a run of one file does not remove the
/// tests of another).
pub fn compare(old: &RunRecord, new: &RunRecord) -> Comparison {
    let before = old.status_by_nodeid();
    let after = new.status_by_nodeid();
    let mut c = Comparison::default();
    for t in &new.tests {
        let now: TestStatus = t.outcome.into();
        match before.get(t.nodeid.as_str()) {
            Some(prev) if prev.is_failure() && now.is_failure() => {
                c.still_failing.push(t.nodeid.clone())
            }
            Some(prev) if prev.is_failure() && now == TestStatus::Passed => {
                c.fixed.push(t.nodeid.clone())
            }
            Some(prev) if !prev.is_failure() && now.is_failure() => {
                c.newly_failed.push(t.nodeid.clone())
            }
            Some(_) => {}
            None => {
                if now.is_failure() {
                    c.newly_failed.push(t.nodeid.clone());
                }
                c.added.push(t.nodeid.clone());
            }
        }
    }
    if old.args == new.args {
        c.removed = old
            .tests
            .iter()
            .filter(|t| !after.contains_key(t.nodeid.as_str()))
            .map(|t| t.nodeid.clone())
            .collect();
    }
    c
}

/// Run history of one project.
#[derive(Debug, Clone)]
pub struct History {
    dir: PathBuf,
}

/// Stable 64-bit FNV-1a hash (std's hasher may change between releases).
/// Directory name for per-project data: the folder name and a hash of the
/// full path (`myproj-0123456789abcdef`).
pub(crate) fn project_key(root: &Path) -> String {
    let name: String = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{name}-{:016x}", fnv1a(root.to_string_lossy().as_bytes()))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

impl History {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// History of the project at `root`, in the platform data directory.
    pub fn for_project(root: &Path) -> Option<Self> {
        let base = directories::ProjectDirs::from("", "", "pytrine")?
            .data_local_dir()
            .join("history");
        Some(Self::new(base.join(project_key(root))))
    }

    fn path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    fn ids(&self) -> Vec<u64> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut ids: Vec<u64> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json")?.parse().ok())
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Saves `record` and deletes the oldest runs beyond `limit`.
    pub fn save(&self, record: &RunRecord, limit: usize) -> Result<()> {
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("cannot create {}", self.dir.display()))?;
        let path = self.path(record.id);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(record)?)
            .with_context(|| format!("cannot write {}", tmp.display()))?;
        std::fs::rename(&tmp, &path)?;
        let ids = self.ids();
        let excess = ids.len().saturating_sub(limit.max(1));
        for id in &ids[..excess] {
            let _ = std::fs::remove_file(self.path(*id));
        }
        Ok(())
    }

    pub fn load(&self, id: u64) -> Result<RunRecord> {
        let path = self.path(id);
        let bytes =
            std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        serde_json::from_slice(&bytes).with_context(|| format!("invalid {}", path.display()))
    }

    /// All saved runs, newest first. Unreadable files are skipped.
    pub fn list(&self) -> Vec<RunSummary> {
        self.ids()
            .into_iter()
            .rev()
            .filter_map(|id| match self.load(id) {
                Ok(record) => Some(record.summary()),
                Err(err) => {
                    log::warn!("{err:#}");
                    None
                }
            })
            .collect()
    }

    /// The newest run with the same target args, older than `before`.
    pub fn previous(&self, args: &[String], before: u64) -> Option<RunRecord> {
        self.ids()
            .into_iter()
            .rev()
            .filter(|&id| id < before)
            .filter_map(|id| self.load(id).ok())
            .find(|r| r.args == args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Outcome;

    fn report(nodeid: &str, outcome: Outcome, duration: f64) -> TestReport {
        TestReport {
            nodeid: nodeid.into(),
            outcome,
            duration,
            path: "t.py".into(),
            line: Some(1),
            stdout: "out".into(),
            stderr: String::new(),
            log: String::new(),
            longrepr: String::new(),
            crash_path: None,
            crash_line: None,
            message: None,
        }
    }

    fn record(id: u64, tests: Vec<TestReport>) -> RunRecord {
        RunRecord {
            id,
            label: "tests".into(),
            args: vec!["tests".into()],
            duration: 1.0,
            exit_code: Some(1),
            interrupted: false,
            rootdir: None,
            tests,
        }
    }

    #[test]
    fn compare_runs() {
        let old = record(
            1,
            vec![
                report("t.py::a", Outcome::Passed, 0.1),
                report("t.py::b", Outcome::Failed, 0.1),
                report("t.py::c", Outcome::Failed, 0.1),
                report("t.py::gone", Outcome::Passed, 0.1),
            ],
        );
        let new = record(
            2,
            vec![
                report("t.py::a", Outcome::Failed, 0.1),
                report("t.py::b", Outcome::Passed, 0.1),
                report("t.py::c", Outcome::Error, 0.1),
                report("t.py::new", Outcome::Failed, 0.1),
            ],
        );
        let c = compare(&old, &new);
        assert_eq!(c.newly_failed, ["t.py::a", "t.py::new"]);
        assert_eq!(c.fixed, ["t.py::b"]);
        assert_eq!(c.still_failing, ["t.py::c"]);
        assert_eq!(c.added, ["t.py::new"]);
        assert_eq!(c.removed, ["t.py::gone"]);
    }

    #[test]
    fn save_list_prune_and_previous() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path().join("h"));
        for id in 1..=4 {
            let mut r = record(id, vec![report("t.py::a", Outcome::Passed, id as f64)]);
            if id == 3 {
                r.args = vec!["other".into()];
            }
            history.save(&r, 3).unwrap();
        }
        let list = history.list();
        assert_eq!(list.iter().map(|s| s.id).collect::<Vec<_>>(), [4, 3, 2]);
        assert_eq!(list[0].counts.get(TestStatus::Passed), 1);
        let prev = history.previous(&["tests".into()], 4).unwrap();
        assert_eq!(prev.id, 2);
    }

    #[test]
    fn model_round_trip_and_slowest() {
        let r = record(
            1,
            vec![
                report("t.py::a", Outcome::Passed, 0.5),
                report("t.py::b", Outcome::Failed, 2.0),
            ],
        );
        let model = r.to_model();
        assert_eq!(model.counts().total(), 2);
        assert_eq!(model.failed_nodeids(), ["t.py::b"]);
        assert_eq!(r.slowest(1)[0].nodeid, "t.py::b");
        let again = RunRecord::from_model(2, "x".into(), vec![], false, &model);
        assert_eq!(again.counts(), r.counts());
        assert!(again.tests.iter().all(|t| t.stdout.is_empty()));
    }

    #[test]
    fn truncates_on_char_boundary() {
        let mut s = "čččč".to_string();
        truncate(&mut s, 3);
        assert!(s.starts_with('č') && s.ends_with("(truncated)"));
    }
}
