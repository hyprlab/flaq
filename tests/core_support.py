"""Helpers for the core tests (tests/test_core_*.py, tests/test_realtime*.py).

People are made through the API, the way the client makes them: the first
through the setup wizard (an admin), the rest through the sign-up form. Each
is a ``Person`` with a test client of their own and its CSRF token. What the
server publishes to someone is read off a ``Connection`` registered in the
app's hub, as a socket would receive it.
"""

import json
import queue

from tack.hub import Connection

from .conftest import token_for

PASSWORD = "password1"


class Person:
    """A signed-in account with its own session."""

    def __init__(self, app, email: str, name: str):
        self.app, self.email, self.name = app, email, name
        self.client = app.test_client()
        self.csrf = token_for(self.client)
        self.id = 0

    def call(self, method: str, url: str, body=None, **kwargs):
        headers = {"X-CSRF": self.csrf, **kwargs.pop("headers", {})}
        if body is not None:
            kwargs["json"] = body
        return self.client.open(url, method=method, headers=headers, **kwargs)

    def ok(self, method: str, url: str, body=None, status: int | None = None) -> dict:
        resp = self.call(method, url, {} if body is None and method != "GET" else body)
        if status is None:
            assert resp.status_code in (200, 201), (url, resp.status_code, resp.get_data(as_text=True))
        else:
            assert resp.status_code == status, (url, resp.status_code, resp.get_data(as_text=True))
        return resp.get_json()

    def refused(self, method: str, url: str, body=None, status: int = 400) -> str:
        """The error text of a request that must be turned down with status."""
        resp = self.call(method, url, {} if body is None else body)
        assert resp.status_code == status, (url, resp.status_code, resp.get_data(as_text=True))
        return (resp.get_json() or {}).get("error", "")

    # Shortcuts for what most tests do.
    def say(self, conv_id: int, text: str, **extra) -> dict:
        return self.ok("POST", f"/api/v1/conversations/{conv_id}/messages", {"text": text, **extra})[
            "message"
        ]

    def history(self, conv_id: int, query: str = "") -> dict:
        return self.ok("GET", f"/api/v1/conversations/{conv_id}/messages{query}")

    def channel(self, name: str) -> dict:
        convs = self.ok("GET", "/api/v1/conversations")["conversations"]
        return next(c for c in convs if c["name"] == name)

    def dm(self, *others: "Person") -> dict:
        return self.ok("POST", "/api/v1/dms", {"user_ids": [o.id for o in others]})["conversation"]


def _setup(person: Person) -> None:
    resp = person.client.post(
        "/setup",
        json={
            "username": person.email,
            "password": PASSWORD,
            "name": person.name,
            "registration_open": True,
            "worker_minutes": 0,
        },
        headers={"X-CSRF": person.csrf},
    )
    assert resp.status_code == 200, resp.get_data(as_text=True)


def register(person: Person) -> None:
    form = {"_csrf": person.csrf, "username": person.email, "name": person.name}
    resp = person.client.post("/register", data={**form, "password": PASSWORD, "confirm": PASSWORD})
    assert resp.status_code == 302, resp.get_data(as_text=True)


NAMES = ["Ada", "Grace", "Alan", "Linus", "Margaret", "Edsger"]


def team(app, count: int = 2) -> list[Person]:
    """count people: the first an admin made by the setup wizard."""
    people = []
    for n, name in enumerate(NAMES[:count]):
        person = Person(app, f"{name.lower()}@example.com", name)
        (register if n else _setup)(person)
        person.id = person.ok("GET", "/api/v1/me")["user"]["id"]
        people.append(person)
    return people


def listen(app, user_id: int) -> Connection:
    """A socket's queue for user_id, registered in the app's hub."""
    conn = Connection(user_id)
    app.extensions["hub"].add(conn)
    return conn


def drain(conn: Connection) -> list[dict]:
    """Every event queued for the connection so far, oldest first."""
    out = []
    while True:
        try:
            out.append(json.loads(conn.queue.get_nowait()))
        except queue.Empty:
            return out


def types(conn: Connection) -> list[str]:
    return [e["type"] for e in drain(conn)]


def query(app, model, **where) -> list:
    """Rows of model matching where, read in a fresh app context."""
    from tack.models import db

    with app.app_context():
        rows = model.query.filter_by(**where).all()
        for row in rows:
            db.session.expunge(row)
        return rows


def upload(person: Person, name: str = "notes.txt", data: bytes = b"some notes") -> dict:
    import io

    resp = person.call("POST", "/api/v1/files", data={"file": (io.BytesIO(data), name)})
    assert resp.status_code == 201, resp.get_data(as_text=True)
    return resp.get_json()["file"]


class Gunicorn:
    """The app under gunicorn in a process of its own, with the production
    settings (gunicorn.conf.py: one gevent worker without Redis), started the
    way the browser tests start it (tests/browser/serve.py). Not imported
    from there: that module patches this process for gevent."""

    def __init__(self, data_dir, **env):
        import os
        import socket

        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            self.port = probe.getsockname()[1]
        self.url = f"http://127.0.0.1:{self.port}"
        self.env = {
            **os.environ,
            "DATA_DIR": str(data_dir),
            "SECRET_KEY": "socket-tests",
            "WORKER_MINUTES": "0",
        }
        self.env.update(env)

    def __enter__(self):
        import subprocess
        import sys
        import time
        from pathlib import Path

        import requests

        root = Path(__file__).resolve().parent.parent
        serve = root / "tests" / "browser" / "serve.py"
        self.proc = subprocess.Popen([sys.executable, str(serve), str(self.port)], cwd=root, env=self.env)
        for _ in range(400):
            try:
                if requests.get(self.url + "/healthz", timeout=1).ok:
                    return self
            except requests.RequestException:
                time.sleep(0.05)
        self.__exit__()
        raise RuntimeError("gunicorn did not come up")

    def __exit__(self, *exc):
        self.proc.terminate()
        self.proc.wait(timeout=10)
