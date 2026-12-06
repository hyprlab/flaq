"""The WebSocket every client keeps open, and publishing events to it.

Clients send messages over HTTP, which answers with the result; the socket
carries what happens next, to everyone it concerns: ``events.publish()``
after a commit. A client sends only small, disposable things up the socket:
typing, idleness, and pings. After a reconnect it catches up over HTTP.

    → {"type": "hello", "user_id": 7, "presence": {"active": [1, 7], "status": {"1": "online", ...}}}
    → {"type": "message.new", "message": {...}}, and the rest in docs/API.md
    ← {"type": "typing", "conversation_id": 3, "thread_id": null}
    ← {"type": "idle", "idle": true}
    ← {"type": "ping"}                      → {"type": "pong"}
"""

import contextlib
import json
import logging
import threading
import time
from urllib.parse import urlparse

from flask import Flask, current_app, request
from flask_login import current_user
from flask_sock import Sock

from . import events
from .auth import bearer_token
from .broker import make_broker
from .hub import Connection, Hub
from .models import ApiToken, Membership, User, db

log = logging.getLogger(__name__)
sock = Sock()

HEARTBEAT = 25
TYPING_GAP = 2.5


def init_app(app: Flask) -> None:
    hub = Hub()
    broker = make_broker(hub, app.config["REDIS_URL"])
    app.extensions["hub"], app.extensions["broker"] = hub, broker
    sock.init_app(app)
    if not app.config.get("TESTING"):
        broker.start()
        threading.Thread(target=_heartbeat, args=(app,), daemon=True, name="flaq-presence").start()


def _heartbeat(app: Flask) -> None:
    hub, broker = app.extensions["hub"], app.extensions["broker"]
    while True:
        time.sleep(HEARTBEAT)
        try:
            broker.touch(hub.user_ids())
            with app.app_context():
                for uid in broker.reap():
                    _gone(uid)
                if broker.lock("calls", HEARTBEAT - 5):
                    _calls_tidy()
        except Exception:
            log.exception("presence heartbeat failed")
        finally:
            with app.app_context():
                db.session.remove()


def _calls_tidy() -> None:
    from . import call_ring, call_state

    call_state.reap()
    call_state.reconcile()
    call_ring.stop_ringing()


def presence_map() -> dict:
    """How everyone shown online shows: "status" maps each to online, idle
    or dnd, and "active" lists those online or dnd, not idle (what older apps
    and @here read). Someone invisible, or with no app open, is in neither."""
    broker = current_app.extensions["broker"]
    online = broker.online()
    if not online:
        return {"active": [], "status": {}}
    idle = broker.idle()
    chosen = dict(db.session.query(User.id, User.presence).filter(User.id.in_(online)).all())
    status = {}
    for uid in sorted(online):
        pick = chosen.get(uid, "online")
        if pick == "dnd" or pick == "invisible":
            status[uid] = pick
        else:
            status[uid] = "idle" if pick == "idle" or uid in idle else "online"
    shown = {uid: s for uid, s in status.items() if s != "invisible"}
    return {
        "active": [uid for uid, s in shown.items() if s != "idle"],
        "status": {str(uid): s for uid, s in shown.items()},
    }


def _gone(user_id: int) -> None:
    events.publish(None, {"type": "presence", "user_id": user_id, "presence": "away", "status": "offline"})


def announce(user_id: int) -> None:
    """Tell everyone this user's presence as it now stands."""
    shown = presence_map()
    status = shown["status"].get(str(user_id), "offline")
    state = "active" if user_id in shown["active"] else "away"
    events.publish(None, {"type": "presence", "user_id": user_id, "presence": state, "status": status})


def _origin_ok() -> bool:
    """A browser's socket rides on the session cookie, so it must come from
    this site: otherwise any page could open one as the signed-in user. An
    app's token excuses that only when the token is what signed the socket
    in: a page elsewhere can put any ?token= in the URL, and the browser
    still sends the cookie, which wins."""
    origin = request.headers.get("Origin")
    if not origin or urlparse(origin).netloc == request.host:
        return True
    token = bearer_token()
    row = ApiToken.query.filter_by(token_hash=ApiToken.digest(token)).first() if token else None
    return row is not None and row.user_id == current_user.id


@sock.route("/api/v1/ws")
def socket(ws):
    if not current_user.is_authenticated or not _origin_ok():
        ws.close(4401, "Sign in first.")
        return
    user_id = current_user.id
    hub, broker = current_app.extensions["hub"], current_app.extensions["broker"]
    conn = Connection(user_id, request.args.get("client", "web")[:20])
    was_online = user_id in broker.online()
    hub.add(conn)
    # From here on the socket is counted, so whatever happens (a client gone
    # before its hello, Redis away) it must be uncounted, or the person
    # stays online for good.
    try:
        broker.touch([user_id])
        if not was_online:
            announce(user_id)
        ws.send(json.dumps({"type": "hello", "user_id": user_id, "presence": presence_map()}))
        db.session.remove()  # a socket lives for hours: give the connection back
        app = current_app._get_current_object()
        threading.Thread(target=_send_loop, args=(ws, conn), daemon=True).start()
        _receive_loop(app, ws, conn)
    finally:
        conn.closed.set()
        if hub.remove(conn):
            broker.release(user_id)
            broker.set_idle(user_id, False)
            if user_id not in broker.online():
                _gone(user_id)
        db.session.remove()


def _send_loop(ws, conn: Connection) -> None:
    import queue

    while not conn.closed.is_set():
        try:
            payload = conn.queue.get(timeout=HEARTBEAT)
        except queue.Empty:
            payload = '{"type":"ping"}'
        try:
            ws.send(payload)
        except Exception:
            break
    conn.closed.set()
    with contextlib.suppress(Exception):
        ws.close(1011 if conn.queue.full() else 1000)


def _receive_loop(app: Flask, ws, conn: Connection) -> None:
    last_typing: dict = {}
    while not conn.closed.is_set():
        raw = ws.receive(timeout=HEARTBEAT * 3)
        if raw is None:
            if not ws.connected:
                return
            continue
        try:
            msg = json.loads(raw)
        except (TypeError, ValueError):
            continue
        if not isinstance(msg, dict):
            continue
        with app.app_context():
            _handle(conn, msg, last_typing)
            db.session.remove()


def _handle(conn: Connection, msg: dict, last_typing: dict) -> None:
    kind = msg.get("type")
    if kind == "ping":
        conn.put('{"type":"pong"}')
    elif kind == "typing":
        _typing(conn, msg, last_typing)
    elif kind == "idle":
        current_app.extensions["broker"].set_idle(conn.user_id, bool(msg.get("idle")))
        announce(conn.user_id)


def _typing(conn: Connection, msg: dict, last_typing: dict) -> None:
    try:
        conv_id = int(msg.get("conversation_id"))
        thread_id = int(msg["thread_id"]) if msg.get("thread_id") else None
    except (TypeError, ValueError):
        return
    key, now = (conv_id, thread_id), time.monotonic()
    if now - last_typing.get(key, 0) < TYPING_GAP:
        return
    last_typing[key] = now
    members = [uid for (uid,) in db.session.query(Membership.user_id).filter_by(conversation_id=conv_id)]
    if conn.user_id not in members:
        return
    event = {"type": "typing", "conversation_id": conv_id, "thread_id": thread_id, "user_id": conn.user_id}
    events.publish([m for m in members if m != conn.user_id], event)
