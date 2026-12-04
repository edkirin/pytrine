//! Application settings.
//!
//! Settings come in two layers, both TOML: the global file in the platform
//! config directory (e.g. `~/.config/pytrine/settings.toml`) and an optional
//! per-project file `.pytrine/settings.toml`. A project file may override the
//! sections listed in [`PROJECT_SECTIONS`]; the effective settings are the
//! defaults, overlaid with the global table, overlaid with the project table.
//!
//! The layers are kept as raw TOML tables so that a dialog can edit single
//! keys in either layer and reset a key by removing it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

/// Sections a project's `.pytrine/settings.toml` may override.
pub const PROJECT_SECTIONS: &[&str] = &["explorer", "editor", "python", "runner"];

/// A color theme. `Light` and `Dark` are Pytrine's own palettes; the rest
/// follow popular editor themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeKind {
    Light,
    #[default]
    Dark,
    OneDark,
    OneLight,
    GithubDark,
    GithubLight,
    Dracula,
    Monokai,
    SolarizedDark,
    SolarizedLight,
    Nord,
    GruvboxDark,
    TokyoNight,
    CatppuccinMocha,
    CatppuccinLatte,
}

impl ThemeKind {
    /// Every theme as `(settings value, display name)`, in menu order.
    pub const CHOICES: &'static [(&'static str, &'static str)] = &[
        ("dark", "Pytrine Dark"),
        ("light", "Pytrine Light"),
        ("one_dark", "One Dark"),
        ("one_light", "One Light"),
        ("github_dark", "GitHub Dark"),
        ("github_light", "GitHub Light"),
        ("dracula", "Dracula"),
        ("monokai", "Monokai"),
        ("solarized_dark", "Solarized Dark"),
        ("solarized_light", "Solarized Light"),
        ("nord", "Nord"),
        ("gruvbox_dark", "Gruvbox Dark"),
        ("tokyo_night", "Tokyo Night"),
        ("catppuccin_mocha", "Catppuccin Mocha"),
        ("catppuccin_latte", "Catppuccin Latte"),
    ];

    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            ThemeKind::Light
                | ThemeKind::OneLight
                | ThemeKind::GithubLight
                | ThemeKind::SolarizedLight
                | ThemeKind::CatppuccinLatte
        )
    }

    /// The light/dark counterpart of the theme; themes without one switch
    /// to Pytrine's own light or dark theme.
    pub fn toggled(self) -> Self {
        match self {
            ThemeKind::Light => ThemeKind::Dark,
            ThemeKind::Dark => ThemeKind::Light,
            ThemeKind::OneDark => ThemeKind::OneLight,
            ThemeKind::OneLight => ThemeKind::OneDark,
            ThemeKind::GithubDark => ThemeKind::GithubLight,
            ThemeKind::GithubLight => ThemeKind::GithubDark,
            ThemeKind::SolarizedDark => ThemeKind::SolarizedLight,
            ThemeKind::SolarizedLight => ThemeKind::SolarizedDark,
            ThemeKind::CatppuccinMocha => ThemeKind::CatppuccinLatte,
            ThemeKind::CatppuccinLatte => ThemeKind::CatppuccinMocha,
            ThemeKind::Dracula
            | ThemeKind::Monokai
            | ThemeKind::Nord
            | ThemeKind::GruvboxDark
            | ThemeKind::TokyoNight => ThemeKind::Light,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DurationFormat {
    /// `9 sec 809 ms`
    #[default]
    Long,
    /// `9.81s`
    Short,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: ThemeKind,
    /// UI font size in pixels.
    pub ui_font_size: f32,
    /// Monospace font for the preview and the output; empty = platform default.
    pub mono_font: String,
    pub mono_font_size: f32,
    /// Line height as a multiple of the monospace font size.
    pub line_height: f32,
    pub density: Density,
    pub show_durations: bool,
    pub duration_format: DurationFormat,
    /// Text labels next to the icons of the run toolbar.
    pub toolbar_labels: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeKind::default(),
            ui_font_size: 14.0,
            mono_font: String::new(),
            mono_font_size: 12.5,
            line_height: 1.45,
            density: Density::default(),
            show_durations: true,
            duration_format: DurationFormat::default(),
            toolbar_labels: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Explorer {
    /// Glob patterns matched against file and folder names.
    pub hidden: Vec<String>,
    pub respect_gitignore: bool,
    /// Show only folders and files containing tests.
    pub only_tests: bool,
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            hidden: crate::ExplorerOptions::default().hidden_patterns,
            respect_gitignore: true,
            only_tests: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Editor {
    pub line_numbers: bool,
    /// Columns a tab character expands to in the preview.
    pub tab_width: u32,
    /// Command opening a file in an external editor, with `{file}`, `{line}`
    /// and `{column}` placeholders. Empty: the system's default application.
    pub external_editor: String,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            line_numbers: true,
            tab_width: 4,
            external_editor: String::new(),
        }
    }
}

/// Ready-made external editor commands: (name, command).
pub const EXTERNAL_EDITOR_PRESETS: &[(&str, &str)] = &[
    ("VS Code", "code -g {file}:{line}:{column}"),
    ("PyCharm", "pycharm --line {line} {file}"),
    ("Zed", "zed {file}:{line}:{column}"),
    ("Neovim", "nvim +{line} {file}"),
    ("Sublime Text", "subl {file}:{line}:{column}"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Python {
    /// Default interpreter path; empty = auto-detect.
    pub interpreter: String,
    /// Extra pytest arguments added to every run (shell syntax).
    pub pytest_args: String,
    /// Run `uv sync` before tests in uv projects.
    pub uv_sync: bool,
}

impl Default for Python {
    fn default() -> Self {
        Self {
            interpreter: String::new(),
            pytest_args: String::new(),
            uv_sync: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SameTarget {
    /// Rerun in the existing tab.
    #[default]
    Replace,
    /// Open a new tab.
    New,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WatchMode {
    /// Rerun the whole run.
    #[default]
    All,
    /// Rerun failed tests (all when none failed).
    Failed,
    /// Run the changed test files (the whole run when none is a test file).
    Changed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Runner {
    /// Select the first failed test when a run finishes.
    pub focus_failure: bool,
    pub same_target: SameTarget,
    /// Runs kept in history per project.
    pub history_limit: u32,
    /// Output lines kept per run.
    pub max_output_lines: u32,
    /// After Stop, kill the process if it is still running after this many
    /// milliseconds; 0 = only on a second Stop.
    pub kill_timeout_ms: u64,
    pub watch_mode: WatchMode,
    pub watch_debounce_ms: u64,
}

impl Default for Runner {
    fn default() -> Self {
        Self {
            focus_failure: true,
            same_target: SameTarget::default(),
            history_limit: 50,
            max_output_lines: 100_000,
            kill_timeout_ms: 3_000,
            watch_mode: WatchMode::default(),
            watch_debounce_ms: 300,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyWhen {
    Always,
    /// Only when the window is not focused.
    #[default]
    Unfocused,
    Never,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Notifications {
    pub when: NotifyWhen,
    /// Notify only about runs with failures.
    pub only_failures: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub restore_session: bool,
    /// Entries in the recent projects list.
    pub recent_projects: u32,
}

impl Default for General {
    fn default() -> Self {
        Self {
            restore_session: true,
            recent_projects: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub explorer: Explorer,
    pub editor: Editor,
    pub python: Python,
    pub runner: Runner,
    pub notifications: Notifications,
    pub general: General,
    /// Shortcut overrides: action name -> keystrokes (`ctrl-shift-p`); an
    /// empty string unbinds the action.
    pub keymap: BTreeMap<String, String>,
}

impl Settings {
    /// Location of the global settings file, if the platform has a config dir.
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "pytrine")
            .map(|dirs| dirs.config_dir().join("settings.toml"))
    }

    /// The project settings file of `root`.
    pub fn project_path(root: &Path) -> PathBuf {
        root.join(".pytrine").join("settings.toml")
    }

    /// All settings at their defaults, as a table.
    pub fn defaults_table() -> Table {
        match Value::try_from(Settings::default()) {
            Ok(Value::Table(t)) => t,
            _ => Table::new(),
        }
    }

    pub fn from_table(table: &Table) -> Result<Self> {
        Ok(Value::Table(table.clone()).try_into()?)
    }

    /// Effective settings: defaults < `global` < `project` (only the
    /// [`PROJECT_SECTIONS`] of `project` are used). Invalid values make the
    /// offending layer be ignored.
    pub fn resolve(global: &Table, project: Option<&Table>) -> Self {
        let mut merged = global.clone();
        if let Some(project) = project {
            merge(&mut merged, &project_only(project));
            match Self::from_table(&merged) {
                Ok(settings) => return settings,
                Err(err) => log::warn!("invalid project settings: {err:#}"),
            }
        }
        Self::from_table(global).unwrap_or_else(|err| {
            log::warn!("invalid settings: {err:#}");
            Self::default()
        })
    }

    /// Loads a settings table; a missing file yields an empty table.
    pub fn load_table(path: &Path) -> Result<Table> {
        match std::fs::read_to_string(path) {
            Ok(text) => text
                .parse::<Table>()
                .with_context(|| format!("invalid settings file {}", path.display())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Table::new()),
            Err(err) => Err(err).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    /// Writes a settings table, dropping empty sections. An empty table
    /// removes the file (so projects don't get a stray `.pytrine/`).
    pub fn save_table(path: &Path, table: &Table) -> Result<()> {
        let mut table = table.clone();
        table.retain(|_, v| !matches!(v, Value::Table(t) if t.is_empty()));
        if table.is_empty() {
            return match std::fs::remove_file(path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
                _ => Ok(()),
            };
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, toml::to_string_pretty(&table)?)
            .with_context(|| format!("cannot write {}", path.display()))
    }

    /// The global settings table, empty on any error.
    pub fn load_global_table() -> Table {
        let Some(path) = Self::default_path() else {
            return Table::new();
        };
        Self::load_table(&path).unwrap_or_else(|err| {
            log::warn!("{err:#}");
            Table::new()
        })
    }

    /// The effective global settings.
    pub fn load() -> Self {
        Self::resolve(&Self::load_global_table(), None)
    }

    /// Sets one key in the global file (e.g. the theme toggle).
    pub fn save_global_value(key: &str, value: Value) -> Result<()> {
        let path = Self::default_path().context("no config directory on this platform")?;
        let mut table = Self::load_table(&path)?;
        set_path(&mut table, key, value);
        Self::save_table(&path, &table)
    }
}

/// The overridable sections of a project table.
fn project_only(project: &Table) -> Table {
    project
        .iter()
        .filter(|(k, _)| PROJECT_SECTIONS.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Overlays `over` onto `base`, merging nested tables.
pub fn merge(base: &mut Table, over: &Table) {
    for (key, value) in over {
        match (base.get_mut(key), value) {
            (Some(Value::Table(b)), Value::Table(o)) => merge(b, o),
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Value at a dotted key path (`runner.history_limit`).
pub fn get_path<'a>(table: &'a Table, key: &str) -> Option<&'a Value> {
    let mut parts = key.split('.');
    let mut value = table.get(parts.next()?)?;
    for part in parts {
        value = value.as_table()?.get(part)?;
    }
    Some(value)
}

/// Sets the value at a dotted key path, creating tables on the way.
pub fn set_path(table: &mut Table, key: &str, value: Value) {
    let mut parts: Vec<&str> = key.split('.').collect();
    let Some(last) = parts.pop() else { return };
    let mut current = table;
    for part in parts {
        let entry = current
            .entry(part.to_string())
            .or_insert_with(|| Value::Table(Table::new()));
        if !entry.is_table() {
            *entry = Value::Table(Table::new());
        }
        current = entry.as_table_mut().expect("just made a table");
    }
    current.insert(last.to_string(), value);
}

/// Removes the value at a dotted key path; returns whether it was there.
pub fn remove_path(table: &mut Table, key: &str) -> bool {
    let mut parts: Vec<&str> = key.split('.').collect();
    let Some(last) = parts.pop() else {
        return false;
    };
    let mut current = table;
    for part in parts {
        match current.get_mut(part).and_then(Value::as_table_mut) {
            Some(t) => current = t,
            None => return false,
        }
    }
    current.remove(last).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip() {
        let table = Settings::defaults_table();
        assert_eq!(Settings::from_table(&table).unwrap(), Settings::default());
        assert_eq!(
            Settings::from_table(&Table::new()).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn project_overrides_only_its_sections() {
        let global: Table = "[runner]\nhistory_limit = 7\nwatch_debounce_ms = 100\n\
                             [appearance]\ntheme = \"light\"\n"
            .parse()
            .unwrap();
        let project: Table = "[runner]\nhistory_limit = 3\n[appearance]\ntheme = \"dark\"\n"
            .parse()
            .unwrap();
        let s = Settings::resolve(&global, Some(&project));
        assert_eq!(s.runner.history_limit, 3);
        assert_eq!(s.runner.watch_debounce_ms, 100);
        // appearance is global-only
        assert_eq!(s.appearance.theme, ThemeKind::Light);
    }

    #[test]
    fn invalid_project_layer_is_ignored() {
        let global: Table = "[runner]\nhistory_limit = 7\n".parse().unwrap();
        let project: Table = "[runner]\nhistory_limit = \"many\"\n".parse().unwrap();
        assert_eq!(
            Settings::resolve(&global, Some(&project))
                .runner
                .history_limit,
            7
        );
    }

    #[test]
    fn theme_choices_cover_every_theme() {
        let kinds: Vec<ThemeKind> = ThemeKind::CHOICES
            .iter()
            .map(|(id, _)| Value::String(id.to_string()).try_into().unwrap())
            .collect();
        for kind in &kinds {
            assert_eq!(kinds.iter().filter(|k| *k == kind).count(), 1);
            assert_eq!(kind.toggled().is_dark(), !kind.is_dark(), "{kind:?}");
        }
        // Adding a variant without a choice entry fails here.
        assert_eq!(kinds.len(), 15);
    }

    #[test]
    fn key_paths() {
        let mut t = Table::new();
        set_path(&mut t, "a.b.c", Value::Integer(1));
        assert_eq!(get_path(&t, "a.b.c"), Some(&Value::Integer(1)));
        assert!(remove_path(&mut t, "a.b.c"));
        assert!(!remove_path(&mut t, "a.b.c"));
        assert_eq!(get_path(&t, "a.b.c"), None);
    }

    #[test]
    fn save_table_drops_empty_and_removes_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".pytrine/settings.toml");
        let mut t = Table::new();
        set_path(&mut t, "runner.history_limit", Value::Integer(5));
        Settings::save_table(&path, &t).unwrap();
        assert_eq!(Settings::load_table(&path).unwrap(), t);
        remove_path(&mut t, "runner.history_limit");
        Settings::save_table(&path, &t).unwrap();
        assert!(!path.exists());
    }
}
