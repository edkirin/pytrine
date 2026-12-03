//! One open project: explorer on the left, preview tabs on the right.

use std::path::PathBuf;

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    resizable::{h_resizable, resizable_panel},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::code_view::CodeView;
use crate::explorer::{Explorer, ExplorerEvent};
use crate::theme::ActiveTheme as _;

pub struct ProjectView {
    root: PathBuf,
    explorer: Entity<Explorer>,
    tabs: Vec<Entity<CodeView>>,
    active_tab: Option<usize>,
    file_count: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl ProjectView {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let explorer = cx.new(|cx| Explorer::new(root.clone(), cx));
        let subscription = cx.subscribe(&explorer, |this, _, event, cx| match event {
            ExplorerEvent::OpenFile(path) => this.open_file(path.clone(), cx),
            ExplorerEvent::Scanned { files } => {
                this.file_count = Some(*files);
                cx.notify();
            }
        });
        Self {
            root,
            explorer,
            tabs: Vec::new(),
            active_tab: None,
            file_count: None,
            _subscriptions: vec![subscription],
        }
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }

    pub fn file_count(&self) -> Option<usize> {
        self.file_count
    }

    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(ix) = self.tabs.iter().position(|t| t.read(cx).path() == &path) {
            self.active_tab = Some(ix);
        } else {
            self.tabs.push(cx.new(|cx| CodeView::new(path, cx)));
            self.active_tab = Some(self.tabs.len() - 1);
        }
        cx.notify();
    }

    pub fn close_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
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
            let view = tab.read(cx);
            let is_python = view.path().extension().is_some_and(|e| e == "py");
            let title = view.title();
            let tooltip_path: SharedString = view
                .path()
                .strip_prefix(&self.root)
                .unwrap_or(view.path())
                .display()
                .to_string()
                .into();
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
                    .child(
                        if is_python {
                            Icon::new(crate::assets::ExtraIcon::FileCode)
                        } else {
                            Icon::new(IconName::File)
                        }
                        .small()
                        .text_color(if is_python {
                            colors.icon_python
                        } else {
                            colors.icon_file
                        }),
                    )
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
                        cx.notify();
                    }))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip_path.clone())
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
                .child(div().flex_1().min_h_0().child(tab.clone()))
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.background)
                .text_sm()
                .text_color(colors.text_muted)
                .child("Select a file in the explorer to preview it")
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
