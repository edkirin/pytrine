//! A run tab: toolbar, summary with progress, live result tree and output.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::{
    Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
    resizable::{h_resizable, resizable_panel},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::{NotifyWhen, WatchMode, text_search};
use pytrine_runner::{
    Comparison, History, ModelSnapshot, NodeKind, OutputBuffer, ResultNode, RunHandle, RunMessage,
    RunModel, RunRecord, RunRequest, RunState, RunTabSnapshot, StatusFilter, StyledLine,
    TestStatus, TreeSort, TreeUiState, Workers, compare, find_links, format_duration,
};

use crate::assets::ExtraIcon;
use crate::project::{Project, ProjectEvent, RunTarget, UvSync};
use crate::search_bar::{self, SearchBar, SearchBarEvent};
use crate::settings_store::AppSettings;
use crate::text_selection::{CopySelection, SelectAllText, Selection, TEXT_CONTEXT, TextPos};
use crate::theme::{ActiveTheme as _, Theme};
use crate::ui::{ansi_highlight, duration_text, status_icon, status_label};
use crate::wrap::{self, Wrapped};

const MAX_BATCH: usize = 512;
/// Find in the output stops counting after this many matches.
const MAX_MATCHES: usize = 10_000;

pub enum RunViewEvent {
    /// Open a source file at a zero-based line.
    OpenLocation { path: PathBuf, line: usize },
    /// Show the run history, preselecting this run if it was saved.
    ShowHistory { run_id: u64 },
}

/// Output composed for one selected test.
struct Detail {
    node: usize,
    revision: u64,
    buffer: OutputBuffer,
}

pub struct RunView {
    project: Entity<Project>,
    target: RunTarget,
    model: RunModel,
    output: OutputBuffer,
    handle: Option<Arc<RunHandle>>,
    request: Option<RunRequest>,
    error: Option<SharedString>,
    interrupted: bool,
    waiting_for_interpreter: bool,
    /// `uv sync` is running.
    syncing: bool,
    /// `uv sync` already ran for this run.
    synced: bool,
    started: Instant,
    collapsed: HashSet<usize>,
    selected: usize,
    /// Outcomes shown in the result tree.
    status_filter: StatusFilter,
    /// Order of siblings in the result tree.
    sort: TreeSort,
    rows: Vec<(usize, usize)>,
    rows_dirty: bool,
    tree_scroll: UniformListScrollHandle,
    output_scroll: UniformListScrollHandle,
    detail: Option<Detail>,
    focus: FocusHandle,
    output_focus: FocusHandle,
    selection: Option<Selection>,
    selecting: bool,
    /// Text layouts of the output lines painted last frame, for hit testing.
    line_layouts: HashMap<usize, TextLayout>,
    _task: Option<Task<()>>,
    _ticker: Option<Task<()>>,
    /// Repaints when the project changes (interpreter, worker count).
    _observe_project: Subscription,
    /// File changes, for watch mode.
    _project_events: Subscription,
    /// pytest target arguments of the current run: the target's, or failed
    /// tests / changed files in watch mode.
    run_args: Vec<String>,
    /// Watch mode: run again when Python files change.
    watch: bool,
    watch_mode: WatchMode,
    /// Files changed while a run was going (watch mode); handled at its end.
    pending_watch: Option<Vec<PathBuf>>,
    /// Start time (ms since the epoch); the run's id in the history.
    run_id: u64,
    /// Shown from the history rather than run here.
    from_history: bool,
    /// Differences from the previous run with the same arguments.
    comparison: Option<Comparison>,
    /// Kills the process when Stop does not end it in time.
    _kill_timer: Option<Task<()>>,
    /// Source link under the last right click in the output, for its menu.
    context_link: Option<LinkPaths>,
    /// The last press in the output was not a left click, so link text must
    /// not treat its release as a click (InteractiveText ignores the button).
    suppress_link_click: bool,
    /// Name filter above the result tree (created on first render).
    tree_filter: Option<(Entity<SearchBar>, Subscription)>,
    tree_query: String,
    /// Find bar above the output, while open.
    find_bar: Option<(Entity<SearchBar>, Subscription)>,
    find_query: String,
    /// Find matches in the shown output as (line, byte range).
    out_matches: Rc<Vec<(usize, Range<usize>)>>,
    out_current: Option<usize>,
    /// What `out_matches` was computed for: selected node, revision, line
    /// count, dropped lines and query.
    out_matches_key: Option<(usize, u64, usize, usize, String)>,
    /// Soft wrap of the output.
    soft_wrap: bool,
    /// Visual rows of the shown output while soft wrap is on.
    out_wrapped: Wrapped,
    /// What `out_wrapped` was built for: run, selected node, revision,
    /// dropped lines (rows are rebuilt when it changes; new lines are added).
    out_wrap_key: Option<(u64, usize, u64, usize)>,
    /// Width of the output last frame.
    out_width: Rc<std::cell::Cell<Pixels>>,
}

impl EventEmitter<RunViewEvent> for RunView {}

impl RunView {
    pub fn new(project: Entity<Project>, target: RunTarget, cx: &mut Context<Self>) -> Self {
        let mut this = Self::build(project, target, cx);
        this.start(cx);
        this
    }

    fn build(project: Entity<Project>, target: RunTarget, cx: &mut Context<Self>) -> Self {
        let observe_project = cx.observe(&project, |_, _, cx| cx.notify());
        let project_events = cx.subscribe(&project, |this, _, event, cx| {
            if let ProjectEvent::FilesChanged(paths) = event {
                this.files_changed(paths, cx);
            }
        });
        let watch_mode = project.read(cx).settings().runner.watch_mode;
        let run_args = target.args.clone();
        Self {
            project,
            target,
            model: RunModel::new(),
            output: OutputBuffer::default(),
            handle: None,
            request: None,
            error: None,
            interrupted: false,
            waiting_for_interpreter: false,
            syncing: false,
            synced: false,
            started: Instant::now(),
            collapsed: HashSet::new(),
            selected: RunModel::ROOT,
            status_filter: StatusFilter::default(),
            sort: TreeSort::Natural,
            rows: Vec::new(),
            rows_dirty: true,
            tree_scroll: UniformListScrollHandle::new(),
            output_scroll: UniformListScrollHandle::new(),
            detail: None,
            focus: cx.focus_handle(),
            output_focus: cx.focus_handle(),
            selection: None,
            selecting: false,
            line_layouts: HashMap::new(),
            _task: None,
            _ticker: None,
            _observe_project: observe_project,
            _project_events: project_events,
            run_args,
            watch: false,
            watch_mode,
            pending_watch: None,
            run_id: now_ms(),
            from_history: false,
            comparison: None,
            _kill_timer: None,
            context_link: None,
            suppress_link_click: false,
            tree_filter: None,
            tree_query: String::new(),
            find_bar: None,
            find_query: String::new(),
            out_matches: Rc::new(Vec::new()),
            out_current: None,
            out_matches_key: None,
            soft_wrap: false,
            out_wrapped: Wrapped::default(),
            out_wrap_key: None,
            out_width: Rc::new(std::cell::Cell::new(px(0.))),
        }
    }

    /// A read-only view of a run from the history (no output is stored).
    pub fn from_record(
        project: Entity<Project>,
        record: RunRecord,
        cx: &mut Context<Self>,
    ) -> Self {
        let target = RunTarget {
            label: record.label.clone(),
            args: record.args.clone(),
        };
        let mut this = Self::build(project, target, cx);
        this.model = record.to_model();
        this.run_id = record.id;
        this.from_history = true;
        this.interrupted = record.interrupted;
        this.output = OutputBuffer::from_text(&format!(
            "Run from {} — captured output is not kept in the history.\n\
             Select a test to see its traceback.\n",
            format_time(record.id)
        ));
        this.rows_dirty = true;
        this
    }

    /// Everything needed to show this tab again after a restart.
    pub fn snapshot(&self) -> RunTabSnapshot {
        let nodeid = |ix: usize| self.model.node(ix).nodeid.clone();
        let mut collapsed: Vec<String> = self.collapsed.iter().map(|&ix| nodeid(ix)).collect();
        collapsed.sort();
        RunTabSnapshot {
            id: self.run_id,
            label: self.target.label.clone(),
            args: self.target.args.clone(),
            run_args: self.run_args.clone(),
            // A run still going is cut short by the exit.
            interrupted: self.interrupted || self.is_running(),
            from_history: self.from_history,
            model: ModelSnapshot::of(&self.model),
            output: self.output.to_ansi(),
            comparison: self.comparison.clone(),
            ui: TreeUiState {
                collapsed,
                selected: (self.selected != RunModel::ROOT).then(|| nodeid(self.selected)),
                show_passed: self.status_filter.passed,
                status_filter: Some(self.status_filter),
                sort: self.sort,
                filter: self.tree_query.clone(),
                watch: self.watch,
            },
        }
    }

