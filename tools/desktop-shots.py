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
It fails when any scene's layout share is above --layout (0.5%). The window's
corners are left out: Windows draws them.
"""

import argparse
import os
import shlex
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
PORT = 18197
WIN_DIR = r"C:\flaq"
WIN_SHOTS = r"C:\flaq-shots"
LINUX_DIR = "Projects/flaq"
WIDTH, HEIGHT = 1280, 800
SETTLE = 2.5
# How far from the right the window controls reach, with the bar's buttons.
CONTROLS = 300

# name: steps, each ("click", x, y), ("right", x, y), ("keys", "ctrl+k") or
# ("type", "text"), in logical pixels. Each scene starts from #general.
SCENES = {
    "conversation": [],
    "message-menu": [("right", 600, 400)],
    "conversation-menu": [("right", 150, 380)],
    "switcher": [("click", 800, 711), ("keys", "ctrl+k"), ("type", "ra")],
    "shortcuts": [("click", 800, 711), ("keys", "ctrl+slash")],
    "me-menu": [("click", 150, 760)],
    "emoji-picker": [("click", 606, 755)],
}


def run(cmd: str, host: str | None = None, check: bool = True, **kw) -> str:
    """A shell command here, or on `host` over SSH; its output."""
    argv = ["ssh", host, cmd] if host else ["sh", "-c", cmd]
    done = subprocess.run(argv, capture_output=True, text=True, **kw)
    if check and done.returncode:
        sys.exit(f"failed ({host or 'here'}): {cmd}\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    return done.stdout


def ps(host: str, script: str, check: bool = True) -> str:
    """PowerShell on the Windows host, the script on its input (its SSH shell is cmd)."""
    argv = ["ssh", host, "powershell -NoProfile -ExecutionPolicy Bypass -Command -"]
    done = subprocess.run(argv, input=script + "\nexit $LASTEXITCODE\n", capture_output=True, text=True)
    if check and done.returncode:
        sys.exit(f"failed ({host}): {script}\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    return done.stdout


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


class Linux:
    """Xvfb on the build host, as clients/desktop/dev/headless.sh runs it."""

    def __init__(self, host: str, scale: float, theme: str):
        self.host, self.scale, self.theme = host, scale, theme
        self.env = (
            "DISPLAY=:78 WAYLAND_DISPLAY= FLAQ_CONFIG_DIR=/tmp/flaq-shots/config TZ=America/New_York "
            f"LANG=en_US.UTF-8 GPUI_X11_SCALE_FACTOR={scale} "
            "VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json"
        )

    def prepare(self) -> None:
        files = run("git ls-files -co --exclude-standard | grep -v '^temp/'", cwd=ROOT)
        subprocess.run(
            ["rsync", "-a", "--files-from=-", ".", f"{self.host}:{LINUX_DIR}/"],
            input=files,
            text=True,
            cwd=ROOT,
        )
        cargo = f"cd {LINUX_DIR} && PATH=$HOME/.cargo/bin:$PATH"
        run(f"{cargo} cargo build -q -p flaq-desktop -p flaq-core --examples --bins", self.host)
        run(
            "rm -rf /tmp/flaq-shots && mkdir -p /tmp/flaq-shots && "
            f"{cargo} {self.env} cargo run -q -p flaq-core --example sign-in -- "
            f"http://127.0.0.1:{PORT} admin@example.com password1 && "
            f'sed -i \'s/"theme":"[a-z]*"/"theme":"{self.theme}"/\' /tmp/flaq-shots/config/accounts.json',
            self.host,
        )

    def start(self) -> None:
        # Room around the window, which is cut out of the screen by its
        # geometry. With no window manager GPUI falls back to the server's
        # frame there, which draws nothing: no controls, square corners.
        w, h = round(WIDTH * self.scale) + 120, round(HEIGHT * self.scale) + 120
        run(
            f"(Xvfb :78 -screen 0 {w}x{h}x24 >/tmp/flaq-shots/xvfb.log 2>&1 & echo $! >/tmp/flaq-shots/xvfb.pid); "
            f"sleep 1; cd {LINUX_DIR} && ({self.env} target/debug/flaq >/tmp/flaq-shots/app.log 2>&1 & "
            "echo $! >/tmp/flaq-shots/app.pid)",
            self.host,
        )

    def geometry(self) -> tuple[int, int, int, int]:
        """The window's place on the screen: x, y, width, height."""
        place = run(
            "DISPLAY=:78 xdotool search --onlyvisible --class flaq getwindowgeometry --shell", self.host
        )
        geo = dict(line.split("=", 1) for line in place.split() if "=" in line)
        return int(geo["X"]), int(geo["Y"]), int(geo["WIDTH"]), int(geo["HEIGHT"])

    def step(self, step: tuple) -> None:
        kind, *args = step
        if kind in ("click", "right"):
            left, top, _, _ = self.geometry()
            x, y = (round(a * self.scale) for a in args)
            button = 3 if kind == "right" else 1
            run(f"DISPLAY=:78 xdotool mousemove {left + x} {top + y} click {button}", self.host)
        elif kind == "keys":
            run(f"DISPLAY=:78 xdotool key {args[0]}", self.host)
        else:
            run(f"DISPLAY=:78 xdotool type --delay 40 {shlex.quote(args[0])}", self.host)
        time.sleep(0.8)

    def shot(self, out: Path) -> None:
        run("DISPLAY=:78 import -window root /tmp/flaq-shots/shot.png", self.host)
        subprocess.run(["scp", "-q", f"{self.host}:/tmp/flaq-shots/shot.png", str(out)], check=True)
        x, y, w, h = self.geometry()
        Image.open(out).convert("RGB").crop((x, y, x + w, y + h)).save(out)

    def stop(self) -> None:
        pids = " ".join(f"/tmp/flaq-shots/{p}.pid" for p in ("app", "xvfb"))
        run(f"kill $(cat {pids}) 2>/dev/null", self.host, check=False)


