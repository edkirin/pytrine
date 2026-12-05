//! Read-only source preview with line numbers, syntax highlighting, a
//! gutter with run / result icons for tests, and selectable text.
//!
//! Rendering is virtualized with `uniform_list`, so large files are cheap.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    menu::{ContextMenuExt as _, PopupMenuItem},
    resizable::{h_resizable, resizable_panel},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::text_search;
use pytrine_discovery::StaticTest;
use pytrine_runner::TestStatus;

use crate::file_tests::{FileTests, FileTestsEvent};
use crate::project::Project;
use crate::search_bar::{self, SearchBar, SearchBarEvent};
use crate::syntax::{self, HighlightedLine, Token};
use crate::text_selection::{CopySelection, SelectAllText, Selection, TEXT_CONTEXT, TextPos};
use crate::theme::{ActiveTheme as _, SyntaxColors};
use crate::ui::status_icon_parts;
use crate::wrap::{self, Wrapped};

/// Files larger than this are not previewed.
const MAX_PREVIEW_BYTES: u64 = 8 * 1024 * 1024;
/// Find stops counting after this many matches.
const MAX_MATCHES: usize = 10_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BarKind {
    Find,
    GoToLine,
}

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
    /// The open find or go-to-line bar.
    bar: Option<(BarKind, Entity<SearchBar>, Subscription)>,
    /// Last find query, kept when the bar closes.
    find_query: String,
    /// Find matches as (line, byte range), in document order.
    matches: Rc<Vec<(usize, Range<usize>)>>,
    current_match: Option<usize>,
    selection: Option<Selection>,
    /// A left-button drag is extending the selection.
    selecting: bool,
    /// Text layouts of the lines painted last frame, for hit testing.
    line_layouts: Rc<RefCell<HashMap<usize, TextLayout>>>,
    /// Line under the last right click, for the context menu.
    context_line: Option<usize>,
    soft_wrap: bool,
    /// Visual rows while soft wrap is on, and the columns they were made for.
    wrapped: Option<(usize, Rc<Wrapped>)>,
    /// Line to show at the top once the rows are rebuilt (soft wrap toggled).
    keep_line: Option<usize>,
    /// Width of the text area last frame.
    body_width: Rc<Cell<Pixels>>,
    /// The file's tests, left of the source (when it has any).
    tests_panel: Entity<FileTests>,
    _observe: Subscription,
    _tests_panel_events: Subscription,
}

