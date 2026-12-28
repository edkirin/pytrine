# Pytrine user guide

The full reference for using Pytrine. For an overview, see the
[README](../README.md).

- [Running tests](#running-tests)
- [Command line and editors](#command-line-and-editors)
- [Shortcuts](#shortcuts)
- [Selecting, finding and wrapping text](#selecting-finding-and-wrapping-text)
- [Links in the output](#links-in-the-output)
- [Projects and sessions](#projects-and-sessions)
- [Command palette and quick open](#command-palette-and-quick-open)
- [Watch mode](#watch-mode)
- [Run history](#run-history)
- [External editor](#external-editor)
- [Notifications](#notifications)
- [Settings](#settings)
- [Desktop integration](#desktop-integration)

## Running tests

```sh
pytrine                                # welcome screen with recent projects
pytrine /path/to/project               # open a project
pytrine /path/to/project tests/x.py    # ...and preview a file
pytrine /path/to/project --run tests/  # ...and start a run
```

`--run` takes a path, a pytest node id or `FILE:LINE`, and can be given more
than once. See [Command line and editors](#command-line-and-editors) for all
options. `pytrine --version` prints the version.

Clicking a file in the explorer shows it in a preview tab (its title in
italics) that the next clicked file replaces, so browsing does not pile up
tabs. Double-click the file, or press Enter on it, to open it in a tab of its
own; double-clicking the preview tab's title keeps it open too.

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

## Command line and editors

```text
pytrine [PROJECT [FILE]] [OPTIONS] [-- PYTEST_ARGS...]
```

| Option | Meaning |
| --- | --- |
| `--run TARGET` | Run a path, a node id (`tests/test_a.py::TestK::test_m`) or `FILE:LINE`: the innermost test class or function containing that line (1-based, decorators included; outside any test, the whole file). Repeat for several targets: they run together in one run. |
| `-k EXPR` | Only tests matching the pytest `-k` expression. |
| `-m MARKERS` | Only tests matching the pytest `-m` expression. |
| `-n`, `--workers N` | pytest-xdist workers: `auto`, `off` or a number. Also sets the project's *Workers* picker. |
| `--python PATH` | Interpreter to use. Also selects it in the status bar. |
| `-- ARGS...` | Any other pytest arguments, e.g. `-- -x --lf`. |
| `--headless` | No window: print pytest's output and exit with pytest's exit code. |
| `--new-instance` | Open a new window instead of using a running Pytrine. |
| `-h`, `--help` | List the options. |

When `PROJECT` is omitted, it is found from the first target (or the current
folder): the nearest folder with `pytest.ini`, `pyproject.toml`, `tox.ini`,
`setup.cfg` or `setup.py`, else the nearest one with `.git`. Relative targets
are resolved from `PROJECT` when it is given, else from the current folder.
With only `-k`, `-m` or pytest arguments, all tests run.

**A running Pytrine is reused.** When Pytrine is already open, `pytrine` sends
the request to it: the project is opened (or focused) there, the run starts,
and the command exits right away. This is what makes it handy from an editor:
bind a key to `pytrine --run FILE:LINE` and results show in the Pytrine window.
(The request goes over a socket in `$XDG_RUNTIME_DIR`, private to your user.
Not available on Windows yet, where each start opens a window.)

**Headless runs** use the same setup as the window: the interpreter picked for
the project, `uv sync`, the worker count, the extra pytest arguments from the
settings. They are saved to the run history too, so they show in the history
tab. Ctrl+C stops the run (press it twice to kill it).

### Zed

Add tasks to `.zed/tasks.json` (or the global `tasks.json`) and bind them to
keys with `task::Spawn`:

```json
[
  {
    "label": "pytrine: test at cursor",
    "command": "pytrine",
    "args": ["--run", "$ZED_FILE:$ZED_ROW"],
    "hide": "always",
    "reveal": "never"
  },
  {
    "label": "pytrine: test file",
    "command": "pytrine",
    "args": ["--run", "$ZED_FILE"],
    "hide": "always",
    "reveal": "never"
  },
  {
    "label": "pytrine: test at cursor (terminal)",
    "command": "pytrine",
    "args": ["--headless", "--run", "$ZED_FILE:$ZED_ROW"]
  }
]
```

### Vim / Neovim

```vim
" Results in the Pytrine window
nnoremap <silent> <leader>tt :call system(['pytrine', '--run', expand('%:p') . ':' . line('.')])<CR>
nnoremap <silent> <leader>tf :call system(['pytrine', '--run', expand('%:p')])<CR>
" Results in a terminal split
nnoremap <leader>tT :execute 'terminal pytrine --headless --run ' . shellescape(expand('%:p') . ':' . line('.'))<CR>
```

If no Pytrine is running, `system()` would wait until the window is closed;
start Pytrine first, or use `jobstart()` (Neovim) / `job_start()` (Vim)
instead.

## Shortcuts

| Shortcut (Linux/Windows) | macOS          | Action                      |
| ------------------------ | -------------- | --------------------------- |
| Ctrl+Shift+P             | Cmd+Shift+P    | Command palette             |
| Ctrl+P                   | Cmd+P          | Go to file or test          |
| Ctrl+O                   | Cmd+O          | Open project                |
| Ctrl+Alt+O               | Cmd+Option+O   | Switch project              |
| Ctrl+,                   | Cmd+,          | Settings                    |
| Shift+F10                | Shift+F10      | Rerun                       |
| Ctrl+Shift+F10           | Cmd+Shift+F10  | Rerun failed tests          |
| Ctrl+F2                  | Cmd+F2         | Stop run                    |
| Ctrl+H                   | Cmd+Y          | Run history                 |
| Ctrl+Alt+E               | Cmd+Option+E   | Open in external editor     |
| Ctrl+F                   | Cmd+F          | Find in preview / output    |
| F3 / Shift+F3            | F3 / Shift+F3  | Find next / previous        |
| Ctrl+G                   | Ctrl+G         | Go to line (preview)        |
| Ctrl+L                   | Cmd+L          | Locate file in explorer     |
| /                        | /              | Filter explorer (explorer focused) |
| Alt+Z                    | Option+Z       | Toggle soft wrap (preview / output) |
| Alt+T                    | Option+T       | Toggle tests panel (preview)        |
| Ctrl+W                   | Cmd+W          | Close tab                   |
| Ctrl+Shift+W             | Cmd+Option+W   | Close other tabs            |
| Ctrl+Q                   | Cmd+Q          | Quit                        |
| Ctrl+C / Ctrl+Insert     | Cmd+C          | Copy selected text          |
| Ctrl+A                   | Cmd+A          | Select all (output, preview) |
| Shift+Insert             | Shift+Insert   | Paste (text inputs)         |
| Shift+Delete             | Shift+Delete   | Cut (text inputs)           |

Text inputs (find, filter and search fields) also take the
IBM CUA clipboard keys: Ctrl+Insert copies, Shift+Insert pastes and
Shift+Delete cuts, next to the usual Ctrl+C / Ctrl+V / Ctrl+X.

*Toggle watch mode*, *Reload project* and *Toggle light/dark theme* have no
default shortcut; all actions are in the command palette. Shortcuts can be
changed on the *Keymap* page of the settings or in the `[keymap]` section of
the settings file (`rerun = "ctrl-r"`, an empty string unbinds). Conflicts and
invalid keystrokes are flagged in the dialog.

## Selecting, finding and wrapping text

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

The run toolbar's *Passed* button hides or shows passed tests, and its
*Filter* menu does the same for each outcome (passed, failed, errors,
skipped, xfail, xpass), with the number of tests of each; *Show all* brings
everything back. Tests that have not run yet are always shown, a group is
shown while it holds a shown test, and *Previous / Next failure* skip hidden
failures. The *Sort* menu orders the tests and groups of each level by name,
by duration (slowest first, groups by their total) or by status (failures and
errors first, then unexpected passes, running, not run, skipped, xfailed and
passed), or keeps the collection order (the default). The button of a menu
is highlighted while it changes the tree.
The run toolbar buttons have text labels; *Show labels* in the toolbar's
right-click menu (or Settings → Appearance → Toolbar labels) switches to icons
only.

## Links in the output

Source references in the output (`tests/x.py:12`, `File "...", line 3`) are
links: a click opens the file at that line, and their context menu has *Copy
path* (relative to the project root) and *Copy path from system root*
(absolute).

## Main menu

The menu button (☰) at the left of the header lists the main commands with
their shortcuts: open, switch, reload and close a project, the command palette and
go to file or test, rerun, rerun failed tests, stop the run, watch mode and
run history, the light/dark theme, settings, about and quit.

## Projects and sessions

One project is open at a time; its tabs (previews, run tabs, run history) are
shown in the header, next to the project switcher. Opening another project
closes the current one, as closing it would: its state and run tabs are saved
and its runs are stopped. The open project and the window size, position and
state (normal / maximized / fullscreen) are saved to
`~/.local/share/pytrine/session.toml` (platform data dir) and restored on the
next start. A project given on the command line replaces the open one. On Wayland the compositor
places windows, so only size and state are restored there.

Each project's UI state is saved there too and restored when the project is
opened again (also after it was closed): expanded folders and the selected
item in the explorer, the open tabs in order and the active one, the explorer
width, the width of the result tree (run tabs) and of the run list (history), an interpreter picked by hand in the status bar, and the xdist worker
count. Run tabs come back with their result tree (every test report, captured
output included), the process output, and the tree's collapsed nodes,
selection, name filter, outcome filter, sort order and watch mode. They are written to
`~/.local/share/pytrine/tabs/<project>-<hash>/` when the app quits or the
project is closed; a run still going at that moment is restored as
interrupted. The history tab is not restored.
The welcome screen lists recently opened projects. The project switcher
(Ctrl+Alt+O, or the button with the active project's name at the left of the
header) lists the open project, then the recent ones. Type to filter them by
name (fuzzy); Up / Down and Enter, or a click, switch to a project, and Escape
closes the list. The ✕ that appears on a hovered row closes the open project,
or removes a recent one from the list. With *Restore the previous session*
turned off in the settings, the session is not restored.

## Command palette and quick open

The command palette (Ctrl+Shift+P, or the search button in the header) lists
every action with its shortcut. Quick open (Ctrl+P) fuzzy-searches the
project's files and tests (`test_name`, `Class::test`, `tests/x.py`) and opens
the file at the chosen test. Test files and tests are listed before the other
files, best match first within each group. Page Up / Page Down move the
selection by a page, Ctrl+Page Up / Ctrl+Page Down to the first or last
result.

*Locate file* (Ctrl+L, or the target button in the explorer's toolbar) selects
the active preview's file in the explorer, expanding its folders and scrolling
it into view. In a run tab it locates the file of the selected test. Files the
explorer hides (ignored, or filtered out by *Only files with tests*) cannot be
located.

The explorer's toolbar also has *Expand tests* (the flask button), *Expand
all* and *Collapse all*. *Expand tests* expands exactly the folders that hold
tests, collapses every other folder and selects the project's tests folder:
the first `testpaths` entry from the pytest configuration that holds tests,
else a top-level `tests` or `test` folder, else the only top-level folder with
tests. *Collapse all* moves a selection inside a folder to its top-level
folder.

To filter the explorer, press `/` while it has the focus (or click the filter
button in its toolbar, or run *Filter project explorer* from the command
palette) and type. The tree then shows only the files whose name contains the
text, with all their folders open; a query with a `/` (`unit/test_`) is
matched against the path from the project root instead. Matching is smart
case: all lowercase ignores case, an uppercase letter makes it case
sensitive. Enter selects the first match and moves to the tree. Escape, in the
filter or in the tree, closes the filter and shows the whole tree again, with
your folders as they were and the selected file revealed.

## Watch mode

The eye button in the run toolbar turns on watch mode for that run tab: when a
`.py` file in the project changes, the run starts again. The dropdown next to
it chooses what is rerun: *all* (the same target), *failed* (the failed tests,
or everything if none failed) or *changed* (the changed test files, or the
whole target if none of them is a test file). Changes during a run are queued
until it finishes. The file tree, test markers and open previews follow file
changes on disk whether or not watch mode is on.

## Run history

Every finished run is saved (without captured output) to
`~/.local/share/pytrine/history/<project>-<hash>/` (platform data dir), keeping
the last *Runs kept in history* (default 50). The run summary compares the run
with the previous run of the same target (new failures, fixed). The history
tab (Ctrl+H or the clock button in the run toolbar) lists past runs; for each
it shows the comparison with an earlier run of your choice (new failures,
fixed, still failing, new and removed tests), the 20 slowest tests, and
buttons to open the results or run the target again.

## External editor

*Open in external editor* is in the context menus of the explorer, the
preview gutter and the result tree, and works on the active tab (Ctrl+Alt+E).
The command is set in *Settings → Editor*, with presets for VS Code, PyCharm,
Zed, Neovim and Sublime Text. `{file}`, `{line}` and `{column}` are replaced;
without `{file}` the path is appended. An empty command opens the file with
the system default application.

## Notifications

When a run finishes, a desktop notification shows the result: always, only
while the window is unfocused (default), or never, optionally only for failed
runs.

## Settings

Settings (Ctrl+, or *Settings* in the menu at the left of the header) are grouped into Appearance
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

## Desktop integration

To add Pytrine to the application menu on Linux, with its icon:

```sh
pytrine --install-desktop
```

This writes `pytrine.desktop` to `~/.local/share/applications` and the icons
to `~/.local/share/icons/hicolor` (or under `$XDG_DATA_HOME`). The files are
embedded in the binary, so no clone of the repository is needed. The entry
starts the binary by its full path, so it doesn't have to be on `PATH`; run
the command again after moving the binary. If the icon doesn't show right
away, log out and in again (on KDE, `kbuildsycoca6` refreshes the menu).

On Wayland the window icon comes only from this desktop entry: the desktop
matches the window's app id (`pytrine`) to `pytrine.desktop`. Without it,
windows get a generic icon.

`assets/icon.svg` is the app icon; `assets/icon-small.svg` is a simplified
version for 16–32 px. `assets/png/` has PNG renders (16–512 px).

The release archive has the same files: `pytrine.svg`, `icons/pytrine-*.png`
and `pytrine.desktop`.

