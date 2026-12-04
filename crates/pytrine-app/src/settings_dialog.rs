//! The settings dialog.
//!
//! Edits a *draft* of the global settings table and, when a project is open,
//! of its `.pytrine/settings.toml`. Pages of sections a project may override
//! have a "Global / This project" switch; in project scope a value is stored
//! in the project file and resetting it falls back to the global value.
//! OK and Apply write the files; Cancel drops the draft. Appearance changes
//! are previewed live.

use std::rc::Rc;

use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    setting::{NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pytrine_core::settings::{get_path, remove_path, set_path};
use pytrine_core::{EXTERNAL_EDITOR_PRESETS, Settings as AppConfig};
use toml::{Table, Value};

use crate::keymap::{self, ACTIONS};
use crate::project::Project;
use crate::settings_store::AppSettings;
use crate::theme::{self, ActiveTheme as _};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Global,
    Project,
}

/// The settings being edited.
struct Draft {
    global: Table,
    project: Option<(Entity<Project>, Table)>,
    scope: Scope,
    defaults: Table,
}

impl Draft {
    fn table(&self, scope: Scope) -> Option<&Table> {
        match scope {
            Scope::Global => Some(&self.global),
            Scope::Project => self.project.as_ref().map(|(_, t)| t),
        }
    }

    fn table_mut(&mut self, scope: Scope) -> Option<&mut Table> {
        match scope {
            Scope::Global => Some(&mut self.global),
            Scope::Project => self.project.as_mut().map(|(_, t)| t),
        }
    }

    /// Scope edits of `key` go to.
    fn scope_for(&self, project_key: bool) -> Scope {
        if project_key && self.project.is_some() {
            self.scope
        } else {
            Scope::Global
        }
    }

    /// Effective value of `key` as seen in `scope`.
    fn value(&self, key: &str, scope: Scope) -> Value {
        if scope == Scope::Project
            && let Some(v) = self.table(Scope::Project).and_then(|t| get_path(t, key))
        {
            return v.clone();
        }
        get_path(&self.global, key)
            .or_else(|| get_path(&self.defaults, key))
            .cloned()
            .unwrap_or(Value::String(String::new()))
    }

    /// Whether `key` is set in `scope` (so it can be reset).
    fn is_set(&self, key: &str, scope: Scope) -> bool {
        self.table(scope)
            .is_some_and(|t| get_path(t, key).is_some())
    }

    fn set(&mut self, key: &str, scope: Scope, value: Value) {
        if self.value(key, scope) == value && !self.is_set(key, scope) {
            // Showing an inherited value must not create an override.
            return;
        }
        if let Some(t) = self.table_mut(scope) {
            set_path(t, key, value);
        }
    }

    fn reset(&mut self, key: &str, scope: Scope) {
        if let Some(t) = self.table_mut(scope) {
            remove_path(t, key);
        }
    }

