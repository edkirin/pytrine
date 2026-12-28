//! Root view of the main window: header, the open project (or a welcome
//! screen) and the status bar.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::{
    Icon, IconName, Sizable as _, Size,
    button::{Button, ButtonVariants as _},
    menu::{DropdownMenu as _, PopupMenuItem},
    popover::Popover,
    progress::Progress,
    spinner::Spinner,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::{Session, WindowMode, WindowState};

use crate::cli::OpenRequest;
use crate::explorer::project_name;
use crate::keymap::*;
use crate::project_switcher::{ProjectSwitcher, SwitcherEvent, SwitcherProject};
use crate::project_view::{ProjectView, ProjectViewEvent};
use crate::settings_store::AppSettings;
use crate::theme::ActiveTheme as _;

pub struct Workspace {
    /// The open project, with its subscriptions; one at a time, the
    /// switcher replaces it.
    project: Option<(Entity<ProjectView>, [Subscription; 2])>,
    session: Session,
    /// The header dropdown of open and recent projects.
    switcher: Entity<ProjectSwitcher>,
    /// Name of the project being opened, while the opening waits for a
    /// frame that shows it, and the task doing it.
    opening: Option<(SharedString, Task<()>)>,
    focus: FocusHandle,
    /// Window title last set, to update it only when it changes.
    title: String,
    _save_task: Option<Task<()>>,
    /// Watches the global settings file for outside edits.
    _settings_watcher: Option<crate::watcher::FsWatcher>,
    _subscriptions: Vec<Subscription>,
}

/// Delay before writing the session after window moves/resizes.
const SESSION_SAVE_DELAY: Duration = Duration::from_millis(500);

