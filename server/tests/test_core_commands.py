"""Slash commands typed into the composer."""

from datetime import timedelta

from flaq.models import User, utcnow
from flaq.permissions import VIEW

from .core_support import query, team


def run(person, conv_id: int, text: str, thread_id=None):
    """A "/name args" line as the app sends it: the name and the arguments."""
    name, _, args = text.lstrip("/").partition(" ")
    body = {"name": name, "args": args, "thread_id": thread_id}
    return person.call("POST", f"/api/v1/conversations/{conv_id}/commands", body)


def ok(person, conv_id: int, text: str, **extra) -> dict:
    resp = run(person, conv_id, text, **extra)
    assert resp.status_code in (200, 201), resp.get_data(as_text=True)
    return resp.get_json()


def error(person, conv_id: int, text: str, status: int = 400, **extra) -> str:
    resp = run(person, conv_id, text, **extra)
    assert resp.status_code == status, resp.get_data(as_text=True)
    return resp.get_json()["error"]


def me(app, person) -> User:
    (user,) = query(app, User, id=person.id)
    return user


def test_listing(app):
    (ada,) = team(app, 1)
    names = [c["name"] for c in ada.ok("GET", "/api/v1/commands")["commands"]]
    assert names[:3] == ["me", "shrug", "topic"] and "dnd" in names


