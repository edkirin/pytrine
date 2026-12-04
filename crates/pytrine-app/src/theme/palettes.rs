//! Palettes of the popular editor themes, as compact specs from which
//! [`super::Theme::from_spec`] derives every semantic color.
//!
//! Colors follow each theme's published palette; UI roles without an exact
//! counterpart (hover, current line, ...) use the nearest shade.

use pytrine_core::ThemeKind;

pub struct Syntax {
    pub text: u32,
    pub keyword: u32,
    pub string: u32,
    pub escape: u32,
    pub number: u32,
    pub comment: u32,
    pub function: u32,
    pub builtin: u32,
    pub type_: u32,
    pub constant: u32,
    /// `self`, `cls`.
    pub self_: u32,
    pub property: u32,
    pub decorator: u32,
    pub operator: u32,
}

pub struct Spec {
    pub bg: u32,
    pub surface: u32,
    pub bar: u32,
    pub border: u32,
    pub fg: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub selection: u32,
    pub hover: u32,
    pub gutter: u32,
    pub current_line: u32,
    pub text_selection: u32,
    pub red: u32,
    pub green: u32,
    pub yellow: u32,
    pub blue: u32,
    pub magenta: u32,
    pub cyan: u32,
    pub orange: u32,
    pub syntax: Syntax,
    pub ansi: [u32; 16],
}

/// The spec of a theme; Pytrine's own `Light` and `Dark` are defined in full
/// in the parent module and fall back to One Dark here.
pub fn spec(kind: ThemeKind) -> Spec {
    match kind {
        ThemeKind::OneLight => one_light(),
        ThemeKind::GithubDark => github_dark(),
        ThemeKind::GithubLight => github_light(),
        ThemeKind::Dracula => dracula(),
        ThemeKind::Monokai => monokai(),
        ThemeKind::SolarizedDark => solarized(true),
        ThemeKind::SolarizedLight => solarized(false),
        ThemeKind::Nord => nord(),
        ThemeKind::GruvboxDark => gruvbox_dark(),
        ThemeKind::TokyoNight => tokyo_night(),
        ThemeKind::CatppuccinMocha => catppuccin_mocha(),
        ThemeKind::CatppuccinLatte => catppuccin_latte(),
        ThemeKind::OneDark | ThemeKind::Dark | ThemeKind::Light => one_dark(),
    }
}

fn one_dark() -> Spec {
    Spec {
        bg: 0x282c34,
        surface: 0x21252b,
        bar: 0x21252b,
        border: 0x181a1f,
        fg: 0xabb2bf,
        muted: 0x7f848e,
        accent: 0x4d78cc,
        accent_text: 0xffffff,
        selection: 0x2c3a52,
        hover: 0x2c313a,
        gutter: 0x495162,
        current_line: 0x2c313c,
        text_selection: 0x3e4451,
        red: 0xe06c75,
        green: 0x98c379,
        yellow: 0xe5c07b,
        blue: 0x61afef,
        magenta: 0xc678dd,
        cyan: 0x56b6c2,
        orange: 0xd19a66,
        syntax: Syntax {
            text: 0xabb2bf,
            keyword: 0xc678dd,
            string: 0x98c379,
            escape: 0x56b6c2,
            number: 0xd19a66,
            comment: 0x7f848e,
            function: 0x61afef,
            builtin: 0x56b6c2,
            type_: 0xe5c07b,
            constant: 0xd19a66,
            self_: 0xe06c75,
            property: 0xe06c75,
            decorator: 0x61afef,
            operator: 0x56b6c2,
        },
        ansi: [
            0x3f4451, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
            0x5c6370, 0xff7b86, 0xb1e18b, 0xefcb8c, 0x7ec0ff, 0xd896ec, 0x6fd0dc, 0xffffff,
        ],
    }
}

