mod about;
mod assets;
mod code_view;
mod explorer;
mod external;
mod file_icons;
mod file_tests;
mod fonts;
mod history_view;
mod keymap;
mod palette;
mod project;
mod project_view;
mod run_view;
mod search_bar;
mod settings_dialog;
mod settings_store;
mod syntax;
mod text_selection;
mod theme;
mod ui;
mod watcher;
mod workspace;
mod wrap;

use std::path::PathBuf;

use gpui_kit::*;
use pytrine_core::{Session, Settings, WindowMode};

use crate::workspace::Workspace;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    // Usage: pytrine [PROJECT_DIR [FILE]] [--run TARGET]... | pytrine --version
    let mut positional = Vec::new();
    let mut runs = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--version" || arg == "-V" {
            println!("{}", about::long_version());
            return;
        } else if arg == "--run" {
            match args.next() {
                Some(target) => runs.push(target.to_string_lossy().into_owned()),
                None => {
                    eprintln!("pytrine: --run needs a target (path or pytest node id)");
                    std::process::exit(2);
                }
            }
        } else {
            positional.push(PathBuf::from(arg));
        }
    }
    let mut positional = positional.into_iter();
    let project: Option<PathBuf> = positional.next();
    let file: Option<PathBuf> = positional.next();
    if let Some(path) = &project
        && !path.is_dir()
    {
        eprintln!("pytrine: not a directory: {}", path.display());
        std::process::exit(2);
    }
    let settings_table = Settings::load_global_table();
    let mut session = Session::load();
    if !Settings::resolve(&settings_table, None)
        .general
        .restore_session
    {
        session.projects.clear();
        session.active_project = None;
    }

    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            settings_store::AppSettings::init(settings_table, cx);
            // Quit when the last window closes (Linux/Windows keep running otherwise).
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                window_bounds: Some(initial_bounds(&session, cx)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Pytrine".into()),
                    ..Default::default()
                }),
                app_id: Some("pytrine".into()),
                ..Default::default()
            };
            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                let view = cx.new(|cx| Workspace::new(project, file, runs, session, window, cx));
                let focus = view.read(cx).focus_handle().clone();
                window.focus(&focus, cx);
                view
            });
            if let Err(err) = opened {
                eprintln!("pytrine: cannot open window: {err:#}");
                cx.quit();
            }
            cx.activate(true);
        });
}

/// Window placement from the saved session, else a centered default.
fn initial_bounds(session: &Session, cx: &App) -> WindowBounds {
    let Some(w) = session.window else {
        return WindowBounds::centered(None, size(px(1280.), px(820.)), cx);
    };
    let bounds = Bounds::new(point(px(w.x), px(w.y)), size(px(w.width), px(w.height)));
    match w.mode {
        WindowMode::Normal => WindowBounds::Windowed(bounds),
        WindowMode::Maximized => WindowBounds::Maximized(bounds),
        WindowMode::Fullscreen => WindowBounds::Fullscreen(bounds),
    }
}
