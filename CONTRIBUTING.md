# Contributing to Pytrine

Thanks for your interest in Pytrine! Bug reports, ideas, docs, themes and code
are all welcome.

## Ways to help

- **Report a bug.** [Open an issue](https://github.com/edkirin/pytrine/issues/new)
  with your OS, Python and pytest versions, what you did, what you expected
  and what happened. A small project that reproduces the problem helps a lot.
- **Suggest a feature.** Open an issue first, so we can agree on the approach
  before you write code. The [roadmap](README.md#roadmap) lists what's planned.
- **Test on macOS or Windows.** Only Linux is tested so far. Reports from
  other platforms are very useful.
- **Add a theme.** See [Theme](#theme) below. It's a good first PR.
- **Improve the docs.** The [README](README.md) and the
  [user guide](docs/USER_GUIDE.md).

## Getting started

```sh
git clone https://github.com/edkirin/pytrine.git
cd pytrine
make run ARGS=/path/to/a/python/project
```

The toolchain is pinned in `rust-toolchain.toml` (GPUI needs a recent Rust);
rustup installs it on the first build. The Makefile wraps the common commands:
`make run` (debug build, arguments in `ARGS`, e.g.
`make run ARGS="/path/to/project --run tests/"`), `make build` and
`make build-release` (binary in `target/release/pytrine`).

## Pull requests

1. Fork the repository and create a branch from **`develop`** (the default
   branch). `main` only receives releases.
2. Keep each PR focused on one change, and add tests where it makes sense.
   Describe user-visible changes under **Unreleased** in
   [CHANGELOG.md](CHANGELOG.md) (`Added`, `Changed`, `Fixed`, ...). PRs
   without a user-visible change (docs, CI, refactoring) can be labeled
   `no-changelog` instead.
3. Before pushing, format the code and make sure clippy and the tests pass
   (CI runs clippy and the tests too):

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

4. Open the pull request against `develop` and describe what changed and why.
   Screenshots help for UI changes.

## Project layout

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

## Running the tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
# end-to-end runner tests need a Python with pytest:
PYTRINE_TEST_PYTHON=/path/to/venv/bin/python cargo test -p pytrine-runner
```

## CI and releases

GitHub Actions (`.github/`). Feature branches are merged into `develop`
(the default branch); merging `develop` into `main` makes a release.

- **Pull request into `develop` or `main` opened, reopened or pushed to**
  (`pr.yml`): `cargo fmt --check`, clippy (`-D warnings`) and all tests on
  the PR branch, including the end-to-end tests against real pytest and
  pytest-xdist. `changelog.yml` checks that the PR adds an entry under
  Unreleased in `CHANGELOG.md` (skipped with the `no-changelog` label; the
  `develop` → `main` PR must have entries to release). The rulesets require
  both checks (`tests / Clippy and tests`, `Changelog`) to pass before the PR
  can be merged.
- **Push to `develop` or `main`** (`branch.yml`, e.g. a merged PR): the same
  tests on the branch. Only these runs save the cargo cache
  (`Swatinem/rust-cache` in `.github/actions/setup-rust`); pull request runs
  restore the cache of their base branch but don't save one, since a cache
  saved by a PR is visible only to that PR.
- **`develop` → `main` PR merged** (`release.yml`):
  1. the same tests on `main`;
  2. bumps the workspace version in `Cargo.toml` / `Cargo.lock` (patch; label
     the PR `release:minor` or `release:major` for a bigger bump), turns the
     Unreleased section of `CHANGELOG.md` into `## [X.Y.Z] - date`, commits
     `Release vX.Y.Z` and tags `vX.Y.Z`;
  3. builds the Linux x86_64 release binary (on Ubuntu 22.04, so it runs
     on distributions with glibc 2.35 or newer);
  4. pushes `main` and the tag and publishes the GitHub release
     (`pytrine-vX.Y.Z-linux-x86_64.tar.gz` with a SHA-256 checksum), with the
     version's changelog section as the release notes;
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
