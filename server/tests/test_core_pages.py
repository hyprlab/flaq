"""The page routes (every screen is the same shell) and the bootstrap."""

import json
import re

import pytest

from .core_support import team

BOOT_RE = re.compile(r'<script type="application/json" id="boot">(.*?)</script>', re.S)


def boot_of(html: str) -> dict:
    return json.loads(BOOT_RE.search(html).group(1))


def test_bootstrap_contents(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = grace.say(general, f"hello <@{ada.id}>")
    ada.say(general, "reply", thread_id=root["id"])
    grace.say(general, "again", thread_id=root["id"])
    ada.ok("POST", f"/api/v1/messages/{root['id']}/save")
    boot = ada.ok("GET", "/api/v1/bootstrap")
    assert set(boot) >= {
        "me",
        "users",
        "conversations",
        "presence",
        "saved_ids",
        "thread_unreads",
        "custom_emoji",
        "commands",
        "limits",
        "push_key",
    }
    assert boot["me"]["email"] == ada.email and boot["me"]["id"] == ada.id
    assert [u["id"] for u in boot["users"]] == [ada.id, grace.id]
    convs = {c["name"]: c for c in boot["conversations"]}
    assert set(convs) >= {"general", "random"}
    assert (convs["general"]["unread"], convs["general"]["mentions"]) == (1, 1)
    assert boot["saved_ids"] == [root["id"]]
    assert boot["thread_unreads"] == {str(root["id"]): 1}
    assert boot["presence"] == {"active": []}
    assert boot["limits"]["upload_mb"] > 0
    assert any(c["name"] == "shrug" for c in boot["commands"])


@pytest.mark.parametrize(
    "path",
    [
        "/app",
        "/app/c/1",
        "/app/c/1/t/5",
        "/app/c/1/m/5",
        "/app/threads",
        "/app/activity",
        "/app/saved",
        "/app/channels",
        "/app/people",
    ],
)
def test_every_screen_renders_the_shell(app, path):
    (ada,) = team(app, 1)
    resp = ada.client.get(path)
    assert resp.status_code == 200 and resp.mimetype == "text/html"
    assert resp.headers["Cache-Control"] == "no-store"
    assert boot_of(resp.get_data(as_text=True))["me"]["id"] == ada.id


def test_unknown_screens_and_signed_out(app):
    (ada,) = team(app, 1)
    assert ada.client.get("/nothing-here").status_code == 404
    stranger = app.test_client()
    resp = stranger.get("/app/c/1")
    assert resp.status_code == 302 and "/login" in resp.headers["Location"]
    api = stranger.get("/api/v1/bootstrap", headers={"Accept": "application/json"})
    assert api.status_code == 401 and api.get_json()["error"]


def test_the_shell_escapes_what_people_write(app):
    (ada,) = team(app, 1)
    ada.ok("PATCH", "/api/v1/me", {"name": "</script><script>alert(1)</script>"})
    html = ada.client.get("/app").get_data(as_text=True)
    assert "</script><script>alert(1)" not in html
    assert boot_of(html)["me"]["name"] == "</script><script>alert(1)</script>"