fn one_light() -> Spec {
    Spec {
        bg: 0xfafafa,
        surface: 0xeaeaeb,
        bar: 0xeaeaeb,
        border: 0xdbdbdc,
        fg: 0x383a42,
        muted: 0x696c77,
        accent: 0x526fff,
        accent_text: 0xffffff,
        selection: 0xd4dbff,
        hover: 0xdbdbdc,
        gutter: 0x9d9d9f,
        current_line: 0xf0f0f1,
        text_selection: 0xe5e5e6,
        red: 0xe45649,
        green: 0x50a14f,
        yellow: 0xc18401,
        blue: 0x4078f2,
        magenta: 0xa626a4,
        cyan: 0x0184bc,
        orange: 0x986801,
        syntax: Syntax {
            text: 0x383a42,
            keyword: 0xa626a4,
            string: 0x50a14f,
            escape: 0x0184bc,
            number: 0x986801,
            comment: 0xa0a1a7,
            function: 0x4078f2,
            builtin: 0x0184bc,
            type_: 0xc18401,
            constant: 0x986801,
            self_: 0xe45649,
            property: 0xe45649,
            decorator: 0x4078f2,
            operator: 0x0184bc,
        },
        ansi: [
            0x383a42, 0xe45649, 0x50a14f, 0xc18401, 0x4078f2, 0xa626a4, 0x0184bc, 0xa0a1a7,
            0x696c77, 0xca1243, 0x50a14f, 0x986801, 0x526fff, 0xa626a4, 0x0997b3, 0xfafafa,
        ],
    }
}

fn github_dark() -> Spec {
    Spec {
        bg: 0x0d1117,
        surface: 0x161b22,
        bar: 0x161b22,
        border: 0x30363d,
        fg: 0xe6edf3,
        muted: 0x8b949e,
        accent: 0x1f6feb,
        accent_text: 0xffffff,
        selection: 0x1f3a5f,
        hover: 0x21262d,
        gutter: 0x6e7681,
        current_line: 0x161b22,
        text_selection: 0x264f78,
        red: 0xf85149,
        green: 0x3fb950,
        yellow: 0xd29922,
        blue: 0x58a6ff,
        magenta: 0xbc8cff,
        cyan: 0x39c5cf,
        orange: 0xffa657,
        syntax: Syntax {
            text: 0xe6edf3,
            keyword: 0xff7b72,
            string: 0xa5d6ff,
            escape: 0x79c0ff,
            number: 0x79c0ff,
            comment: 0x8b949e,
            function: 0xd2a8ff,
            builtin: 0x79c0ff,
            type_: 0xffa657,
            constant: 0x79c0ff,
            self_: 0x79c0ff,
            property: 0x79c0ff,
            decorator: 0xd2a8ff,
            operator: 0xff7b72,
        },
        ansi: [
            0x484f58, 0xff7b72, 0x3fb950, 0xd29922, 0x58a6ff, 0xbc8cff, 0x39c5cf, 0xb1bac4,
            0x6e7681, 0xffa198, 0x56d364, 0xe3b341, 0x79c0ff, 0xd2a8ff, 0x56d4dd, 0xffffff,
        ],
    }
}

fn github_light() -> Spec {
    Spec {
        bg: 0xffffff,
        surface: 0xf6f8fa,
        bar: 0xf6f8fa,
        border: 0xd0d7de,
        fg: 0x1f2328,
        muted: 0x656d76,
        accent: 0x0969da,
        accent_text: 0xffffff,
        selection: 0xddf4ff,
        hover: 0xeaeef2,
        gutter: 0x8c959f,
        current_line: 0xf6f8fa,
        text_selection: 0xb6e3ff,
        red: 0xcf222e,
        green: 0x1a7f37,
        yellow: 0x9a6700,
        blue: 0x0969da,
        magenta: 0x8250df,
        cyan: 0x1b7c83,
        orange: 0xbc4c00,
        syntax: Syntax {
            text: 0x1f2328,
            keyword: 0xcf222e,
            string: 0x0a3069,
            escape: 0x0550ae,
            number: 0x0550ae,
            comment: 0x6e7781,
            function: 0x8250df,
            builtin: 0x0550ae,
            type_: 0x953800,
            constant: 0x0550ae,
            self_: 0x0550ae,
            property: 0x0550ae,
            decorator: 0x8250df,
            operator: 0xcf222e,
        },
        ansi: [
            0x24292f, 0xcf222e, 0x116329, 0x4d2d00, 0x0969da, 0x8250df, 0x1b7c83, 0x6e7781,
            0x57606a, 0xa40e26, 0x1a7f37, 0x633c01, 0x218bff, 0xa475f9, 0x3192aa, 0x8c959f,
        ],
    }
}

