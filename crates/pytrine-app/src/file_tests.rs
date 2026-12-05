//! The tests panel shown left of a test file preview: the file's test
//! classes and functions (found statically) with their last status, a
//! toolbar to run them and a name filter.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::{
    Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    menu::{ContextMenuExt as _, PopupMenuItem},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::text_search;
use pytrine_discovery::{StaticTest, TestKind};
use pytrine_runner::TestStatus;

use crate::assets::ExtraIcon;
use crate::project::{Project, RunTarget};
use crate::search_bar::{SearchBar, SearchBarEvent};
use crate::theme::ActiveTheme as _;
use crate::ui::status_icon;

pub enum FileTestsEvent {
    /// Show this (zero-based) line in the preview.
    Reveal(usize),
}

impl EventEmitter<FileTestsEvent> for FileTests {}

pub struct FileTests {
    path: PathBuf,
    project: Entity<Project>,
    /// Collapsed classes, by qualname (`TestCart::Inner`).
    collapsed: HashSet<String>,
    /// Selected test, by qualname.
    selected: Option<String>,
    filter: Option<(Entity<SearchBar>, Subscription)>,
    query: String,
    scroll: UniformListScrollHandle,
    _observe: Subscription,
}

/// A visible row: index into the file's tests and its nesting depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub ix: usize,
    pub depth: usize,
    pub has_children: bool,
}

/// Rows of `tests` (in source order, classes before their members) to show:
/// members of collapsed classes are hidden, and with a `query` only tests
/// whose name matches, their classes and their members are kept (expanded).
pub fn visible_rows(tests: &[StaticTest], collapsed: &HashSet<String>, query: &str) -> Vec<Row> {
    let is_within = |inner: &StaticTest, outer: &StaticTest| {
        inner.qualname.len() > outer.qualname.len() && inner.qualname.starts_with(&outer.qualname)
    };
    let matches: Vec<bool> = tests
        .iter()
        .map(|t| query.is_empty() || text_search::contains(t.name(), query))
        .collect();
    let mut rows = Vec::new();
    for (ix, test) in tests.iter().enumerate() {
        let keep = matches[ix]
            || tests
                .iter()
                .enumerate()
                .any(|(j, other)| matches[j] && (is_within(other, test) || is_within(test, other)));
        if !keep {
            continue;
        }
        let hidden = query.is_empty()
            && (1..test.qualname.len()).any(|n| collapsed.contains(&test.qualname[..n].join("::")));
        if hidden {
            continue;
        }
        rows.push(Row {
            ix,
            depth: test.qualname.len() - 1,
            has_children: test.kind == TestKind::Class
                && tests.iter().any(|other| is_within(other, test)),
        });
    }
    rows
}

