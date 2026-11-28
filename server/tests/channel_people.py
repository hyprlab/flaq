"""Arranging people and conversations through the API, for the tests of
channels, direct messages and the lists across them."""

import pytest

from .conftest import person, token_for

API = "/api/v1"


class Person:
    """A signed-in account on a client of its own, speaking JSON as an app
    does, with its token and the keys of a real app (tests/e2e_client.py)."""

    def __init__(self, client, token, keys):
        self.client, self.token, self.keys = client, token, keys
        self.id = keys.id

    def headers(self) -> dict:
        token = self.keys.call.token
        return {"Authorization": f"Bearer {token}"} if token else {"X-CSRF": self.token}

    def call(self, method, url, body=None):
        return self.client.open(API + url, method=method, json=body or {}, headers=self.headers())

    def get(self, url):
        resp = self.client.get(API + url, headers=self.headers())
        assert resp.status_code == 200, (url, resp.get_json())
        return self.keys.opened(resp.get_json())

    def ok(self, method, url, body=None, status=200):
        resp = self.call(method, url, body)
        assert resp.status_code == status, (url, resp.status_code, resp.get_json())
        return self.keys.opened(resp.get_json())

    def refused(self, method, url, body=None, status=400):
        resp = self.call(method, url, body)
        assert resp.status_code == status, (url, resp.status_code, resp.get_json())
        return (resp.get_json() or {}).get("error", "")

    def channel(self, name, **extra):
        return self.ok("POST", "/channels", {"name": name, **extra}, 201)["conversation"]

    def say(self, conv_id, text, **extra):
        """A sealed message, as the web client sends it, opened again."""
        return self.keys.opened(self.keys.send(conv_id, text, **extra))

    def history(self, conv_id):
        return self.keys.opened(self.get(f"/conversations/{conv_id}/messages")["messages"])

    def mine(self):
        return {c["id"]: c for c in self.get("/conversations")["conversations"]}


def sign_up(app, email, name=""):
    """Another account, registered through the sign-up form."""
    browser = app.test_client()
    token = token_for(browser)
    keys = person(app, email, client=browser, csrf=token).register(name or email.split("@")[0])
    return Person(browser, token, keys)


@pytest.fixture()
def ada(app, client, csrf, admin):
    return Person(client, csrf, person(app, admin["username"], client=client, csrf=csrf).login())


@pytest.fixture()
def grace(app, ada):
    return sign_up(app, "grace@example.com", "Grace Hopper")


@pytest.fixture()
def alan(app, ada):
    return sign_up(app, "alan@example.com", "Alan Turing")


def general(person):
    return next(c for c in person.mine().values() if c["name"] == "general")


def system_texts(person, conv_id):
    return [m["text"] for m in person.history(conv_id) if m["kind"] == "system"]
