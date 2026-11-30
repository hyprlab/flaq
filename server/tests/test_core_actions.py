"""Reactions, pins and saves."""

from flaq.actions import MAX_DISTINCT_REACTIONS
from flaq.models import Reaction, db

from .core_support import drain, listen, query, team


def react_url(msg: dict) -> str:
    return f"/api/v1/messages/{msg['id']}/reactions"


def test_reactions_add_and_remove_idempotently(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    msg = ada.say(general, "nice")
    inbox = listen(app, ada.id)
    for _ in range(2):
        grace.ok("POST", react_url(msg), {"emoji": "🎉"})
    ada.ok("POST", react_url(msg), {"emoji": "🎉"})
    ada.ok("POST", react_url(msg), {"emoji": ":party-parrot:"})
    shown = ada.ok("GET", f"/api/v1/messages/{msg['id']}")["message"]["reactions"]
    assert shown == [
        {"emoji": "🎉", "user_ids": [grace.id, ada.id], "count": 2},
        {"emoji": ":party-parrot:", "user_ids": [ada.id], "count": 1},
    ]
    events = drain(inbox)
    assert [e["type"] for e in events] == ["reaction.added"] * 3
    assert events[0] == {
        "type": "reaction.added",
        "conversation_id": general,
        "message_id": msg["id"],
        "thread_id": None,
        "emoji": "🎉",
        "user_id": grace.id,
    }
    for _ in range(2):
        grace.ok("DELETE", react_url(msg), {"emoji": "🎉"})
    assert [e["type"] for e in drain(inbox)] == ["reaction.removed"]
    assert len(query(app, Reaction, message_id=msg["id"])) == 2


def test_emoji_must_be_one_token(app):
    (ada,) = team(app, 1)
    msg = ada.say(ada.channel("general")["id"], "x")
    for bad in ("", "  ", "a b", "x" * 65, 5, None):
        assert ada.refused("POST", react_url(msg), {"emoji": bad}) == "Choose an emoji."


def test_distinct_reaction_limit(app):
    ada, grace = team(app)
    msg = ada.say(ada.channel("general")["id"], "x")
    with app.app_context():
        for n in range(MAX_DISTINCT_REACTIONS):
            db.session.add(Reaction(message_id=msg["id"], user_id=ada.id, emoji=f":e{n}:"))
        db.session.commit()
    assert "as many different reactions" in grace.refused("POST", react_url(msg), {"emoji": ":one-more:"})
    grace.ok("POST", react_url(msg), {"emoji": ":e7:"})  # an existing one is fine


def test_reactions_need_membership_and_a_live_message(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "quiet", "private": True})
    quiet = ada.channel("quiet")["id"]
    msg = ada.say(quiet, "x")
    grace.refused("POST", react_url(msg), {"emoji": "👍"}, 404)  # she can't see it
    ada.ok("DELETE", f"/api/v1/messages/{msg['id']}")
    assert "cannot take reactions" in ada.refused("POST", react_url(msg), {"emoji": "👍"})


def test_pins(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    first, second = ada.say(general, "first"), ada.say(general, "second")
    inbox = listen(app, ada.id)
    grace.ok("POST", f"/api/v1/messages/{first['id']}/pin")
    grace.ok("POST", f"/api/v1/messages/{first['id']}/pin")
    ada.ok("POST", f"/api/v1/messages/{second['id']}/pin")
    pins = ada.ok("GET", f"/api/v1/conversations/{general}/pins")["messages"]
    assert [p["id"] for p in pins] == [second["id"], first["id"]]
    assert pins[1]["pinned"] and pins[1]["pinned_by"] == grace.id
    assert [e["type"] for e in drain(inbox)] == ["message.updated", "message.updated"]
    ada.ok("DELETE", f"/api/v1/messages/{first['id']}/pin")
    ada.ok("DELETE", f"/api/v1/messages/{first['id']}/pin")
    assert [p["id"] for p in ada.ok("GET", f"/api/v1/conversations/{general}/pins")["messages"]] == [
        second["id"]
    ]


def test_system_messages_cannot_be_pinned(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "team", "private": True})
    team_id = ada.channel("team")["id"]
    ada.ok("POST", f"/api/v1/conversations/{team_id}/members", {"user_ids": [grace.id]})
    joined = ada.history(team_id)["messages"][-1]
    assert "cannot be pinned" in ada.refused("POST", f"/api/v1/messages/{joined['id']}/pin")


def test_saves_are_private_and_idempotent(app):
    ada, grace = team(app)
    msg = ada.say(ada.channel("general")["id"], "remember this")
    mine, theirs = listen(app, grace.id), listen(app, ada.id)
    for _ in range(2):
        grace.ok("POST", f"/api/v1/messages/{msg['id']}/save")
    assert drain(mine) == [{"type": "saved", "message_id": msg["id"], "saved": True}]
    assert drain(theirs) == []
    assert grace.ok("GET", "/api/v1/bootstrap")["saved_ids"] == [msg["id"]]
    assert ada.ok("GET", "/api/v1/bootstrap")["saved_ids"] == []
    grace.ok("DELETE", f"/api/v1/messages/{msg['id']}/save")
    grace.ok("DELETE", f"/api/v1/messages/{msg['id']}/save")
    assert drain(mine) == [{"type": "saved", "message_id": msg["id"], "saved": False}]
    assert grace.ok("GET", "/api/v1/bootstrap")["saved_ids"] == []
