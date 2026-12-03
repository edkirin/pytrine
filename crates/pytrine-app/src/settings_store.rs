//! The global settings layer as a GPUI global, and applying changes.
//!
//! Views read effective settings through [`AppSettings::get`] (global-only
//! sections) or `Project::settings` (sections a project may override).
//! Observers of the [`AppSettings`] global are told about every change.

use gpui_kit::*;
use pytrine_core::Settings;
use toml::Table;

use crate::{keymap, theme};

pub struct AppSettings {
    /// The global settings file, as written by the user or the dialog.
    pub table: Table,
    /// Effective global settings.
    pub settings: Settings,
}

impl Global for AppSettings {}

impl AppSettings {
    pub fn get(cx: &App) -> &Settings {
        &cx.global::<AppSettings>().settings
    }

    pub fn table(cx: &App) -> &Table {
        &cx.global::<AppSettings>().table
    }

    /// Installs the settings read at startup and applies them.
    pub fn init(table: Table, cx: &mut App) {
        let settings = Settings::resolve(&table, None);
        theme::apply(&settings.appearance, cx);
        keymap::init(&settings.keymap, cx);
        cx.set_global(AppSettings { table, settings });
    }

    /// Replaces the global layer: applies it, and writes it to disk when
    /// `save` (not when the file itself changed).
    pub fn set_table(table: Table, save: bool, cx: &mut App) {
        if save
            && let Some(path) = Settings::default_path()
            && let Err(err) = Settings::save_table(&path, &table)
        {
            log::warn!("cannot save settings: {err:#}");
        }
        let settings = Settings::resolve(&table, None);
        let old = cx.global::<AppSettings>().settings.clone();
        if old.appearance != settings.appearance {
            theme::apply(&settings.appearance, cx);
        }
        if old.keymap != settings.keymap {
            keymap::update(&old.keymap, &settings.keymap, cx);
        }
        cx.set_global(AppSettings { table, settings });
        cx.refresh_windows();
    }

    /// Re-reads the global file after an outside edit.
    pub fn reload(cx: &mut App) {
        let table = Settings::load_global_table();
        if &table != Self::table(cx) {
            log::info!("settings file changed; reloading");
            Self::set_table(table, false, cx);
        }
    }
}
