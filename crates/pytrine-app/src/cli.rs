//! Command line: parsing and turning targets into a run.
//!
//! ```text
//! pytrine [PROJECT [FILE]] [OPTIONS] [-- PYTEST_ARGS...]
//! ```
//!
//! Targets given with `--run` are paths, pytest node ids, or `FILE:LINE`
//! (the test class or function containing that line). All targets and
//! options make up a single run.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use pytrine_runner::Workers;
use serde::{Deserialize, Serialize};

pub const USAGE: &str = "\
Pytrine: a GUI test runner for pytest.

Usage: pytrine [PROJECT [FILE]] [OPTIONS] [-- PYTEST_ARGS...]

Arguments:
  PROJECT              Project folder. When omitted with --run or a test
                       option, it is found from the first target (or the
                       current folder): the nearest folder with pytest.ini,
                       pyproject.toml, tox.ini, setup.cfg or setup.py.
  FILE                 File to show, relative to PROJECT.
  PYTEST_ARGS          Extra pytest arguments for the run, after `--`.

What to run:
      --run TARGET     Run TARGET: a path, a pytest node id
                       (tests/test_a.py::test_x), or FILE:LINE for the test
                       at that line (1-based). Repeat for several targets;
                       they run together. Relative paths are resolved from
                       PROJECT when it is given, else from the current folder.
  -k EXPR              Only tests matching the pytest -k expression.
  -m MARKERS           Only tests matching the pytest -m marker expression.

How to run:
  -n, --workers N      pytest-xdist workers: auto, off or a number.
      --python PATH    Python interpreter to run the tests with.
      --headless       No window: print the output in the terminal and exit
                       with pytest's exit code.
      --new-instance   Open a new window instead of sending the request to
                       a running Pytrine.

      --install-desktop
                       Add Pytrine to the application menu, with its icon
                       (Linux), then exit.
  -h, --help           Show this help.
  -V, --version        Show the version.

With a running Pytrine, `pytrine ... --run TARGET` opens the project there
and starts the run, then exits right away (handy from an editor).
";

#[derive(Debug, PartialEq)]
pub enum Command {
    Help,
    Version,
    InstallDesktop,
    Open(Cli),
}

/// Parsed command line, before paths are resolved.
#[derive(Debug, Default, PartialEq)]
pub struct Cli {
    pub project: Option<PathBuf>,
    pub file: Option<PathBuf>,
    pub runs: Vec<String>,
    pub keyword: Option<String>,
    pub markers: Option<String>,
    pub workers: Option<Workers>,
    pub python: Option<PathBuf>,
    pub pytest_args: Vec<String>,
    pub headless: bool,
    pub new_instance: bool,
}

impl Cli {
    /// Whether anything asks for a test run.
    pub fn wants_run(&self) -> bool {
        !self.runs.is_empty()
            || self.keyword.is_some()
            || self.markers.is_some()
            || !self.pytest_args.is_empty()
            || self.headless
    }
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut cli = Cli::default();
    let mut positional: Vec<PathBuf> = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let Some(text) = arg.to_str() else {
            positional.push(PathBuf::from(arg));
            continue;
        };
        if text == "--" {
            for rest in args.by_ref() {
                cli.pytest_args.push(rest.to_string_lossy().into_owned());
            }
            break;
        }
        if !text.starts_with('-') || text == "-" {
            positional.push(PathBuf::from(arg));
            continue;
        }
        // `--opt=value` and `-kEXPR` forms.
        let (name, inline) = match text.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_string())),
            _ if !text.starts_with("--") && text.len() > 2 && text.is_char_boundary(2) => {
                (&text[..2], Some(text[2..].into()))
            }
            _ => (text, None),
        };
        let mut value = |what: &str| -> Result<String, String> {
            match inline.clone() {
                Some(v) => Ok(v),
                None => args
                    .next()
                    .map(|v| v.to_string_lossy().into_owned())
                    .ok_or_else(|| format!("{name} needs {what}")),
            }
        };
        match name {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--install-desktop" if inline.is_none() => return Ok(Command::InstallDesktop),
            "--run" => cli
                .runs
                .push(value("a target (path, node id or FILE:LINE)")?),
            "-k" => cli.keyword = Some(value("an expression")?),
            "-m" => cli.markers = Some(value("a marker expression")?),
            "-n" | "--workers" => {
                let text = value("a worker count (auto, off or a number)")?;
                cli.workers = Some(
                    Workers::parse(&text).ok_or_else(|| format!("invalid worker count: {text}"))?,
                );
            }
            "--python" => cli.python = Some(PathBuf::from(value("a path")?)),
            "--headless" if inline.is_none() => cli.headless = true,
            "--new-instance" if inline.is_none() => cli.new_instance = true,
            _ => return Err(format!("unknown option: {text}")),
        }
    }
    let mut positional = positional.into_iter();
    cli.project = positional.next();
    cli.file = positional.next();
    if let Some(extra) = positional.next() {
        return Err(format!(
            "unexpected argument: {} (use --run for targets)",
            extra.display()
        ));
    }
    Ok(Command::Open(cli))
}

