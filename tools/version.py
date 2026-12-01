#!/usr/bin/env python3
"""Read or set Flaq's version: one for the server, the desktop app, the gate,
Flaq Connect and Flaq Relay, which are released together.

    tools/version.py get              print it
    tools/version.py set 1.2.0        set it, as of today
    tools/version.py set 1.2.0 DATE   set it, as of DATE (YYYY-MM-DD)

It lives in `__version__` in server/flaq/__init__.py and in the Cargo
workspace's `[workspace.package] version`, which every crate takes. Setting
it changes both, the workspace's own entries in Cargo.lock, every crate
with no `source` (so `cargo build --locked` still passes, a new crate too),
and adds the release to the desktop app's AppStream metadata, which
software centers show; a prerelease goes in as a development
release. It is the newest released version, or 0.0.0 before the first; the
release tools call `set` (tools/bump-version.sh) and nothing else should.

--dir DIR points it at another repository root, for the tests.
"""

import datetime
import re
import sys
from pathlib import Path

INIT = "server/flaq/__init__.py"
METAINFO = "clients/desktop/packaging/linux/org.hyprlab.Flaq.metainfo.xml"
# A crate of the workspace's own: a lock entry with no `source` after its version.
LOCAL = re.compile(r'(^\[\[package\]\]\nname = "[^"]+"\nversion = ")[^"]+("\n(?!source = ))', re.M)
PYTHON = re.compile(r'^(__version__ = ")([^"]+)(")', re.M)
WORKSPACE = re.compile(r'^(\[workspace\.package\][^\[]*?^version = ")([^"]+)(")', re.M | re.S)


def get(root: Path) -> str:
    m = PYTHON.search((root / INIT).read_text(encoding="utf-8"))
    if not m:
        sys.exit(f"{INIT} has no __version__")
    return m.group(2)


def cargo(root: Path) -> str | None:
    """The workspace's version, which check-docs holds equal to get()."""
    m = WORKSPACE.search((root / "Cargo.toml").read_text(encoding="utf-8"))
    return m.group(2) if m else None


def _replace(path: Path, pattern: re.Pattern, new: str, what: str) -> None:
    text, n = pattern.subn(new, path.read_text(encoding="utf-8"))
    if not n:
        sys.exit(f"{path}: found no {what} to set")
    path.write_text(text, encoding="utf-8")


def set_version(root: Path, version: str, date: str) -> None:
    _replace(root / INIT, PYTHON, rf"\g<1>{version}\g<3>", "__version__")
    _replace(root / "Cargo.toml", WORKSPACE, rf"\g<1>{version}\g<3>", "workspace version")
    _replace(root / "Cargo.lock", LOCAL, rf"\g<1>{version}\g<2>", "workspace crate")
    kind = ' type="development"' if "-" in version else ""
    release = f'<release version="{version}" date="{date}"{kind}/>'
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