    /// A tab saved by [`Self::snapshot`]; not running, ready to rerun.
    pub fn from_snapshot(
        project: Entity<Project>,
        snapshot: RunTabSnapshot,
        cx: &mut Context<Self>,
    ) -> Self {
        let target = RunTarget {
            label: snapshot.label,
            args: snapshot.args,
        };
        let max_lines = project.read(cx).settings().runner.max_output_lines;
        let mut this = Self::build(project, target, cx);
        this.model = snapshot.model.to_model();
        this.run_id = snapshot.id;
        this.run_args = snapshot.run_args;
        this.interrupted = snapshot.interrupted;
        this.from_history = snapshot.from_history;
        this.comparison = snapshot.comparison;
        let mut output = OutputBuffer::new(max_lines.max(1000) as usize);
        output.push_str(&snapshot.output);
        this.output = output;
        let ui = snapshot.ui;
        this.collapsed = ui
            .collapsed
            .iter()
            .filter_map(|id| this.model.find(id))
            .collect();
        if let Some(ix) = ui.selected.as_deref().and_then(|id| this.model.find(id)) {
            this.selected = ix;
        }
        this.status_filter = ui.status_filter();
        this.sort = ui.sort;
        this.tree_query = ui.filter;
        this.watch = ui.watch;
        this.rows_dirty = true;
        this
    }

    /// The id of the run shown (its start time in ms).
    pub fn run_id(&self) -> u64 {
        self.run_id
    }

    pub fn toggle_watch(&mut self, cx: &mut Context<Self>) {
        self.watch = !self.watch;
        self.pending_watch = None;
        cx.notify();
    }

