#!/bin/sh
# Runs the desktop app in a headless GNOME Shell, which shows the window as a
# GNOME desktop does: the app's own frame, corners and controls, which Xvfb
# (headless.sh) can't show. For screenshots and input from scripts.
#   clients/desktop/dev/gnome.sh start BINARY   start the shell and the app
#   clients/desktop/dev/gnome.sh shot FILE      screenshot the screen (1400x900)
#   clients/desktop/dev/gnome.sh input ACTION…  see gnome.py
#   clients/desktop/dev/gnome.sh stop
# The app reads its session from $STATE/config: sign in there first with
# XDG_CONFIG_HOME=$STATE/config cargo run --example sign-in -- URL EMAIL PASSWORD
set -eu
STATE=/tmp/flaq-gnome
HERE=$(cd "$(dirname "$0")" && pwd)
export XDG_RUNTIME_DIR="$STATE/run"
case "$1" in
  start)
    mkdir -p "$STATE/run" "$STATE/config"
    chmod 700 "$STATE/run"
    dbus-daemon --session --fork --print-address=3 --print-pid=4 3>"$STATE/bus" 4>"$STATE/bus.pid"
    export DBUS_SESSION_BUS_ADDRESS="$(cat "$STATE/bus")"
    gnome-shell --headless --wayland --no-x11 --virtual-monitor 1400x900 \
      --wayland-display flaq-wl >"$STATE/shell.log" 2>&1 &
    echo $! >"$STATE/shell.pid"
    sleep 6
    WAYLAND_DISPLAY=flaq-wl XDG_SESSION_TYPE=wayland XDG_CONFIG_HOME="$STATE/config" \
      "$2" >"$STATE/app.log" 2>&1 &
    echo $! >"$STATE/app.pid"
    sleep 6
    python3 "$HERE/gnome.py" input Escape   # leave the overview the shell starts in
    ;;
  shot | input)
    DBUS_SESSION_BUS_ADDRESS="$(cat "$STATE/bus")" python3 "$HERE/gnome.py" "$@"
    ;;
  stop)
    for f in app shell bus; do
      [ -f "$STATE/$f.pid" ] && kill "$(cat "$STATE/$f.pid")" 2>/dev/null || true
      rm -f "$STATE/$f.pid"
    done
    ;;
esac
