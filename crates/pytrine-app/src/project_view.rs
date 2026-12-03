//! One open project: explorer on the left, preview and run tabs on the right.

use std::path::PathBuf;

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    resizable::{h_resizable, resizable_panel},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::code_view::CodeView;
use crate::explorer::{Explorer, ExplorerEvent};
use crate::project::{Project, ProjectEvent, RunTarget};
use crate::run_view::{RunView, RunViewEvent};
use crate::theme::ActiveTheme as _;
use crate::ui::status_icon;

enum Tab {
    Code(Entity<CodeView>),
    Run(Entity<RunView>, #[allow(dead_code)] Subscription),
}

impl Tab {
    fn view(&self) -> AnyView {
        match self {
            Tab::Code(v) => v.clone().into(),
            Tab::Run(v, _) => v.clone().into(),
        }
    }
}

pub struct ProjectView {
    project: Entity<Project>,
    explorer: Entity<Explorer>,
    tabs: Vec<Tab>,
    active_tab: Option<usize>,
    /// The run tab used most recently, for Rerun / Stop shortcuts.
    last_run: Option<WeakEntity<RunView>>,
    _subscriptions: Vec<Subscription>,
}

impl ProjectView {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let project = cx.new(|cx| Project::new(root, cx));
        let explorer = cx.new(|cx| Explorer::new(project.clone(), cx));
        let subscriptions = vec![
            cx.subscribe(&explorer, |this, _, event, cx| match event {
                ExplorerEvent::OpenFile(path) => this.open_file(path.clone(), None, cx),
            }),
            cx.subscribe(&project, |this, _, event, cx| match event {
                ProjectEvent::RunRequested(target) => this.run(target.clone(), cx),
            }),
            cx.observe(&project, |_, _, cx| cx.notify()),
        ];
        Self {
            project,
            explorer,
            tabs: Vec::new(),
            active_tab: None,
            last_run: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn project(&self) -> &Entity<Project> {
        &self.project
    }

    /// Opens (or focuses) a preview of `path`, optionally revealing a line.
    pub fn open_file(&mut self, path: PathBuf, line: Option<usize>, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or(path);
        let existing = self.tabs.iter().position(|t| match t {
            Tab::Code(v) => v.read(cx).path() == &path,
            _ => false,
        });
        let ix = match existing {
            Some(ix) => ix,
            None => {
                let project = self.project.clone();
                self.tabs
                    .push(Tab::Code(cx.new(|cx| CodeView::new(path, project, cx))));
                self.tabs.len() - 1
            }
        };
        self.active_tab = Some(ix);
        if let (Some(line), Tab::Code(view)) = (line, &self.tabs[ix]) {
            view.update(cx, |v, cx| v.reveal_line(line, cx));
        }
        cx.notify();
    }

    /// Runs `target` in its tab, reusing a finished tab for the same target.
    pub fn run(&mut self, target: RunTarget, cx: &mut Context<Self>) {
        let existing = self.tabs.iter().position(|t| match t {
            Tab::Run(v, _) => v.read(cx).target().args == target.args,
            _ => false,
        });
        let ix = match existing {
            Some(ix) => {
                if let Tab::Run(view, _) = &self.tabs[ix] {
                    view.update(cx, |v, cx| v.rerun(cx));
                }
                ix
            }
            None => {
                let project = self.project.clone();
                let view = cx.new(|cx| RunView::new(project, target, cx));
                let subscription = cx.subscribe(&view, |this, _, event, cx| match event {
                    RunViewEvent::OpenLocation { path, line } => {
                        this.open_file(path.clone(), Some(*line), cx)
                    }
                });
                cx.observe(&view, |_, _, cx| cx.notify()).detach();
                self.tabs.push(Tab::Run(view, subscription));
                self.tabs.len() - 1
            }
        };
        if let Tab::Run(view, _) = &self.tabs[ix] {
            self.last_run = Some(view.downgrade());
        }
        self.active_tab = Some(ix);
        cx.notify();
    }

    /// The active run tab, else the run tab used last (if still open).
    fn current_run(&self) -> Option<Entity<RunView>> {
        if let Some(Tab::Run(view, _)) = self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            return Some(view.clone());
        }
        let last = self.last_run.as_ref()?.upgrade()?;
        self.tabs
            .iter()
            .any(|t| matches!(t, Tab::Run(r, _) if *r == last))
            .then_some(last)
    }

