//! Command palette (all actions) and quick open (files and tests).
//!
//! Both are gpui-component `Command` lists in a dialog. Actions are not
//! dispatched from inside the dialog (it is not in the workspace's dispatch
//! path): on confirm the dialog closes, focus goes back to where it was, and
//! the action is dispatched from there.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::{
    Icon, IconName, WindowExt as _,
    command::{Command, CommandItem, CommandState},
};
use gpui_kit::*;
use pytrine_core::fuzzy::fuzzy_filter;

use crate::assets::ExtraIcon;
use crate::keymap::{ACTIONS, display};
use crate::project::Project;
use crate::settings_store::AppSettings;
use crate::theme::ActiveTheme as _;

const MAX_RESULTS: usize = 100;

fn shortcut_hint(text: String, cx: &App) -> AnyElement {
    let colors = cx.app_theme().colors;
    div()
        .flex_none()
        .px_1p5()
        .rounded_sm()
        .border_1()
        .border_color(colors.border)
        .text_xs()
        .text_color(colors.text_muted)
        .child(text)
        .into_any_element()
}

/// Opens the command palette over `window`.
pub fn open_command_palette(window: &mut Window, cx: &mut App) {
    let restore = window.focused(cx);
    let state = cx.new(|cx| CommandState::new(window, cx));
    let focus_state = state.clone();
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            focus_state.update(cx, |s, cx| s.focus(window, cx));
        }
        let overrides = AppSettings::get(cx).keymap.clone();
        let items = ACTIONS.iter().map(|spec| {
            let keys = display(spec.keys(&overrides));
            let label = spec.label;
            CommandItem::new()
                .label(label)
                .keywords([spec.id.replace('_', " ")])
                .child(move |_, cx| {
                    let colors = cx.app_theme().colors;
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .child(div().flex_1().text_color(colors.text).child(label))
                        .when(!keys.is_empty(), |d| {
                            d.child(shortcut_hint(keys.clone(), cx))
                        })
                })
        });
        let restore = restore.clone();
        dialog
            .w(px(560.))
            .margin_top(px(80.))
            .close_button(false)
            .child(
                Command::new(&state)
                    .items(items)
                    .placeholder("Type a command…")
                    .max_h(px(420.))
                    .bordered(false)
                    .on_confirm(move |index, window, cx| {
                        let Some(spec) = ACTIONS.get(index.row) else {
                            return;
                        };
                        window.close_dialog(cx);
                        if let Some(handle) = &restore {
                            window.focus(handle, cx);
                        }
                        window.dispatch_action((spec.build)(), cx);
                    })
                    .on_cancel(|window, cx| window.close_dialog(cx)),
            )
    });
}

use gpui_kit::prelude::FluentBuilder as _;

/// A quick open candidate.
#[derive(Clone)]
struct Candidate {
    /// Text matched against the query.
    search: String,
    /// Main label and secondary (muted) text.
    label: String,
    detail: String,
    path: PathBuf,
    /// Zero-based line to reveal.
    line: Option<usize>,
    is_test: bool,
}

type OnOpen = Rc<dyn Fn(PathBuf, Option<usize>, &mut Window, &mut App)>;

/// Quick open: fuzzy search over the project's files and tests.
pub struct QuickOpen {
    state: Entity<CommandState>,
    candidates: Vec<Candidate>,
    /// Indices into `candidates` with matched byte positions in `search`.
    matches: Vec<(usize, Vec<usize>)>,
    on_open: OnOpen,
    restore: Option<FocusHandle>,
}

impl QuickOpen {
    fn new(
        project: &Entity<Project>,
        on_open: OnOpen,
        restore: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project = project.read(cx);
        let root = project.root().clone();
        let mut candidates = Vec::new();
        if let Some(tree) = project.tree() {
            let mut files = Vec::new();
            collect_files(tree, &mut files);
            for path in files {
                let rel = pytrine_discovery::node_path(&root, &path);
                candidates.push(Candidate {
                    search: rel.clone(),
                    label: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    detail: rel,
                    path: path.clone(),
                    line: None,
                    is_test: false,
                });
                if let Some(tests) = project.tests_in(&path) {
                    let rel = pytrine_discovery::node_path(&root, &path);
                    for test in tests.iter() {
                        let qual = test.qualname.join("::");
                        candidates.push(Candidate {
                            search: format!("{qual} {rel}"),
                            label: qual,
                            detail: format!("{rel}:{}", test.line + 1),
                            path: path.clone(),
                            line: Some(test.line),
                            is_test: true,
                        });
                    }
                }
            }
        }
        let state = cx.new(|cx| CommandState::new(window, cx));
        let mut this = Self {
            state,
            candidates,
            matches: Vec::new(),
            on_open,
            restore,
        };
        this.set_query("");
        this
    }

