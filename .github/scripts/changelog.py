#!/usr/bin/env python3
"""Maintains CHANGELOG.md (Keep a Changelog format).

Usage:
  changelog.py check [--root DIR]
      Fails when the Unreleased section has no entries.
  changelog.py release VERSION [--date YYYY-MM-DD] [--notes FILE] [--root DIR]
      Turns the Unreleased section into `## [VERSION] - DATE`, starts a new
      empty Unreleased section, updates the comparison links at the bottom,
      and writes the version's entries to FILE (the release notes).
"""

import argparse
import datetime
import re
import sys
from pathlib import Path

UNRELEASED_RE = re.compile(r"^## \[Unreleased\][^\n]*\n", re.MULTILINE)
# The next version heading or the link definitions at the bottom.
SECTION_END_RE = re.compile(r"^(## \[|\[[^\]]+\]: )", re.MULTILINE)
UNRELEASED_LINK_RE = re.compile(
    r"^\[Unreleased\]: (?P<repo>\S+)/compare/(?P<prev>\S+)\.\.\.HEAD$", re.MULTILINE
)


def unreleased(text: str) -> tuple[int, int, str]:
    """Start and end of the Unreleased section's body, and the body."""
    heading = UNRELEASED_RE.search(text)
    if not heading:
        raise SystemExit("CHANGELOG.md has no '## [Unreleased]' section")
    end = SECTION_END_RE.search(text, heading.end())
    stop = end.start() if end else len(text)
    return heading.end(), stop, text[heading.end() : stop]


def has_entries(body: str) -> bool:
    return any(re.match(r"\s*[-*] \S", line) for line in body.splitlines())


def check(path: Path) -> int:
    _, _, body = unreleased(path.read_text())
    if not has_entries(body):
        print(
            "CHANGELOG.md: the Unreleased section has no entries; "
            "describe your change there",
            file=sys.stderr,
        )
        return 1
    print("CHANGELOG.md: Unreleased has entries")
    return 0


def release(path: Path, version: str, date: str, notes: Path | None) -> int:
    text = path.read_text()
    start, stop, body = unreleased(text)
    if not has_entries(body):
        print("CHANGELOG.md: nothing to release, Unreleased is empty", file=sys.stderr)
        return 1
    if re.search(rf"^## \[{re.escape(version)}\]", text, re.MULTILINE):
        print(f"CHANGELOG.md already has a {version} section", file=sys.stderr)
        return 1
    entries = body.strip("\n")
    text = text[:start] + f"\n## [{version}] - {date}\n\n{entries}\n\n" + text[stop:]

    link = UNRELEASED_LINK_RE.search(text)
    if link:
        repo, prev = link.group("repo"), link.group("prev")
        tag = f"v{version}"
        text = (
            text[: link.start()]
            + f"[Unreleased]: {repo}/compare/{tag}...HEAD\n"
            + f"[{version}]: {repo}/compare/{prev}...{tag}"
            + text[link.end() :]
        )
    path.write_text(text)
    if notes:
        notes.write_text(entries + "\n")
    print(f"CHANGELOG.md: released {version}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path.cwd())
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("check")
    rel = sub.add_parser("release")
    rel.add_argument("version")
    rel.add_argument("--date", default=datetime.date.today().isoformat())
    rel.add_argument("--notes", type=Path)
    args = parser.parse_args()

    path = args.root / "CHANGELOG.md"
    if args.command == "check":
        return check(path)
    return release(path, args.version, args.date, args.notes)


if __name__ == "__main__":
    sys.exit(main())
