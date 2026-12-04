//! Version information (filled in by `build.rs`) and the About dialog.

use gpui_kit::component::{
    Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::*;

use crate::theme::ActiveTheme as _;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: &str = env!("PYTRINE_BUILD_NUMBER");
pub const COMMIT: &str = env!("PYTRINE_GIT_COMMIT");
pub const BUILD_DATE: &str = env!("PYTRINE_BUILD_DATE");
pub const PROFILE: &str = env!("PYTRINE_PROFILE");
pub const AUTHORS: &str = env!("CARGO_PKG_AUTHORS");
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// `0.1.0 (build 42)`.
pub fn version_string() -> String {
    format!("{VERSION} (build {BUILD})")
}

/// Full one-line description, for `--version`.
pub fn long_version() -> String {
    let mut s = format!("pytrine {}", version_string());
    if !COMMIT.is_empty() {
        s.push_str(&format!(", commit {COMMIT}"));
    }
    s.push_str(&format!(", built {BUILD_DATE}"));
    if PROFILE != "release" {
        s.push_str(&format!(" [{PROFILE}]"));
    }
    s
}

/// Opens the About dialog over `window`.
pub fn open(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        let colors = cx.app_theme().colors;
        let row = |label: &'static str, value: String| {
            div()
                .flex()
                .flex_row()
                .gap_3()
                .child(
                    div()
                        .w(px(80.))
                        .text_right()
                        .text_color(colors.text_muted)
                        .child(label),
                )
                .child(div().text_color(colors.text).child(value))
        };
        let authors = AUTHORS.replace(':', ", ");
        let mut details = div()
            .flex()
            .flex_col()
            .gap_1()
            .mt_2()
            .text_sm()
            .child(row("Author", authors))
            .child(row("Version", VERSION.to_string()))
            .child(row("Build", BUILD.to_string()));
        if !COMMIT.is_empty() {
            details = details.child(row("Commit", COMMIT.to_string()));
        }
        details = details
            .child(row("Built", BUILD_DATE.to_string()))
            .child(row("Profile", PROFILE.to_string()))
            .child(row(
                "Platform",
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            ));
        let copy_text = long_version();
        dialog
            .w(px(400.))
            .margin_top(px(120.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .py_2()
                    .child(
                        Icon::new(crate::assets::ExtraIcon::FlaskConical)
                            .size(px(48.))
                            .text_color(colors.accent),
                    )
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .child("Pytrine"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(colors.text_muted)
                            .child("A fast, standalone test runner for Python projects"),
                    )
                    .child(details)
                    .child(
                        div()
                            .id("about-repository")
                            .mt_2()
                            .text_sm()
                            .text_color(colors.accent)
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(REPOSITORY.trim_start_matches("https://"))
                            .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.text_muted)
                            .child(format!("{} license", env!("CARGO_PKG_LICENSE"))),
                    ),
            )
            .footer(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .w_full()
                    .child(
                        Button::new("about-copy")
                            .ghost()
                            .small()
                            .label("Copy version")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()))
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("about-close")
                            .small()
                            .primary()
                            .label("Close")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    });
}
