//! Core model of Pytrine: projects, file trees and settings.
//!
//! This crate has no UI dependencies so it can be tested in isolation.

pub mod fs_tree;
pub mod settings;

pub use fs_tree::{ExplorerOptions, FsNode, FsNodeKind, scan_project};
pub use settings::{Settings, ThemeKind};
