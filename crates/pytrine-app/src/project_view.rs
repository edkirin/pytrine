//! One open project: explorer on the left, preview and run tabs on the right.

use std::path::{Path, PathBuf};

use pytrine_core::{ProjectState, SameTarget, TabRef};
use pytrine_runner::{TabStore, Workers};

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    resizable::{h_resizable, resizable_panel},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::code_view::CodeView;
use crate::explorer::{Explorer, ExplorerEvent};
use crate::history_view::{HistoryEvent, HistoryView};
use crate::project::{PanelWidths, Project, ProjectEvent, RunTarget};
use crate::run_view::{RunView, RunViewEvent};
use crate::theme::ActiveTheme as _;
use crate::ui::status_icon;

enum Tab {
    Code(Entity<CodeView>),
    Run(Entity<RunView>, #[allow(dead_code)] Subscription),
    History(Entity<HistoryView>, #[allow(dead_code)] Subscription),
}

impl Tab {
    fn view(&self) -> AnyView {
        match self {
            Tab::Code(v) => v.clone().into(),
            Tab::Run(v, _) => v.clone().into(),
            Tab::History(v, _) => v.clone().into(),
        }
    }
}

/// Emitted when state worth restoring on the next start changed.
pub enum ProjectViewEvent {
    StateChanged,
}

impl EventEmitter<ProjectViewEvent> for ProjectView {}

const DEFAULT_EXPLORER_WIDTH: f32 = 280.;

pub struct ProjectView {
    project: Entity<Project>,
    explorer: Entity<Explorer>,
    tabs: Vec<Tab>,
    active_tab: Option<usize>,
    /// The code tab that is only a preview: the next file clicked in the
    /// explorer replaces it. Opening its file for good keeps it.
    preview: Option<EntityId>,
    /// The run tab used most recently, for Rerun / Stop shortcuts.
    last_run: Option<WeakEntity<RunView>>,
    explorer_width: f32,
    /// Last seen user-picked interpreter, to notice changes.
    chosen_interpreter: Option<PathBuf>,
    /// Last seen worker count, to notice changes.
    workers: Workers,
    /// Last seen panel widths, to notice changes.
    panel_widths: PanelWidths,
    _subscriptions: Vec<Subscription>,
}

impl ProjectView {
    /// Opens the project at `root`, restoring its saved UI `state`.
    pub fn new(root: PathBuf, state: ProjectState, cx: &mut Context<Self>) -> Self {
        let project = cx.new(|cx| Project::new(root, cx));
        let workers = state
            .workers
            .as_deref()
            .and_then(Workers::parse)
            .unwrap_or_default();
        let defaults = PanelWidths::default();
        let valid = |w: Option<f32>| w.filter(|w| w.is_finite() && *w > 0.);
        let panel_widths = PanelWidths {
            run_tree: valid(state.run_tree_width).unwrap_or(defaults.run_tree),
            history_list: valid(state.history_list_width).unwrap_or(defaults.history_list),
            file_tests: valid(state.file_tests_width).unwrap_or(defaults.file_tests),
            file_tests_visible: !state.file_tests_hidden,
        };
        project.update(cx, |p, cx| {
            if let Some(path) = state.interpreter.clone() {
                p.restore_interpreter(path);
            }
            p.set_workers(workers, cx);
            p.set_panel_widths(panel_widths, cx);
        });
        let explorer = cx.new(|cx| Explorer::new(project.clone(), &state, cx));
        let subscriptions = vec![
            cx.subscribe(&explorer, |this, _, event, cx| match event {
                ExplorerEvent::PreviewFile(path) => this.preview_file(path.clone(), cx),
                ExplorerEvent::OpenFile(path) => this.open_file(path.clone(), None, cx),
                ExplorerEvent::StateChanged => cx.emit(ProjectViewEvent::StateChanged),
            }),
            cx.subscribe(&project, |this, _, event, cx| match event {
                ProjectEvent::RunRequested(target) => this.run(target.clone(), cx),
                ProjectEvent::FilesChanged(paths) => {
                    for tab in &this.tabs {
                        if let Tab::Code(view) = tab
                            && paths.contains(view.read(cx).path())
                        {
                            view.update(cx, |v, cx| v.reload(cx));
                        }
                    }
                }
            }),
            cx.observe(&project, |this, project, cx| {
                let project = project.read(cx);
                let chosen = project.chosen_interpreter().cloned();
                let workers = project.workers();
                let widths = project.panel_widths();
                if chosen != this.chosen_interpreter
                    || workers != this.workers
                    || widths != this.panel_widths
                {
                    this.chosen_interpreter = chosen;
                    this.workers = workers;
                    this.panel_widths = widths;
                    cx.emit(ProjectViewEvent::StateChanged);
                }
                cx.notify()
            }),
        ];
        let mut this = Self {
            project,
            explorer,
            tabs: Vec::new(),
            active_tab: None,
            preview: None,
            last_run: None,
            explorer_width: state
                .explorer_width
                .filter(|w| w.is_finite())
                .unwrap_or(DEFAULT_EXPLORER_WIDTH),
            chosen_interpreter: state.interpreter.clone(),
            workers,
            panel_widths,
            _subscriptions: subscriptions,
        };
        if state.tabs.is_empty() {
            // Saved before run tabs were kept.
            for path in state.open_files.iter().filter(|p| p.is_file()) {
                this.open_file(path.clone(), None, cx);
            }
            this.active_tab = state
                .active_file
                .and_then(|active| this.code_tab(&active, cx))
                .or(this.active_tab);
        } else {
            this.restore_tabs(&state.tabs, state.active_tab, cx);
        }
        this
    }

    /// Reopens saved tabs in order; previews of deleted files and run tabs
    /// that cannot be read are skipped.
    fn restore_tabs(&mut self, tabs: &[TabRef], active: Option<usize>, cx: &mut Context<Self>) {
        let store = TabStore::for_project(self.project.read(cx).root());
        let mut active_ix = None;
        for (i, tab) in tabs.iter().enumerate() {
            match tab {
                TabRef::File { path } if path.is_file() => self.open_file(path.clone(), None, cx),
                TabRef::File { .. } => continue,
                TabRef::Run { name } => {
                    let snapshot = match store.as_ref().map(|s| s.load(name)) {
                        Some(Ok(snapshot)) => snapshot,
                        Some(Err(err)) => {
                            log::warn!("cannot restore run tab: {err:#}");
                            continue;
                        }
                        None => continue,
                    };
                    let project = self.project.clone();
                    let view = cx.new(|cx| RunView::from_snapshot(project, snapshot, cx));
                    self.add_run_tab(view, cx);
                }
            }
            if active == Some(i) {
                active_ix = Some(self.tabs.len() - 1);
            }
        }
        if let Some(ix) = active_ix.or(self.active_tab) {
            self.active_tab = Some(ix);
            if let Some(Tab::Run(view, _)) = self.tabs.get(ix) {
                self.last_run = Some(view.downgrade());
            }
        }
    }

    /// Name of the file a run tab is saved to, unique among open tabs.
    fn run_tab_name(view: &Entity<RunView>, cx: &App) -> String {
        format!("{}-{}", view.read(cx).run_id(), view.entity_id())
    }

    /// Writes the run tabs to the tab store (on exit or when the project
    /// closes) and deletes saved tabs no longer open.
    pub fn save_run_tabs(&self, cx: &App) {
        let Some(store) = TabStore::for_project(self.project.read(cx).root()) else {
            return;
        };
        let mut names = Vec::new();
        for tab in &self.tabs {
            if let Tab::Run(view, _) = tab {
                let name = Self::run_tab_name(view, cx);
                match store.save(&name, &view.read(cx).snapshot()) {
                    Ok(()) => names.push(name),
                    Err(err) => log::warn!("cannot save run tab: {err:#}"),
                }
            }
        }
        store.retain(&names);
    }

    /// State to restore when the project is opened next time.
    pub fn state(&self, cx: &App) -> ProjectState {
        let (expanded, selected) = self.explorer.read(cx).state();
        // The history tab is not kept; indices are into the kept tabs.
        let mut tabs = Vec::new();
        let mut active_tab = None;
        for (ix, tab) in self.tabs.iter().enumerate() {
            let tab_ref = match tab {
                Tab::Code(v) => TabRef::File {
                    path: v.read(cx).path().clone(),
                },
                Tab::Run(v, _) => TabRef::Run {
                    name: Self::run_tab_name(v, cx),
                },
                Tab::History(..) => continue,
            };
            if self.active_tab == Some(ix) {
                active_tab = Some(tabs.len());
            }
            tabs.push(tab_ref);
        }
        let project = self.project.read(cx);
        let workers = project.workers();
        ProjectState {
            workers: (workers != Workers::default()).then(|| workers.arg()),
            expanded,
            selected,
            tabs,
            active_tab,
            explorer_width: Some(self.explorer_width),
            run_tree_width: Some(project.panel_widths().run_tree),
            history_list_width: Some(project.panel_widths().history_list),
            file_tests_width: Some(project.panel_widths().file_tests),
            file_tests_hidden: !project.panel_widths().file_tests_visible,
            interpreter: project.chosen_interpreter().cloned(),
            ..Default::default()
        }
    }

    fn code_tab(&self, path: &Path, cx: &App) -> Option<usize> {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.tabs.iter().position(|t| match t {
            Tab::Code(v) => v.read(cx).path() == &path,
            _ => false,
        })
    }

    pub fn project(&self) -> &Entity<Project> {
        &self.project
    }

    /// Whether the tab at `ix` is the preview tab.
    fn is_preview(&self, ix: usize) -> bool {
        matches!(self.tabs.get(ix), Some(Tab::Code(v)) if Some(v.entity_id()) == self.preview)
    }

    /// Shows `path` in the preview tab (replacing the file it showed), or
    /// focuses the tab that already has it.
    pub fn preview_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or(path);
        if let Some(ix) = self.code_tab(&path, cx) {
            self.active_tab = Some(ix);
            cx.emit(ProjectViewEvent::StateChanged);
            cx.notify();
            return;
        }
        // Look up the old preview before the new view takes its place.
        let old = (0..self.tabs.len()).find(|&ix| self.is_preview(ix));
        let project = self.project.clone();
        let view = cx.new(|cx| CodeView::new(path, project, cx));
        self.preview = Some(view.entity_id());
        let tab = Tab::Code(view);
        let ix = match old {
            Some(ix) => {
                self.tabs[ix] = tab;
                ix
            }
            None => {
                self.tabs.push(tab);
                self.tabs.len() - 1
            }
        };
        self.active_tab = Some(ix);
        cx.emit(ProjectViewEvent::StateChanged);
        cx.notify();
    }

    /// Opens (or focuses) a tab with `path`, optionally revealing a line. A
    /// preview of `path` becomes a tab of its own.
    pub fn open_file(&mut self, path: PathBuf, line: Option<usize>, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or(path);
        let existing = self.tabs.iter().position(|t| match t {
            Tab::Code(v) => v.read(cx).path() == &path,
            _ => false,
        });
        let ix = match existing {
            Some(ix) => {
                if self.is_preview(ix) {
                    self.preview = None;
                }
                ix
            }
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
        cx.emit(ProjectViewEvent::StateChanged);
        cx.notify();
    }

    /// Runs `target`: in the tab of the same target (unless the settings
    /// ask for a new tab per run), else in a new tab.
    pub fn run(&mut self, target: RunTarget, cx: &mut Context<Self>) {
        let reuse = self.project.read(cx).settings().runner.same_target == SameTarget::Replace;
        let existing = reuse
            .then(|| {
                self.tabs.iter().position(|t| match t {
                    Tab::Run(v, _) => {
                        let v = v.read(cx);
                        v.target().args == target.args && !v.is_running()
                    }
                    _ => false,
                })
            })
            .flatten();
        match existing {
            Some(ix) => {
                if let Tab::Run(view, _) = &self.tabs[ix] {
                    view.update(cx, |v, cx| v.rerun(cx));
                }
                self.activate_run_tab(ix, cx);
            }
            None => {
                let project = self.project.clone();
                let view = cx.new(|cx| RunView::new(project, target, cx));
                self.add_run_tab(view, cx);
            }
        }
    }

    fn add_run_tab(&mut self, view: Entity<RunView>, cx: &mut Context<Self>) {
        let subscription = cx.subscribe(&view, |this, _, event, cx| match event {
            RunViewEvent::OpenLocation { path, line } => {
                this.open_file(path.clone(), Some(*line), cx)
            }
            RunViewEvent::ShowHistory { run_id } => this.show_history(Some(*run_id), cx),
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        self.tabs.push(Tab::Run(view, subscription));
        self.activate_run_tab(self.tabs.len() - 1, cx);
    }

    fn activate_run_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Tab::Run(view, _) = &self.tabs[ix] {
            self.last_run = Some(view.downgrade());
        }
        self.active_tab = Some(ix);
        cx.emit(ProjectViewEvent::StateChanged);
        cx.notify();
    }

    /// Opens (or focuses and reloads) the history tab, selecting `run_id`.
    pub fn show_history(&mut self, run_id: Option<u64>, cx: &mut Context<Self>) {
        if let Some(ix) = self.tabs.iter().position(|t| matches!(t, Tab::History(..))) {
            if let Tab::History(view, _) = &self.tabs[ix] {
                view.update(cx, |v, cx| v.refresh(run_id, cx));
            }
            self.active_tab = Some(ix);
            cx.notify();
            return;
        }
        let project = self.project.clone();
        let view = cx.new(|cx| HistoryView::new(project, run_id, cx));
        let subscription = cx.subscribe(&view, |this, _, event, cx| match event {
            HistoryEvent::OpenRun(record) => {
                let project = this.project.clone();
                let record = (**record).clone();
                let view = cx.new(|cx| RunView::from_record(project, record, cx));
                this.add_run_tab(view, cx);
            }
            HistoryEvent::OpenLocation { path, line } => {
                this.open_file(path.clone(), Some(*line), cx)
            }
            HistoryEvent::Run(target) => this.run(target.clone(), cx),
        });
        self.tabs.push(Tab::History(view, subscription));
        self.active_tab = Some(self.tabs.len() - 1);
        cx.notify();
    }

    pub fn rerun_failed(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current_run() {
            view.update(cx, |v, cx| v.rerun_failed(cx));
        }
    }

    pub fn toggle_watch(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current_run() {
            view.update(cx, |v, cx| v.toggle_watch(cx));
        }
    }

    /// Opens the active preview's file, or the selected test of the active
    /// run, in the external editor.
    pub fn open_in_external_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = self
            .project
            .read(cx)
            .settings()
            .editor
            .external_editor
            .clone();
        match self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            Some(Tab::Code(view)) => {
                let (path, line) = {
                    let v = view.read(cx);
                    (v.path().clone(), v.current_line() + 1)
                };
                crate::external::open_in_editor(&command, &path, line, window, cx);
            }
            Some(Tab::Run(view, _)) => {
                view.update(cx, |v, cx| v.open_selected_external(window, cx));
            }
            _ => {}
        }
    }

    /// Selects the active tab's file in the explorer: the preview's file, or
    /// the file of the test selected in a run tab.
    pub fn locate_file(&mut self, cx: &mut Context<Self>) {
        let path = match self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            Some(Tab::Code(view)) => Some(view.read(cx).path().clone()),
            Some(Tab::Run(view, _)) => view.read(cx).selected_path(cx),
            _ => None,
        };
        if let Some(path) = path {
            self.explorer.update(cx, |e, cx| e.locate(&path, cx));
        }
    }