impl Workspace {
    /// Restores the projects of `session`, then opens `project` (from the
    /// command line) and makes it active.
    pub fn new(
        request: OpenRequest,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let switcher = cx.new(|cx| ProjectSwitcher::new(window, cx));
        let subscriptions = vec![
            cx.observe(&switcher, |_, _, cx| cx.notify()),
            cx.subscribe(&switcher, |this, _, event, cx| {
                this.switcher_event(event, cx)
            }),
            cx.observe_window_bounds(window, |this, window, cx| this.window_changed(window, cx)),
            cx.on_app_quit(|this, cx| {
                this.save_run_tabs(cx);
                this.record_all_project_states(cx);
                this.save_session_now();
                async {}
            }),
        ];
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| {
                this.record_window(window);
                this.save_run_tabs(cx);
                this.record_all_project_states(cx);
                this.save_session_now();
            })
            .ok();
            true
        });

        let mut this = Self {
            project: None,
            session: session.clone(),
            switcher,
            opening: None,
            focus: cx.focus_handle(),
            title: String::new(),
            _save_task: None,
            _settings_watcher: watch_settings_file(cx),
            _subscriptions: subscriptions,
        };
        let restored = session
            .active_project
            .and_then(|ix| session.projects.get(ix))
            .or(session.projects.first());
        if let Some(path) = restored {
            this.set_project(path.clone(), cx);
        }

        this.open_request(request, cx);
        this.record_window(window);
        this.record_all_project_states(cx);
        this.save_session_now();
        this
    }

    /// Opens the project of a command line request (from this process or
    /// another `pytrine`), shows its file and starts its run.
    pub fn open_request(&mut self, request: OpenRequest, cx: &mut Context<Self>) {
        let Some(path) = request.project.clone() else {
            return;
        };
        self.open_project(path, cx);
        let Some(view) = self.active_project().cloned() else {
            return;
        };
        let project = view.read(cx).project().clone();
        project.update(cx, |p, cx| {
            if let Some(workers) = request.workers() {
                p.set_workers(workers, cx);
            }
            if let Some(python) = request.python.clone() {
                p.use_interpreter(python, cx);
            }
        });
        view.update(cx, |p, cx| {
            if let Some(file) = request.file.clone() {
                p.open_file(file, None, cx);
            }
            if let Some(run) = request.run.clone() {
                p.run(
                    crate::project::RunTarget {
                        label: run.label,
                        args: run.args,
                    },
                    cx,
                );
            }
        });
    }

    /// Sets the window title to the active project: `myproject — Pytrine`.
    fn update_title(&mut self, window: &mut Window, cx: &App) {
        let title = match self.active_project() {
            Some(view) => format!("{} — Pytrine", project_name(&Self::project_root(view, cx))),
            None => "Pytrine".to_string(),
        };
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    fn active_project(&self) -> Option<&Entity<ProjectView>> {
        self.project.as_ref().map(|(p, _)| p)
    }

    fn project_root(view: &Entity<ProjectView>, cx: &App) -> PathBuf {
        view.read(cx).project().read(cx).root().clone()
    }

    /// Shows the project at `path`; the caller has closed the previous one.
    fn set_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let state = self
            .session
            .project_states
            .get(&path)
            .cloned()
            .unwrap_or_default();
        let view = cx.new(|cx| ProjectView::new(path, state, cx));
        let observe = cx.observe(&view, |_, _, cx| cx.notify());
        let subscription = cx.subscribe(&view, |this, view, event, cx| match event {
            ProjectViewEvent::StateChanged => {
                this.record_project_state(&view, cx);
                this.schedule_save(cx);
            }
        });
        self.project = Some((view, [observe, subscription]));
    }

    /// Opens a project in place of the current one (closing it), unless it
    /// is the current one.
    pub fn open_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or(path);
        let limit = AppSettings::get(cx).general.recent_projects as usize;
        self.session.add_recent(path.clone(), limit);
        let current = self.active_project().map(|v| Self::project_root(v, cx));
        if current.as_ref() != Some(&path) {
            self.close_project(cx);
            self.set_project(path, cx);
        }
        self.session_changed(cx);
        cx.notify();
    }

    /// Opens a project like [`Self::open_project`], after showing that it is
    /// being opened: closing the current project and restoring the new one's
    /// tabs block the window for a moment.
    fn open_project_later(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let current = self.active_project().map(|v| Self::project_root(v, cx));
        if current.as_ref() == Some(&path.canonicalize().unwrap_or(path.clone())) {
            return;
        }
        let name: SharedString = project_name(&path).into();
        let task = cx.spawn(async move |this, cx| {
            // Long enough for a frame showing the indicator to be drawn.
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            this.update(cx, |this, cx| {
                this.opening = None;
                this.open_project(path, cx);
            })
            .ok();
        });
        self.opening = Some((name, task));
        cx.notify();
    }

    /// Acts on a pick in the project switcher.
    fn switcher_event(&mut self, event: &SwitcherEvent, cx: &mut Context<Self>) {
        match event {
            SwitcherEvent::Open(path) => self.open_project_later(path.clone(), cx),
            SwitcherEvent::Close => self.close_and_show_welcome(cx),
            SwitcherEvent::Forget(path) => {
                self.session.remove_recent(path);
                self.save_session_now();
                cx.notify();
            }
        }
    }

    /// The projects for the switcher: the open one, then the recent ones.
    fn switcher_projects(&self, cx: &App) -> Vec<SwitcherProject> {
        let current = self.active_project().map(|v| Self::project_root(v, cx));
        let recent = self
            .session
            .recent_projects
            .iter()
            .filter(|p| current.as_ref() != Some(*p))
            .cloned();
        current
            .iter()
            .cloned()
            .chain(recent)
            .map(|path| SwitcherProject {
                name: project_name(&path),
                active: current.as_ref() == Some(&path),
                path,
            })
            .collect()
    }

    /// Closes the open project and shows the welcome screen.
    fn close_and_show_welcome(&mut self, cx: &mut Context<Self>) {
        self.close_project(cx);
        self.session_changed(cx);
        cx.notify();
    }

    fn close_project_action(&mut self, _: &CloseProject, _: &mut Window, cx: &mut Context<Self>) {
        self.close_and_show_welcome(cx);
    }

    fn switch_project(&mut self, _: &SwitchProject, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher
            .update(cx, |s, cx| s.set_open(true, window, cx));
    }

    /// Closes the open project, saving its state and run tabs and
    /// stopping its runs.
    fn close_project(&mut self, cx: &mut Context<Self>) {
        let Some((view, _)) = self.project.take() else {
            return;
        };
        view.read(cx).save_run_tabs(cx);
        self.record_project_state(&view, cx);
        view.update(cx, |p, cx| p.stop_all(cx));
    }

    // -- session -----------------------------------------------------------

    fn record_window(&mut self, window: &Window) {
        let (bounds, mode) = match window.window_bounds() {
            WindowBounds::Windowed(b) => (b, WindowMode::Normal),
            WindowBounds::Maximized(b) => (b, WindowMode::Maximized),
            WindowBounds::Fullscreen(b) => (b, WindowMode::Fullscreen),
        };
        let state = WindowState {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
            mode,
        };
        if state.is_valid() {
            self.session.window = Some(state);
        }
    }

    fn record_project_state(&mut self, view: &Entity<ProjectView>, cx: &App) {
        let root = Self::project_root(view, cx);
        let state = view.read(cx).state(cx);
        self.session.project_states.insert(root, state);
    }

    /// Writes every project's run tabs to disk (output included); done only
    /// on exit and close, not on every state change.
    fn save_run_tabs(&self, cx: &App) {
        if let Some(view) = self.active_project() {
            view.read(cx).save_run_tabs(cx);
        }
    }

    fn record_all_project_states(&mut self, cx: &App) {
        if let Some(view) = self.active_project().cloned() {
            self.record_project_state(&view, cx);
        }
    }

    fn window_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.record_window(window);
        self.schedule_save(cx);
    }

    fn session_changed(&mut self, cx: &mut Context<Self>) {
        self.session.projects = self
            .active_project()
            .map(|p| Self::project_root(p, cx))
            .into_iter()
            .collect();
        self.session.active_project = self.project.as_ref().map(|_| 0);
        self.save_session_now();
    }

    /// Saves after a short delay; a newer call replaces a pending one.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self._save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SESSION_SAVE_DELAY).await;
            this.update(cx, |this, _| this.save_session_now()).ok();
        }));
    }

    fn save_session_now(&mut self) {
        self._save_task = None;
        if let Err(err) = self.session.save() {
            log::warn!("cannot save session: {err:#}");
        }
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
                this.update(cx, |this, cx| this.open_project_later(path, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn toggle_theme(&mut self, _: &ToggleTheme, _: &mut Window, cx: &mut Context<Self>) {
        let kind = cx.app_theme().kind.toggled();
        let mut table = AppSettings::table(cx).clone();
        if let Ok(value) = toml::Value::try_from(kind) {
            pytrine_core::settings::set_path(&mut table, "appearance.theme", value);
        }
        AppSettings::set_table(table, true, cx);
    }

    fn close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project() {
            project.update(cx, |p, cx| p.close_active_tab(cx));
        }
    }

    fn close_other_tabs(&mut self, _: &CloseOtherTabs, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project() {
            project.update(cx, |p, cx| p.close_other_tabs(cx));
        }
    }

    fn rerun(&mut self, _: &Rerun, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project() {
            project.update(cx, |p, cx| p.rerun(cx));
        }
    }

    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.find(window, cx));
        }
    }

    fn find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.find_step(true, window, cx));
        }
    }

    fn find_previous(&mut self, _: &FindPrevious, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.find_step(false, window, cx));
        }
    }

    fn toggle_soft_wrap(&mut self, _: &ToggleSoftWrap, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.toggle_soft_wrap(cx));
        }
    }

    fn toggle_file_tests(&mut self, _: &ToggleFileTests, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.active_project().cloned() {
            let project = view.read(cx).project().clone();
            project.update(cx, |p, cx| p.toggle_file_tests(cx));
        }
    }

    fn locate_file(&mut self, _: &LocateFile, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.locate_file(cx));
        }
    }

    fn filter_explorer(&mut self, _: &FilterExplorer, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.filter_explorer(window, cx));
        }
    }

    fn go_to_line(&mut self, _: &GoToLine, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.go_to_line(window, cx));
        }
    }

    fn stop_run(&mut self, _: &StopRun, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project() {
            project.update(cx, |p, cx| p.stop(cx));
        }
    }

    fn rerun_failed(&mut self, _: &RerunFailed, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project() {
            project.update(cx, |p, cx| p.rerun_failed(cx));
        }
    }

    fn toggle_watch(&mut self, _: &ToggleWatch, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project() {
            project.update(cx, |p, cx| p.toggle_watch(cx));
        }
    }

    fn show_history(&mut self, _: &ShowHistory, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.active_project() {
            project.update(cx, |p, cx| p.show_history(None, cx));
        }
    }

    fn open_external(
        &mut self,
        _: &OpenInExternalEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(project) = self.active_project().cloned() {
            project.update(cx, |p, cx| p.open_in_external_editor(window, cx));
        }
    }

    fn reload_project(&mut self, _: &ReloadProject, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.active_project() {
            let project = view.read(cx).project().clone();
            project.update(cx, |p, cx| {
                p.rescan(cx);
                p.detect_interpreters(cx);
            });
        }
    }

    fn command_palette(&mut self, _: &CommandPalette, window: &mut Window, cx: &mut Context<Self>) {
        crate::palette::open_command_palette(window, cx);
    }

    fn quick_open(&mut self, _: &QuickOpen, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.active_project().cloned() else {
            return;
        };
        let project = view.read(cx).project().clone();
        let weak = view.downgrade();
        crate::palette::open_quick_open(
            &project,
            move |path, line, _, cx| {
                weak.update(cx, |p, cx| p.open_file(path, line, cx)).ok();
            },
            window,
            cx,
        );
    }

    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        let project = self
            .active_project()
            .map(|view| view.read(cx).project().clone());
        crate::settings_dialog::open(project, window, cx);
    }

    fn about(&mut self, _: &About, window: &mut Window, cx: &mut Context<Self>) {
        crate::about::open(window, cx);
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        // The open project's tabs (previews, runs, history) fill the header.
        let tabs = self
            .active_project()
            .cloned()
            .map(|view| view.update(cx, |p, cx| p.render_tab_bar(cx)));
        div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap_2()
            .relative()
            .h(px(38.))
            .px_2()
            .bg(colors.bar)
            .border_b_1()
            .border_color(colors.border)
            .when(self.is_loading(cx), |d| {
                d.child(
                    div().absolute().left_0().right_0().bottom_0().child(
                        Progress::new("project-loading")
                            .loading(true)
                            .with_size(Size::Size(px(2.)))
                            .color(colors.accent),
                    ),
                )
            })
            .child(render_app_menu(cx.entity().downgrade()))
            .child(self.render_switcher(cx))
            .child(div().flex_1().min_w_0().h_full().children(tabs))
            .child(
                Button::new("command-palette")
                    .ghost()
                    .small()
                    .icon(IconName::Search)
                    .tooltip("Command palette")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(CommandPalette), cx)),
            )
    }

    /// A project is being opened, or the open one is still being scanned.
    fn is_loading(&self, cx: &App) -> bool {
        self.opening.is_some()
            || self
                .active_project()
                .is_some_and(|view| view.read(cx).project().read(cx).tree().is_none())
    }

    /// Shown in place of the project while another one is being opened.
    fn render_opening(&self, name: SharedString, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        div()
            .size_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(colors.background)
            .text_sm()
            .text_color(colors.text_muted)
            .child(Spinner::new().color(colors.accent))
            .child(format!("Opening {name}…"))
    }

    /// The project switcher's trigger button and popover.
    fn render_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label: SharedString = match self.active_project() {
            Some(view) => project_name(&Self::project_root(view, cx)).into(),
            None => "Pytrine".into(),
        };
        let tooltip = crate::keymap::tooltip(
            "Switch project",
            "switch_project",
            &AppSettings::get(cx).keymap,
        );
        let switcher = self.switcher.clone();
        let content = switcher.clone();
        let toggle = switcher.clone();
        Popover::new("project-switcher")
            .p_2()
            .open(switcher.read(cx).is_open())
            .track_focus(&switcher.read(cx).focus_handle(cx))
            .on_open_change(move |open, window, cx| {
                toggle.update(cx, |s, cx| s.set_open(*open, window, cx));
            })
            .trigger(
                Button::new("project-switcher-button")
                    .ghost()
                    .small()
                    .icon(
                        Icon::new(crate::assets::ExtraIcon::FlaskConical)
                            .text_color(cx.app_theme().colors.accent),
                    )
                    .label(label)
                    .dropdown_caret(true)
                    .tooltip(tooltip),
            )
            .content(move |_, _, _| content.clone())
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let bar = div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap_3()
            .h(px(26.))
            .px_2()
            .text_xs()
            .text_color(colors.text_muted)
            .bg(colors.bar)
            .border_t_1()
            .border_color(colors.border);
        let Some(view) = self.active_project() else {
            return bar.child("No project");
        };
        let project_entity = view.read(cx).project().clone();
        let project = project_entity.read(cx);

        let (interp_label, interp_color): (SharedString, Hsla) = match project.interpreter() {
            _ if project.is_detecting_interpreters() => {
                ("Detecting Python…".into(), colors.text_muted)
            }
            None => ("No Python interpreter".into(), colors.status_failed),
            Some(i) => match &i.pytest_version {
                Some(v) => (
                    format!("{} · pytest {v}", i.label()).into(),
                    colors.text_muted,
                ),
                None => (
                    format!("{} · pytest not installed", i.label()).into(),
                    colors.status_error,
                ),
            },
        };
        let menu_project = project_entity.clone();
        let interpreter = Button::new("interpreter")
            .ghost()
            .xsmall()
            .label(interp_label)
            .text_color(interp_color)
            .tooltip("Python interpreter used to run tests")
            .dropdown_menu(move |mut menu, _, cx| {
                let project = menu_project.read(cx);
                let selected = project.interpreter_index();
                for (ix, interp) in project.interpreters().iter().enumerate() {
                    let pytest = match &interp.pytest_version {
                        Some(v) => format!("pytest {v}"),
                        None => "no pytest".into(),
                    };
                    let label = format!(
                        "{}  —  {}  ({pytest})",
                        interp.label(),
                        interp.path.display()
                    );
                    let p = menu_project.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(selected == Some(ix))
                            .on_click(move |_, _, cx| {
                                p.update(cx, |p, cx| p.select_interpreter(ix, cx))
                            }),
                    );
                }
                let p = menu_project.clone();
                menu.separator().item(
                    PopupMenuItem::new("Detect interpreters again")
                        .on_click(move |_, _, cx| p.update(cx, |p, cx| p.detect_interpreters(cx))),
                )
            });

        let tests: SharedString = match project.tree() {
            None => "Scanning…".into(),
            Some(_) => match project.test_count() {
                1 => "1 test found".into(),
                n => format!("{n} tests found").into(),
            },
        };
        let files: SharedString = project
            .file_count()
            .map(|n| format!("{n} files"))
            .unwrap_or_default()
            .into();
        let root: SharedString = project.root().display().to_string().into();

        let uv = project.is_uv_project();
        bar.child(interpreter)
            .when(uv, |d| d.child("uv"))
            .child(tests)
            .child(div().flex_1())
            .child(root)
            .child(files)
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
            .when(!self.session.recent_projects.is_empty(), |d| {
                let mut list = div().flex().flex_col().gap_0p5().mt_4().w(px(420.)).child(
                    div()
                        .text_xs()
                        .text_color(colors.text_muted)
                        .pb_1()
                        .child("RECENT PROJECTS"),
                );
                for (i, path) in self.session.recent_projects.iter().enumerate() {
                    let open = path.clone();
                    list = list.child(
                        div()
                            .id(("recent", i))
                            .flex()
                            .flex_col()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|d| d.bg(colors.hover))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(colors.text)
                                    .child(project_name(path)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.text_muted)
                                    .truncate()
                                    .child(path.display().to_string()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_project_later(open.clone(), cx)
                            })),
                    );
                }
                d.child(list)
            })
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_title(window, cx);
        let projects = self.switcher_projects(cx);
        self.switcher
            .update(cx, |s, cx| s.set_projects(projects, cx));
        let colors = cx.app_theme().colors;
        let body = match self.active_project() {
            _ if self.opening.is_some() => {
                let name = self.opening.as_ref().map(|(n, _)| n.clone());
                self.render_opening(name.unwrap_or_default(), cx)
                    .into_any_element()
            }
            Some(project) => project.clone().into_any_element(),
            None => self.render_welcome(cx).into_any_element(),
        };
        div()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::prompt_open_project))
            .on_action(cx.listener(Self::switch_project))
            .on_action(cx.listener(Self::close_project_action))
            .on_action(cx.listener(Self::toggle_theme))
            .on_action(cx.listener(Self::close_tab))
            .on_action(cx.listener(Self::close_other_tabs))
            .on_action(cx.listener(Self::rerun))
            .on_action(cx.listener(Self::stop_run))
            .on_action(cx.listener(Self::rerun_failed))
            .on_action(cx.listener(Self::toggle_watch))
            .on_action(cx.listener(Self::show_history))
            .on_action(cx.listener(Self::open_external))
            .on_action(cx.listener(Self::reload_project))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(Self::go_to_line))
            .on_action(cx.listener(Self::toggle_soft_wrap))
            .on_action(cx.listener(Self::toggle_file_tests))
            .on_action(cx.listener(Self::locate_file))
            .on_action(cx.listener(Self::filter_explorer))
            .on_action(cx.listener(Self::command_palette))
            .on_action(cx.listener(Self::quick_open))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::about))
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

