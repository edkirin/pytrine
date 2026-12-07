//! Project file explorer (left panel).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    list::ListItem,
    menu::PopupMenuItem,
    tree::{TreeEvent, TreeItem, TreeState, tree},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::{FsNode, ProjectState};
use pytrine_runner::TestStatus;

use crate::assets::ExtraIcon;
use crate::keymap::LocateFile;
use crate::project::Project;
use crate::settings_store::AppSettings;
use crate::theme::{ActiveTheme as _, ThemeColors};

pub enum ExplorerEvent {
    OpenFile(PathBuf),
    /// Expanded folders or the selection changed.
    StateChanged,
}

pub struct Explorer {
    project: Entity<Project>,
    tree: Entity<TreeState>,
    tree_revision: u64,
    /// `explorer.only_tests` the items were built with.
    only_tests: bool,
    /// Expanded folders; kept here so they survive rescans and restarts.
    expanded: HashSet<PathBuf>,
    /// Selected item; restored after rescans.
    selected: Option<PathBuf>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ExplorerEvent> for Explorer {}

impl Explorer {
    pub fn new(project: Entity<Project>, state: &ProjectState, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        let subscriptions = vec![
            cx.observe(&project, |this, _, cx| this.sync(cx)),
            cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
                match event {
                    TreeEvent::Expanded(id) => {
                        this.expanded.insert(PathBuf::from(id.as_ref()));
                    }
                    TreeEvent::Collapsed(id) => {
                        this.expanded.remove(&PathBuf::from(id.as_ref()));
                    }
                }
                cx.emit(ExplorerEvent::StateChanged);
            }),
            cx.observe(&tree, |this, tree, cx| {
                // Before the first scan the tree is empty: keep the saved selection.
                if this.tree_revision == 0 {
                    return;
                }
                let selected = tree
                    .read(cx)
                    .selected_item()
                    .map(|item| PathBuf::from(item.id.as_ref()));
                if selected != this.selected {
                    this.selected = selected;
                    cx.emit(ExplorerEvent::StateChanged);
                }
            }),
        ];
        let mut this = Self {
            project,
            tree,
            tree_revision: 0,
            only_tests: false,
            expanded: state.expanded.iter().cloned().collect(),
            selected: state.selected.clone(),
            _subscriptions: subscriptions,
        };
        this.sync(cx);
        this
    }

    /// Expanded folders (that still exist) and the selected item.
    pub fn state(&self) -> (Vec<PathBuf>, Option<PathBuf>) {
        let mut expanded: Vec<PathBuf> = self
            .expanded
            .iter()
            .filter(|p| p.is_dir())
            .cloned()
            .collect();
        expanded.sort();
        (expanded, self.selected.clone())
    }

    /// Expands the folders above `path`, selects it and scrolls it into view.
    /// Does nothing for files the tree does not show (hidden or filtered).
    pub fn locate(&mut self, path: &Path, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let id = SharedString::from(path.to_string_lossy().into_owned());
        self.tree.update(cx, |tree, cx| {
            tree.reveal_item(&id, ScrollStrategy::Center, cx);
            if let Some(ix) = tree.index_of(&id) {
                tree.set_selected_index(Some(ix), cx);
            }
        });
    }

    /// Rebuilds tree items when the project's file tree changed, keeping
    /// expanded folders and the selection.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let only_tests = project.settings().explorer.only_tests;
        if (project.tree_revision() != self.tree_revision || only_tests != self.only_tests)
            && let Some(root) = project.tree().cloned()
        {
            let first = self.tree_revision == 0;
            self.tree_revision = project.tree_revision();
            self.only_tests = only_tests;
            let keep = |node: &FsNode| !only_tests || project.has_tests(&node.path);
            let items: Vec<TreeItem> = root
                .children()
                .iter()
                .filter(|node| keep(node))
                .map(|node| to_tree_item(node, &self.expanded, &keep))
                .collect();
            let selected = self
                .selected
                .as_ref()
                .map(|p| SharedString::from(p.to_string_lossy().into_owned()));
            self.tree.update(cx, |tree, cx| {
                tree.set_items(items, cx);
                if let Some(id) = selected
                    && let Some(ix) = tree.index_of(&id)
                {
                    tree.set_selected_index(Some(ix), cx);
                    if first {
                        tree.scroll_to_item(ix, ScrollStrategy::Center);
                    }
                }
            });
        }
        cx.notify();
    }
}

fn to_tree_item(
    node: &FsNode,
    expanded: &HashSet<PathBuf>,
    keep: &dyn Fn(&FsNode) -> bool,
) -> TreeItem {
    let id: SharedString = node.path.to_string_lossy().into_owned().into();
    TreeItem::new(id, node.name.clone())
        .expanded(expanded.contains(&node.path))
        .children(
            node.children()
                .iter()
                .filter(|child| keep(child))
                .map(|child| to_tree_item(child, expanded, keep)),
        )
}

