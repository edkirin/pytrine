//! Project file explorer (left panel).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui_kit::component::{
    Icon, IconName, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    list::ListItem,
    menu::PopupMenuItem,
    tree::{TreeEvent, TreeItem, TreeState, tree},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::{FsNode, ProjectState, filter_matches};
use pytrine_discovery::{read_config, tests_dir};
use pytrine_runner::TestStatus;

use crate::assets::ExtraIcon;
use crate::keymap::{FilterExplorer, LocateFile, PROJECT_TREE_CONTEXT};
use crate::project::Project;
use crate::search_bar::{SearchBar, SearchBarEvent};
use crate::settings_store::AppSettings;
use crate::theme::{ActiveTheme as _, ThemeColors};

pub enum ExplorerEvent {
    /// A file was clicked: show it in the preview tab, which the next
    /// clicked file replaces.
    PreviewFile(PathBuf),
    /// A file was double-clicked or confirmed with Enter: open it in a tab
    /// of its own.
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
    /// The open filter bar; while it is open the tree shows only matching
    /// files and their folders, all expanded.
    filter: Option<(Entity<SearchBar>, Subscription)>,
    /// The filter bar's query.
    query: String,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ExplorerEvent> for Explorer {}

impl Explorer {
    pub fn new(project: Entity<Project>, state: &ProjectState, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        let subscriptions = vec![
            cx.observe(&project, |this, _, cx| this.sync(cx)),
            cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
                // Folders toggled in the filtered tree are not remembered.
                if this.filter.is_some() {
                    return;
                }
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
                // Filtering out the selected item keeps it for when the filter
                // closes.
                if selected.is_none() && this.filter.is_some() {
                    return;
                }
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
            filter: None,
            query: String::new(),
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

    /// Expands every folder the tree shows.
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        self.clear_filter();
        let project = self.project.read(cx);
        let Some(root) = project.tree().cloned() else {
            return;
        };
        let only_tests = self.only_tests;
        let keep = |node: &FsNode| !only_tests || project.has_tests(&node.path);
        collect_dirs(&root, &keep, &mut self.expanded);
        self.rebuild(false, cx);
        cx.emit(ExplorerEvent::StateChanged);
    }

    /// Collapses every folder. A selection inside one moves to its top-level
    /// folder, so it stays visible.
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.clear_filter();
        let root = self.project.read(cx).root().clone();
        self.expanded.clear();
        if let Some(selected) = &self.selected {
            self.selected = selected
                .ancestors()
                .find(|p| p.parent() == Some(root.as_path()))
                .map(Path::to_path_buf);
        }
        self.rebuild(false, cx);
        cx.emit(ExplorerEvent::StateChanged);
    }

    /// Expands exactly the folders that hold tests, collapsing the others,
    /// and selects the project's tests folder (see [`tests_dir`]).
    pub fn expand_tests(&mut self, cx: &mut Context<Self>) {
        self.clear_filter();
        let project = self.project.read(cx);
        let Some(tree) = project.tree().cloned() else {
            return;
        };
        let has_tests = |node: &FsNode| project.has_tests(&node.path);
        self.expanded.clear();
        collect_dirs(&tree, &has_tests, &mut self.expanded);
        let top_level: Vec<PathBuf> = tree
            .children()
            .iter()
            .filter(|node| node.is_dir())
            .map(|node| node.path.clone())
            .collect();
        let root = project.root();
        let testpaths = read_config(root).testpaths;
        if let Some(dir) = tests_dir(root, &testpaths, &top_level, |p| project.has_tests(p)) {
            self.selected = Some(dir);
        }
        self.rebuild(true, cx);
        cx.emit(ExplorerEvent::StateChanged);
    }

    /// Opens the filter bar, or focuses it when it is open.
    pub fn open_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((bar, _)) = &self.filter {
            bar.update(cx, |b, cx| b.focus(window, cx));
            return;
        }
        let bar = cx.new(|cx| SearchBar::new("Filter files", false, window, cx));
        let subscription =
            cx.subscribe_in(&bar, window, |this, _, event, window, cx| match event {
                SearchBarEvent::Changed(query) => {
                    if *query != this.query {
                        this.query = query.clone();
                        this.rebuild(false, cx);
                    }
                }
                SearchBarEvent::Navigate { .. } => this.select_first_match(window, cx),
                SearchBarEvent::Close => this.close_filter(window, cx),
            });
        bar.update(cx, |b, cx| b.focus(window, cx));
        self.filter = Some((bar, subscription));
        cx.notify();
    }

    /// Closes the filter bar and shows the whole tree again, with the
    /// selection (possibly made while filtering) revealed and focused.
    fn close_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.clear_filter() {
            return;
        }
        self.rebuild(true, cx);
        if let Some(selected) = self.selected.clone() {
            self.locate(&selected, cx);
        }
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    /// Drops the filter bar without rebuilding; returns whether it was open.
    fn clear_filter(&mut self) -> bool {
        self.query.clear();
        self.filter.take().is_some()
    }

