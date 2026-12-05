//! Embeds version information: a build number that goes up whenever the
//! sources change and the app is rebuilt, the git commit and the build date.
//!
//! The counter lives in `build-number` at the workspace root (outside the
//! watched directories, so writing it does not trigger another rebuild).

use std::path::Path;
use std::process::Command;

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let root = Path::new(&manifest).join("../..");

    // Rerun (and count a build) when any crate's sources change.
    println!("cargo:rerun-if-changed={}", root.join("crates").display());
    println!(
        "cargo:rerun-if-changed={}",
        root.join("Cargo.toml").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        root.join("Cargo.lock").display()
    );
    // ...or when a commit / checkout moves HEAD (keeps the hash current).
    let head_log = root.join(".git/logs/HEAD");
    if head_log.exists() {
        println!("cargo:rerun-if-changed={}", head_log.display());
    }

    let counter = root.join("build-number");
    let build: u64 = std::fs::read_to_string(&counter)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
        + 1;
    if let Err(err) = std::fs::write(&counter, format!("{build}\n")) {
        println!("cargo:warning=cannot write {}: {err}", counter.display());
    }

    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let commit = git(&["rev-parse", "--short=9", "HEAD"]).unwrap_or_default();
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|s| s.lines().any(|l| !l.ends_with("build-number")));
    let commit = if dirty && !commit.is_empty() {
        format!("{commit}-dirty")
    } else {
        commit
    };
    let date = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();

    println!("cargo:rustc-env=PYTRINE_BUILD_NUMBER={build}");
    println!("cargo:rustc-env=PYTRINE_GIT_COMMIT={commit}");
    println!("cargo:rustc-env=PYTRINE_BUILD_DATE={date}");
    println!(
        "cargo:rustc-env=PYTRINE_PROFILE={}",
        std::env::var("PROFILE").unwrap_or_default()
    );
}
