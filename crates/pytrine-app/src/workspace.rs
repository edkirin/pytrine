//! Root view of the main window: header, the open project (or a welcome
//! screen) and the status bar.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    menu::{DropdownMenu as _, PopupMenuItem},
    popover::Popover,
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
    projects: Vec<(Entity<ProjectView>, Subscription)>,
    active: Option<usize>,
    session: Session,
    /// The header dropdown of open and recent projects.
    switcher: Entity<ProjectSwitcher>,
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
            projects: Vec::new(),
            active: None,
            session: session.clone(),
            switcher,
            focus: cx.focus_handle(),
            title: String::new(),
            _save_task: None,
            _settings_watcher: watch_settings_file(cx),
            _subscriptions: subscriptions,
        };
        for path in &session.projects {
            this.add_project(path.clone(), cx);
        }
        this.active = session
            .active_project
            .filter(|&ix| ix < this.projects.len())
            .or(if this.projects.is_empty() {
                None
            } else {
                Some(0)
            });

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
        self.active
            .and_then(|ix| self.projects.get(ix))
            .map(|(p, _)| p)
    }

    fn project_root(view: &Entity<ProjectView>, cx: &App) -> PathBuf {
        view.read(cx).project().read(cx).root().clone()
    }

    fn add_project(&mut self, path: PathBuf, cx: &mut Context<Self>) -> usize {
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
        self._subscriptions.push(subscription);
        self.projects.push((view, observe));
        self.projects.len() - 1
    }

    /// Opens a project in a new tab, or focuses its tab if already open.
    pub fn open_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or(path);
        let existing = self
            .projects
            .iter()
            .position(|(p, _)| Self::project_root(p, cx) == path);
        let limit = AppSettings::get(cx).general.recent_projects as usize;
        self.session.add_recent(path.clone(), limit);
        let ix = match existing {
            Some(ix) => ix,
            None => self.add_project(path, cx),
        };
        self.active = Some(ix);
        self.session_changed(cx);
        cx.notify();
    }

    /// Acts on a pick in the project switcher.
    fn switcher_event(&mut self, event: &SwitcherEvent, cx: &mut Context<Self>) {
        match event {
            SwitcherEvent::Open(path) => self.open_project(path.clone(), cx),
            SwitcherEvent::Close(path) => {
                if let Some(ix) = self
                    .projects
                    .iter()
                    .position(|(p, _)| Self::project_root(p, cx) == *path)
                {
                    self.close_project(ix, cx);
                }
            }
            SwitcherEvent::Forget(path) => {
                self.session.remove_recent(path);
                self.save_session_now();
                cx.notify();
            }
        }
    }

    /// The projects for the switcher: open ones in tab order, then the
    /// recent ones that are not open.
    fn switcher_projects(&self, cx: &App) -> Vec<SwitcherProject> {
        let open: Vec<PathBuf> = self
            .projects
            .iter()
            .map(|(p, _)| Self::project_root(p, cx))
            .collect();
        let recent = self
            .session
            .recent_projects
            .iter()
            .filter(|p| !open.contains(p))
            .map(|path| (path.clone(), false));
        open.iter()
            .cloned()
            .map(|path| (path, true))
            .chain(recent)
            .enumerate()
            .map(|(ix, (path, is_open))| SwitcherProject {
                name: project_name(&path),
                active: is_open && self.active == Some(ix),
                open: is_open,
                path,
            })
            .collect()
    }

    fn switch_project(&mut self, _: &SwitchProject, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher
            .update(cx, |s, cx| s.set_open(true, window, cx));
    }

    fn activate_project(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.projects.len() {
            self.active = Some(ix);
            self.session_changed(cx);
            cx.notify();
        }
    }

    /// Moves the project tab at `from` to position `to`; the active project
    /// stays active.
    fn move_project(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let len = self.projects.len();
        if from >= len || to >= len || from == to {
            return;
        }
        let active = self
            .active
            .and_then(|a| self.projects.get(a))
            .map(|(v, _)| v.entity_id());
        let item = self.projects.remove(from);
        self.projects.insert(to, item);
        self.active =
            active.and_then(|id| self.projects.iter().position(|(v, _)| v.entity_id() == id));
        self.session_changed(cx);
        cx.notify();
    }

    fn close_project(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.projects.len() {
            return;
        }
        let (view, _) = self.projects.remove(ix);
        view.read(cx).save_run_tabs(cx);
        self.record_project_state(&view, cx);
        view.update(cx, |p, cx| p.stop_all(cx));
        self.active = match self.active {
            _ if self.projects.is_empty() => None,
            Some(a) if a > ix || a == self.projects.len() => Some(a - 1),
            other => other,
        };
        self.session_changed(cx);
        cx.notify();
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
        for (view, _) in &self.projects {
            view.read(cx).save_run_tabs(cx);
        }
    }

    fn record_all_project_states(&mut self, cx: &App) {
        let views: Vec<_> = self.projects.iter().map(|(v, _)| v.clone()).collect();
        for view in &views {
            self.record_project_state(view, cx);
        }
    }

    fn window_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.record_window(window);
        self.schedule_save(cx);
    }

    fn session_changed(&mut self, cx: &mut Context<Self>) {
        self.session.projects = self
            .projects
            .iter()
            .map(|(p, _)| Self::project_root(p, cx))
            .collect();
        self.session.active_project = self.active;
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
                this.update(cx, |this, cx| this.open_project(path, cx)).ok();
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
        let mut tabs = div()
            .id("project-tabs")
            .flex()
            .flex_row()
            .items_center()
            .h_full()
            .overflow_x_scroll();
        for (ix, (view, _)) in self.projects.iter().enumerate() {
            let root = Self::project_root(view, cx);
            let active = self.active == Some(ix);
            let name: SharedString = project_name(&root).into();
            let tooltip: SharedString = root.display().to_string().into();
            tabs = tabs.child(
                div()
                    .id(("project-tab", ix))
                    .flex()
                    .flex_row()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .h(px(28.))
                    .pl_2p5()
                    .pr_1()
                    .mr_1()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(colors.hover)
                            .text_color(colors.text)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| {
                        d.text_color(colors.text_muted)
                            .hover(|s| s.bg(colors.hover))
                    })
                    .child(name.clone())
                    .child(
                        div()
                            .id(("project-close", ix))
                            .p_0p5()
                            .rounded_sm()
                            .hover(|s| s.bg(colors.selection))
                            .child(
                                Icon::new(IconName::Close)
                                    .xsmall()
                                    .text_color(colors.text_muted),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_project(ix, cx);
                            })),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.activate_project(ix, cx)))
                    .on_drag(
                        DraggedProjectTab {
                            ix,
                            name: name.clone(),
                        },
                        |tab, _, _, cx| cx.new(|_| tab.clone()),
                    )
                    .drag_over::<DraggedProjectTab>(move |style, tab, _, cx| {
                        if tab.ix == ix {
                            return style;
                        }
                        // A bar on the side the tab will be put on.
                        let accent = cx.app_theme().colors.accent;
                        let side = if tab.ix < ix { px(-2.) } else { px(2.) };
                        style.shadow(vec![BoxShadow {
                            color: accent,
                            offset: point(side, px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(0.),
                            inset: true,
                        }])
                    })
                    .on_drop(cx.listener(move |this, tab: &DraggedProjectTab, _, cx| {
                        this.move_project(tab.ix, ix, cx);
                    }))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                            .build(window, cx)
                    }),
            );
        }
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
            .child(render_app_menu())
            .child(self.render_switcher(cx))
            .child(div().flex_1().min_w_0().h_full().child(tabs))
            .child(
                Button::new("command-palette")
                    .ghost()
                    .small()
                    .icon(IconName::Search)
                    .tooltip("Command palette")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(CommandPalette), cx)),
            )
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
                                this.open_project(open.clone(), cx)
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
            Some(project) => project.clone().into_any_element(),
            None => self.render_welcome(cx).into_any_element(),
        };
        div()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::prompt_open_project))
            .on_action(cx.listener(Self::switch_project))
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
/// with their shortcuts.
fn render_app_menu() -> impl IntoElement {
    Button::new("app-menu")
        .ghost()
        .small()
        .icon(crate::assets::ExtraIcon::Menu)
        .tooltip("Menu")
        .dropdown_menu(|menu, _, _| {
            menu.menu("Open project…", Box::new(OpenProject))
                .menu("Switch project…", Box::new(SwitchProject))
                .menu("Reload project", Box::new(ReloadProject))
                .separator()
                .menu("Command palette", Box::new(CommandPalette))
                .menu("Go to file or test", Box::new(QuickOpen))
                .separator()
                .menu("Rerun", Box::new(Rerun))
                .menu("Rerun failed tests", Box::new(RerunFailed))
                .menu("Stop run", Box::new(StopRun))
                .menu("Toggle watch mode", Box::new(ToggleWatch))
                .menu("Run history", Box::new(ShowHistory))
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

/// A project tab being dragged to a new position; also its drag preview.
#[derive(Clone)]
struct DraggedProjectTab {
    ix: usize,
    name: SharedString,
}

impl Render for DraggedProjectTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        div()
            .flex()
            .items_center()
            .h(px(28.))
            .px_2p5()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .shadow_md()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text)
            .child(self.name.clone())
    }
}
