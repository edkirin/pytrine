# CLAUDE.md

Pytrine is a native GUI test runner for pytest, written in Rust on GPUI
(gpui-kit). See [CONTRIBUTING.md](CONTRIBUTING.md) for the full project
layout, runner protocol and CI/release flow.

## Required workflow

1. **Check the branch first.** Before changing any file, run
   `git branch --show-current`. If it is `develop` or `main`, warn the user
   that both are protected (changes reach them only through pull requests)
   and suggest a feature branch (`git switch -c <name>`), before going on.
   Don't create or switch branches without the user's OK.
2. **Format what you changed.** After editing, run `cargo fmt --all` (the
   tree is kept fmt-clean, so this only touches your changes; CI runs
   `cargo fmt --all --check`). Then make sure
   `cargo clippy --workspace --all-targets -- -D warnings` and
   `cargo test --workspace` pass.
3. **Update the changelog.** After adding a feature or fixing a bug, add an
   entry under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md), in the
   right section (`### Added`, `### Changed`, `### Fixed`, `### Removed`,
   ...; create it if missing). Write for users: what they can do now or what
   no longer goes wrong, not which functions changed. Skip it for changes
   with no user-visible effect (docs, CI, refactoring, tests). Never edit
   released sections or the version: the release workflow does that.
4. **Update the docs** when behaviour changes: [README.md](README.md) for
   headline features, [docs/USER_GUIDE.md](docs/USER_GUIDE.md) for the full
   reference, and the `USAGE` text in `crates/pytrine-app/src/cli.rs` for
   command line options.
5. Commit, push or open pull requests only when asked. Pull requests target
   `develop`; only the release PR goes from `develop` to `main`.

## Commands

Run cargo from the repository root: `rust-toolchain.toml` pins the toolchain,
and builds from other directories pick up a different one and fail.

```sh
cargo build --bin pytrine                        # or: make build / make run ARGS="..."
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
PYTRINE_TEST_PYTHON=/path/to/venv/bin/python cargo test -p pytrine-runner   # end-to-end, real pytest
```

The end-to-end tests pass trivially without `PYTRINE_TEST_PYTHON`; set it to a
Python with `pytest` (and `pytest-xdist`) when changing the runner or the
plugin.

## Code layout and conventions

- `pytrine-core`, `pytrine-python`, `pytrine-discovery` and `pytrine-runner`
  have no UI dependencies: put logic there and unit test it. `pytrine-app` is
  the GPUI app; keep views thin.
- `python/pytrine_plugin.py` is embedded in the binary (`include_str!`) and
  talks to the runner over JSON lines (`pytrine-runner/src/protocol.rs`).
  Change both sides together and keep old fields optional (`#[serde(default)]`).
- UI code never hardcodes colors: use the semantic roles in
  `pytrine-app/src/theme.rs` (`cx.app_theme().colors`).
- Settings are layered TOML (defaults < global < `.pytrine/settings.toml`);
  add a field with a default in `pytrine-core/src/settings.rs` and expose it in
  `settings_dialog.rs`.
- Command line parsing is hand-written in `pytrine-app/src/cli.rs` (no clap);
  `headless.rs` is `--headless`, `ipc.rs` the single-instance socket,
  `desktop.rs` `--install-desktop`.
- Every item gets a short `///` doc comment saying what it is or does; comments
  explain why, not what. Match the surrounding style: plain names, early
  returns, `anyhow` with `.context(...)` for errors, `log::warn!` for
  recoverable problems.
- Keep diffs focused: don't reformat, rename or refactor unrelated code.
- Add tests next to the code (`#[cfg(test)] mod tests`) for new logic.

## Trying the app

`cargo run --bin pytrine -- /path/to/project` opens a window. To try the GUI
without touching the user's real session, history and running instance, point
the XDG directories at a scratch folder (keep Wayland reachable):

```sh
XDG_DATA_HOME=$TMP/data XDG_CONFIG_HOME=$TMP/config XDG_RUNTIME_DIR=$TMP/run \
WAYLAND_DISPLAY=/run/user/$(id -u)/wayland-1 target/debug/pytrine /path/to/project
```

`--headless` runs need no window: `target/debug/pytrine --headless --run tests/test_x.py:12`.

## CI and releases

Feature branch → PR into `develop` (checks: `tests / Clippy and tests`,
`Changelog`; label `no-changelog` to skip the changelog check) → merge. A
`develop` → `main` PR (labels `release:minor` / `release:major`, else patch)
releases on merge: tests, version bump, changelog stamping, build on
ubuntu-22.04 (glibc 2.35+), GitHub release, back-merge into `develop`. Don't
bump versions or create tags by hand.
