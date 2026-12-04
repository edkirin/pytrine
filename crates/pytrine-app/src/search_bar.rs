//! A small search bar: a text input with a match counter, previous / next
//! buttons and a close button. Used for find in the preview and the output,
//! filtering the result tree and go to line.
//!
//! The owner subscribes to [`SearchBarEvent`]s and reports the match counter
//! back with [`SearchBar::set_matches`].

use std::ops::Range;

use gpui_kit::component::{
    Disableable as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{ActiveTheme as _, ThemeColors};

pub enum SearchBarEvent {
    /// The query changed.
    Changed(String),
    /// Enter (`forward`) or Shift+Enter, or a navigation button.
    Navigate { forward: bool },
    /// Escape or the close button.
    Close,
}

impl EventEmitter<SearchBarEvent> for SearchBar {}

pub struct SearchBar {
    input: Entity<InputState>,
    /// Show the counter and previous / next buttons.
    navigation: bool,
    /// Current match (zero-based) and match count.
    matches: Option<(Option<usize>, usize)>,
    _subscription: Subscription,
}

impl SearchBar {
    pub fn new(
        placeholder: &str,
        navigation: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder.to_string();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&input, window, |this, input, event, _, cx| {
            match event {
                InputEvent::Change => {
                    let query = input.read(cx).value().to_string();
                    cx.emit(SearchBarEvent::Changed(query));
                }
                InputEvent::PressEnter { shift, .. } => {
                    if this.navigation {
                        cx.emit(SearchBarEvent::Navigate { forward: !shift });
                    } else {
                        // Without navigation Enter confirms the query.
                        let query = input.read(cx).value().to_string();
                        cx.emit(SearchBarEvent::Changed(query));
                        cx.emit(SearchBarEvent::Navigate { forward: true });
                    }
                }
                _ => {}
            }
        });
        Self {
            input,
            navigation,
            matches: None,
            _subscription: subscription,
        }
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Focuses the input and selects its text.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub fn set_query(&self, query: &str, window: &mut Window, cx: &mut App) {
        let query = query.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(query, window, cx));
    }

    /// Updates the counter: the current match (if any) and the total.
    pub fn set_matches(&mut self, current: Option<usize>, total: usize, cx: &mut Context<Self>) {
        let value = Some((current, total));
        if self.matches != value {
            self.matches = value;
            cx.notify();
        }
    }
}

impl Render for SearchBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.app_theme().colors;
        let has_query = !self.query(cx).is_empty();
        let counter = match self.matches {
            _ if !has_query => String::new(),
            Some((_, 0)) | None => "No results".into(),
            Some((Some(i), n)) => format!("{} of {n}", i + 1),
            Some((None, n)) => format!("{n} results"),
        };
        let no_results = has_query && matches!(self.matches, Some((_, 0)));
        let can_navigate = matches!(self.matches, Some((_, n)) if n > 0);

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .bg(colors.bar)
            .border_b_1()
            .border_color(colors.border)
            // Escape closes the bar; the input lets it propagate when it has
            // nothing of its own to dismiss.
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(SearchBarEvent::Close);
                    cx.stop_propagation();
                }
            }))
            .child(
                div().flex_1().max_w(px(360.)).child(
                    Input::new(&self.input).small().prefix(
                        gpui_kit::component::Icon::new(IconName::Search)
                            .small()
                            .text_color(colors.text_muted),
                    ),
                ),
            )
            .when(self.navigation, |d| {
                d.child(
                    div()
                        .min_w(px(72.))
                        .px_1()
                        .text_xs()
                        .text_color(if no_results {
                            colors.status_failed
                        } else {
                            colors.text_muted
                        })
                        .child(counter),
                )
                .child(nav_button(
                    "search-prev",
                    IconName::ChevronUp,
                    "Previous (Shift+Enter, Shift+F3)",
                    can_navigate,
                    false,
                    cx,
                ))
                .child(nav_button(
                    "search-next",
                    IconName::ChevronDown,
                    "Next (Enter, F3)",
                    can_navigate,
                    true,
                    cx,
                ))
            })
            .child(div().flex_1())
            .child(
                Button::new("search-close")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip("Close (Escape)")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SearchBarEvent::Close))),
            )
    }
}

fn nav_button(
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    enabled: bool,
    forward: bool,
    cx: &mut Context<SearchBar>,
) -> impl IntoElement {
    Button::new(id)
        .ghost()
        .xsmall()
        .icon(icon)
        .tooltip(tooltip)
        .disabled(!enabled)
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchBarEvent::Navigate { forward })))
}

/// Index of the match to move to from `current` among `count` matches.
pub fn step(current: Option<usize>, count: usize, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (current, forward) {
        (None, true) => 0,
        (None, false) => count - 1,
        (Some(i), true) => (i + 1) % count,
        (Some(i), false) => (i + count - 1) % count,
    })
}

/// Background colors of search matches: all matches and the current one.
pub fn match_colors(colors: &ThemeColors) -> (Hsla, Hsla) {
    (
        Hsla {
            a: 0.25,
            ..colors.status_error
        },
        Hsla {
            a: 0.6,
            ..colors.status_error
        },
    )
}

/// Overlays match backgrounds on sorted, non-overlapping `base` highlights
/// of `text`; the result is again sorted and non-overlapping.
pub fn overlay_matches(
    text: &str,
    base: Vec<(Range<usize>, HighlightStyle)>,
    matches: &[(Range<usize>, Hsla)],
) -> Vec<(Range<usize>, HighlightStyle)> {
    if matches.is_empty() {
        return base;
    }
    let mut cuts = vec![0, text.len()];
    for (r, _) in &base {
        cuts.extend([r.start, r.end]);
    }
    for (r, _) in matches {
        cuts.extend([r.start, r.end]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            continue;
        }
        let style = base
            .iter()
            .find(|(r, _)| r.start <= a && b <= r.end)
            .map(|(_, s)| *s);
        let background = matches
            .iter()
            .find(|(r, _)| r.start <= a && b <= r.end)
            .map(|(_, c)| *c);
        if style.is_none() && background.is_none() {
            continue;
        }
        let mut style = style.unwrap_or_default();
        if background.is_some() {
            style.background_color = background;
        }
        out.push((a..b, style));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{overlay_matches, step};
    use gpui_kit::{HighlightStyle, Hsla};

    #[test]
    fn step_wraps_around() {
        assert_eq!(step(None, 3, true), Some(0));
        assert_eq!(step(None, 3, false), Some(2));
        assert_eq!(step(Some(2), 3, true), Some(0));
        assert_eq!(step(Some(0), 3, false), Some(2));
        assert_eq!(step(Some(0), 0, true), None);
    }

    #[test]
    fn overlay_splits_base_spans() {
        let base = vec![(0..6, HighlightStyle::default())];
        let red = Hsla::default();
        let out = overlay_matches("abcdefgh", base, &[(2..7, red)]);
        let ranges: Vec<_> = out.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![0..2, 2..6, 6..7]);
        assert!(out[0].1.background_color.is_none());
        assert!(out[1].1.background_color.is_some());
        assert!(out[2].1.background_color.is_some());
    }
}
