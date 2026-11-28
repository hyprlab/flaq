"""Helpers for the core tests (tests/test_core_*.py, tests/test_realtime*.py).

People are made through the API, the way the apps make them: the first
through the setup wizard (an admin), the rest by signing up from an app. Each
is a ``Person`` with a test client of their own, its app's token and the
end-to-end keys of a real app (tests/e2e_client.py): what they say is sealed,
and what they read is opened, so tests compare plain text. What the server
publishes to someone is read off a ``Connection`` registered in the app's
hub, as a socket would receive it.
"""

import json
import queue

from flaq.hub import Connection

from .conftest import token_for
from .e2e_client import FlaskTransport
from .e2e_client import Person as App

PASSWORD = "password1"


class Person:
    """A signed-in account with its own session and keys."""

    def __init__(self, app, email: str, name: str):
        self.app, self.email, self.name = app, email, name
        self.client = app.test_client()
        self.csrf = token_for(self.client)
        self.keys = App(FlaskTransport(self.client, self.csrf), email, PASSWORD)
        self.id = 0

    def call(self, method: str, url: str, body=None, **kwargs):
        token = self.keys.call.token
        auth = {"Authorization": f"Bearer {token}"} if token else {"X-CSRF": self.csrf}
        headers = {**auth, **kwargs.pop("headers", {})}
        if body is not None:
            kwargs["json"] = body
        return self.client.open(url, method=method, headers=headers, **kwargs)

    def ok(self, method: str, url: str, body=None, status: int | None = None) -> dict:
        """The answer, with every message in it opened."""
        resp = self.call(method, url, {} if body is None and method != "GET" else body)
        if status is None:
            assert resp.status_code in (200, 201), (url, resp.status_code, resp.get_data(as_text=True))
        else:
            assert resp.status_code == status, (url, resp.status_code, resp.get_data(as_text=True))
        return self.keys.opened(resp.get_json())

    def refused(self, method: str, url: str, body=None, status: int = 400) -> str:
        """The error text of a request that must be turned down with status."""
        resp = self.call(method, url, {} if body is None else body)
        assert resp.status_code == status, (url, resp.status_code, resp.get_data(as_text=True))
        return (resp.get_json() or {}).get("error", "")

    # Shortcuts for what most tests do.
    def say(self, conv_id: int, text: str, **extra) -> dict:
        """A sealed message, as an app sends it, opened again."""
        return self.keys.opened(self.keys.send(conv_id, text, **extra))

    def sealed(self, conv_id: int, text: str, **extra) -> dict:
        """The body of a sealed message, to send or tamper with by hand."""
        return self.keys.sealed(conv_id, text, **extra)

    def edit(self, msg: dict, text: str, **extra) -> dict:
        return self.keys.opened(self.keys.edit(msg, text, **extra))

    def command(self, conv_id: int, name: str, args: str = "", thread_id=None) -> dict:
        return self.keys.command(conv_id, name, args, thread_id)

    def history(self, conv_id: int, query: str = "") -> dict:
        return self.ok("GET", f"/api/v1/conversations/{conv_id}/messages{query}")

    def channel(self, name: str) -> dict:
        convs = self.ok("GET", "/api/v1/conversations")["conversations"]
        return next(c for c in convs if c["name"] == name)

    def dm(self, *others: "Person") -> dict:
        return self.ok("POST", "/api/v1/dms", {"user_ids": [o.id for o in others]})["conversation"]


def _setup(person: Person) -> None:
    person.keys.setup(person.name, registration_open=True)


def register(person: Person) -> None:
    person.keys.register(person.name)


NAMES = ["Ada", "Grace", "Alan", "Linus", "Margaret", "Edsger"]


def team(app, count: int = 2) -> list[Person]:
    """count people: the first an admin made by the setup wizard."""
    people = []
    for n, name in enumerate(NAMES[:count]):
        person = Person(app, f"{name.lower()}@example.com", name)
        (register if n else _setup)(person)
        person.id = person.keys.id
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
    from flaq.models import db

    with app.app_context():
        rows = model.query.filter_by(**where).all()
        for row in rows:
            db.session.expunge(row)
        return rows


def upload(person: Person, name: str = "notes.txt", data: bytes = b"some notes", **kw) -> dict:
    """A file sealed and uploaded: its entry for a message's payload, with the
    server's id."""
    return person.keys.upload(data, name, **kw)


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
            "KDF_ITERATIONS": "1000",  # the tests derive sign-in secrets often
            "SIGN_UPS_PER_HOUR": "1000",  # every test person signs up from one address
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
