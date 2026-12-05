//! `--headless`: run in the terminal without a window.
//!
//! Uses the same setup as the window (settings, interpreter, `uv sync`,
//! workers, extra pytest arguments), prints pytest's output, saves the run
//! to the project's history (so it shows in the window's history tab) and
//! returns pytest's exit code.

use std::io::{IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pytrine_core::{Session, Settings};
use pytrine_python::Interpreter;
use pytrine_runner::{History, RunHandle, RunMessage, RunModel, RunRecord, RunRequest, Workers};

use crate::cli::OpenRequest;

/// Exit code when Pytrine itself cannot run the tests (pytest's usage error).
const SETUP_ERROR: i32 = 4;

pub fn run(request: &OpenRequest) -> i32 {
    match try_run(request) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("pytrine: {err}");
            SETUP_ERROR
        }
    }
}

fn try_run(request: &OpenRequest) -> Result<i32, String> {
    let root = request
        .project
        .clone()
        .ok_or("no project to run tests in")?;
    let target = request.run.clone().unwrap_or_default();
    let project_table = Settings::load_table(&Settings::project_path(&root))
        .map_err(|err| eprintln!("pytrine: {err:#}"))
        .ok();
    let settings = Settings::resolve(&Settings::load_global_table(), project_table.as_ref());
    let session = Session::load();
    let state = session.project_states.get(&root);

    let mut interpreter = pick_interpreter(&root, request, &settings, state)?;
    let color = std::io::stdout().is_terminal();

    if let Some((uv, creates_venv)) = uv_sync_plan(&root, &settings, interpreter.as_ref()) {
        dim(color, "$ uv sync");
        let handle = pytrine_runner::start_command(&uv, &["sync"], &root)
            .map_err(|err| format!("cannot run uv sync: {err:#}"))?;
        let code = stream(&Arc::new(handle), None);
        if code != Some(0) {
            return Err(match code {
                Some(code) => format!("uv sync failed (exit code {code})"),
                None => "uv sync was terminated".into(),
            });
        }
        if creates_venv || interpreter.as_ref().is_none_or(|i| !i.has_pytest()) {
            interpreter = pick_interpreter(&root, request, &settings, state)?;
        }
    }
    let interpreter = interpreter.ok_or(
        "no Python interpreter found; create a virtualenv (e.g. `uv venv`) or pass --python",
    )?;
    if !interpreter.has_pytest() {
        eprintln!(
            "pytrine: pytest is not installed in {}",
            interpreter.path.display()
        );
    }

    let mut args = Vec::new();
    if interpreter.has_xdist() {
        let workers = request
            .workers()
            .or_else(|| {
                state
                    .and_then(|s| s.workers.as_deref())
                    .and_then(Workers::parse)
            })
            .unwrap_or_default();
        args.extend(workers.args());
    } else if request.workers().is_some_and(|w| w != Workers::Off) {
        eprintln!("pytrine: pytest-xdist is not installed; running without workers");
    }
    if !color {
        args.push("--color=no".into());
    }
    match pytrine_core::command::split_words(&settings.python.pytest_args) {
        Ok(extra) => args.extend(extra),
        Err(err) => eprintln!("pytrine: ignoring the extra pytest arguments: {err}"),
    }
    args.extend(target.args.iter().cloned());
    let request = RunRequest {
        python: interpreter.path.clone(),
        cwd: root.clone(),
        args,
        env: Vec::new(),
    };
    dim(color, &format!("$ {}", request.shell_command()));

    let run_id = now_ms();
    let handle = Arc::new(
        pytrine_runner::start(&request).map_err(|err| format!("cannot start pytest: {err:#}"))?,
    );
    let mut model = RunModel::new();
    let code = stream(&handle, Some(&mut model));
    model.finish(code);

    if !model.is_empty() {
        let label = if target.label.is_empty() {
            "all tests".into()
        } else {
            target.label.clone()
        };
        let record = RunRecord::from_model(
            run_id,
            label,
            target.args.clone(),
            handle.was_interrupted(),
            &model,
        );
        if let Some(history) = History::for_project(&root)
            && let Err(err) = history.save(&record, settings.runner.history_limit as usize)
        {
            eprintln!("pytrine: cannot save run history: {err:#}");
        }
    }
    // Killed by a signal: report it like a shell does.
    Ok(code.unwrap_or(128 + 2))
}