impl CodeView {
    pub fn new(path: PathBuf, project: Entity<Project>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&project, |_, _, cx| cx.notify());
        let tests_panel = cx.new(|cx| FileTests::new(path.clone(), project.clone(), cx));
        let tests_panel_events = cx.subscribe(
            &tests_panel,
            |this, _, event: &FileTestsEvent, cx| match event {
                FileTestsEvent::Reveal(line) => this.reveal_line(*line, cx),
            },
        );
        let mut this = Self {
            path,
            project,
            content: Content::Loading,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            highlighted_line: None,
            pending_scroll: false,
            first_visible: Rc::new(Cell::new(0)),
            bar: None,
            find_query: String::new(),
            matches: Rc::new(Vec::new()),
            current_match: None,
            selection: None,
            selecting: false,
            line_layouts: Rc::new(RefCell::new(HashMap::new())),
            context_line: None,
            soft_wrap: false,
            wrapped: None,
            keep_line: None,
            body_width: Rc::new(Cell::new(px(0.))),
            tests_panel,
            _observe: observe,
            _tests_panel_events: tests_panel_events,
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
            self.scroll
                .scroll_to_item(self.row_of(line, 0), ScrollStrategy::Center);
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
                // Rows are rebuilt for the new content on the next frame.
                this.wrapped = None;
                if this.pending_scroll
                    && let Some(line) = this.highlighted_line
                {
                    this.pending_scroll = false;
                    if this.soft_wrap {
                        this.keep_line = Some(line);
                    } else {
                        this.scroll.scroll_to_item(line, ScrollStrategy::Center);
                    }
                }
                if matches!(this.bar, Some((BarKind::Find, ..))) {
                    this.update_matches(false, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl CodeView {
    /// Opens the find bar (or focuses it when open).
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((BarKind::Find, bar, _)) = &self.bar {
            bar.update(cx, |b, cx| b.focus(window, cx));
            return;
        }
        let bar = cx.new(|cx| SearchBar::new("Find in file", true, window, cx));
        let subscription = cx.subscribe_in(&bar, window, Self::on_find_event);
        if !self.find_query.is_empty() {
            bar.update(cx, |b, cx| b.set_query(&self.find_query, window, cx));
        }
        bar.update(cx, |b, cx| b.focus(window, cx));
        self.bar = Some((BarKind::Find, bar, subscription));
        self.update_matches(true, cx);
        cx.notify();
    }

    /// Moves to the next (or previous) match; with the find bar closed,
    /// opens it with the last query.
    pub fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.bar, Some((BarKind::Find, ..))) {
            self.open_find(window, cx);
            // Opening selected the first match from the current line on.
            if forward || self.matches.is_empty() {
                return;
            }
        }
        self.current_match = search_bar::step(self.current_match, self.matches.len(), forward);
        self.reveal_current_match(cx);
    }

    /// Opens the go-to-line bar.
    pub fn open_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((BarKind::GoToLine, bar, _)) = &self.bar {
            bar.update(cx, |b, cx| b.focus(window, cx));
            return;
        }
        self.clear_matches();
        let lines = match &self.content {
            Content::Lines(lines) => lines.len(),
            _ => 0,
        };
        let placeholder = format!("Go to line (1–{lines}), optionally line:column");
        let bar = cx.new(|cx| SearchBar::new(&placeholder, false, window, cx));
        let subscription = cx.subscribe_in(&bar, window, Self::on_go_to_line_event);
        bar.update(cx, |b, cx| b.focus(window, cx));
        self.bar = Some((BarKind::GoToLine, bar, subscription));
        cx.notify();
    }

    fn close_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bar = None;
        self.clear_matches();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn clear_matches(&mut self) {
        self.matches = Rc::new(Vec::new());
        self.current_match = None;
    }

    fn on_find_event(
        &mut self,
        _: &Entity<SearchBar>,
        event: &SearchBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SearchBarEvent::Changed(query) => {
                self.find_query = query.clone();
                self.update_matches(true, cx);
            }
            SearchBarEvent::Navigate { forward } => {
                self.current_match =
                    search_bar::step(self.current_match, self.matches.len(), *forward);
                self.reveal_current_match(cx);
            }
            SearchBarEvent::Close => self.close_bar(window, cx),
        }
    }

    fn on_go_to_line_event(
        &mut self,
        bar: &Entity<SearchBar>,
        event: &SearchBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SearchBarEvent::Navigate { .. } => {
                let query = bar.read(cx).query(cx);
                let lines = match &self.content {
                    Content::Lines(lines) => lines.len(),
                    _ => 0,
                };
                if let Some(line) = parse_line(&query, lines) {
                    self.close_bar(window, cx);
                    self.reveal_line(line, cx);
                }
            }
            SearchBarEvent::Close => self.close_bar(window, cx),
            SearchBarEvent::Changed(_) => {}
        }
    }

    /// Finds `find_query` in the content; with `jump`, selects the first
    /// match at or after the current line and scrolls to it.
    fn update_matches(&mut self, jump: bool, cx: &mut Context<Self>) {
        let mut matches = Vec::new();
        if let Content::Lines(lines) = &self.content
            && !self.find_query.is_empty()
        {
            'lines: for (ix, line) in lines.iter().enumerate() {
                for range in text_search::find_all(&line.text, &self.find_query) {
                    if matches.len() >= MAX_MATCHES {
                        break 'lines;
                    }
                    matches.push((ix, range));
                }
            }
        }
        let from_line = self.current_line();
        self.matches = Rc::new(matches);
        if jump || self.current_match.is_some_and(|i| i >= self.matches.len()) {
            self.current_match = if self.matches.is_empty() {
                None
            } else {
                Some(
                    self.matches
                        .iter()
                        .position(|(line, _)| *line >= from_line)
                        .unwrap_or(0),
                )
            };
        }
        if jump {
            self.reveal_current_match(cx);
        } else {
            self.report_matches(cx);
        }
    }

    fn reveal_current_match(&mut self, cx: &mut Context<Self>) {
        if let Some((line, range)) = self.current_match.and_then(|i| self.matches.get(i)) {
            let row = self.row_of(*line, range.start);
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        self.report_matches(cx);
        cx.notify();
    }

    fn report_matches(&self, cx: &mut Context<Self>) {
        if let Some((BarKind::Find, bar, _)) = &self.bar {
            let (current, total) = (self.current_match, self.matches.len());
            bar.update(cx, |b, cx| b.set_matches(current, total, cx));
        }
    }
}

