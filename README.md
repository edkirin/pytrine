# Pytrine

A fast, standalone GUI test runner for Python (pytest) projects, built with
Rust and [GPUI](https://www.gpui.rs/) via [gpui-kit](https://gpui-kit.com).

**Status:** phase 0 (prototype): window, project explorer, syntax-highlighted
file preview, light/dark theme system.

## Running

```sh
cargo run --release -- /path/to/project            # open a project
cargo run --release -- /path/to/project tests/x.py # ...and preview a file
```

The toolchain is pinned in `rust-toolchain.toml` (gpui needs a recent Rust).

| Shortcut         | Action        |
| ---------------- | ------------- |
| Ctrl/Cmd+O       | Open project  |
| Ctrl/Cmd+W       | Close tab     |
| Ctrl/Cmd+Q       | Quit          |

The theme toggle (sun/moon in the header) is saved to
`~/.config/pytrine/settings.toml` (platform config dir).

## Layout

| Crate          | Contents                                                        |
| -------------- | --------------------------------------------------------------- |
| `pytrine-core` | UI-free model: project file tree scanning, settings (TOML)      |
| `pytrine-app`  | GPUI app: workspace, explorer, code preview, theme, highlighting |

Further crates from the design (`pytrine-discovery`, `pytrine-runner`,
`pytrine-python`, the pytest plugin) arrive in later phases.

### Theme

UI code never hardcodes colors. `pytrine-app/src/theme.rs` defines semantic
roles (`surface`, `text_muted`, `selection`, `status_failed`, `syntax.keyword`,
...) with a light and a dark palette, and pushes the palette into
gpui-component's theme so library widgets match. A new theme is a new palette.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```
