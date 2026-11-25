"""Arranging people and conversations through the API, for the tests of
channels, direct messages and the lists across them."""

import pytest

from .conftest import token_for

API = "/api/v1"


class Person:
    """A signed-in account on a client of its own, speaking JSON with CSRF."""

    def __init__(self, client, token):
        self.client, self.token = client, token
        self.id = self.get("/me")["user"]["id"]

    def call(self, method, url, body=None):
        return self.client.open(API + url, method=method, json=body or {}, headers={"X-CSRF": self.token})

    def get(self, url):
        resp = self.client.get(API + url, headers={"X-CSRF": self.token})
        assert resp.status_code == 200, (url, resp.get_json())
        return resp.get_json()

    def ok(self, method, url, body=None, status=200):
        resp = self.call(method, url, body)
        assert resp.status_code == status, (url, resp.status_code, resp.get_json())
        return resp.get_json()

    def refused(self, method, url, body=None, status=400):
        resp = self.call(method, url, body)
        assert resp.status_code == status, (url, resp.status_code, resp.get_json())
        return (resp.get_json() or {}).get("error", "")

    def channel(self, name, **extra):
        return self.ok("POST", "/channels", {"name": name, **extra}, 201)["conversation"]

    def say(self, conv_id, text, **extra):
        return self.ok("POST", f"/conversations/{conv_id}/messages", {"text": text, **extra}, 201)["message"]

    def history(self, conv_id):
        return self.get(f"/conversations/{conv_id}/messages")["messages"]

    def mine(self):
        return {c["id"]: c for c in self.get("/conversations")["conversations"]}


def sign_up(app, email, name=""):
    """Another account, registered through the sign-up form."""
    browser = app.test_client()
    token = token_for(browser)
    form = {"_csrf": token, "username": email, "name": name or email.split("@")[0]}  # sign-up needs a name
    form["password"] = form["confirm"] = "password1"
    assert browser.post("/register", data=form).status_code == 302
    return Person(browser, token)


@pytest.fixture()
def ada(client, csrf, admin):
    return Person(client, csrf)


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
