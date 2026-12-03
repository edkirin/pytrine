//! File system watching for a project.
//!
//! Every folder shown in the explorer is watched non-recursively, so ignored
//! trees (`.venv`, `node_modules`, ...) cost nothing. The watched set follows
//! each rescan.

use std::collections::HashSet;
use std::path::PathBuf;

use notify::{EventKind, RecursiveMode, Watcher as _};
use pytrine_core::{FsNode, FsNodeKind};

/// A batch-able change notification.
#[derive(Debug, Clone)]
pub struct FsChange {
    pub paths: Vec<PathBuf>,
    /// A file or folder was created, removed or renamed.
    pub structural: bool,
}

pub struct FsWatcher {
    watcher: notify::RecommendedWatcher,
    watched: HashSet<PathBuf>,
}

impl FsWatcher {
    /// Starts a watcher that sends changes to `tx`.
    pub fn new(tx: async_channel::Sender<FsChange>) -> notify::Result<Self> {
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            let structural = match event.kind {
                EventKind::Create(_) | EventKind::Remove(_) => true,
                EventKind::Modify(notify::event::ModifyKind::Name(_)) => true,
                EventKind::Modify(_) => false,
                // Reads, closes and metadata-free events change nothing.
                _ => return,
            };
            let _ = tx.try_send(FsChange {
                paths: event.paths,
                structural,
            });
        })?;
        Ok(Self {
            watcher,
            watched: HashSet::new(),
        })
    }

    /// Watches exactly `dirs` (non-recursively).
    pub fn set_dirs(&mut self, dirs: HashSet<PathBuf>) {
        for dir in self.watched.difference(&dirs) {
            let _ = self.watcher.unwatch(dir);
        }
        for dir in dirs.difference(&self.watched) {
            if let Err(err) = self.watcher.watch(dir, RecursiveMode::NonRecursive) {
                log::debug!("cannot watch {}: {err}", dir.display());
            }
        }
        self.watched = dirs;
    }
}

/// All folders of a scanned tree, the root included.
pub fn tree_dirs(node: &FsNode, out: &mut HashSet<PathBuf>) {
    if let FsNodeKind::Dir { children } = &node.kind {
        out.insert(node.path.clone());
        for child in children {
            tree_dirs(child, out);
        }
    }
}
