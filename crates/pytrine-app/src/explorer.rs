//! Project file explorer (left panel).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    list::ListItem,
    tree::{TreeItem, TreeState, tree},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::{ExplorerOptions, FsNode, scan_project};

use crate::assets::ExtraIcon;
use crate::theme::ActiveTheme as _;

#[derive(Debug, Clone, Copy)]
struct NodeInfo {
    is_dir: bool,
    is_python: bool,
}

pub enum ExplorerEvent {
    OpenFile(PathBuf),
    Scanned { files: usize },
}

pub struct Explorer {
    root: PathBuf,
    tree: Entity<TreeState>,
    nodes: HashMap<SharedString, NodeInfo>,
    error: Option<SharedString>,
    loading: bool,
}

impl EventEmitter<ExplorerEvent> for Explorer {}

impl Explorer {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        let mut this = Self {
            root,
            tree,
            nodes: HashMap::new(),
            error: None,
            loading: true,
        };
        this.rescan(cx);
        this
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let task =
            cx.background_spawn(async move { scan_project(&root, &ExplorerOptions::default()) });
        self.loading = true;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(root) => {
                        this.error = None;
                        this.nodes.clear();
                        let items: Vec<TreeItem> = root
                            .children()
                            .iter()
                            .map(|n| to_tree_item(n, &mut this.nodes))
                            .collect();
                        let files = this.nodes.values().filter(|n| !n.is_dir).count();
                        this.tree.update(cx, |tree, cx| tree.set_items(items, cx));
                        cx.emit(ExplorerEvent::Scanned { files });
                    }
                    Err(err) => this.error = Some(format!("{err:#}").into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn to_tree_item(node: &FsNode, nodes: &mut HashMap<SharedString, NodeInfo>) -> TreeItem {
    let id: SharedString = node.path.to_string_lossy().into_owned().into();
    nodes.insert(
        id.clone(),
        NodeInfo {
            is_dir: node.is_dir(),
            is_python: node.is_python(),
        },
    );
    TreeItem::new(id, node.name.clone())
        .children(node.children().iter().map(|c| to_tree_item(c, nodes)))
}

impl Render for Explorer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(32.))
            .px_3()
            .text_xs()
            .text_color(colors.text_muted)
            .child("PROJECT");

        let body = if let Some(err) = &self.error {
            div()
                .p_3()
                .text_sm()
                .text_color(colors.status_failed)
                .child(err.clone())
                .into_any_element()
        } else if self.loading && self.nodes.is_empty() {
            div()
                .p_3()
                .text_sm()
                .text_color(colors.text_muted)
                .child("Scanning…")
                .into_any_element()
        } else {
            let nodes = self.nodes.clone();
            let view = cx.entity().downgrade();
            tree(&self.tree, move |ix, entry, _selected, _window, cx| {
                let colors = cx.app_theme().colors;
                let item = entry.item();
                let info = nodes.get(&item.id).copied().unwrap_or(NodeInfo {
                    is_dir: entry.is_folder(),
                    is_python: false,
                });
                let (icon, icon_color): (Icon, Hsla) = if info.is_dir {
                    let name = if entry.is_expanded() {
                        IconName::FolderOpen
                    } else {
                        IconName::Folder
                    };
                    (Icon::new(name), colors.icon_folder)
                } else if info.is_python {
                    (Icon::new(ExtraIcon::FileCode), colors.icon_python)
                } else {
                    (Icon::new(IconName::File), colors.icon_file)
                };
                let chevron = div().w(px(16.)).flex_none().when(info.is_dir, |d| {
                    d.child(
                        Icon::new(if entry.is_expanded() {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .xsmall()
                        .text_color(colors.text_muted),
                    )
                });
                let path = PathBuf::from(item.id.as_ref());
                let view = view.clone();
                ListItem::new(ix)
                    .h(px(24.))
                    .pl(px(8. + 14. * entry.depth() as f32))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .text_sm()
                            .text_color(colors.text)
                            .whitespace_nowrap()
                            .child(chevron)
                            .child(icon.small().text_color(icon_color))
                            .child(item.label.clone()),
                    )
                    .on_click(move |_, _, cx| {
                        if !info.is_dir {
                            let path = path.clone();
                            view.update(cx, |_, cx| cx.emit(ExplorerEvent::OpenFile(path)))
                                .ok();
                        }
                    })
            })
            .into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.surface)
            .child(header)
            .child(div().flex_1().min_h_0().child(body))
    }
}

/// Display name for a project root.
pub fn project_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}