/// A run to start: tab title and pytest arguments relative to the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSpec {
    pub label: String,
    pub args: Vec<String>,
}

/// What to open and run, with absolute paths. Sent to a running Pytrine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub project: Option<PathBuf>,
    /// Absolute path of a file to show.
    pub file: Option<PathBuf>,
    pub run: Option<RunSpec>,
    pub python: Option<PathBuf>,
    /// Stored form of [`Workers`] (`auto`, `0`, `4`).
    pub workers: Option<String>,
}

impl OpenRequest {
    pub fn workers(&self) -> Option<Workers> {
        self.workers.as_deref().and_then(Workers::parse)
    }
}

/// Resolves paths against `cwd` and builds the request.
pub fn resolve(cli: &Cli, cwd: &Path) -> Result<OpenRequest, String> {
    let explicit_project = cli.project.is_some();
    let project = match &cli.project {
        Some(path) => {
            let path = cwd.join(path);
            if !path.is_dir() {
                return Err(format!("not a directory: {}", path.display()));
            }
            Some(path)
        }
        None if cli.wants_run() || cli.python.is_some() || cli.workers.is_some() => {
            let start = cli
                .runs
                .first()
                .map(|t| cwd.join(split_target(t).0))
                .unwrap_or_else(|| cwd.to_path_buf());
            Some(find_project_root(&start).unwrap_or_else(|| cwd.to_path_buf()))
        }
        None => None,
    };
    let project = project.map(|p| p.canonicalize().unwrap_or(p));
    let file = match (&project, &cli.file) {
        (Some(root), Some(file)) => Some(root.join(file)),
        _ => None,
    };
    let python = cli
        .python
        .as_ref()
        .map(|p| {
            let path = cwd.join(p);
            if path.is_file() {
                Ok(path)
            } else {
                Err(format!("no such interpreter: {}", path.display()))
            }
        })
        .transpose()?;

    let run = match &project {
        Some(root) if cli.wants_run() => {
            let base = if explicit_project {
                root.as_path()
            } else {
                cwd
            };
            let mut labels = Vec::new();
            let mut args = Vec::new();
            for target in &cli.runs {
                let (label, arg) = resolve_target(target, base, root)?;
                labels.push(label);
                args.push(arg);
            }
            let mut options = Vec::new();
            if let Some(k) = &cli.keyword {
                options.extend(["-k".to_string(), k.clone()]);
            }
            if let Some(m) = &cli.markers {
                options.extend(["-m".to_string(), m.clone()]);
            }
            options.extend(cli.pytest_args.iter().cloned());
            if labels.is_empty() {
                labels.push("all tests".into());
            }
            labels.extend(options.iter().cloned());
            args.extend(options);
            Some(RunSpec {
                label: labels.join(" "),
                args,
            })
        }
        _ => None,
    };

    Ok(OpenRequest {
        project,
        file,
        run,
        python,
        workers: cli.workers.map(Workers::arg),
    })
}

/// Splits `path::rest` or `path:LINE` into the path, the node id rest
/// (`::rest`) and the line.
fn split_target(target: &str) -> (&str, Option<&str>, Option<usize>) {
    if let Some(ix) = target.find("::") {
        return (&target[..ix], Some(&target[ix..]), None);
    }
    if let Some((path, line)) = target.rsplit_once(':')
        && !path.is_empty()
        && !line.is_empty()
        && line.bytes().all(|b| b.is_ascii_digit())
    {
        return (path, None, line.parse().ok());
    }
    (target, None, None)
}

/// Turns a target into a tab label and a pytest argument relative to `root`.
fn resolve_target(target: &str, base: &Path, root: &Path) -> Result<(String, String), String> {
    let (path, rest, line) = split_target(target);
    let abs = base.join(path);
    if !abs.exists() {
        return Err(format!("no such file or folder: {}", abs.display()));
    }
    let abs = abs.canonicalize().unwrap_or(abs);
    let Ok(rel) = abs.strip_prefix(root) else {
        return Err(format!(
            "{} is outside the project {}",
            abs.display(),
            root.display()
        ));
    };
    let node_path = match pytrine_discovery::node_path(Path::new(""), rel) {
        p if p.is_empty() => ".".to_string(),
        p => p,
    };
    if let Some(rest) = rest {
        let id = format!("{node_path}{rest}");
        return Ok((id.clone(), id));
    }
    if let Some(line) = line
        && abs.is_file()
    {
        let source = std::fs::read_to_string(&abs)
            .map_err(|err| format!("cannot read {}: {err}", abs.display()))?;
        let matchers = pytrine_discovery::Matchers::new(&pytrine_discovery::read_config(root));
        let tests = pytrine_discovery::parse_tests(&source, &matchers);
        // Outside any test: the whole file.
        if let Some(test) = pytrine_discovery::test_at_line(&tests, line.saturating_sub(1)) {
            let id = format!("{node_path}::{}", test.node_suffix());
            return Ok((test.node_suffix(), id));
        }
    }
    let label = if node_path == "." {
        "all tests".to_string()
    } else {
        node_path.clone()
    };
    Ok((label, node_path))
}