    fn set_query(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            // Files only, in tree order, before anything is typed.
            self.matches = self
                .candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.is_test)
                .take(MAX_RESULTS)
                .map(|(i, _)| (i, Vec::new()))
                .collect();
            return;
        }
        self.matches = fuzzy_filter(
            query,
            self.candidates.iter().map(|c| c.search.as_str()),
            MAX_RESULTS,
        )
        .into_iter()
        .map(|(i, m)| (i, m.positions))
        .collect();
    }
}

fn collect_files(node: &pytrine_core::FsNode, out: &mut Vec<PathBuf>) {
    match &node.kind {
        pytrine_core::FsNodeKind::File => out.push(node.path.clone()),
        pytrine_core::FsNodeKind::Dir { children } => {
            children.iter().for_each(|c| collect_files(c, out))
        }
    }
}

impl Render for QuickOpen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let items = self.matches.iter().map(|(i, positions)| {
            let c = self.candidates[*i].clone();
            // Highlight matched characters that fall in the label.
            let offset = if c.is_test {
                0
            } else {
                c.search.len() - c.label.len()
            };
            let highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = positions
                .iter()
                .filter(|&&p| p >= offset && p - offset < c.label.len())
                .filter_map(|&p| {
                    let start = p - offset;
                    let len = c.label[start..].chars().next()?.len_utf8();
                    Some((
                        start..start + len,
                        HighlightStyle {
                            color: Some(colors.accent),
                            font_weight: Some(FontWeight::BOLD),
                            ..Default::default()
                        },
                    ))
                })
                .collect();
            CommandItem::new()
                .label(c.search.clone())
                .child(move |_, cx| {
                    let colors = cx.app_theme().colors;
                    let icon = if c.is_test {
                        Icon::new(ExtraIcon::FlaskConical).text_color(colors.icon_python)
                    } else if c.path.extension().is_some_and(|e| e == "py") {
                        Icon::new(ExtraIcon::FileCode).text_color(colors.icon_python)
                    } else {
                        Icon::new(IconName::File).text_color(colors.icon_file)
                    };
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .min_w_0()
                        .child(icon)
                        .child(div().flex_none().text_color(colors.text).child(
                            StyledText::new(c.label.clone()).with_highlights(highlights.clone()),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(colors.text_muted)
                                .child(c.detail.clone()),
                        )
                })
        });
        let view = cx.entity().downgrade();
        let confirm_view = view.clone();
        Command::new(&self.state)
            .items(items)
            .filterable(false)
            .placeholder("Go to file or test…")
            .max_h(px(440.))
            .bordered(false)
            .empty(|_, _, _| div().p_3().child("No matching files or tests"))
            .on_query(move |query, _, cx| {
                let query = query.to_string();
                view.update(cx, |this, cx| {
                    this.set_query(&query);
                    cx.notify();
                })
                .ok();
            })
            .on_confirm(move |index, window, cx| {
                let Some(this) = confirm_view.upgrade() else {
                    return;
                };
                let (target, on_open, restore) = {
                    let this = this.read(cx);
                    let target = this
                        .matches
                        .get(index.row)
                        .map(|(i, _)| this.candidates[*i].clone());
                    (target, this.on_open.clone(), this.restore.clone())
                };
                window.close_dialog(cx);
                if let Some(handle) = &restore {
                    window.focus(handle, cx);
                }
                if let Some(c) = target {
                    on_open(c.path, c.line, window, cx);
                }
            })
            .on_cancel(|window, cx| window.close_dialog(cx))
    }
}

/// Opens quick open for `project`; `on_open` opens the chosen location.
pub fn open_quick_open(
    project: &Entity<Project>,
    on_open: impl Fn(PathBuf, Option<usize>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let restore = window.focused(cx);
    let view = cx.new(|cx| QuickOpen::new(project, Rc::new(on_open), restore, window, cx));
    let state = view.read(cx).state.clone();
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            state.update(cx, |s, cx| s.focus(window, cx));
        }
        dialog
            .w(px(640.))
            .margin_top(px(80.))
            .close_button(false)
            .child(view.clone())
    });
}
