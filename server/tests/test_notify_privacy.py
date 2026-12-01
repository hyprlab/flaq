"""Muting for a while, marking many conversations read at once, and the
privacy choices: direct messages and friend requests from whom."""

from datetime import timedelta

from flaq.models import Membership, db, utcnow

from .core_support import team


def test_a_mute_for_a_while_ends_by_itself(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    url = f"/api/v1/conversations/{general}/membership"
    mine = ada.ok("PATCH", url, {"mute_minutes": 60})["conversation"]["membership"]
    assert mine["muted"] is True and mine["muted_until"].endswith("Z")
    assert "between 1 and" in ada.refused("PATCH", url, {"mute_minutes": 0})
    with app.app_context():
        row = Membership.query.filter_by(conversation_id=general, user_id=ada.id).one()
        row.muted_until = utcnow() - timedelta(minutes=1)
        db.session.commit()
    assert ada.channel("general")["membership"]["muted"] is False
    mine = ada.ok("PATCH", url, {"muted": True})["conversation"]["membership"]
    assert (mine["muted"], mine["muted_until"]) == (True, None)


def test_mark_many_read(app):
    ada, grace = team(app)
    general, random = grace.channel("general")["id"], grace.channel("random")["id"]
    last = ada.say(general, "one")["id"]
    ada.say(random, "two")
    grace.ok("POST", "/api/v1/conversations/read", {"conversation_ids": [general, random, 999]})
    assert grace.channel("general")["membership"]["last_read_id"] == last
    assert grace.channel("random")["unread"] == 0
    assert "Say which" in grace.refused("POST", "/api/v1/conversations/read", {"conversation_ids": "all"})


def test_who_may_message_or_befriend_you(app):
    ada, grace, alan = team(app, 3)
    me = grace.ok("PATCH", "/api/v1/me", {"allow_dms": False, "allow_friend_requests": False})["user"]
    assert (me["allow_dms"], me["allow_friend_requests"]) == (False, False)
    assert "can't message" in ada.refused("POST", "/api/v1/dms", {"user_ids": [grace.id]}, 403)
    assert "can't send" in ada.refused("POST", "/api/v1/relationships", {"handle": "grace"}, 403)
    # She may still ask, and a friend may message her.
    grace.ok("PUT", f"/api/v1/relationships/{ada.id}", {"type": "friend"})
    ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "friend"})
    ada.dm(grace)
    assert "can't message" in alan.refused("POST", "/api/v1/dms", {"user_ids": [grace.id]}, 403)
    me = ada.ok("PATCH", "/api/v1/me", {"suppress_everyone": True, "suppress_roles": True})["user"]
    assert (me["suppress_everyone"], me["suppress_roles"]) == (True, True)
