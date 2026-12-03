mod assets;
mod code_view;
mod explorer;
mod project;
mod project_view;
mod run_view;
mod syntax;
mod theme;
mod ui;
mod workspace;

use std::path::PathBuf;

use gpui_kit::*;
use pytrine_core::Settings;

use crate::workspace::Workspace;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    // Usage: pytrine [PROJECT_DIR [FILE]] [--run TARGET]...
    let mut positional = Vec::new();
    let mut runs = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--run" {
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
    let settings = Settings::load();

    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply(settings.appearance.theme, cx);
            workspace::bind_keys(cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1280.), px(820.)), cx)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Pytrine".into()),
                    ..Default::default()
                }),
                app_id: Some("pytrine".into()),
                ..Default::default()
            };
            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                let view = cx.new(|cx| Workspace::new(project, file, runs, settings, cx));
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