    fn resolved_global(&self) -> AppConfig {
        AppConfig::resolve(&self.global, None)
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Switch,
    Text,
    /// Comma-separated list of strings.
    List,
    Int {
        min: f64,
        max: f64,
    },
    Float {
        min: f64,
        max: f64,
        step: f64,
    },
    Choice(&'static [(&'static str, &'static str)]),
    /// An installed monospace font family; empty = platform default.
    MonoFont,
}

struct Field {
    key: &'static str,
    title: &'static str,
    description: &'static str,
    kind: Kind,
}

const fn field(
    key: &'static str,
    title: &'static str,
    description: &'static str,
    kind: Kind,
) -> Field {
    Field {
        key,
        title,
        description,
        kind,
    }
}

struct Page {
    title: &'static str,
    description: &'static str,
    /// The section may be overridden per project.
    project: bool,
    fields: &'static [Field],
}

static PAGES: &[Page] = &[
    Page {
        title: "Appearance",
        description: "Theme, fonts and density.",
        project: false,
        fields: &[
            field(
                "appearance.theme",
                "Theme",
                "Applied immediately.",
                Kind::Choice(pytrine_core::ThemeKind::CHOICES),
            ),
            field(
                "appearance.ui_font_size",
                "UI font size",
                "In pixels.",
                Kind::Float {
                    min: 8.0,
                    max: 32.0,
                    step: 1.0,
                },
            ),
            field(
                "appearance.mono_font",
                "Monospace font",
                "Font of the preview and the output.",
                Kind::MonoFont,
            ),
            field(
                "appearance.mono_font_size",
                "Monospace font size",
                "In pixels.",
                Kind::Float {
                    min: 6.0,
                    max: 48.0,
                    step: 0.5,
                },
            ),
            field(
                "appearance.line_height",
                "Line height",
                "Multiple of the monospace font size.",
                Kind::Float {
                    min: 1.0,
                    max: 3.0,
                    step: 0.05,
                },
            ),
            field(
                "appearance.density",
                "Density",
                "Row height of the explorer and the result tree.",
                Kind::Choice(&[("compact", "Compact"), ("comfortable", "Comfortable")]),
            ),
            field(
                "appearance.show_durations",
                "Show durations",
                "Durations in the result tree.",
                Kind::Switch,
            ),
            field(
                "appearance.duration_format",
                "Duration format",
                "",
                Kind::Choice(&[("long", "9 sec 809 ms"), ("short", "9.81s")]),
            ),
            field(
                "appearance.toolbar_labels",
                "Toolbar labels",
                "Text next to the icons of the run toolbar.",
                Kind::Switch,
            ),
        ],
    },
    Page {
        title: "Explorer",
        description: "Which files the explorer shows.",
        project: true,
        fields: &[
            field(
                "explorer.hidden",
                "Hidden files and folders",
                "Comma-separated name patterns, e.g. __pycache__, *.egg-info.",
                Kind::List,
            ),
            field(
                "explorer.respect_gitignore",
                "Respect .gitignore",
                "Hide files ignored by git.",
                Kind::Switch,
            ),
            field(
                "explorer.only_tests",
                "Only files with tests",
                "Show only folders and files that contain tests.",
                Kind::Switch,
            ),
        ],
    },
    Page {
        title: "Editor",
        description: "File preview and the external editor.",
        project: true,
        fields: &[
            field("editor.line_numbers", "Line numbers", "", Kind::Switch),
            field(
                "editor.tab_width",
                "Tab width",
                "Columns a tab expands to.",
                Kind::Int {
                    min: 1.0,
                    max: 16.0,
                },
            ),
            field(
                "editor.external_editor",
                "External editor command",
                "Placeholders {file}, {line}, {column}; empty = the system's default application. Presets below.",
                Kind::Text,
            ),
        ],
    },
    Page {
        title: "Python",
        description: "Interpreter and pytest.",
        project: true,
        fields: &[
            field(
                "python.interpreter",
                "Default interpreter",
                "Path to a python executable (absolute or relative to the project); empty = auto-detect.",
                Kind::Text,
            ),
            field(
                "python.pytest_args",
                "Additional pytest arguments",
                "Added to every run, e.g. -x --tb=short.",
                Kind::Text,
            ),
            field(
                "python.uv_sync",
                "Run uv sync before tests",
                "In uv projects (uv.lock present).",
                Kind::Switch,
            ),
        ],
    },
    Page {
        title: "Runner",
        description: "Runs, history and watch mode.",
        project: true,
        fields: &[
            field(
                "runner.focus_failure",
                "Select the first failure",
                "When a run finishes.",
                Kind::Switch,
            ),
            field(
                "runner.same_target",
                "Running the same target again",
                "",
                Kind::Choice(&[("replace", "Reuse its tab"), ("new", "Open a new tab")]),
            ),
            field(
                "runner.history_limit",
                "Runs kept in history",
                "Per project.",
                Kind::Int {
                    min: 1.0,
                    max: 1000.0,
                },
            ),
            field(
                "runner.max_output_lines",
                "Output lines kept",
                "Per run; older lines are dropped.",
                Kind::Int {
                    min: 1000.0,
                    max: 10_000_000.0,
                },
            ),
            field(
                "runner.kill_timeout_ms",
                "Kill after Stop (ms)",
                "Kill the process if Stop has not ended it; 0 = only on a second Stop.",
                Kind::Int {
                    min: 0.0,
                    max: 600_000.0,
                },
            ),
            field(
                "runner.watch_mode",
                "Watch mode reruns",
                "Default for new run tabs.",
                Kind::Choice(&[
                    ("all", "All tests of the run"),
                    ("failed", "Failed tests"),
                    ("changed", "Tests in changed files"),
                ]),
            ),
            field(
                "runner.watch_debounce_ms",
                "File change debounce (ms)",
                "",
                Kind::Int {
                    min: 20.0,
                    max: 10_000.0,
                },
            ),
        ],
    },
    Page {
        title: "Notifications",
        description: "Desktop notifications when a run finishes.",
        project: false,
        fields: &[
            field(
                "notifications.when",
                "Notify",
                "",
                Kind::Choice(&[
                    ("unfocused", "When the window is not focused"),
                    ("always", "Always"),
                    ("never", "Never"),
                ]),
            ),
            field(
                "notifications.only_failures",
                "Only for failures",
                "",
                Kind::Switch,
            ),
        ],
    },
    Page {
        title: "General",
        description: "",
        project: false,
        fields: &[
            field(
                "general.restore_session",
                "Restore the previous session",
                "Reopen projects on start.",
                Kind::Switch,
            ),
            field(
                "general.recent_projects",
                "Recent projects",
                "Entries on the start screen.",
                Kind::Int {
                    min: 0.0,
                    max: 50.0,
                },
            ),
        ],
    },
];

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    }
}

