# Changelog

All notable changes to Pytrine are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

Add your change under **Unreleased** in the same pull request, in one of the
sections `Added`, `Changed`, `Deprecated`, `Removed`, `Fixed` or `Security`.
The release workflow turns Unreleased into the new version's section and uses
it as the GitHub release notes.

## [Unreleased]

## [1.1.1] - 2026-12-28

### Added

- A project switcher in the header (Ctrl+Alt+O, or the button with the open
  project's name) lists the open project and the recent ones. Type to filter
  them by name, use the arrow keys and Enter to switch, and the ✕ on a row to
  close the open project or remove one from the recent projects.
- A menu button (☰) at the left of the header lists the main commands with
  their shortcuts. Commands that do not apply right now (*Stop run* with no
  run going, *Rerun failed tests* with nothing failed, project commands with
  no project open) are greyed out, like the matching toolbar buttons.
- *Close project* (in the menu and the command palette) closes the open
  project and shows the welcome screen.

### Changed

- One project is open at a time: the project tabs are gone, and opening or
  switching to another project closes the current one (its state and run
  tabs are saved, its runs stopped). The project's tabs (previews, runs,
  history) moved up into the header. While a project opens, a spinner shows
  in its place and a progress line runs under the header until its files are
  scanned.

- *Open project*, *Settings* and *About Pytrine* moved from header buttons to
  the new menu.

## [1.1.0] - 2026-12-07

### Added

- *Locate file* (Ctrl+L, or the new button in the project explorer's toolbar)
  selects the file of the active preview, or of the selected test in a run
  tab, in the project explorer, expanding its folders and scrolling to it.
- The project explorer's toolbar has *Expand all*, *Collapse all* and
  *Expand tests* buttons. *Expand tests* opens just the folders that hold
  tests, collapses the rest and selects the tests folder (the first
  `testpaths` entry, else a top-level `tests` or `test` folder).
- Filter the project explorer: press `/` in the explorer (or use the filter
  button or the command palette) and type to show only the files whose name
  contains the text (or whose path does, when it has a `/`), with their
  folders opened. Escape closes the filter and restores the whole tree.
- Text inputs accept the IBM CUA clipboard shortcuts: Ctrl+Insert copies,
  Shift+Insert pastes and Shift+Delete cuts.
- Page Up / Page Down move the selection in quick open (Ctrl+P) by a page,
  Ctrl+Page Up / Ctrl+Page Down to the first or last result.
- Filter the result tree by outcome: the *Filter* menu in the run toolbar
  shows or hides passed, failed, errored, skipped, xfailed and xpassed tests,
  with the count of each. Tests not run yet stay visible, and *Previous / Next
  failure* skip the failures that are hidden.
- Sort the result tree: the *Sort* menu in the run toolbar orders tests and
  groups by name, by duration (slowest first) or by status (failures first),
  or keeps pytest's collection order. Filter and sort are kept with the run
  tab when Pytrine restarts.

### Changed

- Quick open (Ctrl+P) lists test files and tests before the other project
  files, so a test file no longer hides behind a better-scoring source file.
- Clicking a file in the project explorer shows it in a preview tab (title in
  italics) that the next clicked file replaces, instead of opening a new tab
  for every file. Double-click the file or press Enter on it to open it in a
  tab of its own; double-clicking the preview tab keeps it too.
- The *Passed* button in the run toolbar hides only passed tests; xfailed
  tests have their own entry in the new *Filter* menu.

## [1.0.0] - 2026-12-05

### Changed

- Pytrine 1.0: the first stable release.

## [0.1.2] - 2026-12-05

### Added

- Run tests from an editor or the terminal: `--run` takes a path, a pytest
  node id or `FILE:LINE` (the test at that line), with `-k`, `-m`,
  `--workers`, `--python` and extra pytest arguments after `--`. The project
  is found from the target when it isn't given. Ready-made Zed tasks and Vim
  mappings are in the user guide.
- `--headless` runs tests in the terminal without a window and exits with
  pytest's exit code. Headless runs are saved to the run history.
- `--install-desktop` adds Pytrine to the application menu, with its icon.
  On Wayland this also gives windows the Pytrine icon.
- `--help` lists all command line options.
- The window title shows the active project.

### Changed

- A running Pytrine is reused: `pytrine` sends the request to the open window
  (opens the project there and starts the run) and exits. `--new-instance`
  opens a separate window. Not available on Windows yet.
- Several `--run` targets now make a single run instead of one tab each.
- The Linux release binary runs on distributions with glibc 2.35 or newer
  (Ubuntu 22.04, Debian 12 and later); it needed glibc 2.39 before.

## [0.1.1] - 2026-12-04

First public release.

### Added

- Live results tree grouped by folder, module and class, with tracebacks,
  captured output and clickable file links; rerun all, rerun failed, stop.
- Test file preview with syntax highlighting, gutter run markers, inline
  assertion errors and a Tests panel.
- Run history with comparison between runs and the slowest tests.
- Watch mode: rerun all, failed or changed tests when files change.
- Interpreter detection (`.venv`, `venv`, `env`, `$VIRTUAL_ENV`, `PATH`),
  `uv sync` for uv projects and pytest-xdist workers.
- Command palette, quick open for files and tests, configurable shortcuts.
- 15 color themes, font and density settings; global and per-project
  settings.
- Multiple projects in tabs with session restore, open in external editor,
  desktop notifications, find, go to line and soft wrap.

[Unreleased]: https://github.com/edkirin/pytrine/compare/v1.1.1...HEAD
[1.1.1]: https://github.com/edkirin/pytrine/compare/v1.1.0...v1.1.1
[1.1.0]: https://github.com/edkirin/pytrine/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/edkirin/pytrine/compare/v0.1.2...v1.0.0
[0.1.2]: https://github.com/edkirin/pytrine/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/edkirin/pytrine/releases/tag/v0.1.1
