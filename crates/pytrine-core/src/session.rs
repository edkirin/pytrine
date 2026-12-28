//! Session state restored on the next start: window placement and the open
//! projects. Stored as TOML in the platform's local data directory
//! (e.g. `~/.local/share/pytrine/session.toml` on Linux).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    #[default]
    Normal,
    Maximized,
    Fullscreen,
}

/// Window placement. `x`, `y`, `width`, `height` are the *restore* bounds
/// (the normal-window bounds, also when maximized), in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub mode: WindowMode,
}

impl WindowState {
    pub const MIN_WIDTH: f32 = 480.0;
    pub const MIN_HEIGHT: f32 = 320.0;

    /// Whether the size is usable; a corrupted file must not open a tiny window.
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite())
            && self.width >= Self::MIN_WIDTH
            && self.height >= Self::MIN_HEIGHT
    }
}

/// A tab of a project, in tab order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TabRef {
    /// A file preview.
    File { path: PathBuf },
    /// A run tab, saved separately under this name (see the runner's
    /// tab store).
    Run { name: String },
}

/// Per-project UI state, restored when the project is opened again.
/// Paths are absolute.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectState {
    /// Expanded folders in the explorer.
    pub expanded: Vec<PathBuf>,
    /// Selected explorer item.
    pub selected: Option<PathBuf>,
    /// Files open in preview tabs, in tab order.
    pub open_files: Vec<PathBuf>,
    /// The active preview tab, if a preview tab was active.
    pub active_file: Option<PathBuf>,
    /// Explorer panel width in logical pixels.
    pub explorer_width: Option<f32>,
    /// Width of the result tree in run tabs.
    pub run_tree_width: Option<f32>,
    /// Width of the run list in the history tab.
    pub history_list_width: Option<f32>,
    /// Width of the tests panel next to a test file preview.
    pub file_tests_width: Option<f32>,
    /// The tests panel next to test file previews is hidden.
    pub file_tests_hidden: bool,
    /// Interpreter picked by the user (not auto-detected).
    pub interpreter: Option<PathBuf>,
    /// pytest-xdist worker count (`auto`, `0`, `4`); `None` is the default.
    pub workers: Option<String>,
    /// Open tabs in order (previews and runs); supersedes `open_files`.
    pub tabs: Vec<TabRef>,
    /// Index into `tabs` of the active tab.
    pub active_tab: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub window: Option<WindowState>,
    /// Open projects, in tab order.
    pub projects: Vec<PathBuf>,
    /// Index into `projects` of the active one.
    pub active_project: Option<usize>,
    /// UI state per project root, kept also for closed projects.
    pub project_states: BTreeMap<PathBuf, ProjectState>,
    /// Recently opened projects, most recent first.
    pub recent_projects: Vec<PathBuf>,
}

impl Session {
    /// Moves `path` to the front of the recent projects, keeping `limit`.
    pub fn add_recent(&mut self, path: PathBuf, limit: usize) {
        self.recent_projects.retain(|p| *p != path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(limit);
    }

    /// Drops `path` from the recent projects.
    pub fn remove_recent(&mut self, path: &Path) {
        self.recent_projects.retain(|p| p != path);
    }

    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "pytrine")
            .map(|dirs| dirs.data_local_dir().join("session.toml"))
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("invalid session file {}", path.display())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Write then rename, so a crash mid-write cannot corrupt the session.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)
            .with_context(|| format!("cannot write {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("cannot write {}", path.display()))
    }

    /// Loads the session, dropping invalid window state and projects whose
    /// folder no longer exists. Errors yield an empty session.
    pub fn load() -> Self {
        let Some(path) = Self::default_path() else {
            return Self::default();
        };
        let mut session = Self::load_from(&path).unwrap_or_else(|err| {
            log::warn!("{err:#}");
            Self::default()
        });
        session.sanitize();
        session
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::default_path().context("no data directory on this platform")?;
        self.save_to(&path)
    }

    fn sanitize(&mut self) {
        if self.window.is_some_and(|w| !w.is_valid()) {
            self.window = None;
        }
        self.project_states.retain(|root, _| root.is_dir());
        let mut seen_recent = std::collections::HashSet::new();
        self.recent_projects
            .retain(|p| p.is_dir() && seen_recent.insert(p.clone()));
        let active = self
            .active_project
            .and_then(|ix| self.projects.get(ix).cloned());
        let mut seen = std::collections::HashSet::new();
        self.projects
            .retain(|p| p.is_dir() && seen.insert(p.clone()));
        self.active_project = active
            .and_then(|a| self.projects.iter().position(|p| *p == a))
            .or(if self.projects.is_empty() {
                None
            } else {
                Some(0)
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_round_trip_through_toml() {
        let mut session = Session::default();
        session.project_states.insert(
            "/p".into(),
            ProjectState {
                tabs: vec![
                    TabRef::File {
                        path: "/p/tests/test_a.py".into(),
                    },
                    TabRef::Run {
                        name: "run-1".into(),
                    },
                ],
                active_tab: Some(1),
                ..Default::default()
            },
        );
        let text = toml::to_string_pretty(&session).unwrap();
        assert_eq!(toml::from_str::<Session>(&text).unwrap(), session);
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s/session.toml");
        assert_eq!(Session::load_from(&path).unwrap(), Session::default());
        let session = Session {
            window: Some(WindowState {
                x: 10.0,
                y: 20.0,
                width: 1200.0,
                height: 800.0,
                mode: WindowMode::Maximized,
            }),
            projects: vec![dir.path().to_path_buf()],
            active_project: Some(0),
            project_states: [(
                dir.path().to_path_buf(),
                ProjectState {
                    expanded: vec![dir.path().join("tests")],
                    selected: Some(dir.path().join("tests/test_a.py")),
                    open_files: vec![dir.path().join("tests/test_a.py")],
                    active_file: None,
                    explorer_width: Some(300.0),
                    interpreter: None,
                    workers: Some("4".into()),
                    ..Default::default()
                },
            )]
            .into(),
            recent_projects: Vec::new(),
        };
        session.save_to(&path).unwrap();
        assert_eq!(Session::load_from(&path).unwrap(), session);
    }

    #[test]
    fn sanitize_drops_missing_projects_and_bad_windows() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let mut session = Session {
            window: Some(WindowState {
                x: 0.0,
                y: 0.0,
                width: 10.0,
                height: 10.0,
                mode: WindowMode::Normal,
            }),
            projects: vec![a.clone(), dir.path().join("gone"), b.clone(), a.clone()],
            active_project: Some(2),
            project_states: [
                (a.clone(), ProjectState::default()),
                (dir.path().join("gone"), ProjectState::default()),
            ]
            .into(),
            recent_projects: Vec::new(),
        };
        session.sanitize();
        assert_eq!(session.window, None);
        assert_eq!(session.projects, [a.clone(), b.clone()]);
        assert_eq!(session.active_project, Some(1));
        assert_eq!(session.project_states.keys().collect::<Vec<_>>(), [&a]);

        session.add_recent(b.clone(), 2);
        session.add_recent(a.clone(), 2);
        session.add_recent(b.clone(), 2);
        assert_eq!(session.recent_projects, [b.clone(), a.clone()]);
        session.remove_recent(&b);
        assert_eq!(session.recent_projects, [a]);
    }
}