fn dracula() -> Spec {
    Spec {
        bg: 0x282a36,
        surface: 0x21222c,
        bar: 0x191a21,
        border: 0x191a21,
        fg: 0xf8f8f2,
        muted: 0x6272a4,
        accent: 0xbd93f9,
        accent_text: 0x282a36,
        selection: 0x44475a,
        hover: 0x343746,
        gutter: 0x6272a4,
        current_line: 0x2e303e,
        text_selection: 0x44475a,
        red: 0xff5555,
        green: 0x50fa7b,
        yellow: 0xf1fa8c,
        blue: 0xbd93f9,
        magenta: 0xff79c6,
        cyan: 0x8be9fd,
        orange: 0xffb86c,
        syntax: Syntax {
            text: 0xf8f8f2,
            keyword: 0xff79c6,
            string: 0xf1fa8c,
            escape: 0xff79c6,
            number: 0xbd93f9,
            comment: 0x6272a4,
            function: 0x50fa7b,
            builtin: 0x8be9fd,
            type_: 0x8be9fd,
            constant: 0xbd93f9,
            self_: 0xbd93f9,
            property: 0xf8f8f2,
            decorator: 0x50fa7b,
            operator: 0xff79c6,
        },
        ansi: [
            0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
            0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
        ],
    }
}

fn monokai() -> Spec {
    Spec {
        bg: 0x272822,
        surface: 0x1e1f1c,
        bar: 0x1e1f1c,
        border: 0x171814,
        fg: 0xf8f8f2,
        muted: 0x90908a,
        accent: 0xa6e22e,
        accent_text: 0x272822,
        selection: 0x49483e,
        hover: 0x3e3d32,
        gutter: 0x90908a,
        current_line: 0x3e3d32,
        text_selection: 0x49483e,
        red: 0xf92672,
        green: 0xa6e22e,
        yellow: 0xe6db74,
        blue: 0x66d9ef,
        magenta: 0xae81ff,
        cyan: 0xa1efe4,
        orange: 0xfd971f,
        syntax: Syntax {
            text: 0xf8f8f2,
            keyword: 0xf92672,
            string: 0xe6db74,
            escape: 0xae81ff,
            number: 0xae81ff,
            comment: 0x88846f,
            function: 0xa6e22e,
            builtin: 0x66d9ef,
            type_: 0x66d9ef,
            constant: 0xae81ff,
            self_: 0xfd971f,
            property: 0xf8f8f2,
            decorator: 0xa6e22e,
            operator: 0xf92672,
        },
        ansi: [
            0x272822, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf8f8f2,
            0x75715e, 0xff669d, 0xbeed5f, 0xe6db74, 0x8ce5f5, 0xc5a3ff, 0xc4f6ef, 0xf9f8f5,
        ],
    }
}