    /// Watch mode: run again after Python files changed.
    fn files_changed(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if !self.watch {
            return;
        }
        let python: Vec<PathBuf> = paths
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "py"))
            .cloned()
            .collect();
        if python.is_empty() {
            return;
        }
        if self.is_running() {
            self.pending_watch
                .get_or_insert_with(Vec::new)
                .extend(python);
            return;
        }
        let args = match self.watch_mode {
            WatchMode::All => None,
            WatchMode::Failed => Some(self.model.failed_nodeids()),
            WatchMode::Changed => {
                let project = self.project.read(cx);
                let mut ids: Vec<String> = python
                    .iter()
                    .filter(|p| project.tests_in(p).is_some())
                    .map(|p| project.node_id(p))
                    .collect();
                ids.sort();
                ids.dedup();
                Some(ids)
            }
        }
        .filter(|args| !args.is_empty())
        .unwrap_or_else(|| self.target.args.clone());
        log::info!("watch: {} file(s) changed, running {args:?}", python.len());
        self.start_with(args, cx);
    }

    pub fn target(&self) -> &RunTarget {
        &self.target
    }

    pub fn title(&self) -> SharedString {
        format!("Tests in {}", self.target.label).into()
    }

    pub fn is_running(&self) -> bool {
        self.handle.is_some() || self.waiting_for_interpreter
    }

    /// Which run commands apply now; the toolbar and the main menu enable
    /// their entries from it.
    pub fn commands(&self) -> RunCommands {
        let running = self.is_running();
        RunCommands {
            can_rerun_failed: !running && !self.model.failed_nodeids().is_empty(),
            can_stop: running,
            watching: self.watch,
        }
    }

    /// Aggregated status, for the tab icon.
    pub fn status(&self) -> TestStatus {
        if self.is_running() {
            TestStatus::Running
        } else if self.error.is_some() {
            TestStatus::Error
        } else {
            self.model.counts().aggregate()
        }
    }

    fn reset(&mut self) {
        self.model = RunModel::new();
        self.output = OutputBuffer::default();
        self.error = None;
        self.interrupted = false;
        self.selected = RunModel::ROOT;
        self.collapsed.clear();
        self.detail = None;
        self.selection = None;
        self.rows_dirty = true;
        self.started = Instant::now();
        self.syncing = false;
        self._ticker = None;
        self._kill_timer = None;
        self.run_id = now_ms();
        self.from_history = false;
        self.comparison = None;
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.start_with(self.target.args.clone(), cx);
    }

    fn start_with(&mut self, args: Vec<String>, cx: &mut Context<Self>) {
        if let Some(handle) = self.handle.take() {
            handle.kill();
        }
        self._task = None;
        self.reset();
        let max_lines = self.project.read(cx).settings().runner.max_output_lines;
        self.output = OutputBuffer::new(max_lines.max(1000) as usize);
        self.run_args = args;
        self.pending_watch = None;
        self.synced = false;
        self.begin(cx);
    }

    /// Next step of starting a run: wait for interpreter detection, then
    /// `uv sync` (uv projects), then pytest.
    fn begin(&mut self, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        if project.is_detecting_interpreters() {
            // Start as soon as interpreter detection finishes.
            self.waiting_for_interpreter = true;
            self._task = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    let ready = this
                        .update(cx, |this, cx| {
                            !this.project.read(cx).is_detecting_interpreters()
                        })
                        .unwrap_or(true);
                    if ready {
                        break;
                    }
                }
                this.update(cx, |this, cx| this.begin(cx)).ok();
            }));
            cx.notify();
            return;
        }
        self.waiting_for_interpreter = false;
        if !self.synced
            && let Some(plan) = project.uv_sync_plan()
        {
            self.start_uv_sync(plan, cx);
            return;
        }
        self.start_pytest(cx);
    }

    fn start_uv_sync(&mut self, plan: UvSync, cx: &mut Context<Self>) {
        let root = self.project.read(cx).root().clone();
        self.output.push_str("\x1b[2m$ uv sync\x1b[0m\n");
        let handle = match pytrine_runner::start_command(&plan.uv, &["sync"], &root) {
            Ok(handle) => Arc::new(handle),
            Err(err) => {
                self.error = Some(format!("Cannot run uv sync: {err:#}").into());
                cx.notify();
                return;
            }
        };
        self.syncing = true;
        self.handle = Some(handle.clone());
        let messages = handle.messages.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            while let Ok(message) = messages.recv().await {
                let exit = match message {
                    RunMessage::Exited(code) => Some(code),
                    _ => None,
                };
                let ok = this.update(cx, |this, cx| match message {
                    RunMessage::Output(bytes) => {
                        this.output.push_bytes(&bytes);
                        if this.selected == RunModel::ROOT {
                            this.output_scroll.scroll_to_bottom();
                        }
                        cx.notify();
                    }
                    RunMessage::Exited(code) => this.uv_sync_finished(code, plan.creates_venv, cx),
                    _ => {}
                });
                if ok.is_err() || exit.is_some() {
                    break;
                }
            }
        }));
        self.start_ticker(cx);
        cx.notify();
    }

    fn uv_sync_finished(&mut self, code: Option<i32>, created_venv: bool, cx: &mut Context<Self>) {
        let interrupted = self.handle.take().is_some_and(|h| h.was_interrupted());
        self.syncing = false;
        log::info!("uv sync finished with {code:?}");
        if code != Some(0) {
            self.interrupted = interrupted;
            self.model.finish(code);
            self.error = Some(if interrupted {
                "Stopped during uv sync".into()
            } else {
                match code {
                    Some(code) => {
                        format!("uv sync failed (exit code {code}) — see the output").into()
                    }
                    None => "uv sync was terminated".into(),
                }
            });
            cx.notify();
            return;
        }
        self.synced = true;
        self.output.push_str("\n");
        let missing_pytest = self
            .project
            .read(cx)
            .interpreter()
            .is_none_or(|i| !i.has_pytest());
        if created_venv || missing_pytest {
            // The environment (or its pytest) is new: detect interpreters again.
            self.project.update(cx, |p, cx| p.detect_interpreters(cx));
        }
        self.begin(cx);
    }

    fn start_pytest(&mut self, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let Some(interpreter) = project.interpreter() else {
            self.error = Some(
                "No Python interpreter found. Create a virtualenv (e.g. `uv venv`) in the project."
                    .into(),
            );
            cx.notify();
            return;
        };
        let mut args = project.parallel_args();
        match pytrine_core::command::split_words(&project.settings().python.pytest_args) {
            Ok(extra) => args.extend(extra),
            Err(err) => log::warn!("ignoring the extra pytest arguments: {err}"),
        }
        args.extend(self.run_args.iter().cloned());
        let request = RunRequest {
            python: interpreter.path.clone(),
            cwd: project.root().clone(),
            args,
            env: Vec::new(),
        };
        // Pick up edits made to test files since the last run.
        self.project.update(cx, |p, cx| p.refresh_tests(cx));

        self.output
            .push_str(&format!("\x1b[2m$ {}\x1b[0m\n", request.shell_command()));
        log::info!("starting {}", request.shell_command());
        let handle = match pytrine_runner::start(&request) {
            Ok(handle) => Arc::new(handle),
            Err(err) => {
                self.error = Some(format!("Cannot start pytest: {err:#}").into());
                cx.notify();
                return;
            }
        };
        self.request = Some(request);
        self.handle = Some(handle.clone());
        let messages = handle.messages.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            while let Ok(first) = messages.recv().await {
                let mut batch = vec![first];
                while batch.len() < MAX_BATCH
                    && let Ok(next) = messages.try_recv()
                {
                    batch.push(next);
                }
                let done = batch.iter().any(|m| matches!(m, RunMessage::Exited(_)));
                if this
                    .update(cx, |this, cx| this.apply_batch(batch, cx))
                    .is_err()
                    || done
                {
                    break;
                }
            }
        }));
        self.start_ticker(cx);
        cx.notify();
    }

    /// Repaints periodically so the elapsed time in the summary advances.
    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        if self._ticker.is_some() {
            return;
        }
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                let running = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.is_running()
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn apply_batch(&mut self, batch: Vec<RunMessage>, cx: &mut Context<Self>) {
        let follow = self.output_scroll.is_scrolled_to_end().unwrap_or(true);
        let mut output_changed = false;
        let mut exited = None;
        for message in batch {
            match message {
                RunMessage::Output(bytes) => {
                    self.output.push_bytes(&bytes);
                    output_changed = true;
                }
                RunMessage::Event(event) => {
                    self.model.apply(event);
                    self.rows_dirty = true;
                }
                RunMessage::ProtocolError(err) => log::warn!("plugin protocol: {err}"),
                RunMessage::Exited(code) => exited = Some(code),
            }
        }
        if let Some(code) = exited {
            self.interrupted = self.handle.as_ref().is_some_and(|h| h.was_interrupted());
            self.model.finish(code);
            self.handle = None;
            self._kill_timer = None;
            self.rows_dirty = true;
            if self.project.read(cx).settings().runner.focus_failure {
                self.select_first_failure();
            }
            log::info!("run {:?} finished: {}", self.run_args, self.summary().1);
            self.finished(cx);
        }
        let changes = self.model.take_changes();
        if !changes.is_empty()
            && let Some(rootdir) = self.model.rootdir.clone()
        {
            self.project
                .update(cx, |p, cx| p.record_results(&rootdir, changes, cx));
        }
        if output_changed && follow && self.selected == RunModel::ROOT {
            self.output_scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    /// After a run: save it to the history, compare it with the previous
    /// run, notify, and start a pending watch run.
    fn finished(&mut self, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let settings = project.settings().clone();
        let root = project.root().clone();
        if !self.model.is_empty() {
            let label = if self.run_args == self.target.args {
                self.target.label.clone()
            } else {
                format!("{} (partial)", self.base_label())
            };
            let record = RunRecord::from_model(
                self.run_id,
                label,
                self.run_args.clone(),
                self.interrupted,
                &self.model,
            );
            let limit = settings.runner.history_limit as usize;
            let task = cx.background_spawn(async move {
                let history = History::for_project(&root)?;
                let previous = history.previous(&record.args, record.id);
                if let Err(err) = history.save(&record, limit) {
                    log::warn!("cannot save run history: {err:#}");
                }
                previous.map(|prev| compare(&prev, &record))
            });
            let run_id = self.run_id;
            cx.spawn(async move |this, cx| {
                let comparison = task.await;
                this.update(cx, |this, cx| {
                    if this.run_id == run_id {
                        this.comparison = comparison;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        self.notify_finished(&settings, cx);
        if let Some(paths) = self.pending_watch.take() {
            self.files_changed(&paths, cx);
        }
    }

    fn notify_finished(&self, settings: &pytrine_core::Settings, cx: &App) {
        let n = &AppSettings::get(cx).notifications;
        let _ = settings;
        let counts = self.model.counts();
        let failed = counts.get(TestStatus::Failed) + counts.get(TestStatus::Error) > 0
            || self.error.is_some();
        let wanted = match n.when {
            NotifyWhen::Never => false,
            NotifyWhen::Always => true,
            NotifyWhen::Unfocused => cx.active_window().is_none(),
        };
        if !wanted || (n.only_failures && !failed) || self.interrupted {
            return;
        }
        let project = crate::explorer::project_name(self.project.read(cx).root());
        let summary = if failed {
            format!("Tests failed — {project}")
        } else {
            format!("Tests passed — {project}")
        };
        crate::external::desktop_notification(
            summary,
            format!("{}\n{}", self.target.label, self.summary().1),
        );
    }

    fn select_first_failure(&mut self) {
        let first = self
            .model
            .leaves()
            .find(|&ix| self.model.node(ix).status.is_failure());
        if let Some(ix) = first {
            self.select(ix);
            self.refresh_rows();
            if let Some(row) = self.rows.iter().position(|(i, _)| *i == ix) {
                self.tree_scroll.scroll_to_item(row, ScrollStrategy::Center);
            }
        }
    }

    pub fn rerun(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.handle.take() {
            handle.kill();
        }
        self._task = None;
        self.start(cx);
    }

    pub fn rerun_failed(&mut self, cx: &mut Context<Self>) {
        let failed = self.model.failed_nodeids();
        if failed.is_empty() || self.is_running() {
            return;
        }
        self.target = RunTarget {
            label: format!("{} (failed)", self.base_label()),
            args: failed,
        };
        self.rerun(cx);
    }

    fn base_label(&self) -> String {
        self.target.label.trim_end_matches(" (failed)").to_string()
    }

    /// Kills the process tree immediately.
    pub fn kill(&mut self) {
        if let Some(handle) = &self.handle {
            handle.kill();
        }
    }

    /// Interrupts the run; a second call kills it, and so does the kill
    /// timeout from the settings.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = &self.handle {
            handle.stop();
            let timeout = self.project.read(cx).settings().runner.kill_timeout_ms;
            if timeout > 0 && self._kill_timer.is_none() {
                let handle = Arc::downgrade(handle);
                self._kill_timer = Some(cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(timeout))
                        .await;
                    if let Some(handle) = handle.upgrade() {
                        log::info!("run did not stop in {timeout} ms; killing it");
                        handle.kill();
                    }
                }));
            }
            cx.notify();
        }
    }

    fn select(&mut self, ix: usize) {
        if self.selected != ix {
            self.selection = None;
        }
        self.selected = ix;
        self.output_scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// Selects the next (or previous) failed test, expanding its parents
    /// and scrolling the tree to it.
    fn select_failure(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(ix) =
            self.model
                .next_failure(self.selected, forward, self.sort, &self.status_filter)
        else {
            return;
        };
        let mut parent = self.model.node(ix).parent;
        while let Some(p) = parent {
            self.collapsed.remove(&p);
            parent = self.model.node(p).parent;
        }
        self.rows_dirty = true;
        self.select(ix);
        self.refresh_rows();
        if let Some(row) = self.rows.iter().position(|(node, _)| *node == ix) {
            self.tree_scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        cx.notify();
    }

    fn on_tree_filter_event(
        &mut self,
        _: &Entity<SearchBar>,
        event: &SearchBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SearchBarEvent::Changed(query) => {
                self.tree_query = query.trim().to_string();
                self.rows_dirty = true;
                cx.notify();
            }
            SearchBarEvent::Close => {
                if let Some((bar, _)) = &self.tree_filter {
                    bar.update(cx, |b, cx| b.set_query("", window, cx));
                }
                self.tree_query.clear();
                self.rows_dirty = true;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            SearchBarEvent::Navigate { .. } => {}
        }
    }

    /// Opens the find bar above the output (or focuses it when open).
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((bar, _)) = &self.find_bar {
            bar.update(cx, |b, cx| b.focus(window, cx));
            return;
        }
        let bar = cx.new(|cx| SearchBar::new("Find in output", true, window, cx));
        let subscription = cx.subscribe_in(&bar, window, Self::on_find_event);
        if !self.find_query.is_empty() {
            let query = self.find_query.clone();
            bar.update(cx, |b, cx| b.set_query(&query, window, cx));
        }
        bar.update(cx, |b, cx| b.focus(window, cx));
        self.find_bar = Some((bar, subscription));
        self.out_matches_key = None;
        self.refresh_output_matches(true, cx);
        cx.notify();
    }

    /// Moves to the next (or previous) output match; with the find bar
    /// closed, opens it with the last query.
    pub fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_bar.is_none() {
            self.open_find(window, cx);
            // Opening selected the first match.
            if forward || self.out_matches.is_empty() {
                return;
            }
        }
        self.out_current = search_bar::step(self.out_current, self.out_matches.len(), forward);
        self.reveal_output_match(cx);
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
                self.refresh_output_matches(true, cx);
            }
            SearchBarEvent::Navigate { forward } => {
                self.out_current =
                    search_bar::step(self.out_current, self.out_matches.len(), *forward);
                self.reveal_output_match(cx);
            }
            SearchBarEvent::Close => {
                self.find_bar = None;
                self.out_matches = Rc::new(Vec::new());
                self.out_current = None;
                self.out_matches_key = None;
                window.focus(&self.output_focus, cx);
                cx.notify();
            }
        }
    }

    /// Recomputes the find matches when the shown output or the query
    /// changed; with `jump`, selects the first match and scrolls to it.
    fn refresh_output_matches(&mut self, jump: bool, cx: &mut Context<Self>) {
        if self.find_bar.is_none() {
            return;
        }
        let revision = self.detail.as_ref().map_or(0, |d| d.revision);
        let buffer = self.shown_output();
        let key = (
            self.selected,
            revision,
            buffer.lines().len(),
            buffer.dropped_lines(),
            self.find_query.clone(),
        );
        if !jump && self.out_matches_key.as_ref() == Some(&key) {
            return;
        }
        let mut matches = Vec::new();
        if !self.find_query.is_empty() {
            'lines: for (ix, line) in buffer.lines().iter().enumerate() {
                for range in text_search::find_all(&line.text, &self.find_query) {
                    if matches.len() >= MAX_MATCHES {
                        break 'lines;
                    }
                    matches.push((ix, range));
                }
            }
        }
        self.out_matches = Rc::new(matches);
        self.out_matches_key = Some(key);
        if jump
            || self
                .out_current
                .is_some_and(|i| i >= self.out_matches.len())
        {
            self.out_current = (!self.out_matches.is_empty()).then_some(0);
        }
        if jump {
            self.reveal_output_match(cx);
        } else {
            self.report_output_matches(cx);
        }
    }

    fn reveal_output_match(&mut self, cx: &mut Context<Self>) {
        if let Some((line, range)) = self.out_current.and_then(|i| self.out_matches.get(i)) {
            let row = self.out_row_of(*line, range.start);
            self.output_scroll
                .scroll_to_item(row, ScrollStrategy::Center);
        }
        self.report_output_matches(cx);
        cx.notify();
    }

    fn report_output_matches(&self, cx: &mut Context<Self>) {
        if let Some((bar, _)) = &self.find_bar {
            let (current, total) = (self.out_current, self.out_matches.len());
            bar.update(cx, |b, cx| b.set_matches(current, total, cx));
        }
    }

    fn toggle(&mut self, ix: usize) {
        if !self.collapsed.remove(&ix) {
            self.collapsed.insert(ix);
        }
        self.rows_dirty = true;
    }

    fn set_all_collapsed(&mut self, collapsed: bool) {
        self.collapsed.clear();
        if collapsed {
            for ix in 1..self.model.len() {
                if !self.model.node(ix).children.is_empty() {
                    self.collapsed.insert(ix);
                }
            }
        }
        self.rows_dirty = true;
    }

    fn refresh_rows(&mut self) {
        if !self.rows_dirty {
            return;
        }
        let status_filter = self.status_filter;
        // A name filter shows every match expanded.
        let keep = (!self.tree_query.is_empty()).then(|| {
            let query = &self.tree_query;
            self.model
                .filter_matches(|node| text_search::contains(&node.name, query))
        });
        self.rows = self.model.visible_rows(
            self.sort,
            |ix| keep.is_none() && self.collapsed.contains(&ix),
            |ix, node| keep.as_ref().is_none_or(|k| k[ix]) && status_filter.shows_node(node),
        );
        self.rows_dirty = false;
    }

    /// Absolute path of a path reported relative to the pytest rootdir.
    fn resolve(&self, path: &str, cx: &App) -> Option<PathBuf> {
        let p = PathBuf::from(path);
        if p.is_absolute() {
            return p.exists().then_some(p);
        }
        let project_root = self.project.read(cx).root().clone();
        [self.model.rootdir.clone(), Some(project_root)]
            .into_iter()
            .flatten()
            .map(|root| root.join(&p))
            .find(|p| p.exists())
    }

    fn open_node_source(&mut self, ix: usize, cx: &mut Context<Self>) {
        let node = self.model.node(ix);
        let location = node.location.clone().or_else(|| match node.kind {
            NodeKind::Module => Some((node.nodeid.clone(), 0)),
            _ => None,
        });
        if let Some((path, line)) = location
            && let Some(path) = self.resolve(&path, cx)
        {
            cx.emit(RunViewEvent::OpenLocation { path, line });
        }
    }

    /// Source location of a node: (absolute path, zero-based line).
    /// File of the selected test or module, if one is selected.
    pub fn selected_path(&self, cx: &App) -> Option<PathBuf> {
        if self.selected == RunModel::ROOT {
            return None;
        }
        self.node_location(self.selected, cx).map(|(path, _)| path)
    }

    fn node_location(&self, ix: usize, cx: &App) -> Option<(PathBuf, usize)> {
        let node = self.model.node(ix);
        let (path, line) = node.location.clone().or_else(|| match node.kind {
            NodeKind::Module => Some((node.nodeid.clone(), 0)),
            _ => None,
        })?;
        Some((self.resolve(&path, cx)?, line))
    }

    fn open_node_external(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((path, line)) = self.node_location(ix, cx) {
            let command = self
                .project
                .read(cx)
                .settings()
                .editor
                .external_editor
                .clone();
            crate::external::open_in_editor(&command, &path, line + 1, window, cx);
        }
    }

    /// Opens the selected test (or the first failure) externally.
    pub fn open_selected_external(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ix = if self.selected != RunModel::ROOT {
            Some(self.selected)
        } else {
            self.model
                .leaves()
                .find(|&ix| self.model.node(ix).status.is_failure())
        };
        match ix.and_then(|ix| self.node_location(ix, cx)) {
            Some((path, line)) => {
                let command = self
                    .project
                    .read(cx)
                    .settings()
                    .editor
                    .external_editor
                    .clone();
                crate::external::open_in_editor(&command, &path, line + 1, window, cx);
                true
            }
            None => false,
        }
    }

    fn run_node(&mut self, ix: usize, cx: &mut Context<Self>) {
        let node = self.model.node(ix);
        if ix == RunModel::ROOT {
            self.rerun(cx);
            return;
        }
        let target = RunTarget {
            label: node.nodeid.clone(),
            args: vec![node.nodeid.clone()],
        };
        self.project.update(cx, |p, cx| p.request_run(target, cx));
    }

    // -- output ------------------------------------------------------------

    fn ensure_detail(&mut self) {
        let ix = self.selected;
        if ix == RunModel::ROOT || !self.model.node(ix).is_leaf() {
            self.detail = None;
            return;
        }
        if self
            .detail
            .as_ref()
            .is_some_and(|d| d.node == ix && d.revision == self.model.revision)
        {
            return;
        }
        let buffer = compose_detail(self.model.node(ix));
        self.detail = Some(Detail {
            node: ix,
            revision: self.model.revision,
            buffer,
        });
    }

    fn shown_output(&self) -> &OutputBuffer {
        match &self.detail {
            Some(d) => &d.buffer,
            None => &self.output,
        }
    }

    fn output_line(&self, ix: usize) -> Option<&str> {
        self.shown_output().lines().get(ix).map(|l| l.text.as_str())
    }

    pub fn toggle_soft_wrap(&mut self, cx: &mut Context<Self>) {
        self.soft_wrap = !self.soft_wrap;
        self.out_wrap_key = None;
        cx.notify();
    }

    /// Brings the wrapped rows up to date with the shown output.
    fn refresh_output_wrap(&mut self, window: &Window, cx: &App) {
        if !self.soft_wrap {
            return;
        }
        let metrics = cx.app_theme().metrics.clone();
        // Row padding (px_3) on both sides and the scrollbar.
        let width = (self.out_width.get() - px(24.) - px(16.)).max(px(0.));
        let columns = wrap::columns(width, &metrics.mono_font, metrics.mono_size, window);
        let revision = self.detail.as_ref().map_or(0, |d| d.revision);
        let mut wrapped = std::mem::take(&mut self.out_wrapped);
        let buffer = self.shown_output();
        let key = (self.run_id, self.selected, revision, buffer.dropped_lines());
        let changed = self.out_wrap_key != Some(key);
        let lines = buffer.lines();
        wrapped.update(lines.len(), columns, |i| lines[i].text.as_str(), changed);
        self.out_wrapped = wrapped;
        self.out_wrap_key = Some(key);
    }

    /// Visual rows of the output.
    fn out_row_count(&self) -> usize {
        if self.soft_wrap {
            self.out_wrapped.len()
        } else {
            self.shown_output().lines().len()
        }
    }

    /// The visual row showing byte `col` of output line `line`.
    fn out_row_of(&self, line: usize, col: usize) -> usize {
        if self.soft_wrap {
            self.out_wrapped.row_of(line, col)
        } else {
            line
        }
    }

    /// The output line and byte range shown in visual row `row`.
    fn out_segment(&self, row: usize) -> Option<(usize, Range<usize>)> {
        if self.soft_wrap {
            self.out_wrapped.row(row).map(|r| (r.line, r.range()))
        } else {
            Some((row, 0..self.output_line(row)?.len()))
        }
    }

    /// Text position under the mouse in visual row `row`.
    fn hit(&self, row: usize, position: Point<Pixels>) -> TextPos {
        let Some((line, segment)) = self.out_segment(row) else {
            return TextPos::default();
        };
        let col = self
            .line_layouts
            .get(&row)
            .map(|layout| match layout.index_for_position(position) {
                Ok(i) | Err(i) => i,
            })
            .unwrap_or(0);
        TextPos::new(line, segment.start + col)
    }

    fn output_mouse_down(
        &mut self,
        ix: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.output_focus, cx);
        let pos = self.hit(ix, event.position);
        let text = self.output_line(pos.line).unwrap_or_default().to_string();
        self.selection = Some(match event.click_count {
            2 => Selection::word(pos.line, &text, pos.col),
            n if n >= 3 => Selection::line(pos.line),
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

    /// Paths of the source link at `position` in visual row `row`, if any.
    fn link_at(&self, row: usize, position: Point<Pixels>, cx: &App) -> Option<LinkPaths> {
        let (line, segment) = self.out_segment(row)?;
        let text = self.output_line(line)?;
        let layout = self.line_layouts.get(&row)?;
        let col = segment.start + layout.index_for_position(position).ok()?;
        let link = find_links(text)
            .into_iter()
            .find(|l| l.range.contains(&col))?;
        let absolute = self.resolve(&link.path, cx).or_else(|| {
            let p = PathBuf::from(&link.path);
            p.is_absolute().then_some(p)
        });
        let root = self.project.read(cx).root();
        let relative = absolute
            .as_ref()
            .and_then(|a| a.strip_prefix(root).ok())
            .map(|r| r.display().to_string())
            .unwrap_or(link.path);
        Some(LinkPaths { relative, absolute })
    }

    fn output_mouse_move(&mut self, ix: usize, event: &MouseMoveEvent, cx: &mut Context<Self>) {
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

    fn selected_text(&self) -> Option<String> {
        let sel = self.selection.filter(|s| !s.is_empty())?;
        Some(sel.text(|ix| self.output_line(ix)))
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn copy_all(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.shown_output().text()));
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let lines = self.shown_output().lines();
        if let Some(last) = lines.last() {
            self.selection = Some(Selection {
                anchor: TextPos::new(0, 0),
                head: TextPos::new(lines.len() - 1, last.text.len()),
            });
            cx.notify();
        }
    }

    fn render_output_line(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.app_theme().clone();
        let Some((ix, segment)) = self.out_segment(row) else {
            return div().into_any_element();
        };
        let Some(line) = self.shown_output().lines().get(ix).cloned() else {
            return div().into_any_element();
        };
        let links = find_links(&line.text);
        let selected = self.selection.and_then(|s| s.range_in_line(ix, &line.text));
        let highlights = line_highlights(&line, &links, selected, &theme);
        let highlights = if self.out_matches.is_empty() {
            highlights
        } else {
            let (match_bg, current_bg) = search_bar::match_colors(&theme.colors);
            let first = self.out_matches.partition_point(|(l, _)| *l < ix);
            let line_matches: Vec<(Range<usize>, Hsla)> = self.out_matches[first..]
                .iter()
                .enumerate()
                .take_while(|(_, (l, _))| *l == ix)
                .map(|(i, (_, r))| {
                    let current = self.out_current == Some(first + i);
                    (r.clone(), if current { current_bg } else { match_bg })
                })
                .collect();
            search_bar::overlay_matches(&line.text, highlights, &line_matches)
        };
        let highlights = wrap::clip(&highlights, &segment);
        // Links cut by a row break stay clickable on each part.
        let links: Vec<_> = links
            .into_iter()
            .filter_map(|mut l| {
                let start = l.range.start.max(segment.start);
                let end = l.range.end.min(segment.end);
                (start < end).then(|| {
                    l.range = start - segment.start..end - segment.start;
                    l
                })
            })
            .collect();
        let text = SharedString::from(line.text[segment].to_string());
        let styled = StyledText::new(text).with_highlights(highlights);
        self.line_layouts.insert(row, styled.layout().clone());
        let _ = window;
        let ix = row;
        let row = div()
            .id(("out-row", ix))
            .h(cx.app_theme().metrics.mono_line)
            .min_w_full()
            .flex()
            .items_center()
            .whitespace_nowrap()
            .px_3()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.output_mouse_down(ix, event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.context_link = this.link_at(ix, event.position, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                this.output_mouse_move(ix, event, cx)
            }));
        if links.is_empty() {
            return row.child(styled).into_any_element();
        }
        let ranges: Vec<Range<usize>> = links.iter().map(|l| l.range.clone()).collect();
        let view = cx.entity().downgrade();
        row.child(
            InteractiveText::new(("out", ix), styled).on_click(ranges, move |i, _, cx| {
                let link = links[i].clone();
                view.update(cx, |this, cx| {
                    if this.suppress_link_click {
                        return;
                    }
                    if let Some(path) = this.resolve(&link.path, cx) {
                        cx.emit(RunViewEvent::OpenLocation {
                            path,
                            line: link.line.saturating_sub(1),
                        });
                    }
                })
                .ok();
            }),
        )
        .into_any_element()
    }

    // -- tree --------------------------------------------------------------

    fn render_row(&mut self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.app_theme().colors;
        let Some(&(ix, depth)) = self.rows.get(row) else {
            return div().into_any_element();
        };
        let node = self.model.node(ix);
        let has_children = !node.children.is_empty();
        let collapsed = self.collapsed.contains(&ix);
        let status = node.display_status();
        let selected = self.selected == ix;
        let finished = node.counts.finished() > 0 || (node.is_leaf() && status.is_finished());
        let duration: Option<SharedString> = (finished
            && AppSettings::get(cx).appearance.show_durations)
            .then(|| duration_text(node.duration, cx).into());
        let name: SharedString = node.name.clone().into();
        let running = self.model.running_nodes().contains(&ix);

        let chevron =
            div()
                .w(px(16.))
                .flex_none()
                .flex()
                .justify_center()
                .when(has_children, |d| {
                    d.child(
                        div()
                            .id(("chevron", ix))
                            .child(
                                Icon::new(if collapsed {
                                    IconName::ChevronRight
                                } else {
                                    IconName::ChevronDown
                                })
                                .xsmall()
                                .text_color(colors.text_muted),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle(ix);
                                cx.notify();
                            })),
                    )
                });

        div()
            .id(("row", ix))
            .h(cx.app_theme().metrics.row)
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .pl(px(6. + 14. * depth as f32))
            .pr_2()
            .text_sm()
            .whitespace_nowrap()
            .cursor_pointer()
            .when(selected, |d| d.bg(colors.selection))
            .when(!selected, |d| d.hover(|s| s.bg(colors.hover)))
            .when(running, |d| d.font_weight(FontWeight::SEMIBOLD))
            .child(chevron)
            .child(
                div()
                    .flex_none()
                    .child(status_icon(("status", ix), status, &colors)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(colors.text)
                    .child(name),
            )
            .when_some(duration, |d, text| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(colors.text_muted)
                        .child(text),
                )
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    if has_children {
                        this.toggle(ix);
                    } else {
                        this.open_node_source(ix, cx);
                    }
                } else {
                    this.select(ix);
                }
                cx.notify();
            }))
            .context_menu({
                let view = cx.entity().downgrade();
                let nodeid = node.nodeid.clone();
                move |menu, _, _| {
                    let (run, open) = (view.clone(), view.clone());
                    let nodeid = nodeid.clone();
                    menu.item(
                        PopupMenuItem::new("Run")
                            .icon(Icon::new(IconName::Play))
                            .on_click(move |_, _, cx| {
                                run.update(cx, |this, cx| this.run_node(ix, cx)).ok();
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Jump to source").on_click(move |_, _, cx| {
                            open.update(cx, |this, cx| this.open_node_source(ix, cx))
                                .ok();
                        }),
                    )
                    .item(
                        PopupMenuItem::new("Open in external editor")
                            .icon(Icon::new(ExtraIcon::SquareArrowOutUpRight))
                            .on_click({
                                let view = view.clone();
                                move |_, window, cx| {
                                    view.update(cx, |this, cx| {
                                        this.open_node_external(ix, window, cx)
                                    })
                                    .ok();
                                }
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Copy pytest node id")
                            .icon(Icon::new(IconName::Copy))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(nodeid.clone()))
                            }),
                    )
                }
            })
            .into_any_element()
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let commands = self.commands();
        let running = commands.can_stop;
        let has_failed = commands.can_rerun_failed;
        let has_failures = self.model.counts().failures() > 0;
        let sep = || div().w(px(1.)).h(px(16.)).mx_1().bg(colors.border);
        let labels = AppSettings::get(cx).appearance.toolbar_labels;
        // Labelled button text, or none when the toolbar shows icons only.
        let label = |text: &'static str| labels.then_some(text);
        div()
            .id("run-toolbar")
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap_0p5()
            .h(px(34.))
            .px_1()
            .bg(colors.bar)
            .border_b_1()
            .border_color(colors.border)
            .context_menu(move |menu, _, _| {
                menu.item(
                    PopupMenuItem::new("Show labels")
                        .checked(labels)
                        .on_click(move |_, _, cx| set_toolbar_labels(!labels, cx)),
                )
            })
            .child(
                Button::new("rerun")
                    .ghost()
                    .small()
                    .icon(Icon::new(ExtraIcon::RotateCcw).text_color(colors.status_passed))
                    .when_some(label("Rerun"), |b, l| b.label(l))
                    .tooltip("Rerun (Shift+F10)")
                    .on_click(cx.listener(|this, _, _, cx| this.rerun(cx))),
            )
            .child(
                Button::new("rerun-failed")
                    .ghost()
                    .small()
                    .icon(Icon::new(ExtraIcon::RotateCcw).text_color(colors.status_failed))
                    .when_some(label("Rerun failed"), |b, l| b.label(l))
                    .tooltip("Rerun failed tests")
                    .disabled(!has_failed)
                    .on_click(cx.listener(|this, _, _, cx| this.rerun_failed(cx))),
            )
            .child(
                Button::new("stop")
                    .ghost()
                    .small()
                    .icon(Icon::new(ExtraIcon::Square).text_color(if running {
                        colors.status_failed
                    } else {
                        colors.text_muted
                    }))
                    .when_some(label("Stop"), |b, l| b.label(l))
                    .tooltip("Stop (click again to kill)")
                    .disabled(!running)
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
            )
            .child(sep())
            .child(
                Button::new("watch")
                    .ghost()
                    .small()
                    .icon(Icon::new(ExtraIcon::Eye).text_color(if self.watch {
                        colors.accent
                    } else {
                        colors.text_muted
                    }))
                    .selected(self.watch)
                    .when_some(label("Watch"), |b, l| b.label(l))
                    .tooltip("Watch mode: run again when Python files change")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_watch(cx))),
            )
            .when(self.watch, |d| {
                let label = match self.watch_mode {
                    WatchMode::All => "all tests",
                    WatchMode::Failed => "failed tests",
                    WatchMode::Changed => "changed files",
                };
                let view = cx.entity().downgrade();
                let current = self.watch_mode;
                d.child(
                    Button::new("watch-mode")
                        .ghost()
                        .small()
                        .label(format!("Rerun: {label}"))
                        .text_color(colors.text_muted)
                        .tooltip("What watch mode runs after a change")
                        .dropdown_menu(move |mut menu, _, _| {
                            for (mode, text) in [
                                (WatchMode::All, "All tests of this run"),
                                (WatchMode::Failed, "Failed tests (all when none failed)"),
                                (WatchMode::Changed, "Tests in changed files"),
                            ] {
                                let view = view.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(text).checked(mode == current).on_click(
                                        move |_, _, cx| {
                                            view.update(cx, |this, cx| {
                                                this.watch_mode = mode;
                                                cx.notify();
                                            })
                                            .ok();
                                        },
                                    ),
                                );
                            }
                            menu
                        }),
                )
            })
            .child(
                Button::new("history")
                    .ghost()
                    .small()
                    .icon(Icon::new(ExtraIcon::ClockFading).text_color(colors.text_muted))
                    .when_some(label("History"), |b, l| b.label(l))
                    .tooltip("Run history")
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.emit(RunViewEvent::ShowHistory {
                            run_id: this.run_id,
                        })
                    })),
            )
            .child(sep())
            .child(
                Button::new("show-passed")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Check).text_color(colors.status_passed))
                    .selected(self.status_filter.passed)
                    .when_some(label("Passed"), |b, l| b.label(l))
                    .tooltip("Show passed tests")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let show = !this.status_filter.passed;
                        this.set_status_shown(TestStatus::Passed, show, cx);
                    })),
            )
            .child(self.render_status_filter(cx))
            .child(self.render_sort(cx))
            .child(sep())
            .child(
                Button::new("prev-failure")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowUp)
                    .when_some(label("Previous failure"), |b, l| b.label(l))
                    .tooltip("Previous failed test")
                    .disabled(!has_failures)
                    .on_click(cx.listener(|this, _, _, cx| this.select_failure(false, cx))),
            )
            .child(
                Button::new("next-failure")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowDown)
                    .when_some(label("Next failure"), |b, l| b.label(l))
                    .tooltip("Next failed test")
                    .disabled(!has_failures)
                    .on_click(cx.listener(|this, _, _, cx| this.select_failure(true, cx))),
            )
            .child(sep())
            .child(
                Button::new("expand-all")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronsUpDown)
                    .when_some(label("Expand all"), |b, l| b.label(l))
                    .tooltip("Expand all")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_all_collapsed(false);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("collapse-all")
                    .ghost()
                    .small()
                    .icon(Icon::new(ExtraIcon::ChevronsDownUp))
                    .when_some(label("Collapse all"), |b, l| b.label(l))
                    .tooltip("Collapse all")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_all_collapsed(true);
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .when_some(self.render_workers(cx), |d, workers| d.child(workers))
            .when_some(self.request.as_ref(), |d, req| {
                let command = req.shell_command();
                d.child(
                    Button::new("copy-command")
                        .ghost()
                        .small()
                        .icon(IconName::Copy)
                        .when_some(label("Copy command"), |b, l| b.label(l))
                        .tooltip("Copy as shell command")
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(command.clone()))
                        }),
                )
            })
    }

    /// Shows or hides tests with `status` in the result tree.
    fn set_status_shown(&mut self, status: TestStatus, show: bool, cx: &mut Context<Self>) {
        self.status_filter.set(status, show);
        self.rows_dirty = true;
        cx.notify();
    }

    /// Orders the result tree's siblings by `sort`.
    fn set_sort(&mut self, sort: TreeSort, cx: &mut Context<Self>) {
        self.sort = sort;
        self.rows_dirty = true;
        cx.notify();
    }

    /// Menu choosing which outcomes the result tree shows, with counts.
    fn render_status_filter(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.app_theme().colors;
        let filtered = !self.status_filter.shows_all();
        let label = AppSettings::get(cx)
            .appearance
            .toolbar_labels
            .then_some("Filter");
        let filter = self.status_filter;
        let counts = self.model.counts();
        let view = cx.entity().downgrade();
        Button::new("status-filter")
            .ghost()
            .small()
            .icon(Icon::new(ExtraIcon::ListFilter).text_color(if filtered {
                colors.accent
            } else {
                colors.text_muted
            }))
            .selected(filtered)
            .when_some(label, |b, l| b.label(l))
            .tooltip("Show tests by outcome")
            .dropdown_menu(move |mut menu, _, _| {
                for status in StatusFilter::STATUSES {
                    let shown = filter.shows(status);
                    let view = view.clone();
                    let text = format!("{} ({})", status_menu_label(status), counts.get(status));
                    menu = menu.item(PopupMenuItem::new(text).checked(shown).on_click(
                        move |_, _, cx| {
                            view.update(cx, |this, cx| this.set_status_shown(status, !shown, cx))
                                .ok();
                        },
                    ));
                }
                let view = view.clone();
                menu.separator().item(
                    PopupMenuItem::new("Show all")
                        .disabled(filter.shows_all())
                        .on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| {
                                this.status_filter = StatusFilter::default();
                                this.rows_dirty = true;
                                cx.notify();
                            })
                            .ok();
                        }),
                )
            })
    }

    /// Menu choosing the order of the result tree.
    fn render_sort(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.app_theme().colors;
        let sorted = self.sort != TreeSort::Natural;
        let label = AppSettings::get(cx)
            .appearance
            .toolbar_labels
            .then_some("Sort");
        let current = self.sort;
        let view = cx.entity().downgrade();
        Button::new("tree-sort")
            .ghost()
            .small()
            .icon(
                Icon::new(ExtraIcon::ArrowDownWideNarrow).text_color(if sorted {
                    colors.accent
                } else {
                    colors.text_muted
                }),
            )
            .selected(sorted)
            .when_some(label, |b, l| b.label(l))
            .tooltip("Sort the result tree")
            .dropdown_menu(move |mut menu, _, _| {
                for (sort, text) in [
                    (TreeSort::Natural, "Collection order"),
                    (TreeSort::Name, "Name"),
                    (TreeSort::Duration, "Duration (slowest first)"),
                    (TreeSort::Status, "Status (failures first)"),
                ] {
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(text).checked(sort == current).on_click(
                        move |_, _, cx| {
                            view.update(cx, |this, cx| this.set_sort(sort, cx)).ok();
                        },
                    ));
                }
                menu
            })
    }

    /// Worker count picker, shown when the interpreter has pytest-xdist.
    fn render_workers(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let project = self.project.read(cx);
        let xdist = project.interpreter()?.xdist_version.clone()?;
        let current = project.workers();
        let colors = cx.app_theme().colors;
        let menu_project = self.project.clone();
        Some(
            Button::new("workers")
                .ghost()
                .small()
                .label(format!("Workers: {current}"))
                .text_color(colors.text_muted)
                .tooltip(format!(
                    "pytest-xdist {xdist} workers (-n) — applies to the next run"
                ))
                .dropdown_menu(move |mut menu, _, cx| {
                    let current = menu_project.read(cx).workers();
                    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
                    for workers in Workers::choices(cpus, current) {
                        let label = match workers {
                            Workers::Auto => format!("auto ({cpus} CPUs)"),
                            Workers::Off => "off (no xdist)".to_string(),
                            Workers::Count(n) => n.to_string(),
                        };
                        let p = menu_project.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .checked(workers == current)
                                .on_click(move |_, _, cx| {
                                    p.update(cx, |p, cx| p.set_workers(workers, cx))
                                }),
                        );
                    }
                    menu
                }),
        )
    }

    fn summary(&self) -> (TestStatus, String) {
        if let Some(err) = &self.error {
            return (TestStatus::Error, err.to_string());
        }
        let counts = self.model.counts();
        let total = counts.total();
        let duration = format_duration(if self.is_running() {
            self.started.elapsed().as_secs_f64()
        } else {
            self.model.duration()
        });
        if self.syncing {
            return (TestStatus::Running, "Syncing environment (uv sync)…".into());
        }
        if self.waiting_for_interpreter {
            return (TestStatus::Running, "Detecting Python interpreter…".into());
        }
        if self.is_running() {
            return match self.model.state {
                RunState::Starting => (TestStatus::Running, "Starting pytest…".into()),
                _ if total == 0 => (TestStatus::Running, "Collecting tests…".into()),
                _ => (
                    TestStatus::Running,
                    format!("Running… {} / {total}", counts.finished()),
                ),
            };
        }
        let exit_code = match self.model.state {
            RunState::Finished { exit_code } => exit_code,
            _ => None,
        };
        if total == 0 {
            let text = match (self.model.exitstatus, exit_code) {
                (Some(5), _) => "No tests were found".to_string(),
                (None, Some(code)) if code != 0 => {
                    format!("pytest exited with code {code} — see the output")
                }
                (None, None) => "pytest was terminated".to_string(),
                _ => "No tests ran".to_string(),
            };
            return (TestStatus::Error, text);
        }
        let mut parts = Vec::new();
        for (status, label) in [
            (TestStatus::Failed, "failed"),
            (TestStatus::Error, "error"),
            (TestStatus::Passed, "passed"),
            (TestStatus::Skipped, "skipped"),
            (TestStatus::XFailed, "xfailed"),
            (TestStatus::XPassed, "xpassed"),
            (TestStatus::NotRun, "not run"),
        ] {
            let n = counts.get(status);
            if n > 0 {
                let plural = if status == TestStatus::Error && n > 1 {
                    "s"
                } else {
                    ""
                };
                parts.push(format!("{n} {label}{plural}"));
            }
        }
        let prefix = if self.interrupted { "Stopped: " } else { "" };
        let tests = if total == 1 { "test" } else { "tests" };
        (
            counts.aggregate(),
            format!(
                "{prefix}{} — {total} {tests} total, {duration}",
                parts.join(", ")
            ),
        )
    }

    /// `vs previous run: 2 new failures, 1 fixed`.
    fn comparison_text(&self) -> Option<String> {
        let c = self.comparison.as_ref().filter(|_| !self.is_running())?;
        let mut parts = Vec::new();
        let plural =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        if !c.newly_failed.is_empty() {
            parts.push(plural(c.newly_failed.len(), "new failure", "new failures"));
        }
        if !c.fixed.is_empty() {
            parts.push(format!("{} fixed", c.fixed.len()));
        }
        if !c.added.is_empty() {
            parts.push(plural(c.added.len(), "new test", "new tests"));
        }
        if !c.removed.is_empty() {
            parts.push(plural(c.removed.len(), "test gone", "tests gone"));
        }
        if parts.is_empty() {
            return Some("· same as the previous run".into());
        }
        Some(format!("· vs previous run: {}", parts.join(", ")))
    }

    fn render_summary(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let (status, text) = self.summary();
        let counts = self.model.counts();
        let total = counts.total().max(1) as f32;
        let fraction = if self.is_running() {
            counts.finished() as f32 / total
        } else if counts.total() > 0 {
            1.0
        } else {
            0.0
        };
        let bar_color = if counts.failures() > 0 || self.error.is_some() {
            colors.status_failed
        } else if self.is_running() {
            colors.status_running
        } else {
            colors.status_passed
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(28.))
                    .px_3()
                    .text_sm()
                    .text_color(colors.text)
                    .child(status_icon("summary-status", status, &colors))
                    .child(text)
                    .when_some(self.comparison_text(), |d, text| {
                        d.child(div().text_color(colors.text_muted).child(text))
                    }),
            )
            .child(
                div()
                    .h(px(2.))
                    .w_full()
                    .bg(colors.progress_track)
                    .child(div().h_full().w(relative(fraction)).bg(bar_color)),
            )
    }
}