impl FileTests {
    pub fn new(path: PathBuf, project: Entity<Project>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&project, |_, _, cx| cx.notify());
        Self {
            path,
            project,
            collapsed: HashSet::new(),
            selected: None,
            filter: None,
            query: String::new(),
            scroll: UniformListScrollHandle::new(),
            _observe: observe,
        }
    }

    fn tests(&self, cx: &App) -> Arc<Vec<StaticTest>> {
        self.project
            .read(cx)
            .tests_in(&self.path)
            .cloned()
            .unwrap_or_default()
    }

    fn run_file(&self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.project.update(cx, |p, cx| p.run_path(&path, cx));
    }

    fn run_test(&self, test: &StaticTest, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.project.update(cx, |p, cx| p.run_test(&path, test, cx));
    }

    /// Node ids of the failed test functions in the file.
    fn failed(&self, cx: &App) -> Vec<String> {
        let project = self.project.read(cx);
        self.tests(cx)
            .iter()
            .filter(|t| t.kind == TestKind::Function)
            .filter(|t| {
                project
                    .test_status(&self.path, t)
                    .is_some_and(TestStatus::is_failure)
            })
            .map(|t| project.test_node_id(&self.path, t))
            .collect()
    }

    fn run_failed(&self, cx: &mut Context<Self>) {
        let args = self.failed(cx);
        if args.is_empty() {
            return;
        }
        let label = format!("failed in {}", self.project.read(cx).node_id(&self.path));
        self.project
            .update(cx, |p, cx| p.request_run(RunTarget { label, args }, cx));
    }

    fn set_all_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        self.collapsed.clear();
        if collapsed {
            self.collapsed.extend(
                self.tests(cx)
                    .iter()
                    .filter(|t| t.kind == TestKind::Class)
                    .map(StaticTest::node_suffix),
            );
        }
        cx.notify();
    }

    fn toggle_collapsed(&mut self, qualname: String) {
        if !self.collapsed.remove(&qualname) {
            self.collapsed.insert(qualname);
        }
    }

    fn select(&mut self, test: &StaticTest, cx: &mut Context<Self>) {
        self.selected = Some(test.node_suffix());
        cx.emit(FileTestsEvent::Reveal(test.line));
        cx.notify();
    }

    fn toggle_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.take().is_some() {
            self.query.clear();
            cx.notify();
            return;
        }
        let bar = cx.new(|cx| SearchBar::new("Filter tests", false, window, cx));
        let subscription = cx.subscribe_in(&bar, window, |this, _, event, _, cx| match event {
            SearchBarEvent::Changed(query) => {
                this.query = query.clone();
                cx.notify();
            }
            SearchBarEvent::Navigate { .. } => {}
            SearchBarEvent::Close => {
                this.filter = None;
                this.query.clear();
                cx.notify();
            }
        });
        bar.update(cx, |b, cx| b.focus(window, cx));
        self.filter = Some((bar, subscription));
        cx.notify();
    }

    fn render_toolbar(&self, tests: &[StaticTest], cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.app_theme().colors;
        let has_failed = !self.failed(cx).is_empty();
        let has_classes = tests.iter().any(|t| t.kind == TestKind::Class);
        let functions = tests
            .iter()
            .filter(|t| t.kind == TestKind::Function)
            .count();
        let button = |id: &'static str, tooltip: &'static str| {
            Button::new(id).ghost().xsmall().tooltip(tooltip)
        };
        div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap_0p5()
            .h(px(34.))
            .pl_2()
            .pr_1()
            .bg(colors.bar)
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(format!("TESTS ({functions})")),
            )
            .child(
                button("file-tests-run", "Run all tests in this file")
                    .icon(Icon::new(IconName::Play).text_color(colors.status_passed))
                    .on_click(cx.listener(|this, _, _, cx| this.run_file(cx))),
            )
            .child(
                button("file-tests-rerun-failed", "Rerun failed tests in this file")
                    .icon(Icon::new(ExtraIcon::RotateCcw).text_color(colors.status_failed))
                    .disabled(!has_failed)
                    .on_click(cx.listener(|this, _, _, cx| this.run_failed(cx))),
            )
            .child(
                button("file-tests-filter", "Filter tests by name")
                    .icon(Icon::new(ExtraIcon::ListFilter))
                    .selected(self.filter.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_filter(window, cx))),
            )
            .child(
                button("file-tests-expand", "Expand all")
                    .icon(IconName::ChevronsUpDown)
                    .disabled(!has_classes)
                    .on_click(cx.listener(|this, _, _, cx| this.set_all_collapsed(false, cx))),
            )
            .child(
                button("file-tests-collapse", "Collapse all")
                    .icon(Icon::new(ExtraIcon::ChevronsDownUp))
                    .disabled(!has_classes)
                    .on_click(cx.listener(|this, _, _, cx| this.set_all_collapsed(true, cx))),
            )
            .child(
                button("file-tests-hide", "Hide tests panel (Alt+T)")
                    .icon(Icon::new(ExtraIcon::PanelLeftClose))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.project.update(cx, |p, cx| p.toggle_file_tests(cx));
                    })),
            )
            .into_any_element()
    }
}

impl Render for FileTests {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let tests = self.tests(cx);
        let rows = visible_rows(&tests, &self.collapsed, &self.query);
        let toolbar = self.render_toolbar(&tests, cx);
        let empty = rows.is_empty();
        let view = cx.entity().downgrade();
        let list = uniform_list("file-tests", rows.len(), {
            let tests = tests.clone();
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let project = this.project.read(cx);
                let colors = cx.app_theme().colors;
                let row_height = cx.app_theme().metrics.row;
                range
                    .map(|i| {
                        let row = rows[i];
                        let test = tests[row.ix].clone();
                        let qualname = test.node_suffix();
                        let status = project
                            .test_status(&this.path, &test)
                            .unwrap_or(TestStatus::NotRun);
                        let selected = this.selected.as_deref() == Some(qualname.as_str());
                        let collapsed = this.collapsed.contains(&qualname);
                        let node_id = project.test_node_id(&this.path, &test);
                        render_row(RowProps {
                            i,
                            row,
                            test,
                            qualname,
                            status,
                            selected,
                            collapsed,
                            node_id,
                            row_height,
                            colors,
                            view: view.clone(),
                        })
                    })
                    .collect()
            })
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.surface)
            .child(toolbar)
            .when_some(self.filter.as_ref(), |d, (bar, _)| d.child(bar.clone()))
            .when(empty, |d| {
                d.child(
                    div()
                        .p_3()
                        .text_sm()
                        .text_color(colors.text_muted)
                        .child("No matching tests"),
                )
            })
            .when(!empty, |d| d.child(list).vertical_scrollbar(&self.scroll))
    }
}

struct RowProps {
    i: usize,
    row: Row,
    test: StaticTest,
    qualname: String,
    status: TestStatus,
    selected: bool,
    collapsed: bool,
    node_id: String,
    row_height: Pixels,
    colors: crate::theme::ThemeColors,
    view: WeakEntity<FileTests>,
}

