//! Pytrine's theme: a set of *semantic* colors.
//!
//! UI code never hardcodes colors; it asks the active [`Theme`] for a role
//! (`surface`, `text_muted`, `status_failed`, `syntax.keyword`, ...). Adding a
//! theme means adding a palette here, not touching components.
//!
//! The palette is also pushed into gpui-component's theme so that library
//! widgets (tree rows, scrollbars, buttons, resize handles) match.

use gpui_kit::component::theme::{Colorize as _, Theme as ComponentTheme, ThemeMode};
use std::sync::OnceLock;

use gpui_kit::{App, Global, Hsla, Pixels, Rgba, SharedString, px};
use pytrine_core::settings::Appearance;
use pytrine_core::{Density, ThemeKind};

mod palettes;

fn hex(rgb: u32) -> Hsla {
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

fn hexa(rgb: u32, alpha: f32) -> Hsla {
    let mut color = hex(rgb);
    color.a = alpha;
    color
}

/// Colors of UI surfaces and text.
#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    /// Main window background (behind the editor/preview).
    pub background: Hsla,
    /// Side panels (explorer).
    pub surface: Hsla,
    /// Bars: tab bar, title bar, status bar.
    pub bar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    /// Selected row in lists/trees.
    pub selection: Hsla,
    /// Hovered row or button.
    pub hover: Hsla,
    pub tab_active: Hsla,
    pub tab_active_border: Hsla,

    pub editor_background: Hsla,
    pub editor_gutter_text: Hsla,
    pub editor_current_line: Hsla,

    pub icon_folder: Hsla,
    pub icon_file: Hsla,
    pub icon_python: Hsla,
    /// Python files with tests (not yet run).
    pub icon_test: Hsla,
    pub icon_config: Hsla,
    pub icon_data: Hsla,
    pub icon_doc: Hsla,
    pub icon_media: Hsla,
    pub icon_shell: Hsla,
    pub icon_web: Hsla,

    pub status_passed: Hsla,
    pub status_failed: Hsla,
    pub status_error: Hsla,
    pub status_skipped: Hsla,
    pub status_running: Hsla,
    pub status_not_run: Hsla,

    /// Background of a source line where a test failed.
    pub failed_line_background: Hsla,
    pub link: Hsla,
    pub progress_track: Hsla,
    /// Background of selected text.
    pub text_selection: Hsla,
}

/// The 16 ANSI terminal colors (0-7 normal, 8-15 bright) and defaults.
#[derive(Debug, Clone, Copy)]
pub struct TerminalColors {
    pub foreground: Hsla,
    pub ansi: [Hsla; 16],
}

/// Colors of syntax-highlighted source code.
#[derive(Debug, Clone, Copy)]
pub struct SyntaxColors {
    pub text: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub escape: Hsla,
    pub number: Hsla,
    pub comment: Hsla,
    pub function: Hsla,
    pub function_builtin: Hsla,
    pub type_: Hsla,
    pub constant: Hsla,
    pub variable_builtin: Hsla,
    pub property: Hsla,
    pub decorator: Hsla,
    pub operator: Hsla,
    pub punctuation: Hsla,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub kind: ThemeKind,
    pub colors: ThemeColors,
    pub syntax: SyntaxColors,
    pub terminal: TerminalColors,
    pub metrics: Metrics,
}

/// Font sizes and row heights derived from the appearance settings.
#[derive(Debug, Clone)]
pub struct Metrics {
    pub mono_font: SharedString,
    pub mono_size: Pixels,
    /// Height of a line in the preview and the output.
    pub mono_line: Pixels,
    /// Height of a row in the explorer and the result tree.
    pub row: Pixels,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::from_appearance(&Appearance::default(), "monospace".into())
    }
}

impl Metrics {
    fn from_appearance(a: &Appearance, default_mono: SharedString) -> Self {
        let mono_size = a.mono_font_size.clamp(6.0, 48.0);
        let line = (mono_size * a.line_height.clamp(1.0, 3.0)).round();
        Self {
            mono_font: if a.mono_font.trim().is_empty() {
                default_mono
            } else {
                a.mono_font.trim().to_string().into()
            },
            mono_size: px(mono_size),
            mono_line: px(line),
            row: match a.density {
                Density::Compact => px(20.),
                Density::Comfortable => px(24.),
            },
        }
    }
}

