//! Run history of a project: the saved runs, a run's details, the
//! difference from another run, and the slowest tests.

use std::ops::Range;
use std::path::PathBuf;

use gpui_kit::component::{
    Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    menu::{DropdownMenu as _, PopupMenuItem},
    resizable::{h_resizable, resizable_panel},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_runner::{Comparison, History, RunRecord, RunSummary, TestStatus, compare};

use crate::assets::ExtraIcon;
use crate::project::{Project, RunTarget};
use crate::run_view::format_time;
use crate::theme::ActiveTheme as _;
use crate::ui::{duration_text, status_icon};

/// Entries shown per comparison section.
const MAX_LISTED: usize = 200;
const SLOWEST: usize = 20;

pub enum HistoryEvent {
    /// Open the result tree of a saved run.
    OpenRun(Box<RunRecord>),
    OpenLocation {
        path: PathBuf,
        line: usize,
    },
    Run(RunTarget),
}

pub struct HistoryView {
    project: Entity<Project>,
    history: Option<History>,
    runs: Vec<RunSummary>,
    loading: bool,
    selected: Option<u64>,
    /// Run compared with; `None` = the previous run with the same arguments.
    compare_with: Option<u64>,
    record: Option<RunRecord>,
    other: Option<RunRecord>,
    comparison: Option<Comparison>,
    list_scroll: UniformListScrollHandle,
    _task: Option<Task<()>>,
}

impl EventEmitter<HistoryEvent> for HistoryView {}

impl HistoryView {
    pub fn new(project: Entity<Project>, select: Option<u64>, cx: &mut Context<Self>) -> Self {
        let history = History::for_project(project.read(cx).root());
        let mut this = Self {
            project,
            history,
            runs: Vec::new(),
            loading: true,
            selected: select,
            compare_with: None,
            record: None,
            other: None,
            comparison: None,
            list_scroll: UniformListScrollHandle::new(),
            _task: None,
        };
        this.refresh(select, cx);
        this
    }

    /// Re-reads the history, selecting `select` (or keeping the selection).
    pub fn refresh(&mut self, select: Option<u64>, cx: &mut Context<Self>) {
        let Some(history) = self.history.clone() else {
            self.loading = false;
            return;
        };
        self.loading = true;
        let task = cx.background_spawn(async move { history.list() });
        self._task = Some(cx.spawn(async move |this, cx| {
            let runs = task.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                this.runs = runs;
                let wanted = select
                    .or(this.selected)
                    .filter(|id| this.runs.iter().any(|r| r.id == *id))
                    .or(this.runs.first().map(|r| r.id));
                this.selected = None;
                if let Some(id) = wanted {
                    this.select(id, cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn select(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.selected == Some(id) {
            return;
        }
        self.selected = Some(id);
        self.compare_with = None;
        self.load_selected(cx);
        if let Some(ix) = self.runs.iter().position(|r| r.id == id) {
            self.list_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
    }

    /// Loads the selected run and the run it is compared with.
    fn load_selected(&mut self, cx: &mut Context<Self>) {
        let (Some(history), Some(id)) = (self.history.clone(), self.selected) else {
            return;
        };
        let compare_with = self.compare_with;
        self.record = None;
        self.other = None;
        self.comparison = None;
        let task = cx.background_spawn(async move {
            let record = history.load(id).ok()?;
            let other = match compare_with {
                Some(other) => history.load(other).ok(),
                None => history.previous(&record.args, record.id),
            };
            let comparison = other.as_ref().map(|o| {
                if o.id < record.id {
                    compare(o, &record)
                } else {
                    compare(&record, o)
                }
            });
            Some((record, other, comparison))
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let loaded = task.await;
            this.update(cx, |this, cx| {
                if let Some((record, other, comparison)) = loaded
                    && this.selected == Some(record.id)
                {
                    this.record = Some(record);
                    this.other = other;
                    this.comparison = comparison;
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn open_test(&self, nodeid: &str, cx: &mut Context<Self>) {
        let Some(record) = &self.record else { return };
        let test = record
            .tests
            .iter()
            .find(|t| t.nodeid == nodeid)
            .or_else(|| {
                self.other
                    .as_ref()?
                    .tests
                    .iter()
                    .find(|t| t.nodeid == nodeid)
            });
        let root = record
            .rootdir
            .clone()
            .unwrap_or_else(|| self.project.read(cx).root().clone());
        let (rel, line) = match test {
            Some(t) => (t.path.clone(), t.line.unwrap_or(0)),
            None => (nodeid.split("::").next().unwrap_or("").to_string(), 0),
        };
        let path = root.join(rel);
        if path.is_file() {
            cx.emit(HistoryEvent::OpenLocation { path, line });
        }
    }

    fn render_run_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.app_theme().colors;
        let Some(run) = self.runs.get(ix) else {
            return div().into_any_element();
        };
        let id = run.id;
        let selected = self.selected == Some(id);
        let status = if run.interrupted {
            TestStatus::NotRun
        } else {
            run.counts.aggregate()
        };
        // Two lines (label and details) at the UI font size, plus padding.
        let rem = gpui_kit::component::theme::Theme::global(cx).font_size;
        let (title_line, detail_line) = (rem * 1.3, rem * 1.1);
        div()
            .id(("run", ix))
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(title_line + detail_line + px(2.) + px(14.))
            .px_2()
            .when(selected, |d| d.bg(colors.selection))
            .hover(|d| d.bg(colors.hover))
            .child(status_icon(("run-status", ix), status, &colors))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_sm()
                            .line_height(title_line)
                            .text_color(colors.text)
                            .truncate()
                            .child(run.label.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .line_height(detail_line)
                            .text_color(colors.text_muted)
                            .truncate()
                            .child(format!(
                                "{} · {} · {}",
                                format_time(run.id),
                                counts_text(run),
                                duration_text(run.duration, cx)
                            )),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select(id, cx);
            }))
            .into_any_element()
    }

    fn render_section(
        &self,
        title: &str,
        icon: AnyElement,
        nodeids: &[String],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if nodeids.is_empty() {
            return None;
        }
        let colors = cx.app_theme().colors;
        let mut list = div().flex().flex_col();
        for (i, nodeid) in nodeids.iter().take(MAX_LISTED).enumerate() {
            let id = nodeid.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("{title}-{i}")))
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .text_sm()
                    .text_color(colors.text)
                    .truncate()
                    .cursor_pointer()
                    .hover(|d| d.bg(colors.hover))
                    .child(nodeid.clone())
                    .on_click(cx.listener(move |this, _, _, cx| this.open_test(&id, cx))),
            );
        }
        if nodeids.len() > MAX_LISTED {
            list = list.child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(format!("… and {} more", nodeids.len() - MAX_LISTED)),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text)
                        .child(icon)
                        .child(format!("{title} ({})", nodeids.len())),
                )
                .child(list)
                .into_any_element(),
        )
    }

    fn render_detail(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.app_theme().colors;
        let Some(record) = &self.record else {
            let text = if self.loading || self.selected.is_some() {
                "Loading…"
            } else if self.history.is_none() {
                "Run history is not available on this platform."
            } else {
                "No runs yet. Finished runs are saved here."
            };
            return div()
                .p_4()
                .text_sm()
                .text_color(colors.text_muted)
                .child(text)
                .into_any_element();
        };
        let summary = record.summary();
        let status = summary.counts.aggregate();

        // Header with actions.
        let open_record = record.clone();
        let target = RunTarget {
            label: record.label.trim_end_matches(" (partial)").to_string(),
            args: record.args.clone(),
        };
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(status_icon("history-status", status, &colors))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .truncate()
                            .child(record.label.clone()),
                    )
                    .child(div().text_xs().text_color(colors.text_muted).child(format!(
                        "{} · {} · {}{}",
                        format_time(record.id),
                        counts_text(&summary),
                        duration_text(record.duration, cx),
                        if record.interrupted {
                            " · stopped"
                        } else {
                            ""
                        }
                    ))),
            )
            .child(
                Button::new("open-results")
                    .small()
                    .label("Open results")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(HistoryEvent::OpenRun(Box::new(open_record.clone())))
                    })),
            )
            .child(
                Button::new("run-again")
                    .small()
                    .primary()
                    .icon(IconName::Play)
                    .label("Run again")
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(HistoryEvent::Run(target.clone()))),
                    ),
            );

        // Compare-with picker.
        let view = cx.entity().downgrade();
        let other_label = match &self.other {
            Some(o) => format!("{} — {}", format_time(o.id), o.label),
            None => "no earlier run of this target".into(),
        };
        let choices: Vec<(u64, String)> = self
            .runs
            .iter()
            .filter(|r| r.id != record.id)
            .map(|r| (r.id, format!("{} — {}", format_time(r.id), r.label)))
            .collect();
        let current_other = self.other.as_ref().map(|o| o.id);
        let compare_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .text_sm()
            .text_color(colors.text_muted)
            .child(Icon::new(ExtraIcon::GitCompareArrows).small())
            .child("Compared with")
            .child(
                Button::new("compare-with")
                    .small()
                    .ghost()
                    .label(other_label)
                    .disabled(choices.is_empty())
                    .dropdown_menu(move |mut menu, _, _| {
                        for (id, label) in &choices {
                            let id = *id;
                            let view = view.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label.clone())
                                    .checked(current_other == Some(id))
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |this, cx| {
                                            this.compare_with = Some(id);
                                            this.load_selected(cx);
                                        })
                                        .ok();
                                    }),
                            );
                        }
                        menu
                    }),
            );

        let mut body = div().flex().flex_col().gap_4();
        if let Some(c) = &self.comparison {
            if c.is_empty() {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(colors.text_muted)
                        .child("No differences in test results."),
                );
            }
            let sections = [
                ("New failures", TestStatus::Failed, &c.newly_failed),
                ("Fixed", TestStatus::Passed, &c.fixed),
                ("Still failing", TestStatus::Error, &c.still_failing),
                ("New tests", TestStatus::NotRun, &c.added),
                ("Removed tests", TestStatus::Skipped, &c.removed),
            ];
            for (i, (title, status, ids)) in sections.into_iter().enumerate() {
                let icon = status_icon(("section", i), status, &colors);
                if let Some(section) = self.render_section(title, icon, ids, cx) {
                    body = body.child(section);
                }
            }
        }

        // Slowest tests with a proportional bar.
        let slowest = record.slowest(SLOWEST);
        if !slowest.is_empty() {
            let max = slowest[0].duration.max(1e-9);
            let mut list = div().flex().flex_col().gap_0p5();
            for (i, t) in slowest.iter().enumerate() {
                let id = t.nodeid.clone();
                let fraction = (t.duration / max) as f32;
                list = list.child(
                    div()
                        .id(("slow", i))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(|d| d.bg(colors.hover))
                        .child(
                            div()
                                .w(px(72.))
                                .flex_none()
                                .text_xs()
                                .text_color(colors.text_muted)
                                .child(duration_text(t.duration, cx)),
                        )
                        .child(
                            div()
                                .w(px(80.))
                                .h(px(6.))
                                .flex_none()
                                .rounded_sm()
                                .bg(colors.progress_track)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_sm()
                                        .w(relative(fraction))
                                        .bg(colors.status_running),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .text_color(colors.text)
                                .child(t.nodeid.clone()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.open_test(&id, cx))),
                );
            }
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .child(Icon::new(ExtraIcon::Timer).small())
                            .child(format!("Slowest tests (top {})", slowest.len())),
                    )
                    .child(list),
            );
        }

        div()
            .id("history-detail")
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(header)
            .child(compare_row)
            .child(body)
            .into_any_element()
    }
}