def test_me_and_shrug_are_the_apps_to_carry_out(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    for name in ("me", "shrug", "/Me"):
        assert "is not a command" in error(ada, general, f"/{name} waves")
    root = ada.say(general, "root")
    reply = ada.say(general, "nods", kind="me", thread_id=root["id"])
    assert (reply["thread_id"], reply["kind"], reply["text"]) == (root["id"], "me", "nods")
    assert ada.ok("GET", f"/api/v1/messages/{reply['id']}")["message"]["kind"] == "me"


def test_unknown_commands(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert error(ada, general, "/frobnicate now") == (
        "/frobnicate is not a command. To send it as a message, start it with a space."
    )
    for body in ({"name": None}, {"name": 5, "args": ["x"]}, {}):
        assert "is not a command" in ada.refused("POST", f"/api/v1/conversations/{general}/commands", body)
    assert ok(ada, general, "/MUTE")["command"] == "mute"


def test_topic_and_purpose(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    assert ok(grace, general, "/topic Ship it")["command"] == "topic"
    assert ok(grace, general, "/purpose Everything")["command"] == "purpose"
    convo = ada.channel("general")
    assert (convo["topic"], convo["purpose"]) == ("Ship it", "Everything")
    texts = [m["text"] for m in ada.history(general)["messages"]]
    assert texts == ["set the channel topic: Ship it", "set the channel description: Everything"]
    ok(grace, general, "/topic")
    assert ada.channel("general")["topic"] == ""
    root = ada.say(general, "root")
    assert "not in a thread" in error(ada, general, "/topic x", thread_id=root["id"])
    dm = ada.dm(grace)["id"]
    assert error(ada, dm, "/topic x") == "That command works in channels."


def test_rename_is_for_owners_and_admins(app):
    ada, grace, alan = team(app, 3)
    team_id = grace.ok("POST", "/api/v1/channels", {"name": "team"})["conversation"]["id"]
    grace.ok("POST", f"/api/v1/conversations/{team_id}/members", {"user_ids": [alan.id]})
    assert error(alan, team_id, "/rename crew", 403) == "Only the channel's owner or an admin can do that."
    ok(grace, team_id, "/rename crew")
    assert grace.ok("GET", f"/api/v1/conversations/{team_id}")["conversation"]["name"] == "crew"
    ada.ok("POST", f"/api/v1/conversations/{team_id}/join")
    ok(ada, team_id, "/rename Big Crew")
    assert grace.ok("GET", f"/api/v1/conversations/{team_id}")["conversation"]["name"] == "big-crew"


def test_invite(app):
    ada, grace, alan, linus = team(app, 4)
    team_id = ada.ok("POST", "/api/v1/channels", {"name": "team", "private": True})["conversation"]["id"]
    added = ok(ada, team_id, f"/invite @grace <@{alan.id}> @nobody")["added"]
    assert sorted(added) == [grace.id, alan.id]
    assert error(ada, team_id, "/invite nobody") == "Name who to invite: /invite @someone"
    assert ok(ada, team_id, "/invite @grace")["added"] == []
    dm = ada.dm(grace)["id"]
    assert error(ada, dm, "/invite @linus") == "That command works in channels."


def test_join_and_leave(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    team_id = ada.ok("POST", "/api/v1/channels", {"name": "team"})["conversation"]["id"]
    assert ok(grace, general, "/join #team") == {"ok": True, "command": "join", "conversation_id": team_id}
    assert grace.channel("team")["id"] == team_id
    assert ok(grace, team_id, "/leave") == {"ok": True, "command": "leave"}
    assert ok(grace, general, f"/join <#{team_id}>")["conversation_id"] == team_id
    assert "cannot be left" in error(grace, general, "/leave")
    ada.ok("POST", "/api/v1/channels", {"name": "hidden", "private": True})
    assert error(grace, general, "/join hidden") == "There is no public channel by that name."
    assert error(grace, general, "/join #nope") == "There is no public channel by that name."


def test_join_refuses_an_archived_channel(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    old = ada.ok("POST", "/api/v1/channels", {"name": "old"})["conversation"]["id"]
    ada.ok("PATCH", f"/api/v1/conversations/{old}", {"archived": True})
    assert error(grace, general, "/join #old", 403) == "That channel is archived."
    assert all(
        c["archived"] for c in grace.ok("GET", "/api/v1/conversations")["conversations"] if c["id"] == old
    )


def test_join_refuses_a_channel_hidden_from_them(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    plans = ada.ok("POST", "/api/v1/channels", {"name": "plans"})["conversation"]["id"]
    everyone = ada.ok("GET", "/api/v1/roles")["roles"][-1]["id"]
    hidden = [{"role_id": everyone, "allow": 0, "deny": VIEW}, {"user_id": ada.id, "allow": VIEW, "deny": 0}]
    ada.ok("PUT", f"/api/v1/conversations/{plans}/overwrites", {"overwrites": hidden})
    for text in ("/join #plans", f"/join <#{plans}>"):
        assert error(grace, general, text) == "There is no public channel by that name."
    grace.refused("GET", f"/api/v1/conversations/{plans}", status=404)


def test_join_cannot_undo_a_removal(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    team_id = ada.ok("POST", "/api/v1/channels", {"name": "team"})["conversation"]["id"]
    ada.ok("DELETE", f"/api/v1/conversations/{team_id}/members/{grace.id}")
    for text in ("/join team", f"/join <#{team_id}>"):
        assert error(grace, general, text) == "There is no public channel by that name."
    grace.refused("POST", f"/api/v1/conversations/{team_id}/join", status=404)


def test_mute_toggles(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert ok(ada, general, "/mute")["notice"] == "Muted."
    assert ada.channel("general")["membership"]["muted"] is True
    assert ok(ada, general, "/mute")["notice"] == "Unmuted."


def test_away_toggles(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert ok(ada, general, "/away")["notice"] == "You are set away."
    assert me(app, ada).away is True
    assert ok(ada, general, "/away")["notice"] == "You are active."
    assert me(app, ada).away is False


def test_status(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    ok(ada, general, "/status :palm_tree: On vacation")
    assert (me(app, ada).status_emoji, me(app, ada).status_text) == (":palm_tree:", "On vacation")
    ok(ada, general, "/status 🤒 Out sick")
    assert (me(app, ada).status_emoji, me(app, ada).status_text) == ("🤒", "Out sick")
    ok(ada, general, "/status lunch break")
    assert (me(app, ada).status_emoji, me(app, ada).status_text) == ("💬", "lunch break")
    assert ok(ada, general, "/status")["notice"] == "Status cleared."
    assert (me(app, ada).status_emoji, me(app, ada).status_text) == ("", "")


def test_dnd(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert ok(ada, general, "/dnd")["notice"] == "Paused for an hour."
    until = me(app, ada).dnd_until
    assert timedelta(minutes=59) < until - utcnow() <= timedelta(minutes=60)
    assert ok(ada, general, "/dnd")["notice"] == "Notifications resumed."
    assert me(app, ada).dnd_until is None
    assert ok(ada, general, "/dnd 30m")["notice"] == "Paused for 30 minutes."
    assert error(ada, general, "/dnd soon") == "Say for how many minutes: /dnd 30"
    assert "up to a week" in error(ada, general, "/dnd 99999")
