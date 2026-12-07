"""The way to LiveKit's signaling from outside: /rtc on the server's own
address, relayed to LiveKit on this machine (livekit_api.py), so a call
needs nothing new from a reverse proxy, only the media ports opened. The
LiveKit token in the request is its own sign-in."""

import contextlib
import logging
import threading

import requests
from flask import Blueprint, Response, current_app, request
from simple_websocket import Client, ConnectionClosed

from .realtime import sock

log = logging.getLogger(__name__)
bp = Blueprint("rtc_proxy", __name__)

MAX_MESSAGE = 4 * 1024 * 1024


def _upstream(path: str) -> str:
    return current_app.config["LIVEKIT_URL"] + path


def _headers() -> dict:
    auth = request.headers.get("Authorization")
    return {"Authorization": auth} if auth else {}


def _pump(src, dst) -> None:
    """One direction, until either side closes; then both close."""
    try:
        while True:
            data = src.receive()
            if data is None:
                continue
            dst.send(data)
    except (ConnectionClosed, OSError):
        pass
    finally:
        for ws in (src, dst):
            with contextlib.suppress(Exception):  # already closed
                ws.close()


def _relay(ws, path: str) -> None:
    if not current_app.config["CALLS"]:
        ws.close(4404, "Calls are turned off on this server.")
        return
    query = request.query_string.decode()
    url = _upstream(path).replace("http", "ws", 1) + (f"?{query}" if query else "")
    try:
        up = Client.connect(url, headers=_headers(), max_message_size=MAX_MESSAGE)
    except Exception as exc:
        log.warning("could not reach LiveKit: %s", exc)
        ws.close(1011, "Calls are unavailable right now.")
        return
    threading.Thread(target=_pump, args=(up, ws), daemon=True, name="flaq-rtc").start()
    _pump(ws, up)


@sock.route("/rtc")
def rtc(ws):
    _relay(ws, "/rtc")


@sock.route("/rtc/v1")
def rtc_v1(ws):
    _relay(ws, "/rtc/v1")


@bp.get("/rtc/validate")
@bp.get("/rtc/v1/validate")
def validate():
    """Why a connection failed, which the apps ask after one does."""
    if not current_app.config["CALLS"]:
        return Response("Calls are turned off on this server.", 404)
    try:
        resp = requests.get(_upstream(request.path), params=request.args, headers=_headers(), timeout=5)
    except requests.RequestException:
        return Response("Calls are unavailable right now.", 503)
    return Response(
        resp.content, resp.status_code, content_type=resp.headers.get("Content-Type", "text/plain")
    )