fn value_number(v: &Value) -> f64 {
    match v {
        Value::Integer(i) => *i as f64,
        Value::Float(f) => *f,
        _ => 0.0,
    }
}

fn setting_item(
    draft: &Entity<Draft>,
    f: &'static Field,
    project_page: bool,
    cx: &App,
) -> SettingItem {
    let key = f.key;
    let scope_of = move |cx: &App, draft: &Entity<Draft>| draft.read(cx).scope_for(project_page);
    let get = {
        let draft = draft.clone();
        move |cx: &App| {
            let scope = scope_of(cx, &draft);
            draft.read(cx).value(key, scope)
        }
    };
    let set = {
        let draft = draft.clone();
        Rc::new(move |value: Value, cx: &mut App| {
            let scope = scope_of(cx, &draft);
            draft.update(cx, |d, cx| {
                d.set(key, scope, value);
                cx.notify();
            });
            if key.starts_with("appearance.") {
                let appearance = draft.read(cx).resolved_global().appearance;
                theme::apply(&appearance, cx);
            }
        })
    };
    let dirty = {
        let draft = draft.clone();
        move |cx: &App| {
            let scope = scope_of(cx, &draft);
            draft.read(cx).is_set(key, scope)
        }
    };
    let reset = {
        let draft = draft.clone();
        move |_: &mut Window, cx: &mut App| {
            let scope = scope_of(cx, &draft);
            draft.update(cx, |d, cx| {
                d.reset(key, scope);
                cx.notify();
            });
            if key.starts_with("appearance.") {
                let appearance = draft.read(cx).resolved_global().appearance;
                theme::apply(&appearance, cx);
            }
        }
    };
    let item = match f.kind {
        Kind::Switch => {
            let set = set.clone();
            SettingItem::new(
                f.title,
                SettingField::switch(
                    move |cx| get(cx).as_bool().unwrap_or(false),
                    move |v, cx| set(Value::Boolean(v), cx),
                )
                .on_reset(dirty, reset),
            )
        }
        Kind::Text => {
            let set = set.clone();
            SettingItem::new(
                f.title,
                SettingField::input(
                    move |cx| value_text(&get(cx)).into(),
                    move |v: SharedString, cx| set(Value::String(v.to_string()), cx),
                )
                .on_reset(dirty, reset),
            )
        }
        Kind::List => {
            let set = set.clone();
            SettingItem::new(
                f.title,
                SettingField::input(
                    move |cx| value_text(&get(cx)).into(),
                    move |v: SharedString, cx| {
                        let items = v
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|s| Value::String(s.to_string()))
                            .collect();
                        set(Value::Array(items), cx)
                    },
                )
                .on_reset(dirty, reset),
            )
            .layout(Axis::Vertical)
        }
        Kind::Int { min, max } => {
            let set = set.clone();
            SettingItem::new(
                f.title,
                SettingField::number_input(
                    NumberFieldOptions {
                        min,
                        max,
                        step: 1.0,
                    },
                    move |cx| value_number(&get(cx)),
                    move |v, cx| set(Value::Integer(v.round() as i64), cx),
                )
                .on_reset(dirty, reset),
            )
        }
        Kind::Float { min, max, step } => {
            let set = set.clone();
            SettingItem::new(
                f.title,
                SettingField::number_input(
                    NumberFieldOptions { min, max, step },
                    move |cx| value_number(&get(cx)),
                    move |v, cx| set(Value::Float((v * 100.0).round() / 100.0), cx),
                )
                .on_reset(dirty, reset),
            )
        }
        Kind::Choice(options) => {
            let set = set.clone();
            SettingItem::new(
                f.title,
                SettingField::dropdown(
                    options
                        .iter()
                        .map(|(v, l)| (SharedString::from(*v), SharedString::from(*l)))
                        .collect(),
                    move |cx| value_text(&get(cx)).into(),
                    move |v: SharedString, cx| set(Value::String(v.to_string()), cx),
                )
                .on_reset(dirty, reset),
            )
        }
        Kind::MonoFont => {
            let set = set.clone();
            let current = value_text(&get(cx));
            let mut options: Vec<(SharedString, SharedString)> =
                vec![("".into(), "Platform default".into())];
            let families = crate::fonts::monospace_families(cx);
            // Keep a font set by hand (or no longer installed) selectable.
            if !current.is_empty() && !families.contains(&current) {
                options.push((
                    current.clone().into(),
                    format!("{current} (not found)").into(),
                ));
            }
            options.extend(
                families
                    .iter()
                    .map(|f| (SharedString::from(f.clone()), SharedString::from(f.clone()))),
            );
            SettingItem::new(
                f.title,
                SettingField::scrollable_dropdown(
                    options,
                    move |cx| value_text(&get(cx)).into(),
                    move |v: SharedString, cx| set(Value::String(v.to_string()), cx),
                )
                .on_reset(dirty, reset),
            )
        }
    };
    let item = item.keywords([f.key.replace(['.', '_'], " ")]);
    if f.description.is_empty() {
        item
    } else {
        item.description(f.description)
    }
}

