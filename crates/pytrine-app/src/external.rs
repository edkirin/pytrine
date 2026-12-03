//! Opening files in an external editor and desktop notifications.

use std::path::Path;
use std::process::{Command, Stdio};

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use pytrine_core::command::expand_template;

/// Opens `path` at a one-based `line` with the configured editor command, or
/// with the system's default application when none is configured. Errors
/// are shown as a notification in `window`.
pub fn open_in_editor(command: &str, path: &Path, line: usize, window: &mut Window, cx: &mut App) {
    if command.trim().is_empty() {
        cx.open_with_system(path);
        return;
    }
    let file = path.to_string_lossy();
    let result = expand_template(command, &file, line.max(1), 1).and_then(|(program, args)| {
        log::info!("opening {} with {program}", path.display());
        Command::new(&program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|mut child| {
                // Reap the child in the background; editors may run long.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            })
            .map_err(|err| format!("cannot run {program}: {err}"))
    });
    if let Err(err) = result {
        log::warn!("external editor: {err}");
        window.push_notification(
            Notification::error(format!(
                "{err}. Set the external editor command in Settings → Editor."
            )),
            cx,
        );
    }
}

/// Shows a desktop notification; failures are only logged (no daemon).
pub fn desktop_notification(summary: String, body: String) {
    std::thread::spawn(move || {
        let result = notify_rust::Notification::new()
            .appname("Pytrine")
            .summary(&summary)
            .body(&body)
            .show();
        if let Err(err) = result {
            log::warn!("desktop notification failed: {err}");
        }
    });
}