fn solarized(dark: bool) -> Spec {
    const BASE03: u32 = 0x002b36;
    const BASE02: u32 = 0x073642;
    const BASE01: u32 = 0x586e75;
    const BASE00: u32 = 0x657b83;
    const BASE0: u32 = 0x839496;
    const BASE1: u32 = 0x93a1a1;
    const BASE2: u32 = 0xeee8d5;
    const BASE3: u32 = 0xfdf6e3;
    const YELLOW: u32 = 0xb58900;
    const ORANGE: u32 = 0xcb4b16;
    const RED: u32 = 0xdc322f;
    const MAGENTA: u32 = 0xd33682;
    const VIOLET: u32 = 0x6c71c4;
    const BLUE: u32 = 0x268bd2;
    const CYAN: u32 = 0x2aa198;
    const GREEN: u32 = 0x859900;
    let (bg, surface, border, fg, muted, selection, hover, gutter, line, text_sel, text, comment) =
        if dark {
            (
                BASE03, 0x00212b, BASE02, BASE1, BASE00, 0x005a6f, 0x0a3c48, BASE01, BASE02,
                0x274642, BASE0, BASE01,
            )
        } else {
            (
                BASE3, BASE2, 0xddd6c1, BASE01, BASE1, 0xdfca88, 0xe4ddc8, BASE1, BASE2, 0xe0dbc7,
                BASE00, BASE1,
            )
        };
    Spec {
        bg,
        surface,
        bar: surface,
        border,
        fg,
        muted,
        accent: BLUE,
        accent_text: BASE3,
        selection,
        hover,
        gutter,
        current_line: line,
        text_selection: text_sel,
        red: RED,
        green: GREEN,
        yellow: YELLOW,
        blue: BLUE,
        magenta: MAGENTA,
        cyan: CYAN,
        orange: ORANGE,
        syntax: Syntax {
            text,
            keyword: GREEN,
            string: CYAN,
            escape: RED,
            number: MAGENTA,
            comment,
            function: BLUE,
            builtin: ORANGE,
            type_: YELLOW,
            constant: ORANGE,
            self_: BLUE,
            property: BLUE,
            decorator: VIOLET,
            operator: GREEN,
        },
        ansi: [
            BASE02, RED, GREEN, YELLOW, BLUE, MAGENTA, CYAN, BASE2, BASE03, ORANGE, BASE01, BASE00,
            BASE0, VIOLET, BASE1, BASE3,
        ],
    }
}

fn nord() -> Spec {
    Spec {
        bg: 0x2e3440,
        surface: 0x3b4252,
        bar: 0x3b4252,
        border: 0x434c5e,
        fg: 0xd8dee9,
        muted: 0x7b88a1,
        accent: 0x88c0d0,
        accent_text: 0x2e3440,
        selection: 0x4c566a,
        hover: 0x434c5e,
        gutter: 0x4c566a,
        current_line: 0x3b4252,
        text_selection: 0x434c5e,
        red: 0xbf616a,
        green: 0xa3be8c,
        yellow: 0xebcb8b,
        blue: 0x81a1c1,
        magenta: 0xb48ead,
        cyan: 0x88c0d0,
        orange: 0xd08770,
        syntax: Syntax {
            text: 0xd8dee9,
            keyword: 0x81a1c1,
            string: 0xa3be8c,
            escape: 0xebcb8b,
            number: 0xb48ead,
            comment: 0x616e88,
            function: 0x88c0d0,
            builtin: 0x88c0d0,
            type_: 0x8fbcbb,
            constant: 0x81a1c1,
            self_: 0x81a1c1,
            property: 0xd8dee9,
            decorator: 0xd08770,
            operator: 0x81a1c1,
        },
        ansi: [
            0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
            0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
        ],
    }
}

fn gruvbox_dark() -> Spec {
    Spec {
        bg: 0x282828,
        surface: 0x1d2021,
        bar: 0x1d2021,
        border: 0x3c3836,
        fg: 0xebdbb2,
        muted: 0xa89984,
        accent: 0x83a598,
        accent_text: 0x282828,
        selection: 0x504945,
        hover: 0x3c3836,
        gutter: 0x665c54,
        current_line: 0x32302f,
        text_selection: 0x504945,
        red: 0xfb4934,
        green: 0xb8bb26,
        yellow: 0xfabd2f,
        blue: 0x83a598,
        magenta: 0xd3869b,
        cyan: 0x8ec07c,
        orange: 0xfe8019,
        syntax: Syntax {
            text: 0xebdbb2,
            keyword: 0xfb4934,
            string: 0xb8bb26,
            escape: 0xfe8019,
            number: 0xd3869b,
            comment: 0x928374,
            function: 0xfabd2f,
            builtin: 0xfe8019,
            type_: 0x8ec07c,
            constant: 0xd3869b,
            self_: 0x83a598,
            property: 0x83a598,
            decorator: 0x8ec07c,
            operator: 0xebdbb2,
        },
        ansi: [
            0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
            0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
        ],
    }
}

