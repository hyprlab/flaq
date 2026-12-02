#!/usr/bin/env python3
"""The desktop app on Linux and on Windows, compared pixel by pixel.

    BUILD_HOST=jason@10.0.1.23 WIN_HOST=jason@10.0.1.35 \\
        .venv/bin/python tools/desktop-shots.py [--out DIR] [--scale 1.25] [--only NAME]

A throwaway server (clients/desktop/dev/demo_server.py's) is seeded and
reached from both machines through SSH tunnels. Each builds the app from this
working tree, signs in with a config folder of its own (FLAQ_CONFIG_DIR), and
draws the same scenes at the same size and scale: on Linux in Xvfb with
GPUI_X11_SCALE_FACTOR, on Windows in the signed-in session at its display
scale, which --scale must match (the laptop's is 125%). Each scene is a few
clicks and keys in logical pixels, the window being 1280 by 800.

For each scene it writes linux.png, windows.png and diff.png to --out, and
counts the pixels that differ: everywhere ("fine": font rasterizers differ,
so text edges always do a little), and after shrinking both fourfold
("layout": what a person would see as moved, missing or a different color).
It fails when any scene's layout share is above --layout (1%). The window's
corners are left out: Windows draws them.
"""

import argparse
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from desktop_machines import PORT, Linux, Windows
from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SETTLE = 2.5
# Where the pointer waits while a scene is shot: the bar's empty middle.
PARK = (900, 30)
# How far from the right the window controls reach, with the bar's buttons.
CONTROLS = 300

# name: steps, each ("click", x, y), ("right", x, y), ("move", x, y),
# ("keys", "ctrl+k") or ("type", "text"), in logical pixels. Each scene
# starts from #general. One that ends in a move is shot with the pointer
# there, for what shows on hover.
SCENES = {
    "conversation": [],
    "message-menu": [("right", 600, 400)],
    "conversation-menu": [("right", 150, 380)],
    "switcher": [("click", 800, 711), ("keys", "ctrl+k"), ("type", "ra")],
    "shortcuts": [("click", 800, 711), ("keys", "ctrl+slash")],
    "me-menu": [("click", 150, 760)],
    "emoji-picker": [("click", 606, 755)],
    "sticker-picker": [("click", 663, 755)],
    "poll-dialog": [("click", 692, 755)],
    "profile-card": [("click", 1127, 210)],
    "member-menu": [("right", 1127, 210)],
    "friends": [("click", 150, 251)],
    "rail-hover": [("move", 36, 96)],
    "rail-menu": [("right", 36, 96)],
    "rail-right": [("right", 36, 400)],
    "account-settings": [("right", 36, 96), ("click", 150, 172)],
    "app-settings": [("click", 36, 764)],
    "server-settings": [("click", 150, 760), ("click", 150, 652)],
    "settings-me-menu": [("click", 150, 760), ("click", 150, 652), ("click", 150, 760)],
}


def start_server() -> tuple[subprocess.Popen, str]:
    demo = ROOT / "clients/desktop/dev/demo_server.py"
    proc = subprocess.Popen(
        [sys.executable, str(demo)], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True
    )
    url = proc.stdout.readline().strip()
    if not url.startswith("http"):
        sys.exit("the demo server didn't start")
    return proc, url


def tunnel(host: str, url: str) -> subprocess.Popen:
    port = url.rsplit(":", 1)[1]
    return subprocess.Popen(
        ["ssh", "-N", "-o", "ExitOnForwardFailure=yes", "-R", f"{PORT}:127.0.0.1:{port}", host],
        stderr=subprocess.DEVNULL,
    )


def compare(linux: Path, windows: Path, out: Path, scale: float) -> tuple[float, float]:
    """(fine, layout): the shares of pixels that differ, as above."""
    a, b = Image.open(linux).convert("RGB"), Image.open(windows).convert("RGB")
    if a.size != b.size:
        b = b.resize(a.size)
    mask = Image.new("L", a.size, 255)
    draw, r = ImageDraw.Draw(mask), round(16 * scale)
    for x, y in ((0, 0), (a.width - r, 0), (0, a.height - r), (a.width - r, a.height - r)):
        draw.rectangle((x, y, x + r, y + r), fill=0)
    # The window controls, and the bar's buttons they push aside: Xvfb has
    # no window manager, so Linux draws none there (see Linux.start).
    draw.rectangle((a.width - round(CONTROLS * scale), 0, a.width, round(58 * scale)), fill=0)
    diff = ImageChops.difference(a, b).convert("L")
    diff = ImageChops.multiply(diff, mask)
    diff.point(lambda v: 255 if v > 48 else 0).save(out)
    fine = sum(1 for v in diff.get_flattened_data() if v > 48) / (a.width * a.height)
    small = (a.width // 4, a.height // 4)
    coarse = ImageChops.difference(a.resize(small, Image.BOX), b.resize(small, Image.BOX)).convert("L")
    coarse = ImageChops.multiply(coarse, mask.resize(small))
    layout = sum(1 for v in coarse.get_flattened_data() if v > 24) / (small[0] * small[1])
    return fine, layout


def shoot(machine, name: str, steps: list, out: Path) -> None:
    for step in steps:
        machine.step(step)
    # The pointer away from anything that shows on hover, unless the scene
    # is what does.
    if not steps or steps[-1][0] != "move":
        machine.step(("move", *PARK))
    time.sleep(SETTLE)
    machine.shot(out)
    machine.step(("keys", "Escape" if isinstance(machine, Linux) else "esc"))
    machine.step(("click", 150, 378))  # #general, under the Events row


def main() -> None:
    args = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    args.add_argument("--out", type=Path, default=Path(tempfile.gettempdir()) / "flaq-shots")
    args.add_argument("--scale", type=float, default=1.25)
    # Text rasterizers place letters a fraction of a pixel apart on each
    # system, which the shrunken comparison still sees as up to about 0.6%.
    args.add_argument("--layout", type=float, default=0.01)
    args.add_argument("--only", action="append")
    args.add_argument("--theme", choices=["dark", "light"], default="dark")
    opts = args.parse_args()
    hosts = os.environ.get("BUILD_HOST"), os.environ.get("WIN_HOST")
    if not all(hosts):
        sys.exit("set BUILD_HOST and WIN_HOST")
    server, url = start_server()
    machines = [Linux(hosts[0], opts.scale, opts.theme), Windows(hosts[1], opts.scale, opts.theme)]
    tunnels = [tunnel(h, url) for h in hosts]
    worst = 0.0
    try:
        for m in machines:
            m.prepare()
            m.start()
        time.sleep(12)
        for name, steps in SCENES.items():
            if opts.only and name not in opts.only:
                continue
            folder = opts.out / name
            folder.mkdir(parents=True, exist_ok=True)
            for m, file in zip(machines, ("linux.png", "windows.png"), strict=True):
                shoot(m, name, steps, folder / file)
            fine, layout = compare(
                folder / "linux.png", folder / "windows.png", folder / "diff.png", opts.scale
            )
            worst = max(worst, layout)
            print(f"{name:20} fine {fine:6.2%}  layout {layout:6.2%}  {folder}")
    finally:
        for m in machines:
            m.stop()
        for t in tunnels:
            t.terminate()
        server.terminate()
    if worst > opts.layout:
        sys.exit(f"the platforms differ: {worst:.2%} of the layout, more than {opts.layout:.2%}")


if __name__ == "__main__":
    main()