/// Icon for a file/folder row given its test state.
fn row_icon(
    is_dir: bool,
    expanded: bool,
    path: &Path,
    has_tests: bool,
    status: Option<TestStatus>,
    c: &ThemeColors,
) -> Icon {
    let failed = status.is_some_and(TestStatus::is_failure);
    let passed = matches!(status, Some(TestStatus::Passed));
    if is_dir {
        let (name, color) = if failed {
            (ExtraIcon::FolderX, c.status_failed)
        } else if passed {
            (ExtraIcon::FolderCheck, c.status_passed)
        } else if expanded {
            (
                ExtraIcon::FolderOpen,
                if has_tests {
                    c.icon_test
                } else {
                    c.icon_folder
                },
            )
        } else {
            (
                ExtraIcon::Folder,
                if has_tests {
                    c.icon_test
                } else {
                    c.icon_folder
                },
            )
        };
        return Icon::new(name).text_color(color);
    }
    if has_tests && (failed || passed) {
        let (name, color) = if failed {
            (ExtraIcon::FileX, c.status_failed)
        } else {
            (ExtraIcon::FileCheck, c.status_passed)
        };
        return Icon::new(name).text_color(color);
    }
    crate::file_icons::file_icon(path, has_tests, c)
}

impl Render for Explorer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(32.))
            .pl_3()
            .pr_1()
            .text_xs()
            .text_color(colors.text_muted)
            .child(div().flex_1().min_w_0().child("PROJECT"))
            .child(
                Button::new("locate-file")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(ExtraIcon::Locate))
                    .tooltip(crate::keymap::tooltip(
                        "Locate file",
                        "locate_file",
                        &AppSettings::get(cx).keymap,
                    ))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(LocateFile), cx)),
            );

        let project = self.project.read(cx);
        let body = if let Some(err) = project.scan_error() {
            div()
                .p_3()
                .text_sm()
                .text_color(colors.status_failed)
                .child(err.to_string())
                .into_any_element()
        } else if project.tree().is_none() {
            div()
                .p_3()
                .text_sm()
                .text_color(colors.text_muted)
                .child("Scanning…")
                .into_any_element()
        } else {
            let view = cx.entity().downgrade();
            let project_entity = self.project.clone();
            let menu_project = self.project.clone();
            tree(&self.tree, move |ix, entry, _selected, _window, cx| {
                let colors = cx.app_theme().colors;
                let item = entry.item();
                let path = PathBuf::from(item.id.as_ref());
                let is_dir = entry.is_folder() || path.is_dir();
                let project = project_entity.read(cx);
                let has_tests = project.has_tests(&path);
                let status = project.path_status(&path);
                let icon = row_icon(
                    is_dir,
                    entry.is_expanded(),
                    &path,
                    has_tests,
                    status,
                    &colors,
                );
                let chevron = div().w(px(16.)).flex_none().when(entry.is_folder(), |d| {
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
                let view = view.clone();
                ListItem::new(ix)
                    .h(cx.app_theme().metrics.row)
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
                            .child(icon.small())
                            .child(
                                div()
                                    .when(has_tests && !is_dir, |d| {
                                        d.font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .child(item.label.clone()),
                            ),
                    )
                    .on_click(move |_, _, cx| {
                        if !is_dir {
                            let path = path.clone();
                            view.update(cx, |_, cx| cx.emit(ExplorerEvent::OpenFile(path)))
                                .ok();
                        }
                    })
            })
            .context_menu(move |_ix, entry, menu, _window, cx| {
                let path = PathBuf::from(entry.item().id.as_ref());
                let project = menu_project.read(cx);
                let can_run = project.has_tests(&path) || path.is_dir();
                let node_id = project.node_id(&path);
                let run_project = menu_project.clone();
                let run_path = path.clone();
                menu.item(
                    PopupMenuItem::new("Run tests")
                        .icon(Icon::new(IconName::Play))
                        .disabled(!can_run)
                        .on_click(move |_, _, cx| {
                            run_project.update(cx, |p, cx| p.run_path(&run_path, cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("Copy path")
                        .icon(Icon::new(IconName::Copy))
                        .on_click({
                            let path = path.display().to_string();
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))
                            }
                        }),
                )
                .item(
                    PopupMenuItem::new("Copy pytest node id").on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(node_id.clone()))
                    }),
                )
                .item(
                    PopupMenuItem::new("Open in external editor")
                        .icon(Icon::new(ExtraIcon::SquareArrowOutUpRight))
                        .disabled(path.is_dir())
                        .on_click({
                            let path = path.clone();
                            let project = menu_project.clone();
                            move |_, window, cx| {
                                let command =
                                    project.read(cx).settings().editor.external_editor.clone();
                                crate::external::open_in_editor(&command, &path, 1, window, cx);
                            }
                        }),
                )
                .item(PopupMenuItem::new("Reveal in file manager").on_click({
                    let path = path.clone();
                    move |_, _, cx| cx.reveal_path(&path)
                }))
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
