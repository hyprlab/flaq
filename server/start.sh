#!/bin/sh
# The container's processes: the gate (docs/CONNECT.md), which does nothing
# until the admin lists the server on Flaq Connect, then the server itself.
# FLAQ_GATE=0 leaves the gate out.
if [ "${FLAQ_GATE:-1}" != "0" ]; then
    flaq-gate &
fi
exec gunicorn --config gunicorn.conf.py "flaq:create_app()"