/// The hamburger menu at the left of the header: the app's main commands,
/// with their shortcuts, enabled like the matching buttons.
fn render_app_menu(workspace: WeakEntity<Workspace>) -> impl IntoElement {
    Button::new("app-menu")
        .ghost()
        .small()
        .icon(crate::assets::ExtraIcon::Menu)
        .tooltip("Menu")
        .dropdown_menu(move |menu, _, cx| {
            let project = workspace
                .upgrade()
                .and_then(|w| w.read(cx).active_project().cloned());
            let has_project = project.is_some();
            let run = project.and_then(|p| p.read(cx).run_commands(cx));
            let has_run = run.is_some();
            let can = |f: fn(&crate::run_view::RunCommands) -> bool| run.as_ref().is_some_and(f);
            menu.menu("Open project…", Box::new(OpenProject))
                .menu("Switch project…", Box::new(SwitchProject))
                .menu_with_enable("Reload project", Box::new(ReloadProject), has_project)
                .menu_with_enable("Close project", Box::new(CloseProject), has_project)
                .separator()
                .menu("Command palette", Box::new(CommandPalette))
                .menu_with_enable("Go to file or test", Box::new(QuickOpen), has_project)
                .separator()
                .menu_with_enable("Rerun", Box::new(Rerun), has_run)
                .menu_with_enable(
                    "Rerun failed tests",
                    Box::new(RerunFailed),
                    can(|r| r.can_rerun_failed),
                )
                .menu_with_enable("Stop run", Box::new(StopRun), can(|r| r.can_stop))
                .menu_with_check_and_disabled(
                    "Watch mode",
                    can(|r| r.watching),
                    Box::new(ToggleWatch),
                    !has_run,
                )
                .menu_with_enable("Run history", Box::new(ShowHistory), has_project)
                .separator()
                .menu("Toggle light/dark theme", Box::new(ToggleTheme))
                .menu("Settings", Box::new(OpenSettings))
                .separator()
                .menu("About Pytrine", Box::new(About))
                .menu("Quit", Box::new(Quit))
        })
}

/// Reloads the global settings when their file changes on disk.
fn watch_settings_file(cx: &mut Context<Workspace>) -> Option<crate::watcher::FsWatcher> {
    let path = pytrine_core::Settings::default_path()?;
    let dir = path.parent()?.to_path_buf();
    std::fs::create_dir_all(&dir).ok()?;
    let (tx, rx) = async_channel::unbounded();
    let mut watcher = crate::watcher::FsWatcher::new(tx)
        .map_err(|err| log::warn!("cannot watch the settings file: {err}"))
        .ok()?;
    watcher.set_dirs([dir].into_iter().collect());
    cx.spawn(async move |this, cx| {
        while let Ok(change) = rx.recv().await {
            if this.upgrade().is_none() {
                break;
            }
            if !change.paths.contains(&path) {
                continue;
            }
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            while rx.try_recv().is_ok() {}
            cx.update(AppSettings::reload);
        }
    })
    .detach();
    Some(watcher)
}