    pub fn rerun(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current_run() {
            view.update(cx, |v, cx| v.rerun(cx));
        }
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current_run() {
            view.update(cx, |v, cx| v.stop(cx));
        }
    }

    pub fn close_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        if let Tab::Run(view, _) = &self.tabs[ix] {
            view.update(cx, |v, cx| v.stop(cx));
        }
        self.tabs.remove(ix);
        self.active_tab = match self.active_tab {
            _ if self.tabs.is_empty() => None,
            Some(active) if active > ix || active == self.tabs.len() => Some(active - 1),
            other => other,
        };
        cx.notify();
    }

    pub fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(ix) = self.active_tab {
            self.close_tab(ix, cx);
        }
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let root = self.project.read(cx).root().clone();
        let mut bar = div()
            .id("tab-bar")
            .flex()
            .flex_row()
            .flex_none()
            .h(px(34.))
            .bg(colors.bar)
            .border_b_1()
            .border_color(colors.border)
            .overflow_x_scroll();

        for (ix, tab) in self.tabs.iter().enumerate() {
            let active = Some(ix) == self.active_tab;
            let (icon, title, tooltip): (AnyElement, SharedString, SharedString) = match tab {
                Tab::Code(view) => {
                    let view = view.read(cx);
                    let is_python = view.path().extension().is_some_and(|e| e == "py");
                    let icon = if is_python {
                        Icon::new(crate::assets::ExtraIcon::FileCode).text_color(colors.icon_python)
                    } else {
                        Icon::new(IconName::File).text_color(colors.icon_file)
                    };
                    let tooltip = view
                        .path()
                        .strip_prefix(&root)
                        .unwrap_or(view.path())
                        .display()
                        .to_string();
                    (
                        icon.small().into_any_element(),
                        view.title(),
                        tooltip.into(),
                    )
                }
                Tab::Run(view, _) => {
                    let view = view.read(cx);
                    let icon = div()
                        .child(status_icon(("tab-status", ix), view.status(), &colors))
                        .into_any_element();
                    (icon, view.title(), view.target().args.join(" ").into())
                }
            };
            bar = bar.child(
                div()
                    .id(("tab", ix))
                    .flex()
                    .flex_row()
                    .flex_none()
                    .items_center()
                    .gap_1p5()
                    .pl_3()
                    .pr_1()
                    .h_full()
                    .text_sm()
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if active {
                        colors.tab_active_border
                    } else {
                        colors.bar
                    })
                    .when(active, |d| d.bg(colors.tab_active).text_color(colors.text))
                    .when(!active, |d| {
                        d.text_color(colors.text_muted)
                            .hover(|s| s.bg(colors.hover))
                    })
                    .child(icon)
                    .child(title)
                    .child(
                        div()
                            .id(("tab-close", ix))
                            .p_0p5()
                            .rounded_sm()
                            .hover(|s| s.bg(colors.hover))
                            .child(
                                Icon::new(IconName::Close)
                                    .xsmall()
                                    .text_color(colors.text_muted),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_tab(ix, cx);
                            })),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active_tab = Some(ix);
                        if let Some(Tab::Run(view, _)) = this.tabs.get(ix) {
                            this.last_run = Some(view.downgrade());
                        }
                        cx.notify();
                    }))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                            .build(window, cx)
                    }),
            );
        }
        bar
    }
}

impl Render for ProjectView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;

        let main = if let Some(tab) = self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(self.render_tab_bar(cx))
                .child(div().flex_1().min_h_0().child(tab.view()))
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap_2()
                .items_center()
                .justify_center()
                .bg(colors.background)
                .text_sm()
                .text_color(colors.text_muted)
                .child("Select a file in the explorer to preview it.")
                .child("Right-click a folder or test file to run its tests.")
                .into_any_element()
        };

        h_resizable("project-split")
            .child(
                resizable_panel()
                    .size(px(280.))
                    .size_range(px(160.)..px(800.))
                    .child(self.explorer.clone()),
            )
            .child(resizable_panel().child(div().size_full().bg(colors.background).child(main)))
    }
}
