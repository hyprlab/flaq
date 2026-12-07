#!/bin/sh
# The container's processes: the gate (docs/CONNECT.md), which does nothing
# until the admin lists the server on Flaq Connect; LiveKit, which carries
# calls' media (docs/ARCHITECTURE.md#calls); then the server itself.
# FLAQ_GATE=0 leaves the gate out, FLAQ_CALLS=0 LiveKit.
if [ "${FLAQ_GATE:-1}" != "0" ]; then
    flaq-gate &
fi
if [ "${FLAQ_CALLS:-1}" != "0" ]; then
    python -c 'import sys; from flaq.livekit_api import write_config; write_config(sys.argv[1])' \
        "$DATA_DIR/livekit.yaml" || exit 1
    # Started again if it stops (a call drops, the next join reconnects), and
    # when the public address it gives the apps changes, as a home's can.
    python -m flaq.livekit_supervisor "$DATA_DIR/livekit.yaml" &
fi
exec gunicorn --config gunicorn.conf.py "flaq:create_app()"
