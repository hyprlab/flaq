"""Screenshots and input for the headless GNOME Shell that gnome.sh starts.

    gnome.py shot FILE
    gnome.py input ACTION...

An action is a key (Escape, Return), a pointer move relative to where the
pointer is (move:DX,DY; move:-9999,-9999 first puts it in the top-left
corner), or click, press or release of the left button. One call is one
input session: a press and its release go in the same call.
"""

import sys
import time

from gi.repository import Gio, GLib

BUS = Gio.bus_get_sync(Gio.BusType.SESSION)
KEYS = {"Escape": 0xFF1B, "Return": 0xFF0D}
BUTTONS = {"click": (True, False), "press": (True,), "release": (False,)}
LEFT = 0x110
SESSION = "org.gnome.Mutter.RemoteDesktop.Session"


def call(dest, path, iface, method, args=None, reply=None):
    kind = GLib.VariantType(reply) if reply else None
    return BUS.call_sync(dest, path, iface, method, args, kind, 0, 10000, None)


def shot(path: str) -> None:
    # The shell lets the media keys daemon take screenshots; this borrows its
    # name on the private bus, where that daemon doesn't run.
    call(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        GLib.Variant("(su)", ("org.gnome.SettingsDaemon.MediaKeys", 4)),
    )
    call(
        "org.gnome.Shell.Screenshot",
        "/org/gnome/Shell/Screenshot",
        "org.gnome.Shell.Screenshot",
        "Screenshot",
        GLib.Variant("(bbs)", (False, False, path)),
    )


def act(session: str, action: str) -> None:
    def notify(method, signature, *values):
        call("org.gnome.Mutter.RemoteDesktop", session, SESSION, method, GLib.Variant(signature, values))

    if action.startswith("move:"):
        dx, dy = map(float, action[5:].split(","))
        notify("NotifyPointerMotionRelative", "(dd)", dx, dy)
    elif action in BUTTONS:
        for down in BUTTONS[action]:
            notify("NotifyPointerButton", "(ib)", LEFT, down)
            time.sleep(0.1)
    else:
        notify("NotifyKeyboardKeysym", "(ub)", KEYS[action], True)
        notify("NotifyKeyboardKeysym", "(ub)", KEYS[action], False)
    time.sleep(0.6)


def send(actions: list[str]) -> None:
    session = call(
        "org.gnome.Mutter.RemoteDesktop",
        "/org/gnome/Mutter/RemoteDesktop",
        "org.gnome.Mutter.RemoteDesktop",
        "CreateSession",
        None,
        "(o)",
    )[0]
    call("org.gnome.Mutter.RemoteDesktop", session, SESSION, "Start")
    for action in actions:
        act(session, action)
    call("org.gnome.Mutter.RemoteDesktop", session, SESSION, "Stop")


if __name__ == "__main__":
    if len(sys.argv) < 3 or sys.argv[1] not in ("shot", "input"):
        sys.exit(__doc__)
    if sys.argv[1] == "shot":
        shot(sys.argv[2])
    else:
        send(sys.argv[2:])
