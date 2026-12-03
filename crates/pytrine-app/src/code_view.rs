//! Read-only source preview with line numbers, syntax highlighting and a
//! gutter with run / result icons for tests.
//!
//! Rendering is virtualized with `uniform_list`, so large files are cheap.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    menu::{ContextMenuExt as _, PopupMenuItem},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_discovery::StaticTest;
use pytrine_runner::TestStatus;

use crate::project::Project;
use crate::syntax::{self, HighlightedLine, Token};
use crate::theme::{ActiveTheme as _, SyntaxColors};
use crate::ui::status_icon_parts;

/// Files larger than this are not previewed.
const MAX_PREVIEW_BYTES: u64 = 8 * 1024 * 1024;

enum Content {
    Loading,
    Lines(Arc<Vec<HighlightedLine>>),
    Message(SharedString),
}

pub struct CodeView {
    path: PathBuf,
    project: Entity<Project>,
    content: Content,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// Line to reveal and highlight (zero-based).
    highlighted_line: Option<usize>,
    /// Scroll to `highlighted_line` once content is loaded.
    pending_scroll: bool,
    /// First line painted last frame.
    first_visible: Rc<Cell<usize>>,
    _observe: Subscription,
}

impl CodeView {
    pub fn new(path: PathBuf, project: Entity<Project>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&project, |_, _, cx| cx.notify());
        let mut this = Self {
            path,
            project,
            content: Content::Loading,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            highlighted_line: None,
            pending_scroll: false,
            first_visible: Rc::new(Cell::new(0)),
            _observe: observe,
        };
        this.reload(cx);
        this
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn title(&self) -> SharedString {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into()
    }

    /// Scrolls to and highlights a zero-based line.
    /// The revealed line, else the first visible one (zero-based).
    pub fn current_line(&self) -> usize {
        self.highlighted_line
            .unwrap_or_else(|| self.first_visible.get())
    }

    pub fn reveal_line(&mut self, line: usize, cx: &mut Context<Self>) {
        self.highlighted_line = Some(line);
        if matches!(self.content, Content::Lines(_)) {
            self.scroll.scroll_to_item(line, ScrollStrategy::Center);
        } else {
            self.pending_scroll = true;
        }
        cx.notify();
    }

    /// Reads and highlights the file on a background thread.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let tab_width = self.project.read(cx).settings().editor.tab_width;
        let task = cx.background_spawn(async move { load(&path, tab_width) });
        cx.spawn(async move |this, cx| {
            let content = task.await;
            this.update(cx, |this, cx| {
                this.content = content;
                if this.pending_scroll
                    && let Some(line) = this.highlighted_line
                {
                    this.pending_scroll = false;
                    this.scroll.scroll_to_item(line, ScrollStrategy::Center);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn load(path: &Path, tab_width: u32) -> Content {
    let size = match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(err) => return Content::Message(format!("Cannot open file: {err}").into()),
    };
    if size > MAX_PREVIEW_BYTES {
        return Content::Message(
            format!("File is too large to preview ({:.1} MB)", size as f64 / 1e6).into(),
        );
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => return Content::Message(format!("Cannot read file: {err}").into()),
    };
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return Content::Message("Binary file — no preview".into());
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if text.contains('\t') {
        text = text.replace('\t', &" ".repeat(tab_width.clamp(1, 16) as usize));
    }
    let is_python = path.extension().is_some_and(|e| e == "py" || e == "pyi");
    let lines = if is_python {
        syntax::highlight_python(&text)
    } else {
        syntax::plain_lines(&text)
    };
    Content::Lines(Arc::new(lines))
}

fn token_color(token: Token, s: &SyntaxColors) -> Hsla {
    match token {
        Token::Keyword => s.keyword,
        Token::String => s.string,
        Token::Escape => s.escape,
        Token::Number => s.number,
        Token::Comment => s.comment,
        Token::Function => s.function,
        Token::FunctionBuiltin => s.function_builtin,
        Token::Type => s.type_,
        Token::Constant => s.constant,
        Token::VariableBuiltin => s.variable_builtin,
        Token::Property => s.property,
        Token::Decorator => s.decorator,
        Token::Operator => s.operator,
        Token::Punctuation => s.punctuation,
    }
}

/// What the gutter shows on a line.
#[derive(Clone)]
enum GutterMark {
    /// Run the whole module.
    Module(Option<TestStatus>),
    Test(StaticTest, Option<TestStatus>),
}

impl Focusable for CodeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CodeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.app_theme().clone();
        let colors = theme.colors;
        let metrics = theme.metrics.clone();
        let mono = metrics.mono_font.clone();
        let font_size = metrics.mono_size;
        let line_height = metrics.mono_line;
        let line_numbers = self.project.read(cx).settings().editor.line_numbers;
        let first_visible = self.first_visible.clone();

        let base = div()
            .track_focus(&self.focus)
            .size_full()
            .bg(colors.editor_background)
            .font_family(mono)
            .text_size(font_size);

        let lines = match &self.content {
            Content::Loading => {
                return base.child(div().p_4().text_color(colors.text_muted).child("Loading…"));
            }
            Content::Message(msg) => {
                return base
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.text_muted)
                    .child(msg.clone());
            }
            Content::Lines(lines) => lines.clone(),
        };

        // Gutter marks and failure markers from the project.
        let project = self.project.read(cx);
        let mut marks: HashMap<usize, GutterMark> = HashMap::new();
        if let Some(tests) = project.tests_in(&self.path) {
            for test in tests.iter() {
                let status = project.test_status(&self.path, test);
                marks.insert(test.line, GutterMark::Test(test.clone(), status));
            }
            marks
                .entry(0)
                .or_insert(GutterMark::Module(project.path_status(&self.path)));
        }
        let failures: HashMap<usize, SharedString> = project
            .failures_in(&self.path)
            .iter()
            .map(|f| {
                (
                    f.line,
                    f.message
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_string()
                        .into(),
                )
            })
            .collect();
        let has_gutter = !marks.is_empty();

        let digits = lines.len().max(1).to_string().len().max(3);
        let number_width = font_size * 0.62 * digits as f32 + px(16.);
        let syntax = theme.syntax;
        let highlighted = self.highlighted_line;
        let path = self.path.clone();
        let project_entity = self.project.clone();

        let list = uniform_list(
            "code-lines",
            lines.len(),
            move |range: std::ops::Range<usize>, _window, cx| {
                first_visible.set(range.start);
                range
                    .map(|ix| {
                        let line = &lines[ix];
                        let highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = line
                            .spans
                            .iter()
                            .map(|(r, t)| {
                                let mut style = HighlightStyle::color(token_color(*t, &syntax));
                                if *t == Token::Comment {
                                    style.font_style = Some(FontStyle::Italic);
                                }
                                (r.clone(), style)
                            })
                            .collect();
                        let text: SharedString = line.text.clone().into();
                        let failure = failures.get(&ix).cloned();
                        let gutter = render_gutter_mark(
                            ix,
                            marks.get(&ix).cloned(),
                            &path,
                            &project_entity,
                            cx,
                        );
                        div()
                            .id(ix)
                            .flex()
                            .flex_row()
                            .h(line_height)
                            .items_center()
                            .whitespace_nowrap()
                            .when(failure.is_some(), |d| d.bg(colors.failed_line_background))
                            .when(highlighted == Some(ix), |d| {
                                d.bg(colors.editor_current_line)
                            })
                            .when(failure.is_none() && highlighted != Some(ix), |d| {
                                d.hover(|s| s.bg(colors.editor_current_line))
                            })
                            .when(has_gutter, |d| d.child(gutter))
                            .when(line_numbers, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .w(number_width)
                                        .pr(px(14.))
                                        .flex()
                                        .justify_end()
                                        .text_color(colors.editor_gutter_text)
                                        .child(SharedString::from((ix + 1).to_string())),
                                )
                            })
                            .when(!line_numbers, |d| d.child(div().w(px(12.)).flex_none()))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(syntax.text)
                                    .child(StyledText::new(text).with_highlights(highlights)),
                            )
                            .when_some(failure, |d, msg| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .ml(px(24.))
                                        .text_color(colors.status_failed)
                                        .child(msg),
                                )
                            })
                    })
                    .collect()
            },
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.scroll)
        .size_full();

        base.relative().child(list).vertical_scrollbar(&self.scroll)
    }
}