impl Global for Theme {}

impl Theme {
    pub fn new(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Dark => Self::dark(),
            ThemeKind::Light => Self::light(),
            other => Self::from_spec(other, palettes::spec(other)),
        }
    }

    fn from_spec(kind: ThemeKind, p: palettes::Spec) -> Self {
        let dark = kind.is_dark();
        Self {
            kind,
            colors: ThemeColors {
                background: hex(p.bg),
                surface: hex(p.surface),
                bar: hex(p.bar),
                border: hex(p.border),
                text: hex(p.fg),
                text_muted: hex(p.muted),
                accent: hex(p.accent),
                accent_text: hex(p.accent_text),
                selection: hex(p.selection),
                hover: hex(p.hover),
                tab_active: hex(p.bg),
                tab_active_border: hex(p.accent),
                editor_background: hex(p.bg),
                editor_gutter_text: hex(p.gutter),
                editor_current_line: hex(p.current_line),
                icon_folder: hex(p.muted),
                icon_file: hex(p.muted),
                icon_python: hex(p.blue),
                icon_test: hex(p.magenta),
                icon_config: hex(p.yellow),
                icon_data: hex(p.cyan),
                icon_doc: hex(p.blue),
                icon_media: hex(p.magenta),
                icon_shell: hex(p.green),
                icon_web: hex(p.orange),
                status_passed: hex(p.green),
                status_failed: hex(p.red),
                status_error: hex(p.yellow),
                status_skipped: hex(p.muted),
                status_running: hex(p.accent),
                status_not_run: hex(p.gutter),
                failed_line_background: hexa(p.red, if dark { 0.16 } else { 0.12 }),
                link: hex(p.blue),
                progress_track: hex(p.hover),
                text_selection: hex(p.text_selection),
            },
            syntax: SyntaxColors {
                text: hex(p.syntax.text),
                keyword: hex(p.syntax.keyword),
                string: hex(p.syntax.string),
                escape: hex(p.syntax.escape),
                number: hex(p.syntax.number),
                comment: hex(p.syntax.comment),
                function: hex(p.syntax.function),
                function_builtin: hex(p.syntax.builtin),
                type_: hex(p.syntax.type_),
                constant: hex(p.syntax.constant),
                variable_builtin: hex(p.syntax.self_),
                property: hex(p.syntax.property),
                decorator: hex(p.syntax.decorator),
                operator: hex(p.syntax.operator),
                punctuation: hex(p.syntax.text),
            },
            metrics: Metrics::default(),
            terminal: TerminalColors {
                foreground: hex(p.syntax.text),
                ansi: p.ansi.map(hex),
            },
        }
    }

    pub fn dark() -> Self {
        Self {
            kind: ThemeKind::Dark,
            colors: ThemeColors {
                background: hex(0x1e1f22),
                surface: hex(0x2b2d30),
                bar: hex(0x2b2d30),
                border: hex(0x1e1f22),
                text: hex(0xdfe1e5),
                text_muted: hex(0x868a91),
                accent: hex(0x3574f0),
                accent_text: hex(0xffffff),
                selection: hex(0x2e436e),
                hover: hex(0x393b40),
                tab_active: hex(0x1e1f22),
                tab_active_border: hex(0x3574f0),
                editor_background: hex(0x1e1f22),
                editor_gutter_text: hex(0x4b5059),
                editor_current_line: hex(0x26282e),
                icon_folder: hex(0xa8adbd),
                icon_file: hex(0x9da0a8),
                icon_python: hex(0x548af7),
                icon_test: hex(0xb98eff),
                icon_config: hex(0xd9a343),
                icon_data: hex(0x4fb3a5),
                icon_doc: hex(0x7aa2c8),
                icon_media: hex(0xc77dbb),
                icon_shell: hex(0x8fb573),
                icon_web: hex(0xe08855),
                status_passed: hex(0x5fb865),
                status_failed: hex(0xe55765),
                status_error: hex(0xf2c55c),
                status_skipped: hex(0x868a91),
                status_running: hex(0x3574f0),
                status_not_run: hex(0x6f737a),
                failed_line_background: hexa(0xe55765, 0.16),
                link: hex(0x548af7),
                progress_track: hex(0x393b40),
                text_selection: hex(0x214283),
            },
            syntax: SyntaxColors {
                text: hex(0xbcbec4),
                keyword: hex(0xcf8e6d),
                string: hex(0x6aab73),
                escape: hex(0xcf8e6d),
                number: hex(0x2aacb8),
                comment: hex(0x7a7e85),
                function: hex(0x56a8f5),
                function_builtin: hex(0x8888c6),
                type_: hex(0xbcbec4),
                constant: hex(0xc77dbb),
                variable_builtin: hex(0x94558d),
                property: hex(0xc77dbb),
                decorator: hex(0xb3ae60),
                operator: hex(0xbcbec4),
                punctuation: hex(0xbcbec4),
            },
            metrics: Metrics::default(),
            terminal: TerminalColors {
                foreground: hex(0xbcbec4),
                ansi: [
                    hex(0x1e1f22),
                    hex(0xf0524f),
                    hex(0x5c962c),
                    hex(0xa68a0d),
                    hex(0x3993d4),
                    hex(0xa771bf),
                    hex(0x00a3a3),
                    hex(0x808080),
                    hex(0x595959),
                    hex(0xff4050),
                    hex(0x4fc414),
                    hex(0xe5bf00),
                    hex(0x1fb0ff),
                    hex(0xed7eed),
                    hex(0x00e5e5),
                    hex(0xffffff),
                ],
            },
        }
    }

    pub fn light() -> Self {
        Self {
            kind: ThemeKind::Light,
            colors: ThemeColors {
                background: hex(0xffffff),
                surface: hex(0xf7f8fa),
                bar: hex(0xf7f8fa),
                border: hex(0xebecf0),
                text: hex(0x000000),
                text_muted: hex(0x6c707e),
                accent: hex(0x3574f0),
                accent_text: hex(0xffffff),
                selection: hex(0xd5e1ff),
                hover: hex(0xdfe1e5),
                tab_active: hex(0xffffff),
                tab_active_border: hex(0x3574f0),
                editor_background: hex(0xffffff),
                editor_gutter_text: hex(0xaeb3c2),
                editor_current_line: hex(0xf5f8fe),
                icon_folder: hex(0x6c707e),
                icon_file: hex(0x6c707e),
                icon_python: hex(0x3574f0),
                icon_test: hex(0x8a4fd8),
                icon_config: hex(0xb07d10),
                icon_data: hex(0x14857a),
                icon_doc: hex(0x4d77a6),
                icon_media: hex(0xb24a92),
                icon_shell: hex(0x5a8a3a),
                icon_web: hex(0xc4621f),
                status_passed: hex(0x369650),
                status_failed: hex(0xdb3b4b),
                status_error: hex(0xc27d04),
                status_skipped: hex(0x818594),
                status_running: hex(0x3574f0),
                status_not_run: hex(0xa8adbd),
                failed_line_background: hexa(0xdb3b4b, 0.12),
                link: hex(0x2a5fd1),
                progress_track: hex(0xdfe1e5),
                text_selection: hex(0xa6d2ff),
            },
            syntax: SyntaxColors {
                text: hex(0x080808),
                keyword: hex(0x0033b3),
                string: hex(0x067d17),
                escape: hex(0x0037a6),
                number: hex(0x1750eb),
                comment: hex(0x8c8c8c),
                function: hex(0x00627a),
                function_builtin: hex(0x000080),
                type_: hex(0x080808),
                constant: hex(0x871094),
                variable_builtin: hex(0x94558d),
                property: hex(0x871094),
                decorator: hex(0x9e880d),
                operator: hex(0x080808),
                punctuation: hex(0x080808),
            },
            metrics: Metrics::default(),
            terminal: TerminalColors {
                foreground: hex(0x080808),
                ansi: [
                    hex(0x000000),
                    hex(0xc4314b),
                    hex(0x067d17),
                    hex(0x8a6a00),
                    hex(0x0033b3),
                    hex(0x871094),
                    hex(0x00627a),
                    hex(0x6c707e),
                    hex(0x818594),
                    hex(0xe55765),
                    hex(0x369650),
                    hex(0xc27d04),
                    hex(0x3574f0),
                    hex(0xa571e6),
                    hex(0x1a9e9e),
                    hex(0xffffff),
                ],
            },
        }
    }

    pub fn is_dark(&self) -> bool {
        self.kind.is_dark()
    }
}

