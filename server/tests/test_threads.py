"""Threads with names, archiving, and forum posts with tags."""

from datetime import timedelta

from flaq import threads
from flaq.models import Message, db, utcnow

from .core_support import team


def name_body(person, conv_id: int, name: str, **extra) -> dict:
    """A thread's name, sealed as the apps seal it: kind "thread"."""
    return {"cipher": person.sealed(conv_id, name, kind="thread")["cipher"], **extra}


def test_a_thread_gets_a_name_only_its_members_can_read(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = ada.say(general, "Release plan")
    named = grace.ok("POST", f"/api/v1/messages/{root['id']}/thread", name_body(grace, general, "Launch"))
    thread = named["message"]["thread"]
    assert thread["by"] == grace.id and thread["archived"] is False and thread["archive_after"] == 4320
    assert set(thread["name"]) == {"v", "epoch", "kv", "iv", "ct", "sig"}
    with app.app_context():
        assert "Launch" not in db.session.get(Message, root["id"]).thread_name
    # Whoever named it, the channel's owner or an admin renames it.
    third = ada.ok("POST", f"/api/v1/messages/{root['id']}/thread", name_body(ada, general, "Go"))
    assert third["message"]["thread"]["by"] == ada.id
    reply = grace.say(general, "first", thread_id=root["id"])
    assert "Only a message" in grace.refused(
        "POST", f"/api/v1/messages/{reply['id']}/thread", name_body(grace, general, "x")
    )
    assert ada.ok("GET", f"/api/v1/messages/{reply['id']}")["message"]["thread"] is None


def test_threads_archive_by_hand_and_by_themselves_and_come_back(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = ada.say(general, "Old topic")
    grace.say(general, "a reply", thread_id=root["id"])
    url = f"/api/v1/messages/{root['id']}/thread"
    assert ada.ok("PATCH", url, {"archived": True})["message"]["thread"]["archived"] is True

    def listed(q: str = "") -> list[int]:
        return [m["id"] for m in ada.ok("GET", f"/api/v1/conversations/{general}/threads{q}")["messages"]]

    assert listed() == [] and listed("?archived=1") == [root["id"]]
    grace.say(general, "back again", thread_id=root["id"])
    assert listed() == [root["id"]]
    ada.ok("PATCH", url, {"archive_after": 60})
    assert "an hour, a day" in ada.refused("PATCH", url, {"archive_after": 5})
    with app.app_context():
        msg = db.session.get(Message, root["id"])
        msg.last_reply_at = utcnow() - timedelta(minutes=61)
        db.session.commit()
        assert threads.archive_quiet() == 1
        db.session.commit()
    assert listed("?archived=1") == [root["id"]]


def test_a_forum_post_needs_a_title_and_takes_its_forums_tags(app):
    ada, grace = team(app)
    forum = ada.ok("POST", "/api/v1/channels", {"name": "ideas", "channel_type": "forum"}, 201)[
        "conversation"
    ]
    grace.ok("POST", f"/api/v1/conversations/{forum['id']}/join")
    tags = ada.ok(
        "PUT",
        f"/api/v1/conversations/{forum['id']}/tags",
        {"tags": [{"name": "Bug"}, {"name": "Idea", "emoji": "💡"}]},
    )["tags"]
    assert [(t["id"], t["name"]) for t in tags] == [(1, "Bug"), (2, "Idea")]
    assert "Only the channel's owner" in grace.refused(
        "PUT", f"/api/v1/conversations/{forum['id']}/tags", {"tags": []}, 403
    )
    url = f"/api/v1/conversations/{forum['id']}/messages"
    assert "sealed" in grace.refused("POST", url, grace.sealed(forum["id"], "no title"))
    body = grace.sealed(forum["id"], "Dark mode for the console")
    body["thread_name"] = grace.sealed(forum["id"], "Dark mode", kind="thread")["cipher"]
    body["tag_ids"] = [2]
    post = grace.ok("POST", url, body, 201)["message"]
    assert post["thread"]["tag_ids"] == [2] and post["thread"]["by"] == grace.id
    body = {**grace.sealed(forum["id"], "x"), "thread_name": body["thread_name"], "tag_ids": [9]}
    assert "tags" in grace.refused("POST", url, body)
    posts = grace.ok("GET", f"/api/v1/conversations/{forum['id']}/threads")["messages"]
    assert [p["id"] for p in posts] == [post["id"]]
    assert grace.channel("ideas")["forum_tags"][1] == {"id": 2, "name": "Idea", "emoji": "💡"}


def test_what_a_thread_takes_is_checked(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    root = grace.say(general, "Grace's topic")
    url = f"/api/v1/messages/{root['id']}/thread"
    grace.ok("POST", url, name_body(grace, general, "Hers", archive_after=1440))
    assert "whoever started" in alan.refused("POST", url, name_body(alan, general, "Mine"), 403)
    assert "Only a forum's" in grace.refused("PATCH", url, {"tag_ids": [1]})
    assert "does not exist" in grace.refused("POST", "/api/v1/messages/999/thread", {}, 404)
    forum = ada.ok("POST", "/api/v1/channels", {"name": "ideas", "channel_type": "forum"}, 201)[
        "conversation"
    ]
    tags_url = f"/api/v1/conversations/{forum['id']}/tags"
    for bad in ({"tags": "x"}, {"tags": [{"name": ""}]}, {"tags": [{"name": "x" * 31}]}, {"tags": [{}] * 21}):
        ada.refused("PUT", tags_url, bad)
    assert "Only a forum" in ada.refused("PUT", f"/api/v1/conversations/{general}/tags", {"tags": []})
    ada.ok("PUT", tags_url, {"tags": [{"name": "Bug"}]})
    body = grace.sealed(forum["id"], "First")
    body["thread_name"] = grace.sealed(forum["id"], "Post", kind="thread")["cipher"]
    post = grace.ok("POST", f"/api/v1/conversations/{forum['id']}/messages", body, 201)["message"]
    assert post["thread"]["tag_ids"] == []
    tagged = grace.ok("PATCH", f"/api/v1/messages/{post['id']}/thread", {"tag_ids": [1]})["message"]
    assert tagged["thread"]["tag_ids"] == [1]
