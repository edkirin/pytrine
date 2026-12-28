<div align="center">

<img src="assets/icon.svg" alt="Pytrine logo" width="128" height="128">

# Pytrine

**A fast, native GUI test runner for Python.**

Run, watch and explore your pytest suite in a dedicated window, without an IDE.

[![Latest release](https://img.shields.io/github/v/release/edkirin/pytrine?sort=semver)](https://github.com/edkirin/pytrine/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](Cargo.toml)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![pytest](https://img.shields.io/badge/for-pytest-0A9EDC.svg)](https://pytest.org/)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](#contributing)

[Features](#features) ·
[Install](#install) ·
[Quick start](#quick-start) ·
[Roadmap](#roadmap) ·
[Contributing](#contributing) ·
[User guide](docs/USER_GUIDE.md)

<br>

<img src="docs/screenshots/test-run.png" alt="Pytrine showing a test run with a live result tree and a failing test's traceback" width="900">

</div>

## Why Pytrine?

Running `pytest` in a terminal works fine until the suite grows. Then you
scroll back through hundreds of lines to find a traceback, copy node ids by
hand to rerun one test, and lose track of what broke since the last run.
IDE test runners solve this, but they come with the whole IDE.

Pytrine is just the test runner: a standalone desktop app written in Rust
on the GPU-accelerated [GPUI](https://www.gpui.rs/) framework. It opens in
an instant, stays responsive with large suites, and works with whatever
editor you already use.

## Features

### Live results as tests run

Results stream into a tree grouped by folder, module and class while pytest
is still running. Pick a failed test to see its traceback, captured output
and crash location. File references in tracebacks are links: click one to
open the file at that line. Jump between failures with *Previous / Next
failure*, filter the tree by name or outcome, sort it by name, duration or
status, and run everything again, only the failures, or stop the run, all
from the keyboard.

### Tests next to the source

<img src="docs/screenshots/test-file-preview.png" alt="Test file preview with a tests panel, gutter run markers and an inline assertion error" width="900">

Open any test file to see its source with syntax highlighting, a ▶ marker in
the gutter for every module, class and test, and the latest result of each.
The failing line is highlighted with the assertion error inline. A *Tests*
panel lists the file's classes and tests: click to jump, double-click to run.
Tests are found by parsing the source with tree-sitter, before anything is
run.

### Run history and comparison

<img src="docs/screenshots/run-history.png" alt="Run history listing past runs, fixed and still failing tests, and the slowest tests" width="900">

Every run is saved. The summary tells you what changed since the last run of
the same target, and the history tab compares any two runs: **new failures,
fixed, still failing, added and removed tests**. It also ranks the slowest
tests, so you can see where the time goes.

### Keyboard first

<table>
<tr>
<td width="50%"><img src="docs/screenshots/command-palette.png" alt="Command palette listing actions with their shortcuts"></td>
<td width="50%"><img src="docs/screenshots/quick-open.png" alt="Quick open fuzzy-searching tests by name"></td>
</tr>
<tr>
<td align="center"><b>Command palette</b> (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>): every action and its shortcut</td>
<td align="center"><b>Quick open</b> (<kbd>Ctrl</kbd>+<kbd>P</kbd>): fuzzy search across files <i>and</i> tests</td>
</tr>
</table>

Every shortcut can be changed in the settings, which flag conflicts as you
type.

### Watch mode

Turn on the 👁 *Watch* toggle and Pytrine reruns tests when a `.py` file
changes. Choose what to rerun: everything, only the failed tests, or only the
test files that changed. The file tree, gutter markers and open files also
follow changes on disk.

### Fits your Python setup

- **Finds the interpreter on its own:** `.venv`, `venv`, `env`,
  `$VIRTUAL_ENV`, then `python3` on `PATH`. You can switch it from the status
  bar.
- **uv projects:** when a `uv.lock` is present, Pytrine runs `uv sync` before
  each run, so the environment is always up to date.
- **pytest-xdist:** when it's installed, a *Workers* picker runs the suite in
  parallel (`auto`, off, or a fixed count), and results from all workers
  stream in live.
- **Uses your pytest config:** `pyproject.toml`, `pytest.ini`, `setup.cfg`
  and `tox.ini` are read, and you can add extra pytest arguments globally or
  for one project.

### Make it yours

<img src="docs/screenshots/themes.png" alt="The same view in Pytrine Light, Tokyo Night, Catppuccin Latte and Gruvbox Dark" width="900">

**15 color themes:** Pytrine Light and Dark, One Dark and One Light,
GitHub Dark and Light, Dracula, Monokai, Solarized Dark and Light, Nord,
Gruvbox Dark, Tokyo Night, and Catppuccin Mocha and Latte. You can also
change fonts, density and toolbar style.

<img src="docs/screenshots/settings.png" alt="Settings dialog, Appearance page" width="900">

Settings can be global or per project (`.pytrine/settings.toml`, which you
can commit and share with your team). Both files are watched, so edits made
by hand apply right away.

### Small things that add up

- **Multiple projects** in tabs, with a searchable switcher of open and
  recent projects. Pytrine restores your session on start: open projects,
  tabs, run results, panel sizes and the window position.
- **Open in your editor:** jump from any test or traceback line to VS Code,
  PyCharm, Zed, Neovim, Sublime Text or a command of your own, at the exact
  line.
- **Desktop notifications** when a run finishes while you're in another
  window.
- **Find** in sources and output, **go to line**, **soft wrap**, copyable text
  everywhere, and *Copy pytest node id* / *Copy command* for the terminal.

## Install

### Prebuilt binary (Linux x86_64)

Download the latest `pytrine-vX.Y.Z-linux-x86_64.tar.gz` from
[**Releases**](https://github.com/edkirin/pytrine/releases/latest), then:

```sh
tar xzf pytrine-v*-linux-x86_64.tar.gz
install -Dm755 pytrine-v*/pytrine ~/.local/bin/pytrine
```

To add Pytrine to your application menu, with its icon, run
`pytrine --install-desktop` (see
[Desktop integration](docs/USER_GUIDE.md#desktop-integration)).

### From source

You need a [Rust toolchain](https://rustup.rs/). The version is pinned in
`rust-toolchain.toml`, and rustup installs it for you.

```sh
git clone https://github.com/edkirin/pytrine.git
cd pytrine
cargo build --release      # binary: target/release/pytrine
```

Linux is the tested platform. macOS and Windows support is in the code but
not yet tested, so reports from those platforms are very welcome.

Pytrine runs your tests with the project's own Python, which needs
**pytest** installed. Nothing has to be added to your project: Pytrine's
pytest plugin is built into the binary.

## Quick start

```sh
pytrine                                # welcome screen with recent projects
pytrine ~/code/myproject               # open a project
pytrine ~/code/myproject tests/x.py    # ...and show a file
pytrine ~/code/myproject --run tests/  # ...and start a run right away
pytrine --run tests/test_cart.py:42    # run the test at line 42
pytrine --headless -m "not slow"       # run in the terminal, no window
```

When Pytrine is already open, `pytrine --run ...` hands the run to that window
and exits at once, so you can bind it to a key in Zed, Vim or any editor. See
[Command line and editors](docs/USER_GUIDE.md#command-line-and-editors).

Then run tests from the explorer's context menu, from the ▶ markers in the
gutter, or with <kbd>Shift</kbd>+<kbd>F10</kbd> to run again.

<details>
<summary><b>Default keyboard shortcuts</b></summary>

| Linux / Windows                                  | macOS                                          | Action                    |
| ------------------------------------------------ | ---------------------------------------------- | ------------------------- |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>    | <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>   | Command palette           |
| <kbd>Ctrl</kbd>+<kbd>P</kbd>                     | <kbd>Cmd</kbd>+<kbd>P</kbd>                    | Go to file or test        |
| <kbd>Ctrl</kbd>+<kbd>O</kbd>                     | <kbd>Cmd</kbd>+<kbd>O</kbd>                    | Open project              |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>O</kbd>      | <kbd>Cmd</kbd>+<kbd>Option</kbd>+<kbd>O</kbd>  | Switch project            |
| <kbd>Shift</kbd>+<kbd>F10</kbd>                  | <kbd>Shift</kbd>+<kbd>F10</kbd>                | Rerun                     |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F10</kbd>  | <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>F10</kbd> | Rerun failed tests        |
| <kbd>Ctrl</kbd>+<kbd>F2</kbd>                    | <kbd>Cmd</kbd>+<kbd>F2</kbd>                   | Stop run                  |
| <kbd>Ctrl</kbd>+<kbd>H</kbd>                     | <kbd>Cmd</kbd>+<kbd>Y</kbd>                    | Run history               |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd>      | <kbd>Cmd</kbd>+<kbd>Option</kbd>+<kbd>E</kbd>  | Open in external editor   |
| <kbd>Ctrl</kbd>+<kbd>F</kbd>                     | <kbd>Cmd</kbd>+<kbd>F</kbd>                    | Find                      |
| <kbd>Ctrl</kbd>+<kbd>G</kbd>                     | <kbd>Ctrl</kbd>+<kbd>G</kbd>                   | Go to line                |
| <kbd>Ctrl</kbd>+<kbd>,</kbd>                     | <kbd>Cmd</kbd>+<kbd>,</kbd>                    | Settings                  |

The [user guide](docs/USER_GUIDE.md#shortcuts) has the full list.

</details>

## Roadmap

Pytrine is young and under active development. Here's what's planned.
Ideas and votes are welcome in
[issues](https://github.com/edkirin/pytrine/issues).

- [ ] **macOS and Windows releases.** The code is cross-platform, but only
      Linux is built and tested in CI so far.
- [ ] **Packaging:** Flatpak, AppImage, AUR and Homebrew.
- [ ] **Assertion diffs:** side-by-side expected / actual view for failed
      comparisons.
- [ ] **Coverage:** run with `pytest-cov` and show covered lines in the
      gutter.
- [ ] **Flaky test detection** across runs in the history.
- [ ] **Run configurations:** saved targets with their own arguments,
      environment variables and markers (`-m`, `-k`).
- [ ] **Remote interpreters:** run tests inside Docker containers or over
      SSH.
- [ ] **Export results** as JUnit XML or HTML reports.
- [ ] **Follow the system's light / dark mode.**
- [ ] **Other frameworks:** `unittest` projects without pytest.

## Contributing

Contributions of all sizes are welcome: bug reports, feature ideas, docs,
themes and code.

- 🐛 **Found a bug?** [Open an issue](https://github.com/edkirin/pytrine/issues/new)
  with your OS, Python and pytest versions, and the steps to reproduce it.
- 💡 **Have an idea?** Open an issue to discuss it, or pick an item from the
  [roadmap](#roadmap).
- 🎨 **Want an easy first PR?** Add a color theme. It's one small palette
  spec in `crates/pytrine-app/src/theme/palettes.rs`.
- 🔧 **Ready to code?** Read [CONTRIBUTING.md](CONTRIBUTING.md) for the
  project layout, how to run the tests and how pull requests are merged.

If Pytrine saves you time, a ⭐ on GitHub helps others find it.

## Acknowledgements

Pytrine is built on [GPUI](https://www.gpui.rs/) (the UI framework behind the
[Zed](https://zed.dev/) editor), [gpui-kit](https://gpui-kit.com),
[tree-sitter](https://tree-sitter.github.io/) and, of course,
[pytest](https://pytest.org/).

## How Pytrine is made

Pytrine is a human–AI collaboration. Its code is written by
[Claude](https://claude.ai), Anthropic's AI model, with a human closely
involved at every step: setting the direction, reviewing each change,
testing it on real projects and deciding what ships. If something isn't
right, [let us know](https://github.com/edkirin/pytrine/issues).

## License

[MIT](Cargo.toml) © Eden Kirin