fn scope_switch(draft: &Entity<Draft>, cx: &App) -> AnyElement {
    let d = draft.read(cx);
    let Some((project, _)) = &d.project else {
        return div().into_any_element();
    };
    let name = crate::explorer::project_name(project.read(cx).root());
    let scope = d.scope;
    let colors = cx.app_theme().colors;
    let button = |id: &'static str, label: String, value: Scope| {
        let draft = draft.clone();
        Button::new(id)
            .small()
            .label(label)
            .when(scope == value, |b| b.primary())
            .when(scope != value, |b| b.ghost())
            .on_click(move |_, _, cx| {
                draft.update(cx, |d, cx| {
                    d.scope = value;
                    cx.notify();
                })
            })
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .p_0p5()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .child(button("scope-global", "Global".into(), Scope::Global))
        .child(button(
            "scope-project",
            format!("This project ({name})"),
            Scope::Project,
        ))
        .into_any_element()
}

fn editor_presets(draft: &Entity<Draft>) -> SettingItem {
    let draft = draft.clone();
    SettingItem::render(move |_, _, cx| {
        let colors = cx.app_theme().colors;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1()
            .text_xs()
            .text_color(colors.text_muted)
            .child("Presets:");
        for (i, (name, command)) in EXTERNAL_EDITOR_PRESETS.iter().enumerate() {
            let draft = draft.clone();
            row = row.child(
                Button::new(("preset", i))
                    .xsmall()
                    .ghost()
                    .label(*name)
                    .tooltip(*command)
                    .on_click(move |_, _, cx| {
                        draft.update(cx, |d, cx| {
                            let scope = d.scope_for(true);
                            d.set(
                                "editor.external_editor",
                                scope,
                                Value::String(command.to_string()),
                            );
                            cx.notify();
                        })
                    }),
            );
        }
        row
    })
}

