"""Editing and deleting messages."""

from flaq.models import File, Mention, SearchToken

from .core_support import drain, listen, query, team, upload


def msg_url(msg: dict) -> str:
    return f"/api/v1/messages/{msg['id']}"


def test_edit_own_message(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    msg = ada.say(general, "draft")
    inbox = listen(app, grace.id)
    edited = ada.edit(msg, f"final <@{grace.id}>")
    assert edited["text"] == f"final <@{grace.id}>" and edited["edited_at"]
    assert edited["cipher"]["iv"] != msg["cipher"]["iv"]
    assert [m.user_id for m in query(app, Mention, message_id=msg["id"])] == [grace.id]
    (event,) = drain(inbox)
    assert event["type"] == "message.updated" and grace.keys.text(event["message"]) == edited["text"]
    ada.edit(msg, "no one named now")
    assert query(app, Mention, message_id=msg["id"]) == []


def test_an_edit_replaces_the_search_index(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    msg = ada.say(general, "draft")
    before = {t.token for t in query(app, SearchToken, message_id=msg["id"])}
    ada.edit(msg, "final")
    after = {t.token for t in query(app, SearchToken, message_id=msg["id"])}
    assert before and after and not before & after


def test_an_edit_is_sealed_under_the_current_epoch(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    msg = ada.say(general, "draft")
    body = ada.sealed(general, "edited")
    ada.keys.rotate(general, ada.keys.load_keys(general))
    assert "key changed" in ada.refused("PATCH", msg_url(msg), body, 409)
    assert "is not sealed" in ada.refused("PATCH", msg_url(msg), {"text": "plain"})
    assert ada.edit(msg, "edited")["cipher"]["epoch"] == 2


def test_only_the_author_edits(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    msg = grace.say(general, "mine")
    body = ada.sealed(general, "admin too?")
    assert ada.refused("PATCH", msg_url(msg), body, 403) == "You can only edit your own messages."


def test_system_and_deleted_messages_cannot_be_edited(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "team", "private": True})
    team_id = ada.channel("team")["id"]
    ada.ok("POST", f"/api/v1/conversations/{team_id}/members", {"user_ids": [grace.id]})
    joined = grace.history(team_id)["messages"][-1]
    grace.refused("PATCH", msg_url(joined), grace.sealed(team_id, "x"), 403)
    msg = grace.say(team_id, "soon gone")
    grace.ok("DELETE", msg_url(msg))
    grace.refused("PATCH", msg_url(msg), grace.sealed(team_id, "x"), 404)


def test_a_message_with_files_may_lose_its_text(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    entry = upload(ada)
    msg = ada.say(general, "see file", files=[entry])
    edited = ada.edit(msg, "", files=[entry])
    assert edited["text"] == "" and [f["name"] for f in edited["files"]] == ["notes.txt"]


def test_delete_own_and_admin_deletes_anyones(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    first, second = grace.say(general, f"one <@{alan.id}>"), grace.say(general, "two")
    assert alan.refused("DELETE", msg_url(first), status=403) == "You can only delete your own messages."
    grace.ok("DELETE", msg_url(first))
    ada.ok("DELETE", msg_url(second))
    ada.ok("DELETE", msg_url(second))  # again: nothing to do
    assert ada.history(general)["messages"] == []
    assert query(app, Mention, message_id=first["id"]) == []
    assert query(app, SearchToken, message_id=first["id"]) == []
    assert alan.channel("general")["unread"] == 0


def test_deleted_message_loses_files_reactions_and_pin(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    msg = ada.say(general, "with a file", files=[upload(ada)])
    ada.ok("POST", msg_url(msg) + "/reactions", {"emoji": "👍"})
    ada.ok("POST", msg_url(msg) + "/pin")
    ada.ok("DELETE", msg_url(msg))
    gone = ada.ok("GET", msg_url(msg))["message"]
    assert gone["deleted"] and gone["text"] == "" and gone["reactions"] == [] and gone["files"] == []
    assert gone["cipher"] is None
    assert not gone["pinned"] and query(app, File) == []
    assert ada.ok("GET", f"/api/v1/conversations/{general}/pins")["messages"] == []


def test_root_with_replies_stays_as_a_placeholder(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = ada.say(general, "root")
    reply = grace.say(general, "reply", thread_id=root["id"])
    ada.ok("DELETE", msg_url(root))
    (shown,) = ada.history(general)["messages"]
    assert shown["id"] == root["id"] and shown["deleted"] and shown["text"] == ""
    thread = ada.ok("GET", msg_url(root) + "/replies")
    assert [r["id"] for r in thread["replies"]] == [reply["id"]]
    # Once its last reply goes, so does the placeholder.
    grace.ok("DELETE", msg_url(reply))
    assert ada.history(general)["messages"] == []


def test_deleting_a_reply_counts_down_on_the_root(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = ada.say(general, "root")
    replies = [grace.say(general, f"reply {n}", thread_id=root["id"]) for n in range(3)]
    inbox = listen(app, ada.id)
    grace.ok("DELETE", msg_url(replies[1]))
    events = drain(inbox)
    assert [e["type"] for e in events] == ["message.updated", "message.updated"]
    assert events[1]["message"]["id"] == root["id"] and events[1]["message"]["reply_count"] == 2
    thread = ada.ok("GET", msg_url(root) + "/replies")
    assert [r["id"] for r in thread["replies"]] == [replies[0]["id"], replies[2]["id"]]
    assert thread["root"]["reply_count"] == 2
    # Asking for the thread by one of its replies gives the same thread.
    assert ada.ok("GET", msg_url(replies[0]) + "/replies")["root"]["id"] == root["id"]
    later = ada.ok("GET", msg_url(root) + f"/replies?after={replies[0]['id']}")["replies"]
    assert [r["id"] for r in later] == [replies[2]["id"]]


def test_strangers_cannot_reach_a_private_message(app):
    ada, grace = team(app)
    secret = ada.ok("POST", "/api/v1/channels", {"name": "secret", "private": True})["conversation"]["id"]
    msg = ada.say(secret, "hush")
    grace.refused("GET", msg_url(msg), status=404)
    grace.refused("PATCH", msg_url(msg), ada.sealed(secret, "x"), 404)
    grace.refused("DELETE", msg_url(msg), status=404)
