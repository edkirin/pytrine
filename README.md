# Pytrine

A fast, standalone GUI test runner for Python (pytest) projects, built with
Rust and [GPUI](https://www.gpui.rs/) via [gpui-kit](https://gpui-kit.com).

**Status:** phase 3. Phase 1 (MVP) brought interpreter detection, static test
detection with explorer and gutter markers, and running tests through a pytest
plugin with a live result tree, output, summary, rerun / rerun failed / stop
and clickable tracebacks. Phase 3 adds watch mode, the command palette, quick
open, configurable shortcuts, run history with comparison and slowest tests,
an external editor, desktop notifications and a settings dialog.

## Running

```sh
cargo run --release -- /path/to/project            # open a project
cargo run --release -- /path/to/project tests/x.py # ...and preview a file
cargo run --release -- /path/to/project --run tests/ # ...and start a run
```

The Makefile wraps the common commands: `make run` (debug build, arguments in
`ARGS`, e.g. `make run ARGS=/path/to/project`), `make build` and
`make build-release` (binary in `target/release/pytrine`).

Run tests from the explorer's context menu (folder or file), from the ▶ icons
in the preview gutter (module, class, test), or with `--run`. A test file preview
has a *Tests* panel on its left listing the file's classes and test functions
with their last status: click one to show it in the source, double-click (or
its ▶ button) to run it. Its toolbar runs the whole file or only its failed
tests, filters by name, expands / collapses classes and hides the panel
(Alt+T or *Tests panel* in the preview's context menu brings it back). Its
width and visibility are kept per project. The interpreter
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
CPUs). The default is `auto`; the choice is passed as `-n` on the next run (not
at all when off) and remembered per project. Results from all workers stream in live.

The toolchain is pinned in `rust-toolchain.toml` (gpui needs a recent Rust).

### Shortcuts

| Shortcut (Linux/Windows) | macOS          | Action                      |
| ------------------------ | -------------- | --------------------------- |
| Ctrl+Shift+P             | Cmd+Shift+P    | Command palette             |
| Ctrl+P                   | Cmd+P          | Go to file or test          |
| Ctrl+O                   | Cmd+O          | Open project                |
| Ctrl+,                   | Cmd+,          | Settings                    |
| Shift+F10                | Shift+F10      | Rerun                       |
| Ctrl+Shift+F10           | Cmd+Shift+F10  | Rerun failed tests          |
| Ctrl+F2                  | Cmd+F2         | Stop run                    |
| Ctrl+H                   | Cmd+Y          | Run history                 |
| Ctrl+Alt+E               | Cmd+Option+E   | Open in external editor     |
| Ctrl+F                   | Cmd+F          | Find in preview / output    |
| F3 / Shift+F3            | F3 / Shift+F3  | Find next / previous        |
| Ctrl+G                   | Ctrl+G         | Go to line (preview)        |
| Alt+Z                    | Option+Z       | Toggle soft wrap (preview / output) |
| Alt+T                    | Option+T       | Toggle tests panel (preview)        |
| Ctrl+W                   | Cmd+W          | Close tab                   |
| Ctrl+Shift+W             | Cmd+Option+W   | Close other tabs            |
| Ctrl+Q                   | Cmd+Q          | Quit                        |
| Ctrl+C / Ctrl+Insert     | Cmd+C          | Copy selected text          |
| Ctrl+A                   | Cmd+A          | Select all (output, preview) |

*Toggle watch mode*, *Reload project* and *Toggle light/dark theme* have no
default shortcut; all actions are in the command palette. Shortcuts can be
changed on the *Keymap* page of the settings or in the `[keymap]` section of
the settings file (`rerun = "ctrl-r"`, an empty string unbinds). Conflicts and
invalid keystrokes are flagged in the dialog.

Text in the preview and in the output is selectable with the mouse (drag,
double-click for a word, triple-click for a line, Shift+click to extend) and
copied with Ctrl+C or the context menu. The preview's context menu also has
*Run* and *Copy pytest node id* on lines with a test, and *Open in external
editor* at the clicked line.

Soft wrap (Alt+Z, or *Soft wrap* in the context menu) wraps long lines of
the active preview or run output to the width of the view, breaking after a
space where possible; it is set per tab.

Find (Ctrl+F) searches the active preview or the run tab's output: matches
are highlighted, Enter / Shift+Enter (or F3 / Shift+F3, which also reopen a
closed bar with the last query) move between them, Escape closes the bar.
A query with an uppercase letter is case sensitive. Go to line (Ctrl+G) takes
`line` or `line:column`. The filter above the result tree shows tests whose
name matches (with their parents and everything below a matching group), and
the arrow buttons in the run toolbar jump to the previous / next failed test.
The run toolbar buttons have text labels; *Show labels* in the toolbar's
right-click menu (or Settings → Appearance → Toolbar labels) switches to icons
only.

Source references in the output (`tests/x.py:12`, `File "...", line 3`) are
links: a click opens the file at that line, and their context menu has *Copy
path* (relative to the project root) and *Copy path from system root*
(absolute).

Several projects can be open at once, each in its own tab in the header. Open
projects, the active one, and the window size, position and state (normal /
maximized / fullscreen) are saved to `~/.local/share/pytrine/session.toml`
(platform data dir) and restored on the next start. A project given on the
command line is opened in addition and made active. On Wayland the compositor
places windows, so only size and state are restored there.

Each project's UI state is saved there too and restored when the project is
opened again (also after it was closed): expanded folders and the selected
item in the explorer, the open tabs in order and the active one, the explorer
width, the width of the result tree (run tabs) and of the run list (history), an interpreter picked by hand in the status bar, and the xdist worker
count. Run tabs come back with their result tree (every test report, captured
output included), the process output, and the tree's collapsed nodes,
selection, name filter, *show passed* and watch mode. They are written to
`~/.local/share/pytrine/tabs/<project>-<hash>/` when the app quits or the
project is closed; a run still going at that moment is restored as
interrupted. The history tab is not restored.
The welcome screen lists recently opened projects. With *Restore the previous
session* turned off in the settings, the session is not restored.

### Command palette and quick open

The command palette (Ctrl+Shift+P, or the search button in the header) lists
every action with its shortcut. Quick open (Ctrl+P) fuzzy-searches the
project's files and tests (`test_name`, `Class::test`, `tests/x.py`) and opens
the file at the chosen test.

### Watch mode

The eye button in the run toolbar turns on watch mode for that run tab: when a
`.py` file in the project changes, the run starts again. The dropdown next to
it chooses what is rerun: *all* (the same target), *failed* (the failed tests,
or everything if none failed) or *changed* (the changed test files, or the
whole target if none of them is a test file). Changes during a run are queued
until it finishes. The file tree, test markers and open previews follow file
changes on disk whether or not watch mode is on.

### Run history

Every finished run is saved (without captured output) to
`~/.local/share/pytrine/history/<project>-<hash>/` (platform data dir), keeping
the last *Runs kept in history* (default 50). The run summary compares the run
with the previous run of the same target (new failures, fixed). The history
tab (Ctrl+H or the clock button in the run toolbar) lists past runs; for each
it shows the comparison with an earlier run of your choice (new failures,
fixed, still failing, new and removed tests), the 20 slowest tests, and
buttons to open the results or run the target again.

### External editor

*Open in external editor* is in the context menus of the explorer, the
preview gutter and the result tree, and works on the active tab (Ctrl+Alt+E).
The command is set in *Settings → Editor*, with presets for VS Code, PyCharm,
Zed, Neovim and Sublime Text. `{file}`, `{line}` and `{column}` are replaced;
without `{file}` the path is appended. An empty command opens the file with
the system default application.

### Notifications

When a run finishes, a desktop notification shows the result: always, only
while the window is unfocused (default), or never, optionally only for failed
runs.

## Settings

Settings (Ctrl+, or the gear in the header) are grouped into Appearance
(theme, fonts, density, durations), Explorer (hidden files, `.gitignore`,
tests only), Editor, Python (interpreter, extra pytest arguments, uv sync),
Runner (failure focus, reuse of run tabs, history limit, output limit, stop
timeout, watch mode), Notifications, Keymap and General. Apply / OK save;
Cancel reverts the appearance preview. Drag the title to move the dialog and
the bottom-right corner to resize it; a double-click on the title restores the
default. Position and size are kept until the app quits.

Global settings are in `~/.config/pytrine/settings.toml` (platform config
dir). The Explorer, Editor, Python and Runner pages have a *Global / This
project* switch: project values go to `.pytrine/settings.toml` in the project
root and override the global ones. Only changed values are written. Both files
are watched, so edits made by hand apply right away; an invalid file is
ignored with a warning in the log.

```toml
# .pytrine/settings.toml
[python]
pytest_args = ["-x", "--maxfail=3"]
uv_sync = false

[runner]
watch_mode = "failed"
```

## Layout

| Crate               | Contents                                                          |
| ------------------- | ----------------------------------------------------------------- |
| `pytrine-core`      | UI-free model: file tree, settings layers, session, fuzzy matching |
| `pytrine-python`    | Interpreter / virtualenv detection, pytest version probing        |
| `pytrine-discovery` | pytest config reading, static test detection (tree-sitter)        |
| `pytrine-runner`    | Process control, plugin protocol, result tree, output, history    |
| `pytrine-app`       | GPUI app: workspace, explorer, preview, run/history tabs, dialogs |
| `python/pytrine_plugin.py` | pytest plugin, embedded in the binary                      |

### Runner protocol

The plugin is written to a temp dir and loaded with `-p pytrine_plugin`. It
connects to a loopback TCP port (`PYTRINE_PORT`) and streams JSON lines:
`session_started`, `collected`, `collect_error`, `test_started`,
`test_finished` (outcome, duration, captured output, traceback, crash
location) and `session_finished`. pytest runs in its own process group so
Stop (SIGINT, then SIGKILL on a second click or after the stop timeout) reaches
all child processes.

### Theme

UI code never hardcodes colors. `pytrine-app/src/theme.rs` defines semantic
roles (`surface`, `text_muted`, `selection`, `status_failed`, `syntax.keyword`,
...) and pushes them into gpui-component's theme so library widgets match.
Pytrine's own light and dark palettes are defined there in full; the other
themes (One Dark/Light, GitHub Dark/Light, Dracula, Monokai, Solarized,
Nord, Gruvbox, Tokyo Night, Catppuccin) are compact specs in
`theme/palettes.rs` from which every role is derived. A new theme is a new
spec plus a `ThemeKind` variant; it is chosen in *Settings → Appearance*.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
# end-to-end runner tests need a Python with pytest:
PYTRINE_TEST_PYTHON=/path/to/venv/bin/python cargo test -p pytrine-runner
```

## Icon and desktop entry

`assets/icon.svg` is the app icon; `assets/icon-small.svg` is a simplified
version for 16–32 px. `assets/png/` has PNG renders (16–512 px). To add
Pytrine to the application menu on Linux:

```sh
install -Dm644 assets/icon.svg ~/.local/share/icons/hicolor/scalable/apps/pytrine.svg
for s in 16 24 32 48 64 128 256 512; do
  install -Dm644 assets/png/pytrine-$s.png ~/.local/share/icons/hicolor/${s}x${s}/apps/pytrine.png
done
install -Dm644 assets/pytrine.desktop ~/.local/share/applications/pytrine.desktop
```

`pytrine` must be on `PATH`. The window's app id is `pytrine`, so the desktop
shows this icon for its windows.

## CI and releases

GitHub Actions (`.github/`). Feature branches are merged into `develop`
(the default branch); merging `develop` into `main` makes a release.

- **New commits pushed to a pull request into `develop` or `main`**
  (`pr.yml`, not when the PR is opened): clippy (`-D warnings`) and all
  tests on the PR branch, including the end-to-end
  tests against real pytest and pytest-xdist. Merging into `develop` does
  nothing more.
- **`develop` → `main` PR merged** (`release.yml`):
  1. the same tests on `main`;
  2. bumps the workspace version in `Cargo.toml` / `Cargo.lock` (patch; label
     the PR `release:minor` or `release:major` for a bigger bump), commits
     `Release vX.Y.Z` and tags `vX.Y.Z`;
  3. builds the Linux x86_64 release binary;
  4. pushes `main` and the tag and publishes the GitHub release
     (`pytrine-vX.Y.Z-linux-x86_64.tar.gz` with a SHA-256 checksum);
  5. merges `main` back into `develop`.

  Nothing is pushed unless the tests and the build succeed. PRs into `main`
  from other branches don't release.

`main` and `develop` are protected by the rulesets in `.github/rulesets/`
(no direct pushes, no force pushes, no deletion; changes only through pull
requests). Only deploy keys bypass them, so the release workflow pushes with
a deploy key:

1. `ssh-keygen -t ed25519 -N "" -C "pytrine-release" -f release_key`
2. Settings → Deploy keys → *Add deploy key*: paste `release_key.pub`, tick
   *Allow write access*.
3. Settings → Secrets and variables → Actions → *New repository secret*:
   `RELEASE_DEPLOY_KEY` = contents of `release_key`. Delete both key files.
4. Settings → Actions → General → Workflow permissions: *Read and write*
   (the GitHub release is created with `GITHUB_TOKEN`).
5. Settings → Rules → Rulesets → *New ruleset* → *Import a ruleset*:
   import `protect-main.json` and `protect-develop.json`.
6. Settings → General → Default branch: `develop`, so new pull requests
   target it.
