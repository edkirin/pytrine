//! Small shared UI helpers: status icons and ANSI color mapping.

use std::time::Duration;

use gpui_kit::component::Icon;
use gpui_kit::*;
use pytrine_runner::{AnsiColor, AnsiStyle, TestStatus};

use crate::assets::ExtraIcon;
use crate::theme::{Theme, ThemeColors};

/// Icon name and color for a test status.
pub fn status_icon_parts(status: TestStatus, c: &ThemeColors) -> (ExtraIcon, Hsla) {
    match status {
        TestStatus::NotRun => (ExtraIcon::CircleDashed, c.status_not_run),
        TestStatus::Running => (ExtraIcon::LoaderCircle, c.status_running),
        TestStatus::Passed => (ExtraIcon::CircleCheck, c.status_passed),
        TestStatus::Failed => (ExtraIcon::CircleX, c.status_failed),
        TestStatus::Error => (ExtraIcon::CircleAlert, c.status_failed),
        TestStatus::Skipped => (ExtraIcon::CircleSlash, c.status_skipped),
        TestStatus::XFailed => (ExtraIcon::CircleCheck, c.status_skipped),
        TestStatus::XPassed => (ExtraIcon::CircleAlert, c.status_error),
    }
}

/// A status icon; the running icon spins.
pub fn status_icon(id: impl Into<ElementId>, status: TestStatus, c: &ThemeColors) -> AnyElement {
    let (name, color) = status_icon_parts(status, c);
    let icon = Icon::new(name).text_color(color);
    if status == TestStatus::Running {
        icon.with_animation(
            id,
            Animation::new(Duration::from_millis(900)).repeat(),
            |icon, delta| icon.transform(Transformation::rotate(percentage(delta))),
        )
        .into_any_element()
    } else {
        icon.into_any_element()
    }
}

pub fn status_label(status: TestStatus) -> &'static str {
    match status {
        TestStatus::NotRun => "not run",
        TestStatus::Running => "running",
        TestStatus::Passed => "passed",
        TestStatus::Failed => "failed",
        TestStatus::Error => "error",
        TestStatus::Skipped => "skipped",
        TestStatus::XFailed => "xfailed",
        TestStatus::XPassed => "xpassed",
    }
}

fn indexed_color(n: u8, theme: &Theme) -> Hsla {
    match n {
        0..=15 => theme.terminal.ansi[n as usize],
        16..=231 => {
            let n = n - 16;
            let level = |v: u8| {
                if v == 0 {
                    0.0
                } else {
                    (55.0 + 40.0 * v as f32) / 255.0
                }
            };
            Rgba {
                r: level(n / 36),
                g: level((n / 6) % 6),
                b: level(n % 6),
                a: 1.0,
            }
            .into()
        }
        _ => {
            let v = (8.0 + 10.0 * (n - 232) as f32) / 255.0;
            Rgba {
                r: v,
                g: v,
                b: v,
                a: 1.0,
            }
            .into()
        }
    }
}

fn ansi_color(color: AnsiColor, theme: &Theme) -> Hsla {
    match color {
        AnsiColor::Basic(n) => theme.terminal.ansi[(n & 15) as usize],
        AnsiColor::Indexed(n) => indexed_color(n, theme),
        AnsiColor::Rgb(r, g, b) => Rgba {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
        .into(),
    }
}

/// Converts an ANSI style to a GPUI highlight.
pub fn ansi_highlight(style: &AnsiStyle, theme: &Theme) -> HighlightStyle {
    let mut fg = style.fg.map(|c| ansi_color(c, theme));
    // Bold basic colors render as their bright variant, like most terminals.
    if style.bold
        && let Some(AnsiColor::Basic(n @ 0..=7)) = style.fg
    {
        fg = Some(theme.terminal.ansi[(n + 8) as usize]);
    }
    if style.dim {
        fg = Some(fg.unwrap_or(theme.terminal.foreground).opacity(0.6));
    }
    HighlightStyle {
        color: fg,
        background_color: style.bg.map(|c| ansi_color(c, theme)),
        font_weight: style.bold.then_some(FontWeight::BOLD),
        font_style: style.italic.then_some(FontStyle::Italic),
        underline: style.underline.then_some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Formats a duration per the appearance settings.
pub fn duration_text(seconds: f64, cx: &gpui_kit::App) -> String {
    match crate::settings_store::AppSettings::get(cx)
        .appearance
        .duration_format
    {
        pytrine_core::DurationFormat::Long => pytrine_runner::format_duration(seconds),
        pytrine_core::DurationFormat::Short => pytrine_runner::format_duration_short(seconds),
    }
}
