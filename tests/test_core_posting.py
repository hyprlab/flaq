"""Posting: what a message may hold, who it calls on, and threads."""

from tack.models import Mention, ThreadFollow

from .core_support import drain, listen, query, team, upload


def url(conv_id: int) -> str:
    return f"/api/v1/conversations/{conv_id}/messages"


def test_text_limit_and_empty_text(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert len(ada.say(general, "x" * 40000)["text"]) == 40000
    assert "40,000 characters" in ada.refused("POST", url(general), {"text": "x" * 40001})
    assert ada.refused("POST", url(general), {"text": "  \n "}) == "Write something first."
    assert ada.refused("POST", url(general), {"text": None}) == "Write something first."
    assert ada.say(general, "  trimmed\r\nline  ")["text"] == "trimmed\nline"


def test_files_alone_make_a_message(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    f = upload(ada)
    msg = ada.say(general, "", file_ids=[f["id"]])
    assert msg["text"] == "" and [x["id"] for x in msg["files"]] == [f["id"]]
    # A file is sent once.
    assert "gone" in ada.refused("POST", url(general), {"text": "", "file_ids": [f["id"]]})


def test_someone_elses_file_cannot_be_sent(app):
    ada, grace = team(app)
    f = upload(grace)
    general = ada.channel("general")["id"]
    assert "gone" in ada.refused("POST", url(general), {"text": "hi", "file_ids": [f["id"]]})


def test_mentions_become_tokens_outside_code(app):
    ada, grace = team(app)
    general, random = ada.channel("general")["id"], ada.channel("random")["id"]
    text = ada.say(general, "@Grace. see #random, @nobody, a@grace.com and `@grace #random`")["text"]
    assert text == f"<@{grace.id}>. see <#{random}>, @nobody, a@grace.com and `@grace #random`"
    block = ada.say(general, "```\n@grace\n``` @everyone @here")["text"]
    assert block == "```\n@grace\n``` <!channel> <!here>"


def test_mention_rows_name_members_only(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    secret = ada.ok("POST", "/api/v1/channels", {"name": "secret", "private": True})["conversation"]["id"]
    ada.ok("POST", f"/api/v1/conversations/{secret}/members", {"user_ids": [grace.id]})
    msg = ada.say(secret, "@grace @alan @ada `@grace`")
    assert [m.user_id for m in query(app, Mention, message_id=msg["id"])] == [grace.id]
    msg = ada.say(general, "`@alan` only in code")
    assert query(app, Mention, message_id=msg["id"]) == []


def test_at_channel_names_everyone_but_the_author(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    msg = ada.say(general, "@channel lunch")
    assert sorted(m.user_id for m in query(app, Mention, message_id=msg["id"])) == [grace.id, alan.id]


def test_at_here_names_only_who_is_active(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    app.extensions["broker"].touch([ada.id, grace.id])
    msg = ada.say(general, "@here anyone?")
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
    inbox = listen(app, grace.id)
    msg = ada.say(general, "hi", local_id="tmp-1")
    (event,) = drain(inbox)
    assert event == {"type": "message.new", "message": msg, "local_id": "tmp-1"}


def test_a_reply_counts_on_its_root_and_follows_the_thread(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    root = ada.say(general, "question")
    inbox = listen(app, alan.id)
    reply = grace.say(general, "answer @alan", thread_id=root["id"])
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
    ada.refused("POST", url(general), {"text": "x", "thread_id": reply["id"]}, 404)
    ada.refused("POST", url(random), {"text": "x", "thread_id": root["id"]}, 404)
    ada.refused("POST", url(general), {"text": "x", "thread_id": 9999}, 404)
    ada.refused("POST", url(general), {"text": "x", "thread_id": "abc"}, 404)


def test_system_messages_take_no_replies(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "team"})
    team_id = ada.channel("team")["id"]
    ada.ok("POST", f"/api/v1/conversations/{team_id}/members", {"user_ids": [grace.id]})
    joined = ada.history(team_id)["messages"][-1]
    assert joined["kind"] == "system" and joined["text"] == "joined"
    assert "System messages" in ada.refused("POST", url(team_id), {"text": "x", "thread_id": joined["id"]})


def test_garbage_file_ids_are_refused_not_a_crash(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    ada.refused("POST", url(general), {"text": "x", "file_ids": ["abc"]})


def test_non_members_and_archived_channels(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "quiet"})
    quiet = ada.channel("quiet")["id"]
    assert grace.refused("POST", url(quiet), {"text": "hi"}, 403) == "Join the channel first."
    ada.ok("PATCH", f"/api/v1/conversations/{quiet}", {"archived": True})
    assert "archived" in ada.refused("POST", url(quiet), {"text": "hi"}, 403)


def test_a_body_that_is_not_an_object_is_refused_not_a_crash(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    assert ada.refused("POST", url(general), [1, 2]) == "Write something first."
    assert ada.refused("POST", url(general), "text") == "Write something first."
