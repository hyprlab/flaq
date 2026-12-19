"""The two machines tools/desktop-shots.py draws the app on: Linux here, in
Xvfb, and Windows in the signed-in session on the laptop, each building the
app from this working tree and signing in to the demo server on PORT (through
a tunnel on Windows), with a config folder of its own (FLAQ_CONFIG_DIR)."""

import shlex
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
PORT = 18197
WIN_DIR = r"C:\flaq"
WIN_SHOTS = r"C:\flaq-shots"
LINUX_SHOTS = "/tmp/flaq-shots-linux"
WIDTH, HEIGHT = 1280, 800


def run(cmd: str, check: bool = True) -> str:
    """A shell command here, from the repository's root; its output."""
    done = subprocess.run(["sh", "-c", cmd], capture_output=True, text=True, cwd=ROOT)
    if check and done.returncode:
        sys.exit(f"failed: {cmd}\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    return done.stdout


def ps(host: str, script: str, check: bool = True) -> str:
    """PowerShell on the Windows host, the script on its input (its SSH shell is cmd)."""
    argv = ["ssh", host, "powershell -NoProfile -ExecutionPolicy Bypass -Command -"]
    done = subprocess.run(argv, input=script + "\nexit $LASTEXITCODE\n", capture_output=True, text=True)
    if check and done.returncode:
        sys.exit(f"failed ({host}): {script}\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    return done.stdout


class Linux:
    """Xvfb on this machine, as clients/desktop/dev/headless.sh runs it."""

    def __init__(self, scale: float, theme: str):
        self.scale, self.theme = scale, theme
        self.env = (
            f"DISPLAY=:78 WAYLAND_DISPLAY= FLAQ_CONFIG_DIR={LINUX_SHOTS}/config TZ=America/New_York "
            f"LANG=en_US.UTF-8 GPUI_X11_SCALE_FACTOR={scale} "
            "VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json"
        )

    def prepare(self) -> None:
        run("cargo build -q -p flaq-desktop -p flaq-core --examples --bins")
        run(
            f"rm -rf {LINUX_SHOTS} && mkdir -p {LINUX_SHOTS} && "
            f"{self.env} cargo run -q -p flaq-core --example sign-in -- "
            f"http://127.0.0.1:{PORT} admin@example.com password1 && "
            f'sed -i \'s/"theme":"[a-z]*"/"theme":"{self.theme}"/\' {LINUX_SHOTS}/config/accounts.json'
        )

    def start(self) -> None:
        # Room around the window, which is cut out of the screen by its
        # geometry. With no window manager GPUI falls back to the server's
        # frame there, which draws nothing: no controls, square corners.
        w, h = round(WIDTH * self.scale) + 120, round(HEIGHT * self.scale) + 120
        run(
            f"(Xvfb :78 -screen 0 {w}x{h}x24 >{LINUX_SHOTS}/xvfb.log 2>&1 & echo $! >{LINUX_SHOTS}/xvfb.pid); "
            f"sleep 1; ({self.env} target/debug/flaq >{LINUX_SHOTS}/app.log 2>&1 & "
            f"echo $! >{LINUX_SHOTS}/app.pid)"
        )

    def geometry(self) -> tuple[int, int, int, int]:
        """The window's place on the screen: x, y, width, height."""
        place = run("DISPLAY=:78 xdotool search --onlyvisible --class flaq getwindowgeometry --shell")
        geo = dict(line.split("=", 1) for line in place.split() if "=" in line)
        return int(geo["X"]), int(geo["Y"]), int(geo["WIDTH"]), int(geo["HEIGHT"])

    def step(self, step: tuple) -> None:
        kind, *args = step
        if kind in ("click", "right", "move"):
            left, top, _, _ = self.geometry()
            x, y = (round(a * self.scale) for a in args)
            button = {"right": " click 3", "click": " click 1"}.get(kind, "")
            run(f"DISPLAY=:78 xdotool mousemove {left + x} {top + y}{button}")
        elif kind == "keys":
            run(f"DISPLAY=:78 xdotool key {args[0]}")
        else:
            run(f"DISPLAY=:78 xdotool type --delay 40 {shlex.quote(args[0])}")
        time.sleep(0.8)

    def shot(self, out: Path) -> None:
        run(f"DISPLAY=:78 import -window root {shlex.quote(str(out.resolve()))}")
        x, y, w, h = self.geometry()
        Image.open(out).convert("RGB").crop((x, y, x + w, y + h)).save(out)

    def stop(self) -> None:
        pids = " ".join(f"{LINUX_SHOTS}/{p}.pid" for p in ("app", "xvfb"))
        run(f"kill $(cat {pids}) 2>/dev/null", check=False)


class Windows:
    """The signed-in session on the Windows host, through clients/desktop/dev/windows."""

    def __init__(self, host: str, scale: float, theme: str):
        self.host, self.scale, self.theme = host, scale, theme
        self.helpers = rf"{WIN_DIR}\clients\desktop\dev\windows"

    def prepare(self) -> None:
        files = run("git ls-files -co --exclude-standard | grep -v '^temp/'")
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
        # The build on its own, so a failure stops here: its exit code is the script's.
        ps(
            self.host,
            f"Get-Process flaq -ErrorAction SilentlyContinue | Stop-Process -Force; Set-Location {WIN_DIR}; "
            'cmd /c "cargo build -q -p flaq-desktop -p flaq-core --examples --bins 2>&1"',
        )
        ps(
            self.host,
            f"Remove-Item -Recurse -Force {WIN_SHOTS} -ErrorAction SilentlyContinue; "
            f"New-Item -ItemType Directory -Force {WIN_SHOTS} | Out-Null; Set-Location {WIN_DIR}; "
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
        if kind in ("click", "right", "move"):
            x, y = (round(a * self.scale) for a in args)
            how = {"right": " -Right", "move": " -Move"}.get(kind, "")
            self.session(rf"& '{self.helpers}\input.ps1' -Click '{x},{y}'{how}")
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