/// The interpreter given on the command line, else the one picked in the
/// window for this project, else the configured one, else the best guess.
fn pick_interpreter(
    root: &Path,
    request: &OpenRequest,
    settings: &Settings,
    state: Option<&pytrine_core::ProjectState>,
) -> Result<Option<Interpreter>, String> {
    let configured = Some(settings.python.interpreter.trim())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    let wanted: Vec<PathBuf> = match &request.python {
        Some(python) => vec![python.clone()],
        None => state
            .and_then(|s| s.interpreter.clone())
            .into_iter()
            .chain(configured)
            .collect(),
    };
    let mut found = pytrine_python::detect_with(root, &wanted);
    let same = |i: &Interpreter, path: &Path| {
        let path = root.join(path);
        i.path == path || i.path.canonicalize().ok() == path.canonicalize().ok()
    };
    let ix = wanted
        .iter()
        .find_map(|w| found.iter().position(|i| same(i, w)));
    if let (Some(python), None) = (&request.python, ix) {
        return Err(format!("cannot run {}", python.display()));
    }
    Ok(ix
        .or_else(|| pytrine_python::preferred(&found))
        .map(|ix| found.swap_remove(ix)))
}

/// `uv` and whether the sync creates the environment, when `uv sync` should
/// run first (same rules as in the window).
fn uv_sync_plan(
    root: &Path,
    settings: &Settings,
    interpreter: Option<&Interpreter>,
) -> Option<(PathBuf, bool)> {
    if !settings.python.uv_sync || !root.join("uv.lock").is_file() {
        return None;
    }
    let uv = pytrine_python::find_on_path("uv")?;
    let env = match std::env::var_os("UV_PROJECT_ENVIRONMENT") {
        Some(dir) => root.join(dir),
        None => root.join(".venv"),
    };
    if !env.exists() {
        return Some((uv, true));
    }
    let env = env.canonicalize().unwrap_or(env);
    interpreter
        .and_then(|i| i.env_dir.as_ref())
        .is_some_and(|dir| dir.canonicalize().unwrap_or_else(|_| dir.clone()) == env)
        .then_some((uv, false))
}

/// Copies the process' output to stdout and applies plugin events to
/// `model`, until it exits. Ctrl+C stops the run (twice: kills it).
fn stream(handle: &Arc<RunHandle>, mut model: Option<&mut RunModel>) -> Option<i32> {
    let _guard = interrupt::forward_to(handle.clone());
    let mut stdout = std::io::stdout().lock();
    loop {
        match handle.messages.recv_blocking() {
            Ok(RunMessage::Output(bytes)) => {
                let _ = stdout.write_all(&bytes);
                let _ = stdout.flush();
            }
            Ok(RunMessage::Event(event)) => {
                if let Some(model) = model.as_deref_mut() {
                    model.apply(event);
                }
            }
            Ok(RunMessage::ProtocolError(err)) => log::warn!("plugin protocol: {err}"),
            Ok(RunMessage::Exited(code)) => return code,
            Err(_) => return None,
        }
    }
}

fn dim(color: bool, line: &str) {
    if color {
        println!("\x1b[2m{line}\x1b[0m");
    } else {
        println!("{line}");
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// pytest runs in its own process group, so the terminal's Ctrl+C does not
/// reach it; this passes it on.
#[cfg(unix)]
mod interrupt {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use pytrine_runner::RunHandle;

    static PRESSED: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn on_sigint(_: libc::c_int) {
        PRESSED.fetch_add(1, Ordering::SeqCst);
    }

    /// Stops the watcher thread when dropped.
    pub struct Guard(Arc<AtomicBool>);

    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    pub fn forward_to(handle: Arc<RunHandle>) -> Guard {
        unsafe {
            libc::signal(
                libc::SIGINT,
                on_sigint as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        std::thread::spawn(move || {
            let mut seen = PRESSED.load(Ordering::SeqCst);
            while !stop.load(Ordering::SeqCst) {
                let now = PRESSED.load(Ordering::SeqCst);
                for _ in seen..now {
                    handle.stop();
                }
                seen = now;
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        Guard(done)
    }
}

#[cfg(not(unix))]
mod interrupt {
    use std::sync::Arc;

    use pytrine_runner::RunHandle;

    pub struct Guard;

    pub fn forward_to(_: Arc<RunHandle>) -> Guard {
        Guard
    }
}