impl CodeView {
    /// Turns soft wrap on or off, keeping the first visible line in view.
    pub fn toggle_soft_wrap(&mut self, cx: &mut Context<Self>) {
        self.keep_line = Some(self.first_visible.get());
        self.soft_wrap = !self.soft_wrap;
        self.wrapped = None;
        cx.notify();
    }

    /// The visual row showing byte `col` of `line`.
    fn row_of(&self, line: usize, col: usize) -> usize {
        match &self.wrapped {
            Some((_, w)) if self.soft_wrap => w.row_of(line, col),
            _ => line,
        }
    }

    /// The line and byte range shown in visual row `row`.
    fn row_segment(&self, row: usize) -> Option<(usize, Range<usize>)> {
        match &self.wrapped {
            Some((_, w)) if self.soft_wrap => w.row(row).map(|r| (r.line, r.range())),
            _ => Some((row, 0..self.line_text(row)?.len())),
        }
    }

    fn line_text(&self, ix: usize) -> Option<&str> {
        match &self.content {
            Content::Lines(lines) => lines.get(ix).map(|l| l.text.as_str()),
            _ => None,
        }
    }

    /// Text position under the mouse in visual row `row`.
    fn hit(&self, row: usize, position: Point<Pixels>) -> TextPos {
        let Some((line, segment)) = self.row_segment(row) else {
            return TextPos::default();
        };
        let col = self
            .line_layouts
            .borrow()
            .get(&row)
            .map(|layout| match layout.index_for_position(position) {
                Ok(i) | Err(i) => i,
            })
            .unwrap_or(0);
        TextPos::new(line, segment.start + col)
    }

    fn mouse_down(
        &mut self,
        ix: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = self.hit(ix, event.position);
        self.press(pos, event, window, cx);
    }

    /// A press below the last line: the end of the file.
    fn mouse_down_below(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Content::Lines(lines) = &self.content else {
            return;
        };
        let Some(last) = lines.last() else {
            return;
        };
        let pos = TextPos::new(lines.len() - 1, last.text.len());
        self.press(pos, event, window, cx);
    }

    fn press(
        &mut self,
        pos: TextPos,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let ix = pos.line;
        let text = self.line_text(ix).unwrap_or_default().to_string();
        self.selection = Some(match event.click_count {
            2 => Selection::word(ix, &text, pos.col),
            n if n >= 3 => Selection::line(ix),
            _ => match self.selection {
                Some(sel) if event.modifiers.shift => Selection {
                    anchor: sel.anchor,
                    head: pos,
                },
                _ => Selection::caret(pos),
            },
        });
        self.selecting = event.click_count < 2;
        cx.notify();
    }

    fn mouse_move(&mut self, ix: usize, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.selecting {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.selecting = false;
            return;
        }
        let pos = self.hit(ix, event.position);
        if let Some(sel) = &mut self.selection
            && sel.head != pos
        {
            sel.head = pos;
            cx.notify();
        }
    }

    fn has_selection(&self) -> bool {
        self.selection.is_some_and(|s| !s.is_empty())
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some(sel) = self.selection.filter(|s| !s.is_empty()) else {
            return;
        };
        let text = sel.text(|ix| self.line_text(ix));
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        if let Content::Lines(lines) = &self.content
            && let Some(last) = lines.last()
        {
            self.selection = Some(Selection {
                anchor: TextPos::new(0, 0),
                head: TextPos::new(lines.len() - 1, last.text.len()),
            });
            cx.notify();
        }
    }

