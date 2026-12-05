//! Single instance: a second `pytrine` hands its request to the running one.
//!
//! The running Pytrine listens on a Unix socket in a per-user directory
//! (`$XDG_RUNTIME_DIR`, else the data directory). A client sends one
//! [`OpenRequest`] as a JSON line and waits for `ok`. Not available on
//! Windows, where every start opens a new window.

use crate::cli::OpenRequest;

#[cfg(unix)]
pub use unix::{listen, send};

#[cfg(not(unix))]
pub fn send(_: &OpenRequest) -> bool {
    false
}

#[cfg(not(unix))]
pub fn listen() -> Option<async_channel::Receiver<OpenRequest>> {
    None
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::time::Duration;

    use super::OpenRequest;

    fn socket_path() -> Option<PathBuf> {
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|d| d.is_dir())
        {
            return Some(dir.join("pytrine.sock"));
        }
        // Pytrine's own data directory, private to the user.
        let dir = directories::ProjectDirs::from("", "", "pytrine")?
            .data_local_dir()
            .to_path_buf();
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        Some(dir.join("pytrine.sock"))
    }

    /// Sends `request` to a running Pytrine. False when none is running
    /// or it did not accept the request.
    pub fn send(request: &OpenRequest) -> bool {
        let Some(path) = socket_path() else {
            return false;
        };
        let Ok(mut stream) = UnixStream::connect(&path) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let Ok(mut line) = serde_json::to_string(request) else {
            return false;
        };
        line.push('\n');
        if stream.write_all(line.as_bytes()).is_err() {
            return false;
        }
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).is_ok() && reply.trim() == "ok"
    }

    /// Starts listening for requests from other `pytrine` processes. `None`
    /// when the socket cannot be created (requests then open new windows).
    pub fn listen() -> Option<async_channel::Receiver<OpenRequest>> {
        let path = socket_path()?;
        if UnixStream::connect(&path).is_ok() {
            // Another Pytrine (started with --new-instance) keeps answering.
            return None;
        }
        // Nobody listens there, so a leftover socket is stale.
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(err) => {
                log::warn!("cannot listen on {}: {err}", path.display());
                return None;
            }
        };
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                // An empty line is another Pytrine checking that we are alive.
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    continue;
                }
                let reply = match serde_json::from_str::<OpenRequest>(&line) {
                    Ok(request) => {
                        if tx.send_blocking(request).is_err() {
                            break;
                        }
                        "ok\n"
                    }
                    Err(err) => {
                        log::warn!("invalid request from the command line: {err}");
                        "error\n"
                    }
                };
                let _ = (&stream).write_all(reply.as_bytes());
            }
        });
        Some(rx)
    }
}
