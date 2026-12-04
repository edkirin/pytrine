#!/usr/bin/env python3
"""Bumps the workspace version in Cargo.toml and the workspace crates'
entries in Cargo.lock, then prints the new version.

Usage: bump_version.py [major|minor|patch] [--root DIR]
"""

import argparse
import re
import sys
from pathlib import Path

VERSION_RE = re.compile(
    r'(\[workspace\.package\][^\[]*?^version\s*=\s*")(\d+)\.(\d+)\.(\d+)(")',
    re.MULTILINE | re.DOTALL,
)


def bumped(major: int, minor: int, patch: int, part: str) -> str:
    if part == "major":
        return f"{major + 1}.0.0"
    if part == "minor":
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def workspace_crates(root: Path) -> list[str]:
    names = []
    for manifest in sorted(root.glob("crates/*/Cargo.toml")):
        text = manifest.read_text()
        if "version.workspace = true" not in text:
            continue
        match = re.search(r'^name\s*=\s*"([^"]+)"', text, re.MULTILINE)
        if match:
            names.append(match.group(1))
    return names


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("part", nargs="?", default="patch", choices=["major", "minor", "patch"])
    parser.add_argument("--root", type=Path, default=Path.cwd())
    args = parser.parse_args()

    cargo_toml = args.root / "Cargo.toml"
    text = cargo_toml.read_text()
    match = VERSION_RE.search(text)
    if not match:
        print("no [workspace.package] version in Cargo.toml", file=sys.stderr)
        return 1
    old = ".".join(match.group(i) for i in (2, 3, 4))
    new = bumped(*(int(match.group(i)) for i in (2, 3, 4)), args.part)
    cargo_toml.write_text(
        text[: match.start()] + match.group(1) + new + match.group(5) + text[match.end() :]
    )

    cargo_lock = args.root / "Cargo.lock"
    if cargo_lock.exists():
        lock = cargo_lock.read_text()
        for name in workspace_crates(args.root):
            pattern = re.compile(
                rf'(name = "{re.escape(name)}"\nversion = "){re.escape(old)}(")'
            )
            lock, count = pattern.subn(rf"\g<1>{new}\g<2>", lock)
            if count != 1:
                print(f"{name} {old} not found in Cargo.lock", file=sys.stderr)
                return 1
        cargo_lock.write_text(lock)

    print(new)
    return 0


if __name__ == "__main__":
    sys.exit(main())