    /// The gutter mark of `line` (status left out), if it has one.
    fn mark_at(&self, line: usize, cx: &App) -> Option<GutterMark> {
        let tests = self.project.read(cx).tests_in(&self.path)?;
        if let Some(test) = tests.iter().find(|t| t.line == line) {
            return Some(GutterMark::Test(test.clone(), None));
        }
        (line == 0).then_some(GutterMark::Module(None))
    }
}

/// Runs the module or test of a gutter mark.
fn run_mark(project: &Entity<Project>, path: &Path, mark: &GutterMark, cx: &mut App) {
    project.update(cx, |p, cx| match mark {
        GutterMark::Module(_) => p.run_path(path, cx),
        GutterMark::Test(test, _) => p.run_test(path, test, cx),
    });
}

fn mark_node_id(project: &Project, path: &Path, mark: &GutterMark) -> String {
    match mark {
        GutterMark::Module(_) => project.node_id(path),
        GutterMark::Test(test, _) => project.test_node_id(path, test),
    }
}

/// Parses `line` or `line:column` (one-based) into a zero-based line,
/// clamped to the file.
fn parse_line(query: &str, lines: usize) -> Option<usize> {
    let line: usize = query.trim().split(':').next()?.trim().parse().ok()?;
    if lines == 0 {
        return None;
    }
    Some(line.clamp(1, lines) - 1)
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.line_layouts.borrow_mut().clear();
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
            .key_context(TEXT_CONTEXT)
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| this.copy_selection(cx)))
            .on_action(cx.listener(|this, _: &SelectAllText, _, cx| this.select_all(cx)))
            .size_full()
            .bg(colors.editor_background)
            .font_family(mono)
            .text_size(font_size);

        let lines = match &self.content {
            Content::Loading => {
                return base
                    .child(div().p_4().text_color(colors.text_muted).child("Loading…"))
                    .into_any_element();
            }
            Content::Message(msg) => {
                return base
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.text_muted)
                    .child(msg.clone())
                    .into_any_element();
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

        // Soft wrap: rows for the text width left of the gutter, numbers and
        // scrollbar.
        let wrapped = if self.soft_wrap {
            let left = if has_gutter { px(22.) } else { px(0.) }
                + if line_numbers { number_width } else { px(12.) };
            let width = (self.body_width.get() - left - px(16.)).max(px(0.));
            let columns = wrap::columns(width, &metrics.mono_font, font_size, window);
            if self.wrapped.as_ref().is_none_or(|(c, _)| *c != columns) {
                let mut w = Wrapped::default();
                w.update(lines.len(), columns, |i| lines[i].text.as_str(), true);
                self.wrapped = Some((columns, Rc::new(w)));
            }
            self.wrapped.as_ref().map(|(_, w)| w.clone())
        } else {
            None
        };
        if let Some(line) = self.keep_line.take() {
            let row = self.row_of(line, 0);
            self.scroll.scroll_to_item(row, ScrollStrategy::Top);
        }
        let row_count = wrapped.as_ref().map_or(lines.len(), |w| w.len());
        let syntax = theme.syntax;
        let highlighted = self.highlighted_line;
        let matches = self.matches.clone();
        let current_match = self.current_match;
        let (match_bg, current_match_bg) = search_bar::match_colors(&colors);
        let selection = self.selection;
        let layouts = self.line_layouts.clone();
        let view = cx.entity().downgrade();
        let path = self.path.clone();
        let project_entity = self.project.clone();

        let list = uniform_list(
            "code-lines",
            row_count,
            move |range: std::ops::Range<usize>, _window, cx| {
                let line_of_row = |row: usize| wrapped.as_ref().and_then(|w| w.row(row));
                first_visible.set(line_of_row(range.start).map_or(range.start, |r| r.line));
                range
                    .map(|row| {
                        let (ix, segment) = match line_of_row(row) {
                            Some(r) => (r.line, r.range()),
                            None => (row, 0..lines[row].text.len()),
                        };
                        let line = &lines[ix];
                        let first_row = segment.start == 0;
                        let last_row = segment.end == line.text.len();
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
                        let first = matches.partition_point(|(line, _)| *line < ix);
                        let line_matches: Vec<(Range<usize>, Hsla)> = matches[first..]
                            .iter()
                            .enumerate()
                            .take_while(|(_, (line, _))| *line == ix)
                            .map(|(i, (_, r))| {
                                let current = current_match == Some(first + i);
                                (r.clone(), if current { current_match_bg } else { match_bg })
                            })
                            .collect();
                        let highlights =
                            search_bar::overlay_matches(&line.text, highlights, &line_matches);
                        let highlights =
                            match selection.and_then(|s| s.range_in_line(ix, &line.text)) {
                                Some(r) => search_bar::overlay_matches(
                                    &line.text,
                                    highlights,
                                    &[(r, colors.text_selection)],
                                ),
                                None => highlights,
                            };
                        let highlights = wrap::clip(&highlights, &segment);
                        let text: SharedString = line.text[segment].to_string().into();
                        let styled = StyledText::new(text).with_highlights(highlights);
                        layouts.borrow_mut().insert(row, styled.layout().clone());
                        let (down, right_down, moved) = (view.clone(), view.clone(), view.clone());
                        let failed = failures.contains_key(&ix);
                        let failure = failures.get(&ix).filter(|_| last_row).cloned();
                        let gutter = render_gutter_mark(
                            ix,
                            marks.get(&ix).filter(|_| first_row).cloned(),
                            &path,
                            &project_entity,
                            cx,
                        );
                        div()
                            .id(row)
                            .flex()
                            .flex_row()
                            .h(line_height)
                            // The whole width, so a press past the end of the
                            // text still starts a selection.
                            .min_w_full()
                            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                down.update(cx, |this, cx| this.mouse_down(row, event, window, cx))
                                    .ok();
                                // The body would treat it as a press below the text.
                                cx.stop_propagation();
                            })
                            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                                right_down
                                    .update(cx, |this, _| this.context_line = Some(ix))
                                    .ok();
                            })
                            .on_mouse_move(move |event, _, cx| {
                                moved
                                    .update(cx, |this, cx| this.mouse_move(row, event, cx))
                                    .ok();
                            })
                            .items_center()
                            .whitespace_nowrap()
                            .when(failed, |d| d.bg(colors.failed_line_background))
                            .when(highlighted == Some(ix), |d| {
                                d.bg(colors.editor_current_line)
                            })
                            .when(!failed && highlighted != Some(ix), |d| {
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
                                        .when(first_row, |d| {
                                            d.child(SharedString::from((ix + 1).to_string()))
                                        }),
                                )
                            })
                            .when(!line_numbers, |d| d.child(div().w(px(12.)).flex_none()))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(syntax.text)
                                    .cursor(CursorStyle::IBeam)
                                    .child(styled),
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

        let menu_view = cx.entity().downgrade();
        let body = div()
            .id("code-body")
            .relative()
            .flex_1()
            .min_h_0()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.mouse_down_below(event, window, cx)
                }),
            )
            // Before the rows' handlers: a right click below the last line has none.
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, _| {
                this.context_line = None;
            }))
            .child(wrap::width_probe(self.body_width.clone()))
            .child(list)
            .vertical_scrollbar(&self.scroll)
            .context_menu(move |menu, _, cx| {
                let Some(view) = menu_view.upgrade() else {
                    return menu;
                };
                let (line, mark, has_selection, soft_wrap, path, project) = {
                    let this = view.read(cx);
                    let line = this.context_line;
                    (
                        line.unwrap_or_else(|| this.current_line()),
                        line.and_then(|l| this.mark_at(l, cx)),
                        this.has_selection(),
                        this.soft_wrap,
                        this.path.clone(),
                        this.project.clone(),
                    )
                };
                let has_tests = project.read(cx).tests_in(&path).is_some();
                let tests_visible = project.read(cx).panel_widths().file_tests_visible;
                let panel_project = project.clone();
                let mut menu = menu;
                if let Some(mark) = mark {
                    let node_id = mark_node_id(project.read(cx), &path, &mark);
                    let (run_project, run_path) = (project.clone(), path.clone());
                    menu = menu
                        .item(
                            PopupMenuItem::new("Run")
                                .icon(Icon::new(IconName::Play))
                                .on_click(move |_, _, cx| {
                                    run_mark(&run_project, &run_path, &mark, cx)
                                }),
                        )
                        .item(PopupMenuItem::new("Copy pytest node id").on_click(
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(node_id.clone()))
                            },
                        ))
                        .separator();
                }
                let (copy, select, wrap_view) = (view.clone(), view.clone(), view.clone());
                menu.item(
                    PopupMenuItem::new("Copy")
                        .icon(Icon::new(IconName::Copy))
                        .disabled(!has_selection)
                        .on_click(move |_, _, cx| {
                            copy.update(cx, |this, cx| this.copy_selection(cx));
                        }),
                )
                .item(PopupMenuItem::new("Select all").on_click(move |_, _, cx| {
                    select.update(cx, |this, cx| this.select_all(cx));
                }))
                .separator()
                .item(PopupMenuItem::new("Soft wrap").checked(soft_wrap).on_click(
                    move |_, _, cx| {
                        wrap_view.update(cx, |this, cx| this.toggle_soft_wrap(cx));
                    },
                ))
                .when(has_tests, |menu| {
                    menu.item(
                        PopupMenuItem::new("Tests panel")
                            .checked(tests_visible)
                            .on_click(move |_, _, cx| {
                                panel_project.update(cx, |p, cx| p.toggle_file_tests(cx));
                            }),
                    )
                })
                .item(
                    PopupMenuItem::new("Open in external editor")
                        .icon(Icon::new(crate::assets::ExtraIcon::SquareArrowOutUpRight))
                        .on_click(move |_, window, cx| {
                            let command =
                                project.read(cx).settings().editor.external_editor.clone();
                            crate::external::open_in_editor(&command, &path, line + 1, window, cx);
                        }),
                )
            });
        let code = base
            .flex()
            .flex_col()
            .when_some(self.bar.as_ref(), |d, (_, bar, _)| d.child(bar.clone()))
            .child(body);
        let project = self.project.read(cx);
        let widths = project.panel_widths();
        if !has_gutter || !widths.file_tests_visible {
            return code.into_any_element();
        }
        h_resizable("file-tests-split")
            .on_resize({
                let project = self.project.clone();
                move |state, _, cx| {
                    let Some(width) = state.read(cx).sizes().first().copied() else {
                        return;
                    };
                    project.update(cx, |p, cx| {
                        let mut widths = p.panel_widths();
                        widths.file_tests = f32::from(width).round();
                        p.set_panel_widths(widths, cx);
                    });
                }
            })
            .child(
                resizable_panel()
                    .size(px(widths.file_tests))
                    .size_range(px(160.)..px(800.))
                    .child(self.tests_panel.clone()),
            )
            .child(resizable_panel().child(code))
            .into_any_element()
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
    let tooltip: SharedString = match &mark {
        GutterMark::Module(_) => "Run all tests in this file".into(),
        GutterMark::Test(test, _) => format!("Run {}", test.name()).into(),
    };
    let (project, path) = (project.clone(), path.to_path_buf());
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
            .on_click(move |_, _, cx| run_mark(&project, &path, &mark, cx)),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::parse_line;

    #[test]
    fn parses_line_and_column() {
        assert_eq!(parse_line("12", 100), Some(11));
        assert_eq!(parse_line(" 7:3 ", 100), Some(6));
        assert_eq!(parse_line("500", 100), Some(99));
        assert_eq!(parse_line("0", 100), Some(0));
        assert_eq!(parse_line("abc", 100), None);
        assert_eq!(parse_line("1", 0), None);
    }
}