/// The keymap page: one input per action, with conflicts and errors shown.
fn keymap_page(draft: &Entity<Draft>, cx: &App) -> SettingPage {
    let overrides = AppConfig::resolve(&draft.read(cx).global, None).keymap;
    let conflicts = keymap::conflicts(&overrides);
    let mut group = SettingGroup::new().title("Shortcuts").description(
        "Keystrokes like ctrl-shift-p or cmd-k (sequences separated by spaces); empty = no shortcut.",
    );
    for spec in ACTIONS {
        let id = spec.id;
        let key = format!("keymap.{id}");
        let get = {
            let draft = draft.clone();
            let key = key.clone();
            move |cx: &App| -> SharedString {
                match get_path(&draft.read(cx).global, &key) {
                    Some(v) => value_text(v).into(),
                    None => spec.default_keys().into(),
                }
            }
        };
        let set = {
            let draft = draft.clone();
            let key = key.clone();
            move |v: SharedString, cx: &mut App| {
                draft.update(cx, |d, cx| {
                    let v = v.trim().to_string();
                    if v == spec.default_keys() {
                        remove_path(&mut d.global, &key);
                    } else {
                        set_path(&mut d.global, &key, Value::String(v));
                    }
                    cx.notify();
                })
            }
        };
        let dirty = {
            let draft = draft.clone();
            let key = key.clone();
            move |cx: &App| get_path(&draft.read(cx).global, &key).is_some()
        };
        let reset = {
            let draft = draft.clone();
            move |_: &mut Window, cx: &mut App| {
                draft.update(cx, |d, cx| {
                    remove_path(&mut d.global, &key);
                    cx.notify();
                })
            }
        };
        let keys = spec.keys(&overrides).to_string();
        let mut notes = Vec::new();
        if let Err(err) = keymap::validate(&keys, cx) {
            notes.push(format!("Invalid: {err}"));
        }
        if let Some(others) = conflicts.get(id) {
            let names: Vec<&str> = others
                .iter()
                .filter_map(|o| ACTIONS.iter().find(|s| s.id == *o).map(|s| s.label))
                .collect();
            notes.push(format!("Conflicts with: {}", names.join(", ")));
        }
        let mut item = SettingItem::new(
            spec.label,
            SettingField::input(get, set).on_reset(dirty, reset),
        )
        .keywords([id.replace('_', " "), keys.clone()]);
        if !notes.is_empty() {
            item = item.description(notes.join(" · "));
        }
        group = group.item(item);
    }
    SettingPage::new("Keymap")
        .description("Shortcuts apply when you press Apply or OK.")
        .group(group)
}

fn build_pages(draft: &Entity<Draft>, cx: &App) -> Vec<SettingPage> {
    let has_project = draft.read(cx).project.is_some();
    let mut pages: Vec<SettingPage> = PAGES
        .iter()
        .map(|page| {
            let mut group = SettingGroup::new();
            for f in page.fields {
                group = group.item(setting_item(draft, f, page.project, cx));
                if f.key == "editor.external_editor" {
                    group = group.item(editor_presets(draft));
                }
            }
            let mut p = SettingPage::new(page.title).group(group);
            if !page.description.is_empty() {
                p = p.description(page.description);
            }
            if page.project && has_project {
                let draft = draft.clone();
                p = p.title_suffix(move |_, cx| scope_switch(&draft, cx));
            }
            p
        })
        .collect();
    pages.insert(PAGES.len() - 1, keymap_page(draft, cx));
    pages
}

fn apply(draft: &Entity<Draft>, cx: &mut App) {
    let (global, project) = {
        let d = draft.read(cx);
        (d.global.clone(), d.project.clone())
    };
    AppSettings::set_table(global, true, cx);
    if let Some((project, table)) = project {
        project.update(cx, |p, cx| p.set_overrides(table, true, cx));
    }
}

/// Default and minimum size of the settings body (the pages area) and the
/// distance from the top of the window when not moved.
const DEFAULT_SIZE: Size<Pixels> = Size {
    width: px(960.),
    height: px(560.),
};
const MIN_SIZE: Size<Pixels> = Size {
    width: px(640.),
    height: px(280.),
};
const TOP: Pixels = px(48.);
/// Height the dialog adds around the body (title, footer, paddings, gaps).
const CHROME_HEIGHT: Pixels = px(150.);
/// Room kept between the dialog and the window edges.
const EDGE: Pixels = px(8.);

/// Position (offset from the default, centered placement) and body size of
/// the settings dialog, kept while the app runs.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Geometry {
    offset: Point<Pixels>,
    size: Size<Pixels>,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            offset: point(px(0.), px(0.)),
            size: DEFAULT_SIZE,
        }
    }
}