/// Builds the output shown for a single test.
fn compose_detail(node: &ResultNode) -> OutputBuffer {
    let mut b = OutputBuffer::default();
    let status = node.display_status();
    b.push_str(&format!("\x1b[1m{}\x1b[0m\n", node.nodeid));
    let mut meta = vec![status_label(status).to_string()];
    if status.is_finished() {
        meta.push(format_duration(node.duration));
    }
    if let Some((path, line)) = &node.location {
        meta.push(format!("{path}:{}", line + 1));
    }
    b.push_str(&format!("\x1b[2m{}\x1b[0m\n\n", meta.join("  ·  ")));
    if let Some(err) = &node.collect_error {
        b.push_str("\x1b[31mCollection error\x1b[0m\n");
        b.push_str(err);
        b.push_str("\n");
    }
    let Some(report) = &node.report else {
        if node.collect_error.is_none() {
            b.push_str("\x1b[2mNo output (test has not run).\x1b[0m\n");
        }
        return b;
    };
    if !report.longrepr.is_empty() {
        let color = if status.is_failure() { "31" } else { "33" };
        b.push_str(&format!("\x1b[{color}m"));
        b.push_str(&report.longrepr);
        b.push_str("\x1b[0m\n\n");
    }
    for (title, text) in [
        ("Captured stdout", &report.stdout),
        ("Captured stderr", &report.stderr),
        ("Captured log", &report.log),
    ] {
        if !text.is_empty() {
            b.push_str(&format!("\x1b[2m───── {title} ─────\x1b[0m\n"));
            b.push_str(text);
            if !text.ends_with('\n') {
                b.push_str("\n");
            }
        }
    }
    if report.longrepr.is_empty()
        && report.stdout.is_empty()
        && report.stderr.is_empty()
        && report.log.is_empty()
    {
        b.push_str("\x1b[2mNo captured output.\x1b[0m\n");
    }
    b
}

