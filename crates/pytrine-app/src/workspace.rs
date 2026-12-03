//! Root view of the main window: header, the open project (or a welcome
//! screen) and the status bar.

use std::path::PathBuf;

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::*;
use pytrine_core::{Settings, ThemeKind};

use crate::explorer::project_name;
use crate::project_view::ProjectView;
use crate::theme::{self, ActiveTheme as _};

actions!(pytrine, [OpenProject, ToggleTheme, CloseTab, Quit]);

/// The platform's primary shortcut modifier: Cmd on macOS, Ctrl elsewhere.
macro_rules! primary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(primary!("o"), OpenProject, None),
        KeyBinding::new(primary!("w"), CloseTab, None),
        KeyBinding::new(primary!("q"), Quit, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

pub struct Workspace {
    project: Option<Entity<ProjectView>>,
    settings: Settings,
    focus: FocusHandle,
}

impl Workspace {
    pub fn new(
        project: Option<PathBuf>,
        file: Option<PathBuf>,
        settings: Settings,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            project: None,
            settings,
            focus: cx.focus_handle(),
        };
        if let Some(path) = project {
            this.open_project(path.clone(), cx);
            if let (Some(file), Some(project)) = (file, &this.project) {
                let file = path.join(file);
                project.update(cx, |p, cx| {
                    p.open_file(file.canonicalize().unwrap_or(file), cx)
                });
            }
        }
        this
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn open_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or(path);
        self.project = Some(cx.new(|cx| ProjectView::new(path, cx)));
        cx.notify();
    }

    fn prompt_open_project(&mut self, _: &OpenProject, _: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open project".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(path) = paths.pop()
            {
                this.update(cx, |this, cx| this.open_project(path, cx)).ok();
            }
        })
        .detach();
    }

    fn toggle_theme(&mut self, _: &ToggleTheme, _: &mut Window, cx: &mut Context<Self>) {
        let kind = cx.app_theme().kind.toggled();
        self.settings.appearance.theme = kind;
        if let Err(err) = self.settings.save() {
            log::warn!("cannot save settings: {err:#}");
        }
        theme::apply(kind, cx);
    }

    fn close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = &self.project {
            project.update(cx, |p, cx| p.close_active_tab(cx));
        }
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let is_dark = cx.app_theme().kind == ThemeKind::Dark;
        let title: SharedString = match &self.project {
            Some(p) => project_name(p.read(cx).root()).into(),
            None => "Pytrine".into(),
        };
        div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(38.))
            .px_2()
            .bg(colors.bar)
            .border_b_1()
            .border_color(colors.border)
            .child(Icon::new(crate::assets::ExtraIcon::FlaskConical).text_color(colors.accent))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(title),
            )
            .child(div().flex_1())
            .child(
                Button::new("open-project")
                    .ghost()
                    .small()
                    .icon(IconName::FolderOpen)
                    .label("Open…")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenProject), cx)),
            )
            .child(
                Button::new("toggle-theme")
                    .ghost()
                    .small()
                    .icon(if is_dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip(if is_dark {
                        "Switch to light theme"
                    } else {
                        "Switch to dark theme"
                    })
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleTheme), cx)),
            )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let (left, right): (SharedString, SharedString) = match &self.project {
            Some(p) => {
                let p = p.read(cx);
                let count = match p.file_count() {
                    Some(n) => format!("{n} files"),
                    None => "Scanning…".into(),
                };
                (p.root().display().to_string().into(), count.into())
            }
            None => ("No project".into(), "".into()),
        };
        div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(24.))
            .px_3()
            .text_xs()
            .text_color(colors.text_muted)
            .bg(colors.bar)
            .border_t_1()
            .border_color(colors.border)
            .child(left)
            .child(right)
    }

    fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .bg(colors.background)
            .child(
                Icon::new(crate::assets::ExtraIcon::FlaskConical)
                    .size(px(56.))
                    .text_color(colors.accent),
            )
            .child(div().text_xl().text_color(colors.text).child("Pytrine"))
            .child(
                div()
                    .text_sm()
                    .text_color(colors.text_muted)
                    .child("A fast, standalone test runner for Python projects"),
            )
            .child(
                Button::new("welcome-open")
                    .primary()
                    .icon(IconName::FolderOpen)
                    .label("Open project…")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenProject), cx)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child("or run `pytrine <path>` from a terminal"),
            )
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let body = match &self.project {
            Some(project) => project.clone().into_any_element(),
            None => self.render_welcome(cx).into_any_element(),
        };
        div()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::prompt_open_project))
            .on_action(cx.listener(Self::toggle_theme))
            .on_action(cx.listener(Self::close_tab))
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .text_color(colors.text)
            .font_family(
                cx.global::<gpui_kit::component::theme::Theme>()
                    .font_family
                    .clone(),
            )
            .child(self.render_header(cx))
            .child(div().flex_1().min_h_0().child(body))
            .child(self.render_status_bar(cx))
    }
}
