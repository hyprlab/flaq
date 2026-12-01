"""What a socket sends up (pings, typing, idleness) and presence, handled
in-process; tests/test_realtime_socket.py runs the same over real sockets."""

import contextlib
import json
import time

import pytest
from flask_login import login_user
from simple_websocket import ConnectionClosed

from flaq import realtime
from flaq.hub import Connection
from flaq.models import User, db

from .core_support import drain, listen, team


@pytest.fixture()
def three(app):
    people = team(app, 3)
    with app.app_context():
        yield people


def handle(conn, msg, last_typing=None):
    realtime._handle(conn, msg, {} if last_typing is None else last_typing)


def test_ping_answers_pong(app, three):
    conn = Connection(three[0].id)
    handle(conn, {"type": "ping"})
    handle(conn, {"type": "nonsense"})
    assert conn.queue.get_nowait() == '{"type":"pong"}' and conn.queue.empty()


def test_typing_goes_to_the_other_members_only(app, three):
    ada, grace, alan = three
    dm = ada.dm(grace)["id"]
    sockets = {p.id: listen(app, p.id) for p in three}
    sender = Connection(ada.id)
    handle(sender, {"type": "typing", "conversation_id": dm, "thread_id": None})
    assert drain(sockets[grace.id]) == [
        {"type": "typing", "conversation_id": dm, "thread_id": None, "user_id": ada.id}
    ]
    assert drain(sockets[ada.id]) == [] and drain(sockets[alan.id]) == []


def test_typing_is_rate_limited_per_place(app, three):
    ada, grace, _alan = three
    general = ada.channel("general")["id"]
    inbox, sender, seen = listen(app, grace.id), Connection(ada.id), {}
    for _ in range(3):
        handle(sender, {"type": "typing", "conversation_id": general}, seen)
    handle(sender, {"type": "typing", "conversation_id": general, "thread_id": 9}, seen)
    assert [e["thread_id"] for e in drain(inbox)] == [None, 9]


def test_typing_from_outsiders_or_garbage_goes_nowhere(app, three):
    ada, grace, alan = three
    dm = ada.dm(grace)["id"]
    inbox = listen(app, grace.id)
    for msg in (
        {"type": "typing", "conversation_id": dm},  # alan isn't in it
        {"type": "typing", "conversation_id": "x"},
        {"type": "typing"},
        {"type": "typing", "conversation_id": dm, "thread_id": [1]},
    ):
        handle(Connection(alan.id), msg)
    assert drain(inbox) == []


def test_idle_and_presence(app, three):
    ada, grace, alan = three
    broker = app.extensions["broker"]
    broker.touch([ada.id, grace.id])
    on = {str(ada.id): "online", str(grace.id): "online"}
    assert realtime.presence_map() == {"active": [ada.id, grace.id], "status": on}
    inbox = listen(app, alan.id)
    handle(Connection(ada.id), {"type": "idle", "idle": True})
    assert drain(inbox) == [{"type": "presence", "user_id": ada.id, "presence": "away", "status": "idle"}]
    assert realtime.presence_map()["active"] == [grace.id]
    handle(Connection(ada.id), {"type": "idle", "idle": False})
    assert drain(inbox) == [{"type": "presence", "user_id": ada.id, "presence": "active", "status": "online"}]
    grace.ok("PUT", "/api/v1/me/away", {"away": True})
    assert realtime.presence_map() == {"active": [ada.id], "status": {**on, str(grace.id): "idle"}}


@pytest.mark.parametrize(
    ("headers", "query", "ok"),
    [
        ({}, "", True),
        ({"Origin": "http://localhost"}, "", True),
        ({"Origin": "https://evil.example"}, "", False),
        ({"Origin": "null"}, "", False),
    ],
)
def test_origin_check_for_cookie_sockets(app, headers, query, ok):
    with app.test_request_context("/api/v1/ws" + query, headers=headers):
        assert realtime._origin_ok() is ok


class FakeSocket:
    """Stands in for simple_websocket's Server: what the client sends up is
    scripted; what the server sends is kept."""

    def __init__(self, incoming=(), fail_send=False):
        self.incoming, self.sent, self.closed_with = list(incoming), [], None
        self.connected, self.fail_send = True, fail_send

    def send(self, data):
        if self.fail_send:
            raise ConnectionClosed(1006, "gone")
        self.sent.append(json.loads(data))

    def receive(self, timeout=None):
        if self.incoming:
            return self.incoming.pop(0)
        time.sleep(0.05)  # let the send loop catch up, then hang up
        self.connected = False
        return None

    def close(self, code=1000, reason=""):
        self.closed_with = self.closed_with or code


def run_socket(app, user_id, ws, headers=None):
    """The socket view as flask-sock runs it, which ends quietly when the
    connection closes."""
    view = app.view_functions["__flask_sock.socket"].__wrapped__
    with app.test_request_context("/api/v1/ws", headers=headers or {}), contextlib.suppress(ConnectionClosed):
        if user_id:
            login_user(db.session.get(User, user_id))
        view(ws)


def test_a_socket_from_hello_to_goodbye(app, three):
    ada, grace, _alan = three
    general = ada.channel("general")["id"]
    watcher = listen(app, grace.id)
    up = ['{"type":"ping"}', "not json", "[1]", json.dumps({"type": "typing", "conversation_id": general})]
    ws = FakeSocket(up)
    run_socket(app, ada.id, ws)
    hello, *rest = ws.sent
    shown = {"active": [ada.id], "status": {str(ada.id): "online"}}
    assert hello == {"type": "hello", "user_id": ada.id, "presence": shown}
    assert {"type": "pong"} in rest
    events = drain(watcher)
    assert events[0] == {"type": "presence", "user_id": ada.id, "presence": "active", "status": "online"}
    assert events[1]["type"] == "typing"
    assert events[-1] == {"type": "presence", "user_id": ada.id, "presence": "away", "status": "offline"}
    hub = app.extensions["hub"]
    assert ada.id not in hub.user_ids() and app.extensions["broker"].online() == set()


def test_a_client_gone_before_its_hello_is_not_left_online(app, three):
    ada = three[0]
    run_socket(app, ada.id, FakeSocket(fail_send=True))
    assert ada.id not in app.extensions["hub"].user_ids()
    assert app.extensions["broker"].online() == set()


def test_strangers_and_foreign_pages_are_closed_with_4401(app, three):
    ada = three[0]
    ws = FakeSocket()
    run_socket(app, None, ws)
    assert ws.closed_with == 4401 and ws.sent == []
    ws = FakeSocket()
    run_socket(app, ada.id, ws, {"Origin": "https://evil.example"})
    assert ws.closed_with == 4401 and ws.sent == []
