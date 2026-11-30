"""Categories and the order of channels, and what each channel is for."""

from .core_support import drain, listen, team, types


def made(person, name: str, **extra) -> dict:
    return person.ok("POST", "/api/v1/channels", {"name": name, **extra}, 201)["conversation"]


def test_admins_make_rename_and_remove_categories(app):
    ada, grace = team(app)
    first = ada.ok("POST", "/api/v1/categories", {"name": "Projects"}, 201)["category"]
    second = ada.ok("POST", "/api/v1/categories", {"name": "Social"}, 201)["category"]
    assert (first["name"], first["position"], second["position"]) == ("Projects", 1, 2)
    assert (
        ada.ok("PATCH", f"/api/v1/categories/{first['id']}", {"name": "Work"})["category"]["name"] == "Work"
    )
    names = [c["name"] for c in grace.ok("GET", "/api/v1/bootstrap")["categories"]]
    assert names == ["Work", "Social"]
    assert "Manage Channels" in grace.refused("POST", "/api/v1/categories", {"name": "Mine"}, 403)
    assert "a name" in ada.refused("POST", "/api/v1/categories", {"name": "  "})
    channel = made(ada, "plans", category_id=second["id"])
    ada.ok("DELETE", f"/api/v1/categories/{second['id']}")
    assert ada.channel("plans")["category_id"] is None and channel["category_id"] == second["id"]


def test_the_layout_puts_channels_in_order_and_tells_everyone(app):
    ada, grace = team(app)
    work = ada.ok("POST", "/api/v1/categories", {"name": "Work"}, 201)["category"]
    plans, notes = made(ada, "plans"), made(ada, "notes")
    general = ada.channel("general")
    conn = listen(app, grace.id)
    drain(conn)
    body = {
        "categories": [{"id": work["id"], "channel_ids": [notes["id"], plans["id"]]}],
        "uncategorized": [general["id"]],
    }
    laid = ada.ok("PUT", "/api/v1/layout", body)
    places = {c["id"]: (c["category_id"], c["position"]) for c in laid["channels"]}
    assert places[notes["id"]] == (work["id"], 1) and places[plans["id"]] == (work["id"], 2)
    assert places[general["id"]] == (None, 1)
    assert "layout.changed" in types(conn)
    assert (grace.channel("general")["position"], ada.channel("plans")["position"]) == (1, 2)
    assert "Manage Channels" in grace.refused("PUT", "/api/v1/layout", body, 403)
    assert "does not exist" in ada.refused("PUT", "/api/v1/layout", {"uncategorized": [999]}, 404)


def test_the_layout_lists_only_the_channels_you_may_see(app):
    ada, grace = team(app)
    secret = made(ada, "secret", private=True)
    mine = {c["id"] for c in ada.ok("GET", "/api/v1/layout")["channels"]}
    theirs = {c["id"] for c in grace.ok("GET", "/api/v1/layout")["channels"]}
    assert secret["id"] in mine and secret["id"] not in theirs


def test_a_new_channel_goes_last_in_its_category(app):
    (ada,) = team(app, 1)
    work = ada.ok("POST", "/api/v1/categories", {"name": "Work"}, 201)["category"]
    first = made(ada, "one", category_id=work["id"])
    second = made(ada, "two", category_id=work["id"], channel_type="forum")
    assert (first["position"], second["position"], second["channel_type"]) == (1, 2, "forum")
    assert first["channel_type"] == "text"
    assert "not a kind" in ada.refused("POST", "/api/v1/channels", {"name": "x", "channel_type": "voice"})
    assert "does not exist" in ada.refused("POST", "/api/v1/channels", {"name": "y", "category_id": 99}, 404)


def test_only_the_owner_or_an_admin_posts_in_an_announcement_channel(app):
    ada, grace = team(app)
    news = made(ada, "news", channel_type="announcement")
    post = ada.say(news["id"], "Version 2 is out")
    url = f"/api/v1/conversations/{news['id']}/messages"
    assert "permission to post" in grace.refused("POST", url, grace.sealed(news["id"], "me too"), 403)
    reply = grace.say(news["id"], "Congratulations", thread_id=post["id"])
    assert reply["thread_id"] == post["id"]


def test_the_layout_takes_only_what_it_knows(app):
    (ada,) = team(app, 1)
    assert "does not exist" in ada.refused("PATCH", "/api/v1/categories/99", {"name": "x"}, 404)
    assert "as a list" in ada.refused("PUT", "/api/v1/layout", {"categories": "all"})
    assert "list of ids" in ada.refused("PUT", "/api/v1/layout", {"uncategorized": ["general"]})