/// A source link's path relative to the project root (as written when it
/// lies outside the project) and its absolute path, if known.
#[derive(Clone)]
struct LinkPaths {
    relative: String,
    absolute: Option<PathBuf>,
}

/// ANSI highlights with clickable links overlaid (sorted, non-overlapping).
fn line_highlights(
    line: &StyledLine,
    links: &[pytrine_runner::SourceLink],
    selected: Option<Range<usize>>,
    theme: &Theme,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut cuts: Vec<usize> = vec![0, line.text.len()];
    if let Some(r) = &selected {
        cuts.extend([r.start, r.end]);
    }
    for (r, _) in &line.spans {
        cuts.extend([r.start, r.end]);
    }
    for l in links {
        cuts.extend([l.range.start, l.range.end]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b || !line.text.is_char_boundary(a) || !line.text.is_char_boundary(b) {
            continue;
        }
        let ansi = line.spans.iter().find(|(r, _)| r.start <= a && b <= r.end);
        let is_link = links.iter().any(|l| l.range.start <= a && b <= l.range.end);
        let is_selected = selected
            .as_ref()
            .is_some_and(|r| r.start <= a && b <= r.end);
        if ansi.is_none() && !is_link && !is_selected {
            continue;
        }
        let mut style = ansi
            .map(|(_, s)| ansi_highlight(s, theme))
            .unwrap_or_default();
        if is_link {
            style.color = Some(theme.colors.link);
            style.underline = Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            });
        }
        if is_selected {
            style.background_color = Some(theme.colors.text_selection);
        }
        out.push((a..b, style));
    }
    out
}