/// Access to the active theme from any context.
pub trait ActiveTheme {
    fn app_theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn app_theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// Applies the appearance settings (palette, fonts, density) and refreshes
/// every window.
pub fn apply(appearance: &Appearance, cx: &mut App) {
    let mut theme = Theme::new(appearance.theme);
    sync_component_theme(&theme, cx);
    // The platform's monospace font, as gpui-component picked it.
    static DEFAULT_MONO: OnceLock<SharedString> = OnceLock::new();
    let default_mono = DEFAULT_MONO
        .get_or_init(|| ComponentTheme::global(cx).mono_font_family.clone())
        .clone();
    theme.metrics = Metrics::from_appearance(appearance, default_mono);
    let ui_size = px(appearance.ui_font_size.clamp(8.0, 32.0));
    let metrics = theme.metrics.clone();
    ComponentTheme::update(cx, |t| {
        t.font_size = ui_size;
        t.mono_font_family = metrics.mono_font.clone();
        t.mono_font_size = metrics.mono_size;
    });
    cx.set_global(theme);
    cx.refresh_windows();
}

/// Pushes the semantic palette into gpui-component's theme.
fn sync_component_theme(theme: &Theme, cx: &mut App) {
    let mode = if theme.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    ComponentTheme::change(mode, None, cx);
    let c = theme.colors;
    // Buttons and input borders: shades of the text over the background, so
    // they sit naturally on every palette.
    let tint = |amount: f32| c.text.mix_oklab(c.background, amount);
    let button = tint(0.08);
    let button_hover = tint(0.14);
    let button_active = tint(0.20);
    let control_border = tint(0.18);
    let accent_hover = c.accent.mix_oklab(c.text, 0.88);
    let accent_active = c.accent.mix_oklab(c.background, 0.82);
    ComponentTheme::update(cx, |t| {
        t.button = button;
        t.button_hover = button_hover;
        t.button_active = button_active;
        t.button_foreground = c.text;
        t.button_secondary = button;
        t.button_secondary_hover = button_hover;
        t.button_secondary_active = button_active;
        t.button_secondary_foreground = c.text;
        t.secondary = button;
        t.secondary_hover = button_hover;
        t.secondary_active = button_active;
        t.secondary_foreground = c.text;
        t.button_primary = c.accent;
        t.button_primary_hover = accent_hover;
        t.button_primary_active = accent_active;
        t.button_primary_foreground = c.accent_text;
        t.primary_hover = accent_hover;
        t.primary_active = accent_active;
        t.input = control_border;
        t.background = c.background;
        t.foreground = c.text;
        t.border = c.border;
        t.muted_foreground = c.text_muted;
        t.accent = c.hover;
        t.accent_foreground = c.text;
        t.selection = Hsla {
            a: 0.35,
            ..c.accent
        };
        t.ring = c.accent;
        t.primary = c.accent;
        t.primary_foreground = c.accent_text;
        t.list_hover = c.hover;
        t.list_active = c.selection;
        t.list_active_border = c.selection;
        t.list_even = c.surface;
        t.sidebar = c.surface;
        t.sidebar_foreground = c.text;
        t.sidebar_border = c.border;
        t.title_bar = c.bar;
        t.title_bar_border = c.border;
        t.status_bar = c.bar;
        t.status_bar_border = c.border;
        t.tab_bar = c.bar;
        t.tab = c.bar;
        t.tab_active = c.tab_active;
        t.tab_foreground = c.text_muted;
        t.tab_active_foreground = c.text;
        t.drag_border = c.accent;
        t.popover = c.surface;
        t.popover_foreground = c.text;
    });
}
