mod about;
mod assets;
mod cli;
mod code_view;
mod desktop;
mod explorer;
mod external;
mod file_icons;
mod file_tests;
mod fonts;
mod headless;
mod history_view;
mod ipc;
mod keymap;
mod palette;
mod project;
mod project_switcher;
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

use gpui_kit::*;
use pytrine_core::{Session, Settings, WindowMode};

use crate::workspace::Workspace;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let cli = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Command::Open(cli)) => cli,
        Ok(cli::Command::Help) => {
            print!("{}", cli::USAGE);
            return;
        }
        Ok(cli::Command::InstallDesktop) => {
            if let Err(err) = desktop::install() {
                eprintln!("pytrine: {err:#}");
                std::process::exit(1);
            }
            return;
        }
        Ok(cli::Command::Version) => {
            println!("{}", about::long_version());
            return;
        }
        Err(err) => {
            eprintln!("pytrine: {err}\nTry 'pytrine --help' for more information.");
            std::process::exit(2);
        }
    };
    let cwd = std::env::current_dir().unwrap_or_default();
    let request = match cli::resolve(&cli, &cwd) {
        Ok(request) => request,
        Err(err) => {
            eprintln!("pytrine: {err}");
            std::process::exit(2);
        }
    };
    if cli.headless {
        std::process::exit(headless::run(&request));
    }
    // A running Pytrine opens the project and starts the run.
    if !cli.new_instance && ipc::send(&request) {
        return;
    }
    let requests = ipc::listen();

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
                let view = cx.new(|cx| Workspace::new(request, session, window, cx));
                let focus = view.read(cx).focus_handle().clone();
                window.focus(&focus, cx);
                view
            });
            match opened {
                Ok((window, workspace)) => {
                    if let Some(requests) = requests {
                        cx.spawn(async move |cx| {
                            while let Ok(request) = requests.recv().await {
                                let shown = window.update(cx, |_, window, cx| {
                                    workspace.update(cx, |w, cx| w.open_request(request, cx));
                                    window.activate_window();
                                });
                                if shown.is_err() {
                                    break;
                                }
                            }
                        })
                        .detach();
                    }
                }
                Err(err) => {
                    eprintln!("pytrine: cannot open window: {err:#}");
                    cx.quit();
                }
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
