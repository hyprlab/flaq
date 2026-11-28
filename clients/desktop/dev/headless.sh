#!/bin/sh
# Runs the desktop app on a virtual display with software Vulkan, for
# screenshots on a machine whose own screen is in use.
#   clients/desktop/dev/headless.sh start BINARY   start Xvfb :77 and the app
#   clients/desktop/dev/headless.sh shot FILE      screenshot the display
#   clients/desktop/dev/headless.sh stop
set -eu
DISPLAY_NUM=:77
STATE=/tmp/flaq-headless
case "$1" in
  start)
    mkdir -p "$STATE"
    Xvfb "$DISPLAY_NUM" -screen 0 1280x800x24 >"$STATE/xvfb.log" 2>&1 &
    echo $! >"$STATE/xvfb.pid"
    sleep 1
    DISPLAY="$DISPLAY_NUM" WAYLAND_DISPLAY= XDG_CONFIG_HOME="$STATE/config" \
      VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json \
      "$2" >"$STATE/app.log" 2>&1 &
    echo $! >"$STATE/app.pid"
    ;;
  shot)
    DISPLAY="$DISPLAY_NUM" import -window root "$2"
    ;;
  stop)
    for f in app xvfb; do
      [ -f "$STATE/$f.pid" ] && kill "$(cat "$STATE/$f.pid")" 2>/dev/null || true
      rm -f "$STATE/$f.pid"
    done
    ;;
esac