    /// Enter in the filter bar: selects the first matching file and moves
    /// the focus to the tree.
    fn select_first_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| {
            let first = (0..)
                .map_while(|ix| tree.entry(ix).map(|entry| (ix, entry.is_folder())))
                .find(|(_, is_folder)| !is_folder);
            if let Some((ix, _)) = first {
                tree.set_selected_index(Some(ix), cx);
                tree.scroll_to_item(ix, ScrollStrategy::Center);
            }
            tree.focus(window, cx);
        });
    }

    /// Rebuilds tree items when the project's file tree changed, keeping
    /// expanded folders and the selection.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let only_tests = project.settings().explorer.only_tests;
        if (project.tree_revision() != self.tree_revision || only_tests != self.only_tests)
            && project.tree().is_some()
        {
            let first = self.tree_revision == 0;
            self.tree_revision = project.tree_revision();
            self.only_tests = only_tests;
            self.rebuild(first, cx);
        }
        cx.notify();
    }

    /// Replaces the tree items with the project's file tree, using the
    /// expanded folders and the selection kept here; `scroll` scrolls the
    /// selection into view.
    fn rebuild(&mut self, scroll: bool, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let Some(root) = project.tree().cloned() else {
            return;
        };
        let only_tests = self.only_tests;
        let matches = (self.filter.is_some() && !self.query.trim().is_empty())
            .then(|| filter_matches(&root, &self.query));
        let keep = |node: &FsNode| {
            (!only_tests || project.has_tests(&node.path))
                && matches.as_ref().is_none_or(|m| m.contains(&node.path))
        };
        // Filtered, every folder with matches is open.
        let expanded = matches.as_ref().unwrap_or(&self.expanded);
        let items: Vec<TreeItem> = root
            .children()
            .iter()
            .filter(|node| keep(node))
            .map(|node| to_tree_item(node, expanded, &keep))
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
                if scroll {
                    tree.scroll_to_item(ix, ScrollStrategy::Center);
                }
            }
        });
        cx.notify();
    }
}

/// Adds the folders under `node` (not `node` itself) that pass `keep` and
/// whose parents do, to `out`.
fn collect_dirs(node: &FsNode, keep: &dyn Fn(&FsNode) -> bool, out: &mut HashSet<PathBuf>) {
    for child in node.children() {
        if child.is_dir() && keep(child) {
            out.insert(child.path.clone());
            collect_dirs(child, keep, out);
        }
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
            )
            .child(
                Button::new("filter-files")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(ExtraIcon::ListFilter))
                    .selected(self.filter.is_some())
                    .tooltip("Filter files (/)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.filter.is_some() {
                            this.close_filter(window, cx);
                        } else {
                            this.open_filter(window, cx);
                        }
                    })),
            )
            .child(
                Button::new("expand-tests")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(ExtraIcon::FlaskConical))
                    .tooltip("Expand folders with tests, collapse the others")
                    .on_click(cx.listener(|this, _, _, cx| this.expand_tests(cx))),
            )
            .child(
                Button::new("expand-all")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronsUpDown)
                    .tooltip("Expand all")
                    .on_click(cx.listener(|this, _, _, cx| this.expand_all(cx))),
            )
            .child(
                Button::new("collapse-all")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(ExtraIcon::ChevronsDownUp))
                    .tooltip("Collapse all")
                    .on_click(cx.listener(|this, _, _, cx| this.collapse_all(cx))),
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
        } else if !self.query.trim().is_empty() && self.tree.read(cx).entry(0).is_none() {
            div()
                .p_3()
                .text_sm()
                .text_color(colors.text_muted)
                .child("No matching files")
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
                    .on_click(move |event, _, cx| {
                        if !is_dir {
                            let path = path.clone();
                            // The first click of a double click previews, the
                            // second opens the same file for good.
                            let event = if event.click_count() >= 2 {
                                ExplorerEvent::OpenFile(path)
                            } else {
                                ExplorerEvent::PreviewFile(path)
                            };
                            view.update(cx, |_, cx| cx.emit(event)).ok();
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
            .when_some(self.filter.as_ref(), |d, (bar, _)| d.child(bar.clone()))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .key_context(PROJECT_TREE_CONTEXT)
                    .on_action(cx.listener(|this, _: &FilterExplorer, window, cx| {
                        this.open_filter(window, cx)
                    }))
                    // Escape in the tree closes the filter too.
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        if key == "escape" && this.filter.is_some() {
                            this.close_filter(window, cx);
                            cx.stop_propagation();
                        } else if key == "enter" && !event.keystroke.modifiers.modified() {
                            // Enter on a file opens it; on a folder the tree
                            // toggles it.
                            let file = this
                                .tree
                                .read(cx)
                                .selected_entry()
                                .filter(|entry| !entry.is_folder())
                                .map(|entry| PathBuf::from(entry.item().id.as_ref()));
                            if let Some(path) = file.filter(|p| !p.is_dir()) {
                                cx.emit(ExplorerEvent::OpenFile(path));
                                cx.stop_propagation();
                            }
                        }
                    }))
                    .child(body),
            )
    }
}

/// Display name for a project root.
pub fn project_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}