fn render_row(p: RowProps) -> AnyElement {
    let RowProps {
        i,
        row,
        test,
        qualname,
        status,
        selected,
        collapsed,
        node_id,
        row_height,
        colors,
        view,
    } = p;
    let group: SharedString = format!("file-test-{i}").into();
    let is_class = test.kind == TestKind::Class;

    let chevron =
        div()
            .w(px(16.))
            .flex_none()
            .flex()
            .justify_center()
            .when(row.has_children, |d| {
                let view = view.clone();
                let qualname = qualname.clone();
                d.child(
                    div()
                        .id(("file-test-chevron", i))
                        .child(
                            Icon::new(if collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            })
                            .xsmall()
                            .text_color(colors.text_muted),
                        )
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            view.update(cx, |this, cx| {
                                this.toggle_collapsed(qualname.clone());
                                cx.notify();
                            })
                            .ok();
                        }),
                )
            });

    let run_button = {
        let view = view.clone();
        let test = test.clone();
        div()
            .id(("file-test-run", i))
            .flex_none()
            .p_0p5()
            .rounded_sm()
            .cursor_pointer()
            .opacity(if selected { 1. } else { 0. })
            .group_hover(group.clone(), |s| s.opacity(1.))
            .hover(|s| s.bg(colors.hover))
            .child(
                Icon::new(IconName::Play)
                    .xsmall()
                    .text_color(colors.status_passed),
            )
            .tooltip({
                let text: SharedString = format!("Run {}", test.name()).into();
                move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                }
            })
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                view.update(cx, |this, cx| this.run_test(&test, cx)).ok();
            })
    };

    let (click_view, click_test) = (view.clone(), test.clone());
    let (menu_view, menu_test) = (view, test.clone());
    div()
        .id(("file-test", i))
        .group(group)
        .h(row_height)
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .pl(px(6. + 14. * row.depth as f32))
        .pr_1()
        .text_sm()
        .whitespace_nowrap()
        .cursor_pointer()
        .when(selected, |d| d.bg(colors.selection))
        .when(!selected, |d| d.hover(|s| s.bg(colors.hover)))
        .child(chevron)
        .child(
            div()
                .flex_none()
                .child(status_icon(("file-test-status", i), status, &colors)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_color(if is_class {
                    colors.text_muted
                } else {
                    colors.text
                })
                .child(test.name().to_string()),
        )
        .child(run_button)
        .on_click(move |event: &ClickEvent, _, cx| {
            click_view
                .update(cx, |this, cx| {
                    if event.click_count() >= 2 {
                        this.run_test(&click_test, cx);
                    } else {
                        this.select(&click_test, cx);
                    }
                })
                .ok();
        })
        .context_menu(move |menu, _, _| {
            let (run_view, run_test) = (menu_view.clone(), menu_test.clone());
            let (go_view, go_test) = (menu_view.clone(), menu_test.clone());
            let node_id = node_id.clone();
            menu.item(
                PopupMenuItem::new("Run")
                    .icon(Icon::new(IconName::Play))
                    .on_click(move |_, _, cx| {
                        run_view
                            .update(cx, |this, cx| this.run_test(&run_test, cx))
                            .ok();
                    }),
            )
            .item(
                PopupMenuItem::new("Go to source").on_click(move |_, _, cx| {
                    go_view
                        .update(cx, |this, cx| this.select(&go_test, cx))
                        .ok();
                }),
            )
            .separator()
            .item(
                PopupMenuItem::new("Copy pytest node id")
                    .icon(Icon::new(IconName::Copy))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(node_id.clone()))
                    }),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Row, visible_rows};
    use pytrine_discovery::{StaticTest, TestKind};
    use std::collections::HashSet;

    fn t(kind: TestKind, qualname: &[&str]) -> StaticTest {
        StaticTest {
            kind,
            qualname: qualname.iter().map(|s| s.to_string()).collect(),
            line: 0,
            start_line: 0,
            end_line: 0,
        }
    }

    fn sample() -> Vec<StaticTest> {
        vec![
            t(TestKind::Function, &["test_login"]),
            t(TestKind::Class, &["TestCart"]),
            t(TestKind::Function, &["TestCart", "test_total"]),
            t(TestKind::Function, &["TestCart", "test_empty"]),
            t(TestKind::Function, &["test_logout"]),
        ]
    }

    fn ixs(rows: &[Row]) -> Vec<usize> {
        rows.iter().map(|r| r.ix).collect()
    }

    #[test]
    fn nests_and_collapses_classes() {
        let tests = sample();
        let rows = visible_rows(&tests, &HashSet::new(), "");
        assert_eq!(ixs(&rows), [0, 1, 2, 3, 4]);
        assert!(rows[1].has_children);
        assert_eq!(rows[2].depth, 1);
        let collapsed = HashSet::from(["TestCart".to_string()]);
        assert_eq!(ixs(&visible_rows(&tests, &collapsed, "")), [0, 1, 4]);
    }

    #[test]
    fn filter_keeps_classes_of_matches_and_members_of_matching_classes() {
        let tests = sample();
        let collapsed = HashSet::from(["TestCart".to_string()]);
        assert_eq!(ixs(&visible_rows(&tests, &collapsed, "total")), [1, 2]);
        assert_eq!(ixs(&visible_rows(&tests, &collapsed, "cart")), [1, 2, 3]);
        assert_eq!(ixs(&visible_rows(&tests, &collapsed, "log")), [0, 4]);
    }
}