impl Geometry {
    /// Fits the dialog into a viewport: the size first, then the position,
    /// so that the whole dialog stays visible.
    fn clamp(self, viewport: Size<Pixels>) -> Self {
        let max_w = (viewport.width - EDGE * 2.).max(MIN_SIZE.width);
        let max_h = (viewport.height - TOP - CHROME_HEIGHT - EDGE).max(MIN_SIZE.height);
        let width = self.size.width.clamp(MIN_SIZE.width, max_w);
        let height = self.size.height.clamp(MIN_SIZE.height, max_h);
        let base_left = (viewport.width - width) / 2.;
        let room_x = (base_left - EDGE).max(px(0.));
        let x = self.offset.x.clamp(-room_x, room_x);
        let max_y = (viewport.height - TOP - height - CHROME_HEIGHT - EDGE).max(px(0.));
        let y = self.offset.y.clamp(EDGE - TOP, max_y);
        Self {
            offset: point(x, y),
            size: size(width, height),
        }
    }
}

/// What a drag on the dialog does.
#[derive(Debug, Clone, Copy)]
enum DialogDrag {
    Move,
    Resize,
}

/// Drag preview: nothing, the dialog itself moves.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The dialog geometry and, during a drag, the mouse position and geometry
/// at its start.
#[derive(Default)]
struct DialogGeometry {
    current: Geometry,
    start: Option<(Point<Pixels>, Geometry)>,
}

impl Global for DialogGeometry {}

impl DialogGeometry {
    fn current(viewport: Size<Pixels>, cx: &App) -> Geometry {
        cx.try_global::<Self>()
            .map(|g| g.current)
            .unwrap_or_default()
            .clamp(viewport)
    }

    fn begin(mouse: Point<Pixels>, viewport: Size<Pixels>, cx: &mut App) {
        let current = Self::current(viewport, cx);
        let g = cx.default_global::<Self>();
        g.current = current;
        g.start = Some((mouse, current));
    }

    fn drag(kind: DialogDrag, mouse: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let viewport = window.viewport_size();
        let g = cx.default_global::<Self>();
        let Some((start_mouse, start)) = g.start else {
            return;
        };
        let delta = mouse - start_mouse;
        let next = match kind {
            DialogDrag::Move => Geometry {
                offset: start.offset + delta,
                ..start
            },
            DialogDrag::Resize => {
                // The dialog is centered horizontally: shift it by half the
                // width change so its left edge stays put.
                let wanted = size(start.size.width + delta.x, start.size.height + delta.y);
                let fitted = Geometry {
                    offset: start.offset,
                    size: wanted,
                }
                .clamp(viewport)
                .size;
                Geometry {
                    offset: point(
                        start.offset.x + (fitted.width - start.size.width) / 2.,
                        start.offset.y,
                    ),
                    size: fitted,
                }
            }
        }
        .clamp(viewport);
        if next != g.current {
            g.current = next;
            window.refresh();
        }
    }

    fn end(cx: &mut App) {
        cx.default_global::<Self>().start = None;
    }
}

/// The dialog title: drag it to move the dialog, double-click to restore
/// the default size and position.
/// Cancel, Apply and OK share one width.
const FOOTER_BUTTON_WIDTH: Pixels = px(76.);

