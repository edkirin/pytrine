//! Running pytest with the Pytrine plugin and streaming its output and events.

use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, Result};

use crate::protocol::{Event, parse_event};

/// Source of the pytest plugin, embedded in the binary.
pub const PLUGIN_SOURCE: &str = include_str!("../../../python/pytrine_plugin.py");
const PLUGIN_MODULE: &str = "pytrine_plugin";

/// What to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRequest {
    pub python: PathBuf,
    pub cwd: PathBuf,
    /// Extra pytest arguments: node ids, paths, options.
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl RunRequest {
    /// Arguments passed to the interpreter.
    pub fn python_args(&self) -> Vec<String> {
        let mut args: Vec<String> = ["-m", "pytest", "-p", PLUGIN_MODULE, "--color=yes"]
            .into_iter()
            .map(String::from)
            .collect();
        args.extend(self.args.iter().cloned());
        args
    }

    /// The equivalent shell command, without the plugin (for display/copy).
    pub fn shell_command(&self) -> String {
        let mut parts = vec![
            shell_quote(&self.python.to_string_lossy()),
            "-m pytest".into(),
        ];
        parts.extend(self.args.iter().map(|a| shell_quote(a)));
        parts.join(" ")
    }
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

#[derive(Debug)]
pub enum RunMessage {
    /// Raw bytes from the process' stdout or stderr.
    Output(Vec<u8>),
    Event(Event),
    /// A line from the plugin that could not be parsed.
    ProtocolError(String),
    /// The process ended (exit code, `None` if killed by a signal). Always
    /// the last message.
    Exited(Option<i32>),
}

/// A running pytest process. Dropping it does not stop the process.
pub struct RunHandle {
    pid: u32,
    pub messages: async_channel::Receiver<RunMessage>,
    interrupted: AtomicBool,
}

impl RunHandle {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Asks the process tree to stop: SIGINT on Unix (pytest then reports
    /// what ran). A second call kills it.
    pub fn stop(&self) {
        if self.interrupted.swap(true, Ordering::SeqCst) {
            self.kill();
        } else {
            interrupt_tree(self.pid);
        }
    }

    /// Kills the whole process tree.
    pub fn kill(&self) {
        kill_tree(self.pid);
    }

    pub fn was_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst)
    }
}

#[cfg(unix)]
fn interrupt_tree(pid: u32) {
    // The child leads its own process group; signal the whole group.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGINT);
    }
}

#[cfg(unix)]
fn kill_tree(pid: u32) {
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
}

#[cfg(windows)]
fn interrupt_tree(pid: u32) {
    kill_tree(pid);
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn configure_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
}

fn spawn_reader(
    mut source: impl Read + Send + 'static,
    tx: async_channel::Sender<RunMessage>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        loop {
            match source.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx
                        .send_blocking(RunMessage::Output(buf[..n].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    })
}

/// Accepts the plugin's connection and forwards its events until the
/// connection closes, or until the process exits without connecting.
fn spawn_event_listener(
    listener: TcpListener,
    exited: Arc<AtomicBool>,
    tx: async_channel::Sender<RunMessage>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if listener.set_nonblocking(true).is_err() {
            return;
        }
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    if exited.load(Ordering::SeqCst) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return,
            }
        };
        let _ = stream.set_nonblocking(false);
        let reader = BufReader::new(stream);
        for line in reader.split(b'\n') {
            let Ok(line) = line else { break };
            let line = String::from_utf8_lossy(&line);
            if line.trim().is_empty() {
                continue;
            }
            let message = match parse_event(&line) {
                Ok(event) => RunMessage::Event(event),
                Err(err) => RunMessage::ProtocolError(format!("{err}: {line}")),
            };
            if tx.send_blocking(message).is_err() {
                break;
            }
        }
    })
}

