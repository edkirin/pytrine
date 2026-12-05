//! Detection of Python interpreters and virtual environments for a project.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where an interpreter was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterpreterKind {
    /// A virtualenv inside the project (`.venv`, `venv`, `env`).
    ProjectVenv,
    /// The virtualenv active in the environment Pytrine was started from.
    ActiveVenv,
    /// A Python found on `PATH`.
    System,
    /// Set in the settings (`python.interpreter`).
    Configured,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interpreter {
    /// Path to the python executable.
    pub path: PathBuf,
    pub kind: InterpreterKind,
    /// Environment root for venvs (the folder holding `pyvenv.cfg`).
    pub env_dir: Option<PathBuf>,
    /// `3.13.6`; `None` if probing failed.
    pub version: Option<String>,
    /// Installed pytest version, if any.
    pub pytest_version: Option<String>,
    /// Installed pytest-xdist version, if any.
    pub xdist_version: Option<String>,
    /// Project uses uv (has `uv.lock`).
    pub uv_project: bool,
}

impl Interpreter {
    /// Short label, e.g. `.venv (3.13.6)` or `python3 (3.12.1)`.
    pub fn label(&self) -> String {
        let name = match &self.env_dir {
            Some(dir) => dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        match &self.version {
            Some(v) => format!("{name} ({v})"),
            None => name,
        }
    }

    pub fn has_pytest(&self) -> bool {
        self.pytest_version.is_some()
    }

    /// Whether tests can run in parallel workers (`-n`).
    pub fn has_xdist(&self) -> bool {
        self.has_pytest() && self.xdist_version.is_some()
    }
}

/// Path of the python executable inside a virtualenv directory.
pub fn venv_python(env_dir: &Path) -> PathBuf {
    if cfg!(windows) {
        env_dir.join("Scripts").join("python.exe")
    } else {
        env_dir.join("bin").join("python")
    }
}

fn is_venv(dir: &Path) -> bool {
    dir.join("pyvenv.cfg").is_file() && venv_python(dir).exists()
}

/// Finds `name` on `PATH`.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        vec![".exe".into(), String::new()]
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Candidate interpreters, best first, without probing them.
pub fn candidates(project_root: &Path) -> Vec<Interpreter> {
    let uv_project = project_root.join("uv.lock").is_file();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |path: PathBuf, kind, env_dir: Option<PathBuf>| {
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        // Venvs often symlink the same system binary; dedupe by venv, not target.
        let key = env_dir.clone().unwrap_or(key);
        if seen.insert(key) {
            out.push(Interpreter {
                path,
                kind,
                env_dir,
                version: None,
                pytest_version: None,
                xdist_version: None,
                uv_project,
            });
        }
    };

    for name in [".venv", "venv", "env", ".env"] {
        let dir = project_root.join(name);
        if is_venv(&dir) {
            push(venv_python(&dir), InterpreterKind::ProjectVenv, Some(dir));
        }
    }
    if let Some(dir) = std::env::var_os("VIRTUAL_ENV").map(PathBuf::from)
        && is_venv(&dir)
    {
        push(venv_python(&dir), InterpreterKind::ActiveVenv, Some(dir));
    }
    for name in ["python3", "python"] {
        if let Some(path) = find_on_path(name) {
            push(path, InterpreterKind::System, None);
        }
    }
    out
}

const PROBE: &str = "import sys\n\
print(sys.version.split()[0])\n\
try:\n    import pytest\n    print(pytest.__version__)\n\
except Exception:\n    print('')\n\
try:\n    from importlib.metadata import version\n    print(version('pytest-xdist'))\n\
except Exception:\n    print('')\n";

/// Runs the interpreter to find its Python and pytest versions.
pub fn probe(interpreter: &mut Interpreter) {
    let output = Command::new(&interpreter.path)
        .args(["-c", PROBE])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let Ok(output) = output else { return };
    if !output.status.success() {
        return;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines().map(str::trim);
    interpreter.version = lines.next().filter(|s| !s.is_empty()).map(String::from);
    interpreter.pytest_version = lines.next().filter(|s| !s.is_empty()).map(String::from);
    interpreter.xdist_version = lines.next().filter(|s| !s.is_empty()).map(String::from);
}

/// Finds and probes all interpreters for a project. Blocking; run it off the
/// UI thread. Interpreters that fail to run are dropped.
pub fn detect(project_root: &Path) -> Vec<Interpreter> {
    detect_with(project_root, &[])
}

/// Like [`detect`], with configured interpreters (absolute or relative to
/// the project) listed first, in order, when they exist and are not already
/// found.
pub fn detect_with(project_root: &Path, configured: &[PathBuf]) -> Vec<Interpreter> {
    let mut found = candidates(project_root);
    let mut first = 0;
    for path in configured {
        let path = project_root.join(path);
        let same = |i: &Interpreter| {
            i.path == path
                || i.path
                    .canonicalize()
                    .ok()
                    .is_some_and(|p| Some(p) == path.canonicalize().ok())
                    && i.env_dir.is_none()
        };
        if path.is_file() && !found.iter().any(same) {
            // `<env>/bin/python` or `<env>\Scripts\python.exe`
            let env_dir = path
                .parent()
                .and_then(Path::parent)
                .filter(|dir| is_venv(dir))
                .map(Path::to_path_buf);
            found.insert(
                first,
                Interpreter {
                    path,
                    kind: InterpreterKind::Configured,
                    env_dir,
                    version: None,
                    pytest_version: None,
                    xdist_version: None,
                    uv_project: project_root.join("uv.lock").is_file(),
                },
            );
            first += 1;
        }
    }
    for interpreter in &mut found {
        probe(interpreter);
    }
    found.retain(|i| i.version.is_some());
    found
}

/// The interpreter Pytrine should use by default: the first one with pytest,
/// else the first one.
pub fn preferred(interpreters: &[Interpreter]) -> Option<usize> {
    interpreters
        .iter()
        .position(Interpreter::has_pytest)
        .or(if interpreters.is_empty() {
            None
        } else {
            Some(0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_venv_is_first_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let venv = dir.path().join(".venv");
        let python = venv_python(&venv);
        std::fs::create_dir_all(python.parent().unwrap()).unwrap();
        std::fs::write(&python, "").unwrap();
        std::fs::write(venv.join("pyvenv.cfg"), "home = /usr/bin\n").unwrap();
        std::fs::write(dir.path().join("uv.lock"), "").unwrap();

        let found = candidates(dir.path());
        assert_eq!(found[0].path, python);
        assert_eq!(found[0].kind, InterpreterKind::ProjectVenv);
        assert!(found[0].uv_project);
        assert_eq!(found[0].label(), ".venv");
    }

    #[test]
    fn preferred_picks_one_with_pytest() {
        let mk = |pytest: Option<&str>| Interpreter {
            path: "p".into(),
            kind: InterpreterKind::System,
            env_dir: None,
            version: Some("3.12".into()),
            pytest_version: pytest.map(String::from),
            xdist_version: None,
            uv_project: false,
        };
        assert_eq!(preferred(&[mk(None), mk(Some("8.0"))]), Some(1));
        assert_eq!(preferred(&[mk(None)]), Some(0));
        assert_eq!(preferred(&[]), None);
    }
}