fn drag_title(colors: theme::ThemeColors) -> impl IntoElement {
    div()
        .id("settings-drag")
        .w_full()
        .cursor_move()
        .child("Settings")
        .on_mouse_down(MouseButton::Left, |event, window, cx| {
            if event.click_count == 2 {
                cx.set_global(DialogGeometry::default());
                window.refresh();
            } else {
                DialogGeometry::begin(event.position, window.viewport_size(), cx);
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, cx| DialogGeometry::end(cx))
        .on_drag(DialogDrag::Move, |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move::<DialogDrag>(|event, window, cx| {
            let kind = *event.drag(cx);
            DialogGeometry::drag(kind, event.event.position, window, cx);
        })
        .text_color(colors.text)
}

/// The grip in the bottom right corner that resizes the dialog.
fn resize_grip(colors: theme::ThemeColors) -> impl IntoElement {
    div()
        .id("settings-resize")
        .absolute()
        .right(px(-12.))
        .bottom(px(-12.))
        .size(px(14.))
        .cursor(CursorStyle::ResizeUpLeftDownRight)
        .child(
            div()
                .absolute()
                .right(px(3.))
                .bottom(px(3.))
                .size(px(7.))
                .border_r_2()
                .border_b_2()
                .border_color(colors.text_muted),
        )
        .on_mouse_down(MouseButton::Left, |event, window, cx| {
            cx.stop_propagation();
            DialogGeometry::begin(event.position, window.viewport_size(), cx);
        })
        .on_mouse_up(MouseButton::Left, |_, _, cx| DialogGeometry::end(cx))
        .on_drag(DialogDrag::Resize, |_, _, _, cx| cx.new(|_| NoPreview))
}

/// Opens the settings dialog; `project` is the active project, if any.
pub fn open(project: Option<Entity<Project>>, window: &mut Window, cx: &mut App) {
    let project = project.map(|p| {
        let table = p.read(cx).overrides().clone();
        (p, table)
    });
    let global = AppSettings::table(cx).clone();
    let draft = cx.new(|_| Draft {
        global,
        project,
        scope: Scope::Global,
        defaults: AppConfig::defaults_table(),
    });
    // Redraw the dialog when the draft changes (descriptions, scope).
    let observe = window.observe(&draft, cx, |_, window, _| window.refresh());
    let observe = Rc::new(std::cell::RefCell::new(Some(observe)));
    window.open_dialog(cx, move |dialog, window, cx| {
        let colors = cx.app_theme().colors;
        let pages = build_pages(&draft, cx);
        let (ok, apply_draft, cancel) = (draft.clone(), draft.clone(), draft.clone());
        let observe = observe.clone();
        let file_draft = draft.clone();
        let geometry = DialogGeometry::current(window.viewport_size(), cx);
        dialog
            .w(geometry.size.width)
            .margin_top(TOP)
            .relative()
            .left(geometry.offset.x)
            .top(geometry.offset.y)
            .title(drag_title(colors))
            .child(
                div()
                    .h(geometry.size.height)
                    .border_1()
                    .border_color(colors.border)
                    .rounded_md()
                    .child(
                        Settings::new("pytrine-settings")
                            .pages(pages)
                            .sidebar_width(px(200.)),
                    ),
            )
            .footer(
                div()
                    .relative()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(resize_grip(colors))
                    .child(
                        Button::new("open-settings-file")
                            .ghost()
                            .small()
                            .label("Open settings file")
                            .tooltip("Edit the TOML file; changes are picked up automatically")
                            .on_click(move |_, window, cx| {
                                let d = file_draft.read(cx);
                                let path = match (&d.project, d.scope) {
                                    (Some((p, _)), Scope::Project) => {
                                        Some(AppConfig::project_path(p.read(cx).root()))
                                    }
                                    _ => AppConfig::default_path(),
                                };
                                let Some(path) = path else { return };
                                if !path.exists() {
                                    if let Some(parent) = path.parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    let _ = std::fs::write(&path, "");
                                }
                                let command = AppSettings::get(cx).editor.external_editor.clone();
                                crate::external::open_in_editor(&command, &path, 1, window, cx);
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("settings-cancel")
                            .small()
                            .min_w(FOOTER_BUTTON_WIDTH)
                            .label("Cancel")
                            .on_click(move |_, window, cx| {
                                let _ = &cancel;
                                // Undo the live preview.
                                let appearance = AppSettings::get(cx).appearance.clone();
                                theme::apply(&appearance, cx);
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("settings-apply")
                            .small()
                            .min_w(FOOTER_BUTTON_WIDTH)
                            .label("Apply")
                            .on_click(move |_, _, cx| apply(&apply_draft, cx)),
                    )
                    .child(
                        Button::new("settings-ok")
                            .small()
                            .min_w(FOOTER_BUTTON_WIDTH)
                            .primary()
                            .label("OK")
                            .on_click(move |_, window, cx| {
                                apply(&ok, cx);
                                observe.borrow_mut().take();
                                window.close_dialog(cx);
                            }),
                    ),
            )
            .on_cancel(|_, _, cx| {
                let appearance = AppSettings::get(cx).appearance.clone();
                theme::apply(&appearance, cx);
                true
            })
    });
}