    /// Opens (or focuses) the explorer's filter bar.
    pub fn filter_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.explorer.update(cx, |e, cx| e.open_filter(window, cx));
    }

    /// Find in the active tab: the preview's file or the run's output.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            Some(Tab::Code(view)) => view.update(cx, |v, cx| v.open_find(window, cx)),
            Some(Tab::Run(view, _)) => view.update(cx, |v, cx| v.open_find(window, cx)),
            _ => {}
        }
    }

    /// Next (or previous) find match in the active preview or output.
    pub fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            Some(Tab::Code(view)) => view.update(cx, |v, cx| v.find_step(forward, window, cx)),
            Some(Tab::Run(view, _)) => view.update(cx, |v, cx| v.find_step(forward, window, cx)),
            _ => {}
        }
    }

    /// Soft wrap in the active preview or run output.
    pub fn toggle_soft_wrap(&mut self, cx: &mut Context<Self>) {
        match self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            Some(Tab::Code(view)) => view.update(cx, |v, cx| v.toggle_soft_wrap(cx)),
            Some(Tab::Run(view, _)) => view.update(cx, |v, cx| v.toggle_soft_wrap(cx)),
            _ => {}
        }
    }

    /// Go to line in the active preview.
    pub fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Tab::Code(view)) = self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            view.update(cx, |v, cx| v.open_go_to_line(window, cx));
        }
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

    /// Command state of the run that Rerun / Stop act on, if any.
    pub fn run_commands(&self, cx: &App) -> Option<crate::run_view::RunCommands> {
        self.current_run().map(|view| view.read(cx).commands())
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

    /// Stops every run in this project (when the project is closed).
    pub fn stop_all(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let Tab::Run(view, _) = tab {
                view.update(cx, |v, _| v.kill());
            }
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
        cx.emit(ProjectViewEvent::StateChanged);
        cx.notify();
    }

    /// Closes every tab but the active one (runs in them are stopped).
    pub fn close_other_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(active) = self.active_tab else {
            return;
        };
        if self.tabs.len() <= 1 {
            return;
        }
        for (ix, tab) in self.tabs.iter().enumerate() {
            if ix != active
                && let Tab::Run(view, _) = tab
            {
                view.update(cx, |v, cx| v.stop(cx));
            }
        }
        let kept = self.tabs.remove(active);
        self.tabs = vec![kept];
        self.active_tab = Some(0);
        cx.emit(ProjectViewEvent::StateChanged);
        cx.notify();
    }

    pub fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(ix) = self.active_tab {
            self.close_tab(ix, cx);
        }
    }

    /// The tabs (previews, run tabs, history), shown in the window header.
    pub fn render_tab_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.app_theme().colors;
        let root = self.project.read(cx).root().clone();
        let mut bar = div()
            .id("tab-bar")
            .flex()
            .flex_row()
            .h_full()
            .overflow_x_scroll();

        for (ix, tab) in self.tabs.iter().enumerate() {
            let active = Some(ix) == self.active_tab;
            let preview = self.is_preview(ix);
            let (icon, title, tooltip): (AnyElement, SharedString, SharedString) = match tab {
                Tab::Code(view) => {
                    let view = view.read(cx);
                    let has_tests = self.project.read(cx).has_tests(view.path());
                    let icon = crate::file_icons::file_icon(view.path(), has_tests, &colors);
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
                Tab::History(..) => (
                    Icon::new(crate::assets::ExtraIcon::ClockFading)
                        .text_color(colors.text_muted)
                        .into_any_element(),
                    "Run history".into(),
                    "Previous runs of this project".into(),
                ),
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
                    .child(div().when(preview, |d| d.italic()).child(title))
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
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        // Double-clicking the preview tab keeps it open.
                        if event.click_count() >= 2 && this.is_preview(ix) {
                            this.preview = None;
                        }
                        this.active_tab = Some(ix);
                        if let Some(Tab::Run(view, _)) = this.tabs.get(ix) {
                            this.last_run = Some(view.downgrade());
                        }
                        cx.emit(ProjectViewEvent::StateChanged);
                        cx.notify();
                    }))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                            .build(window, cx)
                    }),
            );
        }
        bar.into_any_element()
    }
}

impl Render for ProjectView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;

        let main = if let Some(tab) = self.active_tab.and_then(|ix| self.tabs.get(ix)) {
            div().size_full().child(tab.view()).into_any_element()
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

        let view = cx.entity().downgrade();
        h_resizable("project-split")
            .on_resize(move |state, _, cx| {
                let Some(width) = state.read(cx).sizes().first().copied() else {
                    return;
                };
                view.update(cx, |this, cx| {
                    let width = f32::from(width).round();
                    if width != this.explorer_width {
                        this.explorer_width = width;
                        cx.emit(ProjectViewEvent::StateChanged);
                    }
                })
                .ok();
            })
            .child(
                resizable_panel()
                    .size(px(self.explorer_width))
                    .size_range(px(160.)..px(800.))
                    .child(self.explorer.clone()),
            )
            .child(resizable_panel().child(div().size_full().bg(colors.background).child(main)))
    }
}