class Windows:
    """The signed-in session on the Windows host, through clients/desktop/dev/windows."""

    def __init__(self, host: str, scale: float, theme: str):
        self.host, self.scale, self.theme = host, scale, theme
        self.helpers = rf"{WIN_DIR}\clients\desktop\dev\windows"

    def prepare(self) -> None:
        files = run("git ls-files -co --exclude-standard | grep -v '^temp/'", cwd=ROOT)
        tar = subprocess.Popen(
            ["tar", "cf", "-", "-T", "-"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=ROOT
        )
        tar.stdin.write(files.encode())
        tar.stdin.close()
        subprocess.run(
            ["ssh", self.host, f'powershell -NoProfile -Command "tar -xf - -C {WIN_DIR}"'], stdin=tar.stdout
        )
        tar.wait()
        env = rf"$env:FLAQ_CONFIG_DIR='{WIN_SHOTS}\config'; "
        ps(
            self.host,
            f"Get-Process flaq -ErrorAction SilentlyContinue | Stop-Process -Force; "
            f"Remove-Item -Recurse -Force {WIN_SHOTS} -ErrorAction SilentlyContinue; "
            f"New-Item -ItemType Directory -Force {WIN_SHOTS} | Out-Null; Set-Location {WIN_DIR}; "
            'cmd /c "cargo build -q -p flaq-desktop -p flaq-core --examples --bins 2>&1"; '
            f'{env}cmd /c "cargo run -q -p flaq-core --example sign-in -- '
            f'http://127.0.0.1:{PORT} admin@example.com password1"; '
            rf"$p = '{WIN_SHOTS}\config\accounts.json'; "
            f'(Get-Content $p -Raw) -replace \'"theme":"[a-z]*"\', \'"theme":"{self.theme}"\' | '
            "Set-Content -NoNewline $p",
        )

    def session(self, command: str) -> None:
        quoted = command.replace("'", "''")
        ps(self.host, rf"& '{self.helpers}\run-in-session.ps1' -Command '{quoted}'")

    def start(self) -> None:
        self.session(
            rf"$env:FLAQ_CONFIG_DIR='{WIN_SHOTS}\config'; Start-Process {WIN_DIR}\target\debug\flaq.exe"
        )

    def step(self, step: tuple) -> None:
        kind, *args = step
        if kind in ("click", "right"):
            x, y = (round(a * self.scale) for a in args)
            right = " -Right" if kind == "right" else ""
            self.session(rf"& '{self.helpers}\input.ps1' -Click '{x},{y}'{right}")
        elif kind == "keys":
            self.session(rf"& '{self.helpers}\input.ps1' -Keys {args[0]}")
        else:
            self.session(rf"& '{self.helpers}\input.ps1' -Text '{args[0]}'")
        time.sleep(1.5)

    def shot(self, out: Path) -> None:
        ps(self.host, rf"Remove-Item {WIN_SHOTS}\shot.png -ErrorAction SilentlyContinue", check=False)
        self.session(rf"& '{self.helpers}\shot.ps1' -Out {WIN_SHOTS}\shot.png")
        for _ in range(20):
            time.sleep(0.5)
            if "True" in ps(self.host, rf"Test-Path {WIN_SHOTS}\shot.png"):
                break
        time.sleep(0.5)
        subprocess.run(
            ["scp", "-q", f"{self.host}:{WIN_SHOTS}/shot.png".replace("\\", "/"), str(out)], check=True
        )

    def stop(self) -> None:
        ps(self.host, "Get-Process flaq -ErrorAction SilentlyContinue | Stop-Process -Force", check=False)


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
    time.sleep(SETTLE)
    machine.shot(out)
    machine.step(("keys", "Escape" if isinstance(machine, Linux) else "esc"))
    machine.step(("click", 150, 380))


def main() -> None:
    args = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    args.add_argument("--out", type=Path, default=Path(tempfile.gettempdir()) / "flaq-shots")
    args.add_argument("--scale", type=float, default=1.25)
    args.add_argument("--layout", type=float, default=0.005)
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
