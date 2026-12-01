"""Read positions, unread and mention counts, and thread unreads."""

from flaq import unreads

from .core_support import drain, listen, team


def counts(app, person) -> dict:
    with app.app_context():
        return unreads.counts(person.id)


def thread_counts(app, person) -> dict:
    with app.app_context():
        return unreads.thread_unreads(person.id)


def read(person, conv_id: int, message_id):
    return person.call("POST", f"/api/v1/conversations/{conv_id}/read", {"message_id": message_id})


def test_unread_and_mentions_per_conversation(app):
    ada, grace, alan = team(app, 3)
    general, random = ada.channel("general")["id"], ada.channel("random")["id"]
    ada.say(general, "one")
    ada.say(general, f"two <@{grace.id}>")
    ada.say(random, "<!channel> three")
    grace.say(general, "my own")
    assert counts(app, grace) == {random: (1, 1)}  # her post read the channel
    assert counts(app, alan) == {general: (3, 0), random: (1, 1)}
    assert counts(app, ada) == {general: (1, 0)}
    assert alan.channel("random")["unread"] == 1 and alan.channel("random")["mentions"] == 1


def test_every_unread_direct_message_counts_as_a_mention(app):
    ada, grace = team(app)
    dm = ada.dm(grace)["id"]
    ada.say(dm, "hi")
    ada.say(dm, "there")
    assert counts(app, grace) == {dm: (2, 2)}


def test_deleted_system_and_thread_messages_are_not_unread(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = grace.say(general, "root")
    ada.say(general, f"reply <@{grace.id}>", thread_id=root["id"])
    gone = ada.say(general, "gone")
    ada.ok("DELETE", f"/api/v1/messages/{gone['id']}")
    ada.ok("POST", "/api/v1/channels", {"name": "team", "member_ids": [grace.id]})
    assert counts(app, grace) == {}
    ada.say(general, "sent to the channel too", thread_id=root["id"], broadcast=True)
    assert counts(app, grace) == {general: (1, 0)}


def test_a_mention_in_a_thread_is_the_threads_not_the_channels(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = ada.say(general, "root")
    ada.say(general, f"<@{grace.id}> look", thread_id=root["id"])
    ada.say(general, "plain top-level")
    assert counts(app, grace) == {general: (2, 0)}
    assert thread_counts(app, grace) == {root["id"]: 1}


def test_marking_read_and_unread(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    first, second = ada.say(general, "1"), ada.say(general, "2")
    inbox = listen(app, grace.id)
    assert read(grace, general, second["id"]).status_code == 200
    assert counts(app, grace) == {}
    assert drain(inbox) == [
        {"type": "conversation.read", "conversation_id": general, "last_read_id": second["id"]}
    ]
    read(grace, general, second["id"])
    assert drain(inbox) == []  # already there
    read(grace, general, first["id"] - 1)  # mark unread from the first
    assert counts(app, grace) == {general: (2, 0)}
    assert read(grace, general, -1).status_code == 400
    assert read(grace, general, "7").get_json()["error"] == "Say which message was read."


def test_reading_needs_membership(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "quiet", "private": True})
    quiet = ada.channel("quiet")["id"]
    assert read(grace, quiet, 1).status_code == 404


def test_thread_unreads_follow_the_read_position(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    root = ada.say(general, "root")
    first = grace.say(general, "a", thread_id=root["id"])
    second = alan.say(general, "b", thread_id=root["id"])
    assert thread_counts(app, ada) == {root["id"]: 2}
    assert thread_counts(app, grace) == {root["id"]: 1}  # her own reply read up to itself
    assert thread_counts(app, alan) == {}
    inbox = listen(app, ada.id)
    ada.ok("POST", f"/api/v1/messages/{root['id']}/thread/read", {"message_id": first["id"]})
    assert drain(inbox) == [{"type": "thread.read", "thread_id": root["id"], "last_read_id": first["id"]}]
    assert thread_counts(app, ada) == {root["id"]: 1}
    assert ada.ok("GET", f"/api/v1/messages/{root['id']}/replies")["last_read_id"] == first["id"]
    ada.refused("POST", f"/api/v1/messages/{root['id']}/thread/read", {"message_id": "x"})
    ada.ok("POST", f"/api/v1/messages/{root['id']}/follow", {"following": False})
    assert drain(inbox)[-1] == {"type": "thread.follow", "thread_id": root["id"], "following": False}
    assert thread_counts(app, ada) == {}
    assert ada.ok("GET", f"/api/v1/messages/{root['id']}/replies")["following"] is False
    ada.ok("DELETE", f"/api/v1/messages/{second['id']}")  # admin
    ada.ok("POST", f"/api/v1/messages/{root['id']}/follow", {"following": True})
    assert thread_counts(app, ada) == {}


def test_following_a_thread_never_replied_to(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    root = ada.say(general, "root")
    grace.ok("POST", f"/api/v1/messages/{root['id']}/follow")
    ada.say(general, "reply", thread_id=root["id"])
    assert thread_counts(app, grace) == {root["id"]: 1}