/// The nearest folder at or above `start` that looks like a pytest project
/// root, else the nearest one with `.git`.
pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    const MARKERS: &[&str] = &[
        "pytest.ini",
        ".pytest.ini",
        "pyproject.toml",
        "tox.ini",
        "setup.cfg",
        "setup.py",
    ];
    let start = if start.is_dir() {
        start
    } else {
        start.parent()?
    };
    let ancestors = || start.ancestors();
    ancestors()
        .find(|dir| MARKERS.iter().any(|m| dir.join(m).is_file()))
        .or_else(|| ancestors().find(|dir| dir.join(".git").exists()))
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn cli(list: &[&str]) -> Cli {
        match parse(args(list)).unwrap() {
            Command::Open(cli) => cli,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_options() {
        let c = cli(&[
            "proj",
            "--run",
            "a.py",
            "--run=b.py",
            "-kfoo",
            "-m",
            "slow",
            "--workers=4",
            "--headless",
            "--",
            "-x",
            "--lf",
        ]);
        assert_eq!(c.project, Some("proj".into()));
        assert_eq!(c.runs, ["a.py", "b.py"]);
        assert_eq!(c.keyword.as_deref(), Some("foo"));
        assert_eq!(c.markers.as_deref(), Some("slow"));
        assert_eq!(c.workers, Some(Workers::Count(4)));
        assert!(c.headless);
        assert_eq!(c.pytest_args, ["-x", "--lf"]);
        assert_eq!(parse(args(&["-V"])).unwrap(), Command::Version);
        assert_eq!(
            parse(args(&["--install-desktop"])).unwrap(),
            Command::InstallDesktop
        );
        assert!(parse(args(&["--bogus"])).is_err());
        assert!(parse(args(&["--run"])).is_err());
        assert!(parse(args(&["-n", "lots"])).is_err());
        assert!(parse(args(&["a", "b", "c"])).is_err());
    }

    #[test]
    fn splits_targets() {
        assert_eq!(
            split_target("t/a.py::T::x[1:2]"),
            ("t/a.py", Some("::T::x[1:2]"), None)
        );
        assert_eq!(split_target("t/a.py:12"), ("t/a.py", None, Some(12)));
        assert_eq!(split_target("t/a.py"), ("t/a.py", None, None));
        assert_eq!(split_target("C:\\t\\a.py"), ("C:\\t\\a.py", None, None));
    }

    #[test]
    fn resolves_targets_from_an_editor() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("pyproject.toml"), "").unwrap();
        std::fs::create_dir(root.join("tests")).unwrap();
        std::fs::write(
            root.join("tests/test_a.py"),
            "X = 1\n\nclass TestK:\n    def test_m(self):\n        pass\n\ndef test_f():\n    pass\n",
        )
        .unwrap();
        let file = root.join("tests/test_a.py");

        // Absolute FILE:LINE from inside a subfolder: the root is found.
        let c = cli(&["--run", &format!("{}:5", file.display()), "-k", "m"]);
        let req = resolve(&c, &root.join("tests")).unwrap();
        assert_eq!(req.project.as_deref(), Some(root.as_path()));
        assert_eq!(
            req.run,
            Some(RunSpec {
                label: "TestK::test_m -k m".into(),
                args: vec![
                    "tests/test_a.py::TestK::test_m".into(),
                    "-k".into(),
                    "m".into()
                ],
            })
        );

        // Relative to the current folder; a line outside tests runs the file.
        let c = cli(&["--run", "test_a.py:1", "--run", "test_a.py::test_f"]);
        let run = resolve(&c, &root.join("tests")).unwrap().run.unwrap();
        assert_eq!(run.args, ["tests/test_a.py", "tests/test_a.py::test_f"]);

        // With PROJECT, relative to the project.
        let c = cli(&[root.to_str().unwrap(), "--run", "tests"]);
        let run = resolve(&c, Path::new("/")).unwrap().run.unwrap();
        assert_eq!(run.args, ["tests"]);

        // Only options: all tests.
        let c = cli(&[root.to_str().unwrap(), "-m", "slow"]);
        let run = resolve(&c, Path::new("/")).unwrap().run.unwrap();
        assert_eq!(run.label, "all tests -m slow");
        assert_eq!(run.args, ["-m", "slow"]);

        // No run: just open.
        let c = cli(&[root.to_str().unwrap()]);
        assert_eq!(resolve(&c, Path::new("/")).unwrap().run, None);

        let c = cli(&[root.to_str().unwrap(), "--run", "missing.py"]);
        assert!(resolve(&c, Path::new("/")).is_err());
    }
}