fn render_gutter_mark(
    ix: usize,
    mark: Option<GutterMark>,
    path: &Path,
    project: &Entity<Project>,
    cx: &App,
) -> AnyElement {
    let colors = cx.app_theme().colors;
    let cell = div()
        .flex_none()
        .w(px(22.))
        .h_full()
        .flex()
        .items_center()
        .justify_center();
    let Some(mark) = mark else {
        return cell.into_any_element();
    };

    let status = match &mark {
        GutterMark::Module(s) | GutterMark::Test(_, s) => *s,
    };
    let icon = match status {
        None | Some(TestStatus::NotRun) => {
            Icon::new(IconName::Play).text_color(colors.status_passed)
        }
        Some(s) => {
            let (name, color) = status_icon_parts(s, &colors);
            Icon::new(name).text_color(color)
        }
    };
    let (tooltip, node_id): (SharedString, String) = {
        let p = project.read(cx);
        match &mark {
            GutterMark::Module(_) => ("Run all tests in this file".into(), p.node_id(path)),
            GutterMark::Test(test, _) => (
                format!("Run {}", test.name()).into(),
                p.test_node_id(path, test),
            ),
        }
    };

    let run = {
        let project = project.clone();
        let path = path.to_path_buf();
        let mark = mark.clone();
        move |cx: &mut App| {
            project.update(cx, |p, cx| match &mark {
                GutterMark::Module(_) => p.run_path(&path, cx),
                GutterMark::Test(test, _) => p.run_test(&path, test, cx),
            });
        }
    };
    let run_menu = run.clone();
    let (external_project, external_path) = (project.clone(), path.to_path_buf());
    cell.child(
        div()
            .id(("gutter", ix))
            .p_0p5()
            .rounded_sm()
            .cursor_pointer()
            .hover(|s| s.bg(colors.hover))
            .child(icon.small())
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .on_click(move |_, _, cx| run(cx))
            .context_menu(move |menu, _, _| {
                let run = run_menu.clone();
                let node_id = node_id.clone();
                let (project, path) = (external_project.clone(), external_path.clone());
                menu.item(
                    PopupMenuItem::new("Run")
                        .icon(Icon::new(IconName::Play))
                        .on_click(move |_, _, cx| run(cx)),
                )
                .item(
                    PopupMenuItem::new("Copy pytest node id")
                        .icon(Icon::new(IconName::Copy))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(node_id.clone()))
                        }),
                )
                .item(
                    PopupMenuItem::new("Open in external editor")
                        .icon(Icon::new(crate::assets::ExtraIcon::SquareArrowOutUpRight))
                        .on_click(move |_, window, cx| {
                            let command =
                                project.read(cx).settings().editor.external_editor.clone();
                            crate::external::open_in_editor(&command, &path, ix + 1, window, cx);
                        }),
                )
            }),
    )
    .into_any_element()
}
