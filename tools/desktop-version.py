#!/usr/bin/env python3
"""Read or set the desktop app's version.

    tools/desktop-version.py get              print it
    tools/desktop-version.py set 0.2.0        set it, as of today
    tools/desktop-version.py set 0.2.0 DATE   set it, as of DATE (YYYY-MM-DD)

The version is the `[package] version` in clients/desktop/Cargo.toml.
Setting it also rewrites the app's entry in the workspace's Cargo.lock, so
`cargo build --locked` still passes, and adds the release to
the AppStream metadata that software centers show. It is the newest released
desktop version, or 0.0.0 before the first; the release tools call `set`
(tools/bump-version.sh desktop) and nothing else should.

--dir DIR points it at another repository root, for the tests.
"""

import datetime
import re
import sys
from pathlib import Path

APP = "clients/desktop"
METAINFO = f"{APP}/packaging/linux/org.hyprlab.Flaq.metainfo.xml"
VERSION_LINE = re.compile(r'^(\[package\][^\[]*?^version = ")([^"]+)(")', re.M | re.S)


def get(root: Path) -> str:
    m = VERSION_LINE.search((root / APP / "Cargo.toml").read_text(encoding="utf-8"))
    if not m:
        sys.exit(f"{APP}/Cargo.toml has no [package] version")
    return m.group(2)


def _replace(path: Path, pattern: re.Pattern, new: str, what: str) -> None:
    text, n = pattern.subn(new, path.read_text(encoding="utf-8"))
    if not n:
        sys.exit(f"{path}: found no {what} to set")
    path.write_text(text, encoding="utf-8")


def set_version(root: Path, version: str, date: str) -> None:
    _replace(root / APP / "Cargo.toml", VERSION_LINE, rf"\g<1>{version}\g<3>", "package version")
    entry = re.compile(r'(^name = "flaq-desktop"\nversion = ")[^"]+(")', re.M)
    _replace(root / "Cargo.lock", entry, rf"\g<1>{version}\g<2>", "flaq-desktop entry")
    release = f'<release version="{version}" date="{date}"/>'
    _replace(root / METAINFO, re.compile(r"(<releases>\n)"), rf"\g<1>    {release}\n", "<releases>")


def main(argv: list[str]) -> None:
    root = Path(__file__).resolve().parent.parent
    if argv[:1] == ["--dir"]:
        root, argv = Path(argv[1]), argv[2:]
    if argv == ["get"]:
        print(get(root))
    elif argv[:1] == ["set"] and len(argv) in (2, 3):
        set_version(root, argv[1], argv[2] if len(argv) == 3 else datetime.date.today().isoformat())
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
