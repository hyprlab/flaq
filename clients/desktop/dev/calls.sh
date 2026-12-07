#!/bin/sh
# Two people in a call on one machine, each the app on a virtual display of
# its own, with a private PipeWire (its own runtime directory, so the
# desktop's sound is untouched) whose null sinks stand in for devices: Ada's
# microphone hears a 440 Hz tone, what Bob's speakers play can be recorded
# and measured, and each camera is the moving test pattern.
#
#   clients/desktop/dev/calls.sh start URL     sign Ada and Bob in to URL (call_seed.py) and start both
#   clients/desktop/dev/calls.sh click N X Y   click at X, Y on display N (78 Ada, 79 Bob)
#   clients/desktop/dev/calls.sh shot N FILE   screenshot display N
#   clients/desktop/dev/calls.sh heard         how loud Bob's speakers are, and at what pitch
#   clients/desktop/dev/calls.sh stop
set -eu
STATE=/tmp/flaq-calls
PW=$STATE/pipewire
BIN=${FLAQ_BIN:-target/debug/flaq}

stop() {
    for f in "$STATE"/*.pid "$PW"/*.pid; do
        [ -f "$f" ] && kill "$(cat "$f")" 2>/dev/null || true
    done
}

pipewire_up() {
    mkdir -p "$PW" && chmod 700 "$PW"
    export XDG_RUNTIME_DIR="$PW" DBUS_SESSION_BUS_ADDRESS=disabled:
    pipewire >"$PW/pipewire.log" 2>&1 & echo $! >"$PW/pipewire.pid"
    sleep 1
    wireplumber >"$PW/wireplumber.log" 2>&1 & echo $! >"$PW/wireplumber.pid"
    pipewire-pulse >"$PW/pulse.log" 2>&1 & echo $! >"$PW/pulse.pid"
    sleep 2
    for s in flaq_tone flaq_a_out flaq_b_out flaq_quiet; do
        pactl load-module module-null-sink sink_name=$s sink_properties=device.description=$s >/dev/null
    done
}

# sign NAME EMAIL MICROPHONE SPEAKERS: an account signed in, its devices chosen.
sign() {
    FLAQ_CONFIG_DIR="$STATE/$1" cargo run -q -p flaq-core --example sign-in -- "$URL" "$2" password1 >/dev/null
    python3 - "$STATE/$1/accounts.json" "$3" "$4" <<'PY'
import json, sys
path, mic, speakers = sys.argv[1:]
saved = json.load(open(path))
voice = {"input_device": mic, "output_device": speakers, "camera_device": "Test pattern"}
saved.setdefault("prefs", {}).setdefault("voice", {}).update(voice)
json.dump(saved, open(path, "w"))
PY
}

run() {
    Xvfb ":$2" -screen 0 1280x800x24 >"$STATE/xvfb$2.log" 2>&1 & echo $! >"$STATE/xvfb$2.pid"
    sleep 1
    DISPLAY=":$2" WAYLAND_DISPLAY= FLAQ_CONFIG_DIR="$STATE/$1" XDG_RUNTIME_DIR="$PW" FLAQ_TEST_CAMERA=1 \
      VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json \
      "$BIN" >"$STATE/$1.log" 2>&1 & echo $! >"$STATE/$1.pid"
}

tone() {
    python3 - "$STATE/tone.wav" <<'PY'
import math, struct, sys, wave
w = wave.open(sys.argv[1], "wb")
w.setnchannels(1); w.setsampwidth(2); w.setframerate(48000)
w.writeframes(b"".join(struct.pack("<h", int(9000 * math.sin(2 * math.pi * 440 * i / 48000))) for i in range(96000)))
PY
    (while :; do XDG_RUNTIME_DIR="$PW" paplay --device=flaq_tone "$STATE/tone.wav"; done) >/dev/null 2>&1 &
    echo $! >"$STATE/tone.pid"
}

case "$1" in
  start)
    URL=$2
    stop; sleep 1; rm -rf "$STATE"; mkdir -p "$STATE"
    pipewire_up
    sign ada admin@example.com "Monitor of flaq_tone" flaq_a_out
    sign bob bob@example.com "Monitor of flaq_quiet" flaq_b_out
    run ada 78
    run bob 79
    tone
    ;;
  click) DISPLAY=":$2" xdotool mousemove "$3" "$4" click 1 ;;
  shot) DISPLAY=":$2" import -window root "$3" ;;
  heard)
    XDG_RUNTIME_DIR="$PW" timeout 3 parec --device=flaq_b_out.monitor --raw --format=s16le --rate=48000 --channels=1 \
      >"$STATE/heard.raw" || true
    python3 - "$STATE/heard.raw" <<'PY'
import math, struct, sys
data = open(sys.argv[1], "rb").read()
s = struct.unpack(f"<{len(data) // 2}h", data)
rms = math.sqrt(sum(x * x for x in s) / max(1, len(s)))
rises = sum(1 for a, b in zip(s, s[1:]) if a < 0 <= b)
print(f"Bob hears: rms {rms:.0f}, about {rises * 48000 // max(1, len(s))} Hz")
PY
    ;;
  stop) stop ;;
esac