impl Drop for RunView {
    fn drop(&mut self) {
        // Do not leave pytest running when its tab goes away.
        self.kill();
    }
}

impl Focusable for RunView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RunView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let theme = cx.app_theme().clone();
        let metrics = cx.app_theme().metrics.clone();
        let mono = metrics.mono_font.clone();
        if self.tree_filter.is_none() {
            let bar = cx.new(|cx| SearchBar::new("Filter tests by name", false, window, cx));
            let subscription = cx.subscribe_in(&bar, window, Self::on_tree_filter_event);
            if !self.tree_query.is_empty() {
                let query = self.tree_query.clone();
                bar.update(cx, |b, cx| b.set_query(&query, window, cx));
            }
            self.tree_filter = Some((bar, subscription));
        }
        self.refresh_rows();
        self.ensure_detail();
        self.refresh_output_matches(false, cx);

        let row_count = self.rows.len();
        let tree_list = div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                uniform_list(
                    "results",
                    row_count,
                    cx.processor(|this, range: Range<usize>, _window, cx| {
                        range.map(|row| this.render_row(row, cx)).collect()
                    }),
                )
                .track_scroll(&self.tree_scroll)
                .size_full(),
            )
            .vertical_scrollbar(&self.tree_scroll);
        let tree = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.surface)
            .when_some(self.tree_filter.as_ref(), |d, (bar, _)| {
                d.child(bar.clone())
            })
            .child(tree_list);

        self.refresh_output_wrap(window, cx);
        let line_count = self.out_row_count();
        self.line_layouts.clear();
        let has_selection = self.selection.is_some_and(|s| !s.is_empty());
        let soft_wrap = self.soft_wrap;
        let menu_view = cx.entity().downgrade();
        let output = div()
            .id("output")
            .key_context(TEXT_CONTEXT)
            .track_focus(&self.output_focus)
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| this.copy_selection(cx)))
            .on_action(cx.listener(|this, _: &SelectAllText, _, cx| this.select_all(cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            // Before the rows' handlers: a right click off a link has none.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                this.context_link = None;
                this.suppress_link_click = event.button != MouseButton::Left;
            }))
            .cursor(CursorStyle::IBeam)
            .size_full()
            .relative()
            .bg(colors.editor_background)
            .font_family(mono)
            .text_size(metrics.mono_size)
            .text_color(theme.terminal.foreground)
            .child(wrap::width_probe(self.out_width.clone()))
            .child(
                uniform_list(
                    "output",
                    line_count,
                    cx.processor(|this, range: Range<usize>, window, cx| {
                        range
                            .map(|ix| this.render_output_line(ix, window, cx))
                            .collect()
                    }),
                )
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .track_scroll(&self.output_scroll)
                .size_full()
                .py_1(),
            )
            .vertical_scrollbar(&self.output_scroll)
            .context_menu(move |mut menu, _, cx| {
                let link = menu_view
                    .upgrade()
                    .and_then(|view| view.read(cx).context_link.clone());
                if let Some(link) = link {
                    let relative = link.relative.clone();
                    let absolute = link.absolute.map(|p| p.display().to_string());
                    menu = menu
                        .item(
                            PopupMenuItem::new("Copy path")
                                .icon(Icon::new(IconName::Copy))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        relative.clone(),
                                    ))
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Copy path from system root")
                                .disabled(absolute.is_none())
                                .on_click(move |_, _, cx| {
                                    if let Some(path) = &absolute {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            path.clone(),
                                        ))
                                    }
                                }),
                        )
                        .separator();
                }
                let (copy, all, select) = (menu_view.clone(), menu_view.clone(), menu_view.clone());
                let wrap_view = menu_view.clone();
                menu.item(
                    PopupMenuItem::new("Copy")
                        .icon(Icon::new(IconName::Copy))
                        .disabled(!has_selection)
                        .on_click(move |_, _, cx| {
                            copy.update(cx, |this, cx| this.copy_selection(cx)).ok();
                        }),
                )
                .item(PopupMenuItem::new("Copy all").on_click(move |_, _, cx| {
                    all.update(cx, |this, cx| this.copy_all(cx)).ok();
                }))
                .separator()
                .item(PopupMenuItem::new("Select all").on_click(move |_, _, cx| {
                    select.update(cx, |this, cx| this.select_all(cx)).ok();
                }))
                .separator()
                .item(PopupMenuItem::new("Soft wrap").checked(soft_wrap).on_click(
                    move |_, _, cx| {
                        wrap_view
                            .update(cx, |this, cx| this.toggle_soft_wrap(cx))
                            .ok();
                    },
                ))
            });

        let right = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_summary(cx))
            .when_some(self.find_bar.as_ref(), |d, (bar, _)| d.child(bar.clone()))
            .child(div().flex_1().min_h_0().child(output));

        let tree_width = self.project.read(cx).panel_widths().run_tree;
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_toolbar(cx))
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("run-split")
                        .on_resize({
                            let project = self.project.clone();
                            move |state, _, cx| {
                                let Some(width) = state.read(cx).sizes().first().copied() else {
                                    return;
                                };
                                project.update(cx, |p, cx| {
                                    let mut widths = p.panel_widths();
                                    widths.run_tree = f32::from(width).round();
                                    p.set_panel_widths(widths, cx);
                                });
                            }
                        })
                        .child(
                            resizable_panel()
                                .size(px(tree_width))
                                .size_range(px(180.)..px(1200.))
                                .child(tree),
                        )
                        .child(resizable_panel().child(right)),
                ),
            )
    }
}

