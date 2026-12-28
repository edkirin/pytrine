//! Project switcher: the header dropdown listing the open and the recent
//! projects, filtered by name as you type. Its owner (the workspace) feeds it
//! the projects with [`ProjectSwitcher::set_projects`] and acts on its
//! [`SwitcherEvent`]s.

use std::path::{Path, PathBuf};

use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    input::{Input, InputEvent, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::fuzzy::fuzzy_filter_tiered;

use crate::theme::ActiveTheme as _;

/// A project listed in the switcher.
#[derive(Clone, PartialEq)]
pub struct SwitcherProject {
    pub path: PathBuf,
    pub name: String,
    /// Open in a tab; otherwise only in the recent projects.
    pub open: bool,
    /// The project of the active tab.
    pub active: bool,
}

/// What the user picked in the switcher.
pub enum SwitcherEvent {
    /// Open the project, or go to its tab.
    Open(PathBuf),
    /// Close the tab of an open project.
    Close(PathBuf),
    /// Remove a project from the recent projects.
    Forget(PathBuf),
}

impl EventEmitter<SwitcherEvent> for ProjectSwitcher {}

/// The switcher's list and filter; the workspace shows it in a popover.
pub struct ProjectSwitcher {
    open: bool,
    input: Entity<InputState>,
    /// Open projects in tab order, then the recent ones not open.
    projects: Vec<SwitcherProject>,
    /// Shown projects: indices into `projects` with the matched byte
    /// positions in their name.
    rows: Vec<(usize, Vec<usize>)>,
    /// Selected row, moved with the arrow keys and opened with Enter.
    selected: usize,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl ProjectSwitcher {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter projects"));
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(cx);
            }
        });
        Self {
            open: false,
            input,
            projects: Vec::new(),
            rows: Vec::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The filter input, focused when the popover opens.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// Opens or closes the switcher; opening clears the filter and selects
    /// the first project that is not the active one.
    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.rows = filter_projects(&self.projects, "");
            self.selected = self
                .rows
                .iter()
                .position(|&(i, _)| !self.projects[i].active)
                .unwrap_or(0);
            self.scroll_to_selected();
        }
        cx.notify();
    }

    /// Replaces the listed projects, keeping the filter.
    pub fn set_projects(&mut self, projects: Vec<SwitcherProject>, cx: &mut Context<Self>) {
        if self.projects == projects {
            return;
        }
        self.projects = projects;
        let query = self.input.read(cx).value().to_string();
        self.rows = filter_projects(&self.projects, &query);
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let rows = filter_projects(&self.projects, &query);
        if rows != self.rows {
            self.rows = rows;
            self.selected = 0;
            self.scroll_to_selected();
            cx.notify();
        }
    }

    fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return;
        };
        self.selected = match down {
            true if self.selected >= last => 0,
            true => self.selected + 1,
            false if self.selected == 0 => last,
            false => self.selected - 1,
        };
        self.scroll_to_selected();
        cx.notify();
    }

    /// Scrolls the list so the selected row shows; the section headings are
    /// children of the list too.
    fn scroll_to_selected(&self) {
        let Some(&(i, _)) = self.rows.get(self.selected) else {
            return;
        };
        let any_open = self.rows.iter().any(|&(i, _)| self.projects[i].open);
        let headings = if self.projects[i].open || !any_open {
            1
        } else {
            2
        };
        self.scroll.scroll_to_item(self.selected + headings);
    }

    /// Closes the switcher and asks to open the project of `row`.
    fn confirm(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&(i, _)) = self.rows.get(row) else {
            return;
        };
        let path = self.projects[i].path.clone();
        self.set_open(false, window, cx);
        cx.emit(SwitcherEvent::Open(path));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.shift || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.move_selection(false, cx),
            "down" => self.move_selection(true, cx),
            "enter" => self.confirm(self.selected, window, cx),
            "escape" => self.set_open(false, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_heading(&self, label: &'static str, cx: &App) -> AnyElement {
        let colors = cx.app_theme().colors;
        div()
            .px_2()
            .pt_2()
            .pb_1()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_muted)
            .child(label)
            .into_any_element()
    }

    fn render_row(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.app_theme().colors;
        let (i, positions) = &self.rows[row];
        let project = &self.projects[*i];
        let highlight = HighlightStyle {
            color: Some(colors.accent),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let highlights: Vec<_> = positions
            .iter()
            .filter_map(|&p| {
                let len = project.name.get(p..)?.chars().next()?.len_utf8();
                Some((p..p + len, highlight))
            })
            .collect();
        let path = project.path.clone();
        let (remove_tooltip, event): (&str, fn(PathBuf) -> SwitcherEvent) = if project.open {
            ("Close project", SwitcherEvent::Close)
        } else {
            ("Remove from recent projects", SwitcherEvent::Forget)
        };
        let group: SharedString = format!("switcher-row-{row}").into();
        div()
            .id(("switcher-row", row))
            .group(group.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(30.))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .when(row == self.selected, |d| d.bg(colors.selection))
            .when(row != self.selected, |d| d.hover(|s| s.bg(colors.hover)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(20.))
                    .rounded_sm()
                    .bg(colors.hover)
                    .text_size(px(9.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(colors.text_muted)
                    .child(initials(&project.name)),
            )
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .text_color(colors.text)
                    .when(project.active, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(StyledText::new(project.name.clone()).with_highlights(highlights)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(display_path(&project.path)),
            )
            .when(project.active, |d| {
                d.child(Icon::new(IconName::Check).small().text_color(colors.accent))
            })
            .child(
                div()
                    .id(("switcher-remove", row))
                    .flex_none()
                    .p_0p5()
                    .rounded_sm()
                    .opacity(0.)
                    .group_hover(group, |s| s.opacity(1.))
                    .hover(|s| s.bg(colors.hover))
                    .child(
                        Icon::new(IconName::Close)
                            .xsmall()
                            .text_color(colors.text_muted),
                    )
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(remove_tooltip).build(window, cx)
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(event(path.clone()));
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.confirm(row, window, cx)))
            .into_any_element()
    }
}

impl Render for ProjectSwitcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let mut list = div()
            .id("project-switcher-list")
            .flex()
            .flex_col()
            .max_h(px(420.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        let mut shown_open = false;
        let mut shown_recent = false;
        for row in 0..self.rows.len() {
            let open = self.projects[self.rows[row].0].open;
            if open && !shown_open {
                shown_open = true;
                list = list.child(self.render_heading("Open projects", cx));
            }
            if !open && !shown_recent {
                shown_recent = true;
                list = list.child(self.render_heading("Recent projects", cx));
            }
            list = list.child(self.render_row(row, cx));
        }
        if self.rows.is_empty() {
            let empty = if self.projects.is_empty() {
                "No recent projects"
            } else {
                "No matching projects"
            };
            list = list.child(
                div()
                    .p_3()
                    .text_sm()
                    .text_color(colors.text_muted)
                    .child(empty),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(560.))
            .capture_key_down(cx.listener(Self::on_key_down))
            .child(
                Input::new(&self.input).small().prefix(
                    Icon::new(IconName::Search)
                        .small()
                        .text_color(colors.text_muted),
                ),
            )
            .child(list)
    }
}

/// Projects matching `query` by name, as indices into `projects` with the
/// matched byte positions: all of them in order for an empty query,
/// otherwise best first, open projects before recent ones.
fn filter_projects(projects: &[SwitcherProject], query: &str) -> Vec<(usize, Vec<usize>)> {
    let query = query.trim();
    if query.is_empty() {
        return (0..projects.len()).map(|i| (i, Vec::new())).collect();
    }
    fuzzy_filter_tiered(
        query,
        projects
            .iter()
            .map(|p| (p.name.as_str(), u8::from(!p.open))),
        usize::MAX,
    )
    .into_iter()
    .map(|(i, m)| (i, m.positions))
    .collect()
}

/// Up to two letters standing for a project: the first letters of its first
/// two words (`televend-core` → `TC`), or of a single word (`pytrine` → `PY`).
fn initials(name: &str) -> String {
    let mut words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    let letters: String = match (words.next(), words.next()) {
        (Some(first), Some(second)) => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
        (Some(word), None) => word.chars().take(2).collect(),
        _ => String::new(),
    };
    letters.to_uppercase()
}

/// `path` with the home directory shortened to `~`.
fn display_path(path: &Path) -> String {
    let home = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf());
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{SwitcherProject, filter_projects, initials};

    fn project(name: &str, open: bool) -> SwitcherProject {
        SwitcherProject {
            path: PathBuf::from("/p").join(name),
            name: name.to_string(),
            open,
            active: false,
        }
    }

    #[test]
    fn filter_keeps_order_without_query_and_open_projects_first() {
        let projects = [
            project("zeta-api", true),
            project("alpha", true),
            project("zeta", false),
        ];
        let rows: Vec<usize> = filter_projects(&projects, " ")
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        assert_eq!(rows, [0, 1, 2]);
        // "zeta" matches the recent project better, but open ones come first.
        let rows = filter_projects(&projects, "zeta");
        assert_eq!(rows.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(rows[0].1, [0, 1, 2, 3]);
        assert!(filter_projects(&projects, "xyz").is_empty());
    }

    #[test]
    fn initials_take_two_words_or_two_letters() {
        assert_eq!(initials("televend-core"), "TC");
        assert_eq!(initials("common_ci_resources"), "CC");
        assert_eq!(initials("planogrammer"), "PL");
        assert_eq!(initials("x"), "X");
        assert_eq!(initials("--"), "");
    }
}