fn counts_text(run: &RunSummary) -> String {
    let c = &run.counts;
    let mut parts = Vec::new();
    for (status, name) in [
        (TestStatus::Failed, "failed"),
        (TestStatus::Error, "errors"),
        (TestStatus::Passed, "passed"),
        (TestStatus::Skipped, "skipped"),
    ] {
        let n = c.get(status);
        if n > 0 {
            parts.push(format!("{n} {name}"));
        }
    }
    if parts.is_empty() {
        "no tests".into()
    } else {
        parts.join(", ")
    }
}

impl Render for HistoryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let count = self.runs.len();
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(32.))
            .px_3()
            .text_xs()
            .text_color(colors.text_muted)
            .child(div().flex_1().child(format!("RUNS ({count})")))
            .child(
                Button::new("refresh-history")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(ExtraIcon::RotateCcw))
                    .tooltip("Reload")
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(None, cx))),
            );
        let list = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.surface)
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        uniform_list(
                            "history-runs",
                            count,
                            cx.processor(|this, range: Range<usize>, _window, cx| {
                                range.map(|ix| this.render_run_row(ix, cx)).collect()
                            }),
                        )
                        .track_scroll(&self.list_scroll)
                        .size_full(),
                    )
                    .vertical_scrollbar(&self.list_scroll),
            );
        let list_width = self.project.read(cx).panel_widths().history_list;
        let project = self.project.clone();
        h_resizable("history-split")
            .on_resize(move |state, _, cx| {
                let Some(width) = state.read(cx).sizes().first().copied() else {
                    return;
                };
                project.update(cx, |p, cx| {
                    let mut widths = p.panel_widths();
                    widths.history_list = f32::from(width).round();
                    p.set_panel_widths(widths, cx);
                });
            })
            .child(
                resizable_panel()
                    .size(px(list_width))
                    .size_range(px(200.)..px(800.))
                    .child(list),
            )
            .child(
                resizable_panel().child(
                    div()
                        .size_full()
                        .bg(colors.background)
                        .child(self.render_detail(cx)),
                ),
            )
    }
}