fn tokyo_night() -> Spec {
    Spec {
        bg: 0x1a1b26,
        surface: 0x16161e,
        bar: 0x16161e,
        border: 0x101014,
        fg: 0xc0caf5,
        muted: 0x737aa2,
        accent: 0x7aa2f7,
        accent_text: 0x1a1b26,
        selection: 0x283457,
        hover: 0x292e42,
        gutter: 0x3b4261,
        current_line: 0x1e202e,
        text_selection: 0x283457,
        red: 0xf7768e,
        green: 0x9ece6a,
        yellow: 0xe0af68,
        blue: 0x7aa2f7,
        magenta: 0xbb9af7,
        cyan: 0x7dcfff,
        orange: 0xff9e64,
        syntax: Syntax {
            text: 0xc0caf5,
            keyword: 0xbb9af7,
            string: 0x9ece6a,
            escape: 0x89ddff,
            number: 0xff9e64,
            comment: 0x565f89,
            function: 0x7aa2f7,
            builtin: 0x2ac3de,
            type_: 0x2ac3de,
            constant: 0xff9e64,
            self_: 0xf7768e,
            property: 0x73daca,
            decorator: 0x7aa2f7,
            operator: 0x89ddff,
        },
        ansi: [
            0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
            0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
        ],
    }
}

fn catppuccin_mocha() -> Spec {
    Spec {
        bg: 0x1e1e2e,
        surface: 0x181825,
        bar: 0x181825,
        border: 0x11111b,
        fg: 0xcdd6f4,
        muted: 0x9399b2,
        accent: 0xcba6f7,
        accent_text: 0x1e1e2e,
        selection: 0x45475a,
        hover: 0x313244,
        gutter: 0x6c7086,
        current_line: 0x2a2b3c,
        text_selection: 0x45475a,
        red: 0xf38ba8,
        green: 0xa6e3a1,
        yellow: 0xf9e2af,
        blue: 0x89b4fa,
        magenta: 0xcba6f7,
        cyan: 0x94e2d5,
        orange: 0xfab387,
        syntax: Syntax {
            text: 0xcdd6f4,
            keyword: 0xcba6f7,
            string: 0xa6e3a1,
            escape: 0xf5c2e7,
            number: 0xfab387,
            comment: 0x9399b2,
            function: 0x89b4fa,
            builtin: 0x89dceb,
            type_: 0xf9e2af,
            constant: 0xfab387,
            self_: 0xf38ba8,
            property: 0xb4befe,
            decorator: 0xfab387,
            operator: 0x89dceb,
        },
        ansi: [
            0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
            0x585b70, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8,
        ],
    }
}

fn catppuccin_latte() -> Spec {
    Spec {
        bg: 0xeff1f5,
        surface: 0xe6e9ef,
        bar: 0xe6e9ef,
        border: 0xdce0e8,
        fg: 0x4c4f69,
        muted: 0x6c6f85,
        accent: 0x8839ef,
        accent_text: 0xeff1f5,
        selection: 0xccd0da,
        hover: 0xdce0e8,
        gutter: 0x8c8fa1,
        current_line: 0xe6e9ef,
        text_selection: 0xbcc0cc,
        red: 0xd20f39,
        green: 0x40a02b,
        yellow: 0xdf8e1d,
        blue: 0x1e66f5,
        magenta: 0x8839ef,
        cyan: 0x179299,
        orange: 0xfe640b,
        syntax: Syntax {
            text: 0x4c4f69,
            keyword: 0x8839ef,
            string: 0x40a02b,
            escape: 0xea76cb,
            number: 0xfe640b,
            comment: 0x7c7f93,
            function: 0x1e66f5,
            builtin: 0x04a5e5,
            type_: 0xdf8e1d,
            constant: 0xfe640b,
            self_: 0xd20f39,
            property: 0x7287fd,
            decorator: 0xfe640b,
            operator: 0x04a5e5,
        },
        ansi: [
            0x5c5f77, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xacb0be,
            0x6c6f85, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xbcc0cc,
        ],
    }
}