/// Starts pytest. Output and events arrive on [`RunHandle::messages`].
pub fn start(request: &RunRequest) -> Result<RunHandle> {
    let plugin_dir = tempfile::Builder::new()
        .prefix("pytrine-plugin-")
        .tempdir()
        .context("cannot create temp dir for the pytest plugin")?;
    std::fs::write(
        plugin_dir.path().join(format!("{PLUGIN_MODULE}.py")),
        PLUGIN_SOURCE,
    )
    .context("cannot write the pytest plugin")?;

    let listener = TcpListener::bind("127.0.0.1:0").context("cannot open event socket")?;
    let port = listener.local_addr()?.port();

    let mut pythonpath = vec![plugin_dir.path().to_path_buf()];
    if let Some(existing) = std::env::var_os("PYTHONPATH") {
        pythonpath.extend(std::env::split_paths(&existing));
    }

    let mut cmd = Command::new(&request.python);
    cmd.args(request.python_args())
        .current_dir(&request.cwd)
        .env("PYTHONPATH", std::env::join_paths(pythonpath)?)
        .env("PYTRINE_PORT", port.to_string())
        .env("PYTHONUNBUFFERED", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .envs(request.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_process_group(&mut cmd);

    let mut child: Child = cmd
        .spawn()
        .with_context(|| format!("cannot start {}", request.python.display()))?;
    let pid = child.id();

    let (tx, rx) = async_channel::unbounded();
    let exited = Arc::new(AtomicBool::new(false));
    let stdout = spawn_reader(child.stdout.take().expect("piped"), tx.clone());
    let stderr = spawn_reader(child.stderr.take().expect("piped"), tx.clone());
    let events = spawn_event_listener(listener, exited.clone(), tx.clone());

    thread::spawn(move || {
        let status = child.wait();
        exited.store(true, Ordering::SeqCst);
        let _ = stdout.join();
        let _ = stderr.join();
        let _ = events.join();
        drop(plugin_dir);
        let code = status.ok().and_then(|s| s.code());
        let _ = tx.send_blocking(RunMessage::Exited(code));
    });

    Ok(RunHandle {
        pid,
        messages: rx,
        interrupted: AtomicBool::new(false),
    })
}

/// Runs a plain command (e.g. `uv sync`) with the same output streaming and
/// process-group handling as a test run, but without the plugin. Only
/// [`RunMessage::Output`] and [`RunMessage::Exited`] are sent.
pub fn start_command(program: &Path, args: &[&str], cwd: &Path) -> Result<RunHandle> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_process_group(&mut cmd);
    let mut child = cmd
        .spawn()
        .with_context(|| format!("cannot start {}", program.display()))?;
    let pid = child.id();

    let (tx, rx) = async_channel::unbounded();
    let stdout = spawn_reader(child.stdout.take().expect("piped"), tx.clone());
    let stderr = spawn_reader(child.stderr.take().expect("piped"), tx.clone());
    thread::spawn(move || {
        let status = child.wait();
        let _ = stdout.join();
        let _ = stderr.join();
        let code = status.ok().and_then(|s| s.code());
        let _ = tx.send_blocking(RunMessage::Exited(code));
    });
    Ok(RunHandle {
        pid,
        messages: rx,
        interrupted: AtomicBool::new(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn start_command_streams_output_and_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let handle = start_command(
            Path::new("sh"),
            &["-c", "echo hi; echo err >&2; exit 3"],
            dir.path(),
        )
        .unwrap();
        let mut output = Vec::new();
        let code = loop {
            match handle.messages.recv_blocking().unwrap() {
                RunMessage::Output(bytes) => output.extend(bytes),
                RunMessage::Exited(code) => break code,
                other => panic!("unexpected {other:?}"),
            }
        };
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("hi") && output.contains("err"), "{output}");
        assert_eq!(code, Some(3));
    }

    #[test]
    fn shell_command_quotes_arguments() {
        let request = RunRequest {
            python: "/venv/bin/python".into(),
            cwd: "/p".into(),
            args: vec!["tests/test_a.py::test_x[a b]".into(), "-x".into()],
            env: Vec::new(),
        };
        assert_eq!(
            request.shell_command(),
            "/venv/bin/python -m pytest 'tests/test_a.py::test_x[a b]' -x"
        );
    }
}
