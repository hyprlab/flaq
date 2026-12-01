"""Posting: what a message may hold, who it calls on, and threads."""

from flaq.messaging import MAX_CT, MAX_TOKENS
from flaq.models import Mention, SearchToken, ThreadFollow

from .core_support import drain, listen, query, team, upload


def url(conv_id: int) -> str:
    return f"/api/v1/conversations/{conv_id}/messages"


def test_a_long_message_and_the_limit_on_its_ciphertext(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert len(ada.say(general, "x" * 40000)["text"]) == 40000
    body = ada.sealed(general, "x")
    body["cipher"]["ct"] = "A" * (MAX_CT + 1)
    assert "too long" in ada.refused("POST", url(general), body)


def test_files_alone_make_a_message(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    f = upload(ada)
    msg = ada.say(general, "", files=[f])
    assert msg["text"] == "" and [(x["id"], x["name"]) for x in msg["files"]] == [(f["id"], "notes.txt")]
    # A file is sent once.
    assert "gone" in ada.refused("POST", url(general), {**ada.sealed(general, ""), "file_ids": [f["id"]]})


def test_someone_elses_file_cannot_be_sent(app):
    ada, grace = team(app)
    f = upload(grace)
    general = ada.channel("general")["id"]
    assert "gone" in ada.refused("POST", url(general), {**ada.sealed(general, "hi"), "file_ids": [f["id"]]})


def test_what_isnt_sealed_is_refused(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert "new key" in ada.refused("POST", url(general), {"text": "plain"}, 409)  # no epoch yet
    ada.say(general, "makes the first epoch")
    assert "is not sealed" in ada.refused("POST", url(general), {"text": "plain words"})
    bad = (("v", 2), ("v", True), ("epoch", True), ("kv", 1.0), ("iv", ""), ("sig", None), ("ct", 5))
    for field, value in bad:
        body = ada.sealed(general, "x")
        body["cipher"][field] = value
        ada.refused("POST", url(general), body)
    body = ada.sealed(general, "x")
    body["cipher"]["kv"] += 1
    assert "keys changed" in ada.refused("POST", url(general), body, 409)


def test_the_stored_cipher_is_only_its_known_fields(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    body = ada.sealed(general, "hello")
    body["cipher"]["extra"] = "kept out"
    msg = ada.ok("POST", url(general), body)["message"]
    assert set(msg["cipher"]) == {"v", "epoch", "kv", "iv", "ct", "sig"} and msg["text"] == "hello"


def test_search_tokens_must_be_well_formed(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    for tokens in (["not-hex"], ["ABCDEF0123456789"], ["0" * 17], [5], ["0" * 16] * (MAX_TOKENS + 1)):
        body = ada.sealed(general, "x")
        body["tokens"] = tokens
        assert "search index" in ada.refused("POST", url(general), body), tokens
    body = ada.sealed(general, "x")
    body["tokens"] = ["0123456789abcdef", "0123456789abcdef"]
    msg = ada.ok("POST", url(general), body)["message"]
    assert [t.token for t in query(app, SearchToken, message_id=msg["id"])] == ["0123456789abcdef"]


def test_mentions_must_be_people(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    body = ada.sealed(general, "hi", mentions=["grace"])
    assert ada.refused("POST", url(general), body) == "Mentions must be people."
    msg = ada.say(general, "hi", mentions=[str(grace.id)], mention_all="everyone")
    assert [m.user_id for m in query(app, Mention, message_id=msg["id"])] == [grace.id]
    assert msg["mention_all"] is None  # only "here" and "channel" mean anything


def test_mention_rows_name_members_only(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    secret = ada.ok("POST", "/api/v1/channels", {"name": "secret", "private": True})["conversation"]["id"]
    ada.ok("POST", f"/api/v1/conversations/{secret}/members", {"user_ids": [grace.id]})
    msg = ada.say(secret, f"<@{grace.id}> <@{alan.id}> <@{ada.id}> `<@{grace.id}>`")
    assert [m.user_id for m in query(app, Mention, message_id=msg["id"])] == [grace.id]
    msg = ada.say(general, f"`<@{alan.id}>` only in code")
    assert query(app, Mention, message_id=msg["id"]) == []


def test_at_channel_names_everyone_but_the_author(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    msg = ada.say(general, "<!channel> lunch")
    assert sorted(m.user_id for m in query(app, Mention, message_id=msg["id"])) == [grace.id, alan.id]


def test_at_here_names_only_who_is_active(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    app.extensions["broker"].touch([ada.id, grace.id])
    msg = ada.say(general, "<!here> anyone?")
    assert [m.user_id for m in query(app, Mention, message_id=msg["id"])] == [grace.id]


def test_a_new_message_reopens_a_closed_dm(app):
    ada, grace = team(app)
    dm = grace.dm(ada)["id"]
    grace.ok("PATCH", f"/api/v1/conversations/{dm}/membership", {"hidden": True})
    assert grace.ok("GET", f"/api/v1/conversations/{dm}")["conversation"]["membership"]["hidden"]
    ada.say(dm, "are you there?")
    convo = grace.ok("GET", f"/api/v1/conversations/{dm}")["conversation"]
    assert convo["membership"]["hidden"] is False
    assert (convo["unread"], convo["mentions"]) == (1, 1)


def test_posting_publishes_to_members_with_the_local_id(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    ada.keys.send_key(general)  # the first epoch, and its events, before listening
    inbox = listen(app, grace.id)
    msg = ada.say(general, "hi", local_id="tmp-1")
    (event,) = drain(inbox)
    assert grace.keys.opened(event) == {"type": "message.new", "message": msg, "local_id": "tmp-1"}


def test_a_reply_counts_on_its_root_and_follows_the_thread(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    root = ada.say(general, "question")
    inbox = listen(app, alan.id)
    reply = grace.say(general, f"answer <@{alan.id}>", thread_id=root["id"])
    assert reply["thread_id"] == root["id"]
    root_now = ada.ok("GET", f"/api/v1/messages/{root['id']}")["message"]
    assert root_now["reply_count"] == 1 and root_now["reply_user_ids"] == [grace.id]
    assert root_now["last_reply_at"] == reply["created_at"]
    follows = {f.user_id: f.last_read_id for f in query(app, ThreadFollow, thread_id=root["id"])}
    assert follows == {grace.id: reply["id"], ada.id: 0, alan.id: 0}
    assert [e["type"] for e in drain(inbox)] == ["message.new", "message.updated"]
    alan.say(general, "me too", thread_id=root["id"])
    root_now = ada.ok("GET", f"/api/v1/messages/{root['id']}")["message"]
    assert root_now["reply_count"] == 2 and root_now["reply_user_ids"] == [alan.id, grace.id]


def test_replies_stay_out_of_the_channel_unless_broadcast(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = ada.say(general, "root")
    grace.say(general, "quiet", thread_id=root["id"])
    loud = grace.say(general, "loud", thread_id=root["id"], broadcast=True)
    assert loud["broadcast"] is True
    assert [m["text"] for m in ada.history(general)["messages"]] == ["root", "loud"]
    assert ada.channel("general")["last_message_id"] == loud["id"]
    # broadcast means nothing on a top-level message
    assert ada.say(general, "top", broadcast=True)["broadcast"] is False


def test_threads_are_one_level_and_in_their_conversation(app):
    ada, grace = team(app)
    general, random = ada.channel("general")["id"], ada.channel("random")["id"]
    root = ada.say(general, "root")
    reply = ada.say(general, "reply", thread_id=root["id"])
    ada.say(random, "an epoch in #random too")
    for conv, thread in ((general, reply["id"]), (random, root["id"]), (general, 9999), (general, "abc")):
        ada.refused("POST", url(conv), {**ada.sealed(conv, "x"), "thread_id": thread}, 404)


def test_system_messages_take_no_replies(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "team", "private": True})
    team_id = ada.channel("team")["id"]
    ada.ok("POST", f"/api/v1/conversations/{team_id}/members", {"user_ids": [grace.id]})
    joined = ada.history(team_id)["messages"][-1]
    assert joined["kind"] == "system" and joined["text"] == "joined"
    body = {**ada.sealed(team_id, "x"), "thread_id": joined["id"]}
    assert "System messages" in ada.refused("POST", url(team_id), body)


def test_garbage_file_ids_are_refused_not_a_crash(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    ada.refused("POST", url(general), {**ada.sealed(general, "x"), "file_ids": ["abc"]})


def test_non_members_and_archived_channels(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "quiet", "private": True})
    quiet = ada.channel("quiet")["id"]
    body = ada.sealed(quiet, "hi")
    grace.refused("POST", url(quiet), body, 404)  # she can't see it
    ada.ok("PATCH", f"/api/v1/conversations/{quiet}", {"archived": True})
    assert "archived" in ada.refused("POST", url(quiet), body, 403)


def test_a_body_that_is_not_an_object_is_refused_not_a_crash(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    ada.say(general, "makes the first epoch")
    assert "is not sealed" in ada.refused("POST", url(general), [1, 2])
    assert "is not sealed" in ada.refused("POST", url(general), "text")


def test_an_inline_reply_names_the_message_it_answers(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    first = ada.say(general, "Lunch at noon?")
    reply = grace.say(general, "Yes", reply_to=first["id"])
    assert reply["reply_to"] == first["id"] and reply["thread_id"] is None
    in_thread = grace.say(general, "In the thread", thread_id=first["id"], reply_to=first["id"])
    assert in_thread["reply_to"] == first["id"]
    other = ada.dm(grace)["id"]
    assert "not in this conversation" in grace.refused(
        "POST", url(other), {**grace.sealed(other, "x"), "reply_to": first["id"]}, 404
    )
    assert "not in this conversation" in grace.refused(
        "POST", url(general), {**grace.sealed(general, "x"), "reply_to": 999}, 404
    )
    ada.ok("DELETE", f"/api/v1/messages/{first['id']}")
    assert grace.history(general)["messages"][-1]["reply_to"] == first["id"]  # kept when it is deleted
