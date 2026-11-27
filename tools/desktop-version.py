#!/usr/bin/env python3
"""Read or set the desktop app's version.

    tools/desktop-version.py get              print it
    tools/desktop-version.py set 0.2.0        set it, as of today
    tools/desktop-version.py set 0.2.0 DATE   set it, as of DATE (YYYY-MM-DD)

The version is `[workspace.package] version` in desktop/Cargo.toml, which
both crates inherit. Setting it also rewrites the workspace's two entries in
Cargo.lock, so `cargo build --locked` still passes, and adds the release to
the AppStream metadata that software centers show. It is the newest released
desktop version, or 0.0.0 before the first; the release tools call `set`
(tools/bump-version.sh desktop) and nothing else should.

--dir DIR points it at another desktop/ directory, for the tests.
"""

import datetime
import re
import sys
from pathlib import Path

CRATES = ("flaq-core", "flaq-desktop")
METAINFO = "packaging/linux/org.hyprlab.Flaq.metainfo.xml"
VERSION_LINE = re.compile(r'^(\[workspace\.package\][^\[]*?^version = ")([^"]+)(")', re.M | re.S)


def get(desktop: Path) -> str:
    m = VERSION_LINE.search((desktop / "Cargo.toml").read_text(encoding="utf-8"))
    if not m:
        sys.exit("desktop/Cargo.toml has no [workspace.package] version")
    return m.group(2)


def _replace(path: Path, pattern: re.Pattern, new: str, what: str) -> None:
    text, n = pattern.subn(new, path.read_text(encoding="utf-8"))
    if not n:
        sys.exit(f"{path}: found no {what} to set")
    path.write_text(text, encoding="utf-8")


def set_version(desktop: Path, version: str, date: str) -> None:
    _replace(desktop / "Cargo.toml", VERSION_LINE, rf"\g<1>{version}\g<3>", "workspace version")
    for crate in CRATES:
        entry = re.compile(rf'(^name = "{re.escape(crate)}"\nversion = ")[^"]+(")', re.M)
        _replace(desktop / "Cargo.lock", entry, rf"\g<1>{version}\g<2>", f"{crate} entry")
    release = f'<release version="{version}" date="{date}"/>'
    _replace(desktop / METAINFO, re.compile(r"(<releases>\n)"), rf"\g<1>    {release}\n", "<releases>")


def main(argv: list[str]) -> None:
    desktop = Path(__file__).resolve().parent.parent / "desktop"
    if argv[:1] == ["--dir"]:
        desktop, argv = Path(argv[1]), argv[2:]
    if argv == ["get"]:
        print(get(desktop))
    elif argv[:1] == ["set"] and len(argv) in (2, 3):
        set_version(desktop, argv[1], argv[2] if len(argv) == 3 else datetime.date.today().isoformat())
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
