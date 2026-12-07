"""GET /api/v1/bootstrap, which an app starts from, and the pages that are
gone with the web app."""

import pytest

from .core_support import team


def test_bootstrap_contents(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = grace.say(general, f"hello <@{ada.id}>")
    ada.say(general, "reply", thread_id=root["id"])
    grace.say(general, "again", thread_id=root["id"])
    ada.ok("POST", f"/api/v1/messages/{root['id']}/save")
    boot = ada.ok("GET", "/api/v1/bootstrap")
    assert set(boot) == {
        "me",
        "users",
        "conversations",
        "presence",
        "saved_ids",
        "thread_unreads",
        "custom_emoji",
        "categories",
        "roles",
        "permissions",
        "commands",
        "limits",
        "server",
        "features",
        "stickers",
        "community",
        "automod",
        "app_commands",
        "calls",
        "soundboard",
    }
    assert boot["me"]["email"] == ada.email and boot["me"]["id"] == ada.id
    assert [u["id"] for u in boot["users"]] == [ada.id, grace.id]
    convs = {c["name"]: c for c in boot["conversations"]}
    assert set(convs) >= {"general", "random"}
    assert (convs["general"]["unread"], convs["general"]["mentions"]) == (1, 1)
    assert boot["saved_ids"] == [root["id"]]
    assert boot["thread_unreads"] == {str(root["id"]): 1}
    assert boot["presence"] == {"active": [], "status": {}}
    assert boot["limits"]["upload_mb"] > 0
    assert any(c["name"] == "shrug" for c in boot["commands"])
    assert set(boot["server"]) == {
        "name",
        "icon_url",
        "id",
        "registration",
        "home",
        "accounts_from",
        "email_resets",
        "version",
    }


def test_signed_out(app, admin):
    api = app.test_client().get("/api/v1/bootstrap", headers={"Accept": "application/json"})
    assert api.status_code == 401 and api.get_json()["error"]


@pytest.mark.parametrize(
    "path", ["/app", "/app/c/1", "/app/threads", "/sw.js", "/manifest.webmanifest", "/register"]
)
def test_the_web_apps_pages_are_gone(app, path):
    (ada,) = team(app, 1)
    assert app.test_client().get(path).status_code == 404
