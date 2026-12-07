//! Core model of Pytrine: projects, file trees and settings.
//!
//! This crate has no UI dependencies so it can be tested in isolation.

pub mod command;
pub mod fs_tree;
pub mod fuzzy;
pub mod session;
pub mod settings;
pub mod text_search;

pub use fs_tree::{ExplorerOptions, FsNode, FsNodeKind, HiddenNames, filter_matches, scan_project};
pub use session::{ProjectState, Session, TabRef, WindowMode, WindowState};
pub use settings::{
    Density, DurationFormat, EXTERNAL_EDITOR_PRESETS, NotifyWhen, SameTarget, Settings, ThemeKind,
    WatchMode,
};
