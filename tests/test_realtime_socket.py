"""The WebSocket end to end: the app under gunicorn with its gevent worker,
as in production (tests/browser/serve.py), and clients on real sockets."""

import json
import re
import time

import pytest
import requests
from simple_websocket import Client, ConnectionClosed

from .core_support import NAMES, Gunicorn
from .e2e_client import Person as App
from .e2e_client import RequestsTransport

pytestmark = pytest.mark.slow


class Peer:
    """An account on the running server: an HTTP session with its CSRF
    token and end-to-end keys (tests/e2e_client.py), and a bearer token for
    the sockets that use one."""

    def __init__(self, base: str, email: str, name: str):
        self.base, self.email, self.http = base, email, requests.Session()
        page = self.http.get(base + "/login").text
        self.csrf = re.search(r'name="csrf" content="([^"]+)"', page).group(1)
        self.keys = App(RequestsTransport(self.http, base, self.csrf), email)
        if name == "Ada":
            self.keys.setup(name, registration_open=True)
        else:
            self.keys.register(name)
        self.id = self.keys.id
        resp = requests.post(base + "/api/v1/auth/token", json={"email": email, "auth": self.keys.auth()[0]})
        self.token = resp.json()["token"]

    def post(self, path: str, body: dict) -> dict:
        resp = self.http.post(self.base + path, json=body, headers={"X-CSRF": self.csrf})
        assert resp.ok, resp.text
        return resp.json()

    def channel(self, name: str) -> int:
        convs = self.http.get(self.base + "/api/v1/conversations").json()["conversations"]
        return next(c["id"] for c in convs if c["name"] == name)

    def connect(self, use_cookie: bool = False, origin: str | None = None, query: str = "") -> Client:
        ws_url = self.base.replace("http://", "ws://") + "/api/v1/ws" + query
        if use_cookie:
            headers = {"Cookie": "; ".join(f"{c.name}={c.value}" for c in self.http.cookies)}
        else:
            headers = {"Authorization": f"Bearer {self.token}"}
        if origin:
            headers["Origin"] = origin
        return Client.connect(ws_url, headers=headers)


@pytest.fixture(scope="module")
def world(tmp_path_factory):
    with Gunicorn(tmp_path_factory.mktemp("socket")) as server:
        people = {name.lower(): Peer(server.url, f"{name.lower()}@example.com", name) for name in NAMES[:3]}
        yield {"server": server, **people}


def receive(ws: Client, kind: str, timeout: float = 5.0, match=lambda e: True) -> dict:
    """The next event of this type (and matching), skipping others."""
    deadline = time.monotonic() + timeout
    while (left := deadline - time.monotonic()) > 0:
        raw = ws.receive(timeout=left)
        if raw is None:
            break
        event = json.loads(raw)
        if event["type"] == kind and match(event):
            return event
    raise AssertionError(f"no {kind} within {timeout}s")


def quiet(ws: Client, kind: str, seconds: float = 0.6) -> bool:
    """True if nothing of this type arrives for a while."""
    try:
        receive(ws, kind, seconds)
    except AssertionError:
        return True
    return False


def refused(ws: Client) -> bool:
    """True if the server closes the socket at once, without a hello. It
    closes with 4401; when that close frame arrives in the same packet as
    the handshake, simple_websocket reports no code (1005) instead."""
    with pytest.raises(ConnectionClosed) as closed:
        while True:
            raw = ws.receive(timeout=5)
            assert raw is not None and json.loads(raw)["type"] != "hello", raw
    return closed.value.reason in (4401, 1005)


def test_hello_and_a_message_arriving(world):
    ada, grace = world["ada"], world["grace"]
    a, g = ada.connect(), grace.connect(use_cookie=True)
    try:
        hello = receive(a, "hello")
        assert hello["user_id"] == ada.id and ada.id in hello["presence"]["active"]
        assert receive(g, "hello")["user_id"] == grace.id
        general = ada.channel("general")
        sent = grace.keys.send(general, "over the wire")  # makes the first epoch, then sends
        keys = receive(a, "keys.added")
        assert (keys["conversation_id"], keys["epoch"], keys["envelope"]["by"]) == (general, 1, grace.id)
        assert receive(a, "conversation.epoch") == {
            "type": "conversation.epoch",
            "conversation_id": general,
            "epoch": 1,
        }
        event = receive(a, "message.new")
        assert event["message"] == sent and "over" not in json.dumps(event)
        assert ada.keys.text(event["message"]) == "over the wire"
        assert receive(g, "message.new")["message"]["id"] == sent["id"]
        a.send(json.dumps({"type": "ping"}))
        receive(a, "pong")
    finally:
        a.close()
        g.close()


def test_typing_reaches_the_other_member_only(world):
    ada, grace, alan = world["ada"], world["grace"], world["alan"]
    dm = ada.post("/api/v1/dms", {"user_ids": [grace.id]})["conversation"]["id"]
    sockets = {p: p.connect() for p in (ada, grace, alan)}
    try:
        for ws in sockets.values():
            receive(ws, "hello")
        sockets[ada].send(json.dumps({"type": "typing", "conversation_id": dm, "thread_id": None}))
        event = receive(sockets[grace], "typing")
        assert event == {"type": "typing", "conversation_id": dm, "thread_id": None, "user_id": ada.id}
        assert quiet(sockets[alan], "typing") and quiet(sockets[ada], "typing", 0.1)
    finally:
        for ws in sockets.values():
            ws.close()


def test_presence_follows_connections(world):
    ada, alan = world["ada"], world["alan"]
    a = ada.connect()
    try:
        receive(a, "hello")
        first, second = alan.connect(), alan.connect()
        is_alan = lambda e: e["user_id"] == alan.id  # noqa: E731
        assert receive(a, "presence", match=is_alan)["presence"] == "active"
        first.close()
        assert quiet(a, "presence")  # still connected on the second
        second.send(json.dumps({"type": "idle", "idle": True}))
        assert receive(a, "presence", match=is_alan)["presence"] == "away"
        second.send(json.dumps({"type": "idle", "idle": False}))
        assert receive(a, "presence", match=is_alan)["presence"] == "active"
        second.close()
        assert receive(a, "presence", match=is_alan)["presence"] == "away"
        assert alan.id not in ada.http.get(ada.base + "/api/v1/presence").json()["active"]
    finally:
        a.close()


def test_cookie_sockets_must_come_from_this_site(world):
    grace = world["grace"]
    same = grace.connect(use_cookie=True, origin="http://127.0.0.1")
    assert receive(same, "hello")["user_id"] == grace.id
    same.close()
    assert refused(grace.connect(use_cookie=True, origin="https://evil.example"))
    # Naming a token in the URL doesn't excuse the cookie from the check.
    sneaky = grace.connect(use_cookie=True, origin="https://evil.example", query="?token=tack_made-up")
    assert refused(sneaky)


def test_tokens_in_the_url_and_strangers(world):
    grace, server = world["grace"], world["server"]
    base = server.url.replace("http://", "ws://") + "/api/v1/ws"
    ws = Client.connect(f"{base}?token={grace.token}", headers={"Origin": "app://tack"})
    assert receive(ws, "hello")["user_id"] == grace.id
    ws.close()
    assert refused(Client.connect(base))
    assert refused(Client.connect(f"{base}?token=tack_made-up"))
