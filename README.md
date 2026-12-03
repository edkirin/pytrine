# Pytrine

A fast, standalone GUI test runner for Python (pytest) projects, built with
Rust and [GPUI](https://www.gpui.rs/) via [gpui-kit](https://gpui-kit.com).

**Status:** phase 1 (MVP): interpreter detection, static test detection with
explorer and gutter markers, running tests through a pytest plugin with a live
result tree, output, summary, rerun / rerun failed / stop, clickable tracebacks.

## Running

```sh
cargo run --release -- /path/to/project            # open a project
cargo run --release -- /path/to/project tests/x.py # ...and preview a file
cargo run --release -- /path/to/project --run tests/ # ...and start a run
```

Run tests from the explorer's context menu (folder or file), from the ▶ icons
in the preview gutter (module, class, test), or with `--run`. The interpreter
is detected automatically (`.venv`, `venv`, `env`, `$VIRTUAL_ENV`, then
`python3` on `PATH`) and can be changed from the status bar.

**uv projects** (a `uv.lock` in the root and `uv` on `PATH`, shown as `uv` in
the status bar): every run first does `uv sync` in the project root, with its
output in the run's output panel. This happens when the selected interpreter is
the project environment (`$UV_PROJECT_ENVIRONMENT` or `.venv`) or when that
environment doesn't exist yet. After a sync that created the environment, the
interpreter is detected again. If the sync fails, the run stops and pytest is
not started.

**pytest-xdist:** when the selected interpreter has pytest-xdist installed, the
run toolbar shows a *Workers* picker (auto, off, or a count up to the number of
CPUs). The default is `auto`; the choice is passed as `-n` on the next run and
remembered per project. Results from all workers stream in live.

The toolchain is pinned in `rust-toolchain.toml` (gpui needs a recent Rust).

| Shortcut         | Action        |
| ---------------- | ------------- |
| Ctrl/Cmd+O       | Open project  |
| Ctrl/Cmd+W       | Close tab     |
| Ctrl/Cmd+Q       | Quit          |
| Shift+F10        | Rerun         |
| Ctrl/Cmd+F2      | Stop run      |
| Ctrl/Cmd+C       | Copy selected output (also Ctrl+Insert) |
| Ctrl/Cmd+A       | Select all output |

Source references in the output (`tests/x.py:12`, `File "...", line 3`) are
links: a click opens the file at that line, and their context menu has *Copy
path* (relative to the project root) and *Copy path from system root*
(absolute).

The theme toggle (sun/moon in the header) is saved to
`~/.config/pytrine/settings.toml` (platform config dir).

Several projects can be open at once, each in its own tab in the header. Open
projects, the active one, and the window size, position and state (normal /
maximized / fullscreen) are saved to `~/.local/share/pytrine/session.toml`
(platform data dir) and restored on the next start. A project given on the
command line is opened in addition and made active. On Wayland the compositor
places windows, so only size and state are restored there.

Each project's UI state is saved there too and restored when the project is
opened again (also after it was closed): expanded folders and the selected
item in the explorer, open preview tabs and the active one, the explorer width,
an interpreter picked by hand in the status bar, and the xdist worker count. Run tabs are not restored.

## Layout

| Crate               | Contents                                                          |
| ------------------- | ----------------------------------------------------------------- |
| `pytrine-core`      | UI-free model: project file tree scanning, settings (TOML)        |
| `pytrine-python`    | Interpreter / virtualenv detection, pytest version probing        |
| `pytrine-discovery` | pytest config reading, static test detection (tree-sitter)        |
| `pytrine-runner`    | Process control, plugin protocol, result tree, ANSI output, links |
| `pytrine-app`       | GPUI app: workspace, explorer, preview, run tabs, theme           |
| `python/pytrine_plugin.py` | pytest plugin, embedded in the binary                      |

### Runner protocol

The plugin is written to a temp dir and loaded with `-p pytrine_plugin`. It
connects to a loopback TCP port (`PYTRINE_PORT`) and streams JSON lines:
`session_started`, `collected`, `collect_error`, `test_started`,
`test_finished` (outcome, duration, captured output, traceback, crash
location) and `session_finished`. pytest runs in its own process group so
Stop (SIGINT, second click SIGKILL) reaches all child processes.

### Theme

UI code never hardcodes colors. `pytrine-app/src/theme.rs` defines semantic
roles (`surface`, `text_muted`, `selection`, `status_failed`, `syntax.keyword`,
...) with a light and a dark palette, and pushes the palette into
gpui-component's theme so library widgets match. A new theme is a new palette.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
# end-to-end runner tests need a Python with pytest:
PYTRINE_TEST_PYTHON=/path/to/venv/bin/python cargo test -p pytrine-runner
```