/// Milliseconds since the Unix epoch.
/// Name of an outcome in the status filter menu.
fn status_menu_label(status: TestStatus) -> &'static str {
    match status {
        TestStatus::Passed => "Passed",
        TestStatus::Failed => "Failed",
        TestStatus::Error => "Errors",
        TestStatus::Skipped => "Skipped",
        TestStatus::XFailed => "Expected failures (xfail)",
        TestStatus::XPassed => "Unexpected passes (xpass)",
        TestStatus::NotRun | TestStatus::Running => "",
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Local time of a run id (ms since the epoch), e.g. `Dec 3, 16:18:54`.
pub fn format_time(ms: u64) -> String {
    use chrono::TimeZone as _;
    match chrono::Local.timestamp_millis_opt(ms as i64).single() {
        Some(t) => t.format("%b %-d, %H:%M:%S").to_string(),
        None => String::new(),
    }
}

/// Shows or hides the run toolbar labels (a persisted setting).
fn set_toolbar_labels(on: bool, cx: &mut App) {
    let mut table = AppSettings::table(cx).clone();
    pytrine_core::settings::set_path(&mut table, "appearance.toolbar_labels", on.into());
    AppSettings::set_table(table, true, cx);
}

/// State of a run tab's commands (see [`RunView::commands`]).
#[derive(Clone, Copy)]
pub struct RunCommands {
    /// Failed tests to run again, and no run going.
    pub can_rerun_failed: bool,
    /// A run is going.
    pub can_stop: bool,
    /// Watch mode is on.
    pub watching: bool,
}
