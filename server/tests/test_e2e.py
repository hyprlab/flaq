"""End-to-end encryption, from the outside: Python clients built on the
reference implementation (tools/flaqcrypto.py) talk to the server as apps
do, and the server only ever holds what they sealed (docs/ENCRYPTION.md)."""

from flaq.models import Message, User, db


def general(person) -> int:
    convs = person.ok("GET", "/api/v1/conversations")["conversations"]
    return next(c["id"] for c in convs if c["name"] == "general")


def test_a_message_reaches_the_other_member_and_nobody_else_can_read_it(app, ada, people):
    grace = people("grace@example.com", "Grace")
    gen = general(ada)
    sent = ada.send(gen, "The launch is at nine")
    assert sent["text"] == "" and set(sent["cipher"]) == {"v", "epoch", "kv", "iv", "ct", "sig"}
    grace.share_keys(), ada.share_keys()
    assert grace.history(gen)[-1] == "The launch is at nine"
    with app.app_context():
        stored = db.session.get(Message, sent["id"])
        assert "launch" not in (stored.cipher + stored.text)


def test_the_first_message_makes_the_first_epoch(ada, people):
    people("grace@example.com")
    gen = general(ada)
    assert ada.load_keys(gen)["current_epoch"] == 0
    ada.send(gen, "hello")
    info = ada.load_keys(gen)
    assert info["current_epoch"] == 1 and len(info["recipients"]) == 2


def test_a_newcomer_reads_the_history_once_a_member_shares_it(ada, people):
    gen = general(ada)
    ada.send(gen, "before you came")
    alan = people("alan@example.com")  # joins #general on sign-up
    assert ada.share_keys() >= 1
    assert "before you came" in alan.history(gen)


def test_someone_removed_cant_read_what_follows(ada, people):
    grace = people("grace@example.com")
    body = {"name": "room", "private": True, "member_ids": [grace.id]}
    room = ada.ok("POST", "/api/v1/channels", body)["conversation"]["id"]
    ada.send(room, "both of us")
    ada.ok("DELETE", f"/api/v1/conversations/{room}/members/{grace.id}")
    info = ada.load_keys(room)
    assert info["needs_rotation"] is True
    ada.send(room, "only me now")
    epochs = {k["epoch"] for k in grace.ok("GET", "/api/v1/keys")["keys"] if k["conversation_id"] == room}
    assert epochs == {1}  # nothing for the epoch after they left


def test_rotating_needs_the_next_epoch_and_every_member(ada, people):
    grace = people("grace@example.com")
    gen = general(ada)
    ada.send(gen, "one")
    info = ada.load_keys(gen)
    status, data, _ = ada.call("POST", f"/api/v1/conversations/{gen}/epochs", {"epoch": 1, "envelopes": {}})
    assert status == 409  # epoch 1 is taken
    partial = {"epoch": 2, "envelopes": {str(ada.id): ada._wrap(b"x" * 32, gen, 2, ada.id, ada.version)}}
    status, _, _ = ada.call("POST", f"/api/v1/conversations/{gen}/epochs", partial)
    assert status == 409  # Grace was left out
    assert ada.rotate(gen, info) == 2
    grace.load_keys(gen)
    assert grace.secrets[(gen, 2)] == ada.secrets[(gen, 2)]


def test_a_message_sealed_under_an_old_epoch_is_turned_back(ada, people):
    people("grace@example.com")
    gen = general(ada)
    ada.send(gen, "one")
    body = ada.sealed(gen, "two")
    ada.rotate(gen, ada.load_keys(gen))
    status, data, _ = ada.call("POST", f"/api/v1/conversations/{gen}/messages", body)
    assert status == 409 and "key changed" in data["error"]


def test_a_new_password_keeps_the_same_keys(app, ada):
    gen = general(ada)
    ada.send(gen, "kept")
    old_auth, _ = ada.auth()
    new_auth, new_backupk = ada.auth("password2")
    backup = ada.identity.backup(new_backupk, ada.id)
    ada.ok("POST", "/api/v1/me/password", {"current": old_auth, "new": new_auth, "key_backup": backup})
    from .conftest import person

    again = person(app, "admin@example.com", "password2").login()
    assert again.identity.public_key == ada.identity.public_key
    assert again.history(gen)[-1] == "kept"


def test_after_a_reset_members_share_the_history_again(app, ada, people):
    grace = people("grace@example.com")
    gen = general(ada)
    grace.send(gen, "said before the reset")
    from .conftest import auth_for, person

    ada.ok(
        "POST",
        f"/admin/users/{grace.id}/password",
        {"auth": auth_for(app, "grace@example.com", "fresh-pass1")},
    )
    with app.app_context():
        assert db.session.get(User, grace.id).public_key is None
    renewed = person(app, "grace@example.com", "fresh-pass1").login()
    assert renewed.version == 2
    ada.share_keys()
    assert renewed.history(gen)[-1] == "said before the reset"


def test_search_finds_words_by_their_hashes_only(ada, people):
    grace = people("grace@example.com")
    gen = general(ada)
    ada.send(gen, "Deploying the café menu")
    ada.send(gen, "lunch at noon")
    grace.share_keys(), ada.share_keys()
    grace.load_keys(gen)
    assert grace.search("cafe deploy") == ["Deploying the café menu"]
    assert grace.search("dep") == ["Deploying the café menu"]
    assert grace.search("dinner") == []


def test_files_are_sealed_before_they_leave_the_app(app, ada, people):
    grace = people("grace@example.com")
    gen = general(ada)
    entry = ada.upload(b"secret plans " * 10000, "plans.txt", "text/plain")
    msg = ada.send(gen, "", files=[entry])
    grace.share_keys(), ada.share_keys()
    opened = grace.read(msg)["files"][0]
    assert opened["name"] == "plans.txt" and grace.download(opened) == b"secret plans " * 10000
    with app.app_context():
        from flaq import storage

        key = db.session.get(Message, msg["id"]).files[0].storage_key
        assert b"secret plans" not in b"".join(storage.read(key))


def test_mentions_are_what_the_app_declares(ada, people):
    grace = people("grace@example.com")
    gen = general(ada)
    ada.send(gen, f"hey <@{grace.id}>", mentions=[grace.id])
    counts = {c["id"]: c["mentions"] for c in grace.ok("GET", "/api/v1/conversations")["conversations"]}
    assert counts[gen] == 1


def test_the_server_refuses_what_isnt_sealed(ada):
    gen = general(ada)
    ada.send(gen, "first")  # makes the epoch
    status, data, _ = ada.call("POST", f"/api/v1/conversations/{gen}/messages", {"text": "plain words"})
    assert status == 400
    status, data, _ = ada.call(
        "POST", "/api/v1/auth/token", {"email": "admin@example.com", "auth": "password1"}
    )
    assert status == 400 and "out of date" in data["error"]


def test_an_envelope_must_be_signed_by_who_sends_it(ada, people):
    grace = people("grace@example.com")
    gen = general(ada)
    info = ada.load_keys(gen)
    envelopes = {
        str(r["user_id"]): ada._wrap(b"k" * 32, gen, 1, r["user_id"], r["keys_version"])
        for r in info["recipients"]
    }
    envelopes[str(grace.id)]["by"] = grace.id  # claims someone else wrapped it
    status, _, _ = ada.call(
        "POST", f"/api/v1/conversations/{gen}/epochs", {"epoch": 1, "envelopes": envelopes}
    )
    assert status == 400
