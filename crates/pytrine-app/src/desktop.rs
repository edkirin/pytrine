//! `--install-desktop`: adds Pytrine to the application menu (Linux/BSD).
//!
//! Writes the desktop entry and the icons, embedded in the binary, into the
//! user's data directory (`$XDG_DATA_HOME`, usually `~/.local/share`). On
//! Wayland the window icon comes from this desktop entry, matched by the
//! window's app id (`pytrine`).

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

const DESKTOP_ENTRY: &str = include_str!("../../../assets/pytrine.desktop");
const SVG_ICON: &[u8] = include_bytes!("../../../assets/icon.svg");
const PNG_ICONS: &[(u32, &[u8])] = &[
    (16, include_bytes!("../../../assets/png/pytrine-16.png")),
    (24, include_bytes!("../../../assets/png/pytrine-24.png")),
    (32, include_bytes!("../../../assets/png/pytrine-32.png")),
    (48, include_bytes!("../../../assets/png/pytrine-48.png")),
    (64, include_bytes!("../../../assets/png/pytrine-64.png")),
    (128, include_bytes!("../../../assets/png/pytrine-128.png")),
    (256, include_bytes!("../../../assets/png/pytrine-256.png")),
    (512, include_bytes!("../../../assets/png/pytrine-512.png")),
];

/// Installs the desktop entry and icons, and prints what was written.
pub fn install() -> Result<()> {
    if cfg!(any(target_os = "macos", windows)) {
        anyhow::bail!("--install-desktop is only for Linux and other freedesktop systems");
    }
    let data = directories::BaseDirs::new()
        .context("cannot find the home directory")?
        .data_dir()
        .to_path_buf();
    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .context("cannot find the pytrine executable")?;

    let mut written = Vec::new();
    let icons = data.join("icons").join("hicolor");
    written.push(write(&icons.join("scalable/apps/pytrine.svg"), SVG_ICON)?);
    for (size, png) in PNG_ICONS {
        written.push(write(
            &icons.join(format!("{size}x{size}/apps/pytrine.png")),
            png,
        )?);
    }
    let entry = desktop_entry(&exe);
    written.push(write(
        &data.join("applications/pytrine.desktop"),
        entry.as_bytes(),
    )?);
    // The icon theme's timestamp tells caches to rescan.
    let _ = filetime_touch(&icons);

    for path in &written {
        println!("installed {}", path.display());
    }
    println!(
        "\nPytrine is in the application menu, starting {}.\n\
         Run --install-desktop again if you move the binary. If the icon does not\n\
         show yet, log out and in (on KDE: run kbuildsycoca6).",
        exe.display()
    );
    Ok(())
}

/// The bundled entry, starting this executable (it may not be on `PATH`).
fn desktop_entry(exe: &Path) -> String {
    let exe = exe.to_string_lossy();
    // Desktop entry Exec quoting: quote the path, escape `"`, `` ` ``, `$`, `\`.
    let mut quoted = String::from("\"");
    for c in exe.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    DESKTOP_ENTRY
        .lines()
        .map(|line| match line.strip_prefix("Exec=pytrine") {
            Some(rest) => format!("Exec={quoted}{rest}"),
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn write(path: &Path, bytes: &[u8]) -> Result<PathBuf> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    std::fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path.to_path_buf())
}

/// Updates the modification time of a directory.
fn filetime_touch(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.set_modified(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_starts_this_executable() {
        let entry = desktop_entry(Path::new("/opt/my apps/pytrine"));
        assert!(
            entry.contains("\nExec=\"/opt/my apps/pytrine\" %f\n"),
            "{entry}"
        );
        assert!(entry.contains("\nIcon=pytrine\n"));
        assert!(entry.contains("\nStartupWMClass=pytrine\n"));
    }
}
