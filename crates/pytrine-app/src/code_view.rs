//! Read-only source preview with line numbers and syntax highlighting.
//!
//! Rendering is virtualized with `uniform_list`, so large files are cheap.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, scroll::ScrollableElement as _};
use gpui_kit::*;

use crate::syntax::{self, HighlightedLine, Token};
use crate::theme::{ActiveTheme as _, SyntaxColors};

/// Files larger than this are not previewed.
const MAX_PREVIEW_BYTES: u64 = 8 * 1024 * 1024;

enum Content {
    Loading,
    Lines(Arc<Vec<HighlightedLine>>),
    Message(SharedString),
}

pub struct CodeView {
    path: PathBuf,
    content: Content,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

impl CodeView {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            path,
            content: Content::Loading,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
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

    /// Reads and highlights the file on a background thread.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let task = cx.background_spawn(async move { load(&path) });
        cx.spawn(async move |this, cx| {
            let content = task.await;
            this.update(cx, |this, cx| {
                this.content = content;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn load(path: &std::path::Path) -> Content {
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
    let text = String::from_utf8_lossy(&bytes);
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

impl Focusable for CodeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CodeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.app_theme().clone();
        let colors = theme.colors;
        let mono = cx.theme().mono_font_family.clone();
        let font_size = px(13.);
        let line_height = px(20.);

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

        let digits = lines.len().max(1).to_string().len().max(3);
        let gutter_width = font_size * 0.62 * digits as f32 + px(28.);
        let syntax = theme.syntax;

        let list = uniform_list(
            "code-lines",
            lines.len(),
            move |range: std::ops::Range<usize>, _window, _cx| {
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
                        div()
                            .id(ix)
                            .flex()
                            .flex_row()
                            .h(line_height)
                            .items_center()
                            .whitespace_nowrap()
                            .hover(|s| s.bg(colors.editor_current_line))
                            .child(
                                div()
                                    .flex_none()
                                    .w(gutter_width)
                                    .pr(px(16.))
                                    .flex()
                                    .justify_end()
                                    .text_color(colors.editor_gutter_text)
                                    .child(SharedString::from((ix + 1).to_string())),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(syntax.text)
                                    .child(StyledText::new(text).with_highlights(highlights)),
                            )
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
