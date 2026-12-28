//! Application actions, their default shortcuts and user overrides.
//!
//! Overrides come from `[keymap]` in the settings (`action = "ctrl-shift-x"`,
//! empty = unbound). They are applied without clearing the keymap (which
//! would drop the bindings of library widgets): a changed shortcut binds the
//! old keys to `NoAction` and the new ones to the action. Later bindings take
//! precedence, so this can be repeated for every change.

use std::collections::BTreeMap;

use gpui_kit::component::input;
use gpui_kit::*;

use crate::text_selection::{CopySelection, SelectAllText, TEXT_CONTEXT};

/// Key context of gpui-kit's text inputs (`InputState`).
const INPUT_CONTEXT: &str = "Input";

/// Key context of the project explorer's tree (not its filter bar), where
/// `/` opens the filter.
pub const PROJECT_TREE_CONTEXT: &str = "ProjectTree";

actions!(
    pytrine,
    [
        OpenProject,
        SwitchProject,
        CloseProject,
        ToggleTheme,
        CloseTab,
        CloseOtherTabs,
        Quit,
        Rerun,
        RerunFailed,
        StopRun,
        ToggleWatch,
        CommandPalette,
        QuickOpen,
        OpenSettings,
        ShowHistory,
        OpenInExternalEditor,
        ReloadProject,
        Find,
        FindNext,
        FindPrevious,
        GoToLine,
        ToggleSoftWrap,
        ToggleFileTests,
        LocateFile,
        FilterExplorer,
        About,
    ]
);

/// An action that can be bound and run from the command palette.
pub struct ActionSpec {
    /// Stable id used in the settings file.
    pub id: &'static str,
    pub label: &'static str,
    /// Default keystrokes for Linux/Windows and for macOS; empty = none.
    pub default: &'static str,
    pub default_mac: &'static str,
    pub build: fn() -> Box<dyn Action>,
}

impl ActionSpec {
    pub fn default_keys(&self) -> &'static str {
        if cfg!(target_os = "macos") {
            self.default_mac
        } else {
            self.default
        }
    }

    /// Effective keystrokes given the overrides.
    pub fn keys<'a>(&'a self, overrides: &'a BTreeMap<String, String>) -> &'a str {
        overrides
            .get(self.id)
            .map(String::as_str)
            .unwrap_or(self.default_keys())
            .trim()
    }
}

macro_rules! spec {
    ($id:literal, $label:literal, $default:literal, $mac:literal, $action:expr) => {
        ActionSpec {
            id: $id,
            label: $label,
            default: $default,
            default_mac: $mac,
            build: || Box::new($action),
        }
    };
}

pub static ACTIONS: &[ActionSpec] = &[
    spec!(
        "command_palette",
        "Command palette",
        "ctrl-shift-p",
        "cmd-shift-p",
        CommandPalette
    ),
    spec!(
        "quick_open",
        "Go to file or test",
        "ctrl-p",
        "cmd-p",
        QuickOpen
    ),
    spec!(
        "open_project",
        "Open project…",
        "ctrl-o",
        "cmd-o",
        OpenProject
    ),
    spec!(
        "switch_project",
        "Switch project…",
        "ctrl-alt-o",
        "cmd-alt-o",
        SwitchProject
    ),
    spec!("close_project", "Close project", "", "", CloseProject),
    spec!("open_settings", "Settings", "ctrl-,", "cmd-,", OpenSettings),
    spec!("rerun", "Rerun", "shift-f10", "shift-f10", Rerun),
    spec!(
        "rerun_failed",
        "Rerun failed tests",
        "ctrl-shift-f10",
        "cmd-shift-f10",
        RerunFailed
    ),
    spec!("stop_run", "Stop run", "ctrl-f2", "cmd-f2", StopRun),
    spec!(
        "toggle_watch",
        "Toggle watch mode (rerun on file change)",
        "",
        "",
        ToggleWatch
    ),
    spec!(
        "show_history",
        "Run history",
        "ctrl-h",
        "cmd-y",
        ShowHistory
    ),
    spec!(
        "open_in_external_editor",
        "Open in external editor",
        "ctrl-alt-e",
        "cmd-alt-e",
        OpenInExternalEditor
    ),
    spec!("find", "Find", "ctrl-f", "cmd-f", Find),
    spec!("find_next", "Find next", "f3", "f3", FindNext),
    spec!(
        "find_previous",
        "Find previous",
        "shift-f3",
        "shift-f3",
        FindPrevious
    ),
    spec!("go_to_line", "Go to line", "ctrl-g", "ctrl-g", GoToLine),
    spec!(
        "toggle_soft_wrap",
        "Toggle soft wrap (preview / output)",
        "alt-z",
        "alt-z",
        ToggleSoftWrap
    ),
    spec!(
        "toggle_file_tests",
        "Toggle tests panel (preview)",
        "alt-t",
        "alt-t",
        ToggleFileTests
    ),
    spec!(
        "locate_file",
        "Locate file in project explorer",
        "ctrl-l",
        "cmd-l",
        LocateFile
    ),
    spec!(
        "filter_explorer",
        "Filter project explorer",
        "",
        "",
        FilterExplorer
    ),
    spec!("reload_project", "Reload project", "", "", ReloadProject),
    spec!(
        "toggle_theme",
        "Toggle light/dark theme",
        "",
        "",
        ToggleTheme
    ),
    spec!("close_tab", "Close tab", "ctrl-w", "cmd-w", CloseTab),
    spec!(
        "close_other_tabs",
        "Close other tabs",
        "ctrl-shift-w",
        "cmd-alt-w",
        CloseOtherTabs
    ),
    spec!("about", "About Pytrine", "", "", About),
    spec!("quit", "Quit", "ctrl-q", "cmd-q", Quit),
];

/// Checks a keystroke sequence (`ctrl-k ctrl-s`); empty is valid (unbound).
pub fn validate(keys: &str, cx: &App) -> Result<(), String> {
    if keys.trim().is_empty() {
        return Ok(());
    }
    KeyBinding::load(keys, Box::new(NoAction), None, false, None, cx)
        .map(|_| ())
        .map_err(|err| err.to_string())
}

/// Ids of actions sharing their effective shortcut with another action.
pub fn conflicts(
    overrides: &BTreeMap<String, String>,
) -> BTreeMap<&'static str, Vec<&'static str>> {
    let mut by_keys: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for spec in ACTIONS {
        let keys = spec.keys(overrides);
        if !keys.is_empty() {
            by_keys
                .entry(keys.to_lowercase())
                .or_default()
                .push(spec.id);
        }
    }
    let mut out = BTreeMap::new();
    for ids in by_keys.values().filter(|ids| ids.len() > 1) {
        for &id in ids {
            out.insert(id, ids.iter().copied().filter(|&o| o != id).collect());
        }
    }
    out
}

fn bind(keys: &str, action: Box<dyn Action>, cx: &mut App) {
    if keys.is_empty() {
        return;
    }
    match KeyBinding::load(keys, action, None, false, None, cx) {
        Ok(binding) => cx.bind_keys([binding]),
        Err(err) => log::warn!("invalid shortcut {keys:?}: {err}"),
    }
}

/// Binds every action with `overrides` applied; call once at startup.
pub fn init(overrides: &BTreeMap<String, String>, cx: &mut App) {
    for spec in ACTIONS {
        bind(spec.keys(overrides), (spec.build)(), cx);
    }
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-c"
            } else {
                "ctrl-c"
            },
            CopySelection,
            Some(TEXT_CONTEXT),
        ),
        KeyBinding::new("ctrl-insert", CopySelection, Some(TEXT_CONTEXT)),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            SelectAllText,
            Some(TEXT_CONTEXT),
        ),
    ]);
    // "/" filters the explorer only while its tree has the focus, so it is
    // still typed everywhere else.
    cx.bind_keys([KeyBinding::new(
        "/",
        FilterExplorer,
        Some(PROJECT_TREE_CONTEXT),
    )]);
    // IBM CUA clipboard keys in every text input. Bound after gpui-kit's own
    // input bindings so Shift+Delete cuts instead of deleting.
    cx.bind_keys([
        KeyBinding::new("ctrl-insert", input::Copy, Some(INPUT_CONTEXT)),
        KeyBinding::new("shift-insert", input::Paste, Some(INPUT_CONTEXT)),
        KeyBinding::new("shift-delete", input::Cut, Some(INPUT_CONTEXT)),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

/// Applies a change of overrides from `old` to `new`.
pub fn update(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>, cx: &mut App) {
    for spec in ACTIONS {
        let (before, after) = (spec.keys(old), spec.keys(new));
        if before != after {
            bind(before, Box::new(NoAction), cx);
            bind(after, (spec.build)(), cx);
        }
    }
}

/// Tooltip text for `label` with the effective shortcut of the action `id`
/// appended (`Locate file (Ctrl+L)`), or just `label` when it is unbound.
pub fn tooltip(label: &str, id: &str, overrides: &BTreeMap<String, String>) -> String {
    let keys = ACTIONS
        .iter()
        .find(|spec| spec.id == id)
        .map(|spec| spec.keys(overrides))
        .unwrap_or_default();
    if keys.is_empty() {
        label.to_string()
    } else {
        format!("{label} ({})", display(keys))
    }
}

/// Human-readable form of a keystroke sequence (`Ctrl+Shift+P`).
pub fn display(keys: &str) -> String {
    keys.split_whitespace()
        .map(|stroke| {
            stroke
                .split('-')
                .filter(|p| !p.is_empty())
                .map(|part| match part {
                    "ctrl" => "Ctrl".to_string(),
                    "shift" => "Shift".to_string(),
                    "alt" => if cfg!(target_os = "macos") {
                        "Option"
                    } else {
                        "Alt"
                    }
                    .to_string(),
                    "cmd" => "Cmd".to_string(),
                    "fn" => "Fn".to_string(),
                    "secondary" => if cfg!(target_os = "macos") {
                        "Cmd"
                    } else {
                        "Ctrl"
                    }
                    .to_string(),
                    key => {
                        let mut c = key.chars();
                        match c.next() {
                            Some(f) => f.to_uppercase().chain(c).collect(),
                            None => String::new(),
                        }
                    }
                })
                .collect::<Vec<_>>()
                .join("+")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{ACTIONS, BTreeMap, display, tooltip};

    #[test]
    fn tooltip_appends_effective_shortcut() {
        let mut overrides = BTreeMap::new();
        let default = display(
            ACTIONS
                .iter()
                .find(|s| s.id == "locate_file")
                .unwrap()
                .default_keys(),
        );
        assert_eq!(
            tooltip("Locate file", "locate_file", &overrides),
            format!("Locate file ({default})")
        );
        overrides.insert("locate_file".into(), "alt-f1".into());
        assert_eq!(
            tooltip("Locate file", "locate_file", &overrides),
            "Locate file (Alt+F1)"
        );
        overrides.insert("locate_file".into(), String::new());
        assert_eq!(
            tooltip("Locate file", "locate_file", &overrides),
            "Locate file"
        );
    }
}
