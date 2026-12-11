"""The key routes as apps use them (docs/ENCRYPTION.md, docs/API.md): a
person's envelopes, what their app can share, who a new epoch must reach,
and the events that tell apps about keys. tests/test_e2e.py covers the
journeys; these cover the rules."""

import pytest
from cryptography.hazmat.primitives.asymmetric import ec

from flaq import keys as key_routes
from flaq.models import User, db

from .conftest import auth_for, person
from .core_support import drain, listen, team
from .e2e_client import tc


def room(owner, *members) -> int:
    body = {"name": "room", "private": True, "member_ids": [m.id for m in members]}
    return owner.ok("POST", "/api/v1/channels", body)["conversation"]["id"]


def requests_of(person) -> set[tuple[int, int, int, int]]:
    rows = person.ok("GET", "/api/v1/keys/requests")["requests"]
    return {(r["conversation_id"], r["epoch"], r["user_id"], r["keys_version"]) for r in rows}


def unused_account(app, email: str = "barbara@example.com") -> int:
    """An account an admin made that has never signed in: no identity yet."""
    with app.app_context():
        return User.create_with_password(email, "password1", name="Barbara").id


def share_body(person, conv_id: int, epoch: int, user_id: int, to=None) -> dict:
    """A share of a made-up secret with user_id, wrapped for to (by default
    the same person)."""
    envelope = person.keys._wrap(b"s" * 32, conv_id, epoch, to or user_id, 1)
    item = {"conversation_id": conv_id, "epoch": epoch, "user_id": user_id, "envelope": envelope}
    return {"envelopes": [item]}


def reset_without_keys(app, admin, who):
    """Reset who's password, and sign them in again without making keys: an
    app between the sign-in and its first identity."""
    admin.ok("POST", f"/admin/users/{who.id}/password", {"auth": auth_for(app, who.email, "fresh-pass1")})
    fresh = person(app, who.email, "fresh-pass1")
    status, data, _ = fresh.call("POST", "/api/v1/auth/token", {"email": who.email, "auth": fresh.auth()[0]})
    assert status == 201 and data["identity"]["public_key"] is None
    fresh.call.token, fresh.id = data["token"], data["user"]["id"]
    return fresh


def test_my_envelopes_page_by_id(app, monkeypatch):
    monkeypatch.setattr(key_routes, "PAGE", 2)
    ada, grace = team(app)
    general, random = ada.channel("general")["id"], ada.channel("random")["id"]
    ada.say(general, "one")
    ada.keys.rotate(general, ada.keys.load_keys(general))
    ada.say(random, "two")
    first = grace.ok("GET", "/api/v1/keys")
    assert first["more"] is True and len(first["keys"]) == 2
    after = first["keys"][-1]["id"]
    rest = grace.ok("GET", f"/api/v1/keys?after={after}")
    assert rest["more"] is False
    got = [(k["conversation_id"], k["epoch"]) for k in first["keys"] + rest["keys"]]
    assert got == [(general, 1), (general, 2), (random, 1)]
    env = rest["keys"][0]["envelope"]
    assert set(env) == {"eph", "iv", "ct", "kem", "by", "kv", "rv", "sig"} and env["by"] == ada.id
    assert grace.keys._open(random, 1, env) == ada.keys.secrets[(random, 1)]


def test_requests_list_every_epoch_for_every_member_who_lacks_it(app):
    ada, grace, alan, margaret = team(app, 4)
    barbara = unused_account(app)
    conv = room(ada, grace)
    ada.say(conv, "epoch one")
    ada.keys.rotate(conv, ada.keys.load_keys(conv))
    assert requests_of(ada) == requests_of(grace) == set()
    ada.ok("POST", f"/api/v1/conversations/{conv}/members", {"user_ids": [alan.id, margaret.id, barbara]})
    ada.ok("POST", f"/admin/users/{margaret.id}/active", {"active": False})
    wanted = {(conv, epoch, alan.id, 1) for epoch in (1, 2)}  # not Barbara (no keys) nor Margaret (gone)
    assert requests_of(ada) == requests_of(grace) == wanted
    assert requests_of(alan) == set()  # holds nothing to share
    assert ada.keys.share_keys() == 2
    assert requests_of(grace) == set()
    assert [r for r in alan.history(conv)["messages"] if r["kind"] != "system"][0]["text"] == "epoch one"


def test_sharing_is_refused_for_keys_not_held_or_people_not_there(app):
    ada, grace, alan = team(app, 3)
    barbara = unused_account(app)
    conv = room(ada, grace)
    ada.say(conv, "hello")
    url = "/api/v1/keys/share"
    assert "hold" in alan.refused("POST", url, share_body(alan, conv, 1, grace.id), 403)
    assert "is not in" in ada.refused("POST", url, share_body(ada, conv, 1, alan.id), 404)
    ada.ok("POST", f"/api/v1/conversations/{conv}/members", {"user_ids": [barbara]})
    no_keys = share_body(ada, conv, 1, barbara, to=grace.id)
    assert "is not in" in ada.refused("POST", url, no_keys, 404)  # no identity to share with
    assert "is not in" in ada.refused("POST", url, share_body(ada, conv, 1, 999, to=grace.id), 404)
    assert "hold" in ada.refused("POST", url, share_body(ada, conv, 7, grace.id), 403)  # no such epoch
    forged = share_body(ada, conv, 1, grace.id)
    forged["envelopes"][0]["envelope"]["by"] = grace.id
    assert "could not be read" in ada.refused("POST", url, forged)
    for bad in ({"envelopes": "all"}, {"envelopes": [{"epoch": "x"}]}, {"envelopes": [{}] * 501}):
        ada.refused("POST", url, bad)
    assert ada.ok("POST", url, {"envelopes": []}) == {"shared": 0}


def test_a_share_never_replaces_a_working_key_or_comes_from_outside(app):
    ada, grace, alan, linus = team(app, 4)
    conv = room(ada, grace, alan)
    ada.say(conv, "hello")
    url = "/api/v1/keys/share"
    before = grace.ok("GET", "/api/v1/keys")["keys"]
    assert ada.ok("POST", url, share_body(ada, conv, 1, grace.id)) == {"shared": 0}
    assert grace.ok("GET", "/api/v1/keys")["keys"] == before  # her envelope still opens
    ada.ok("DELETE", f"/api/v1/conversations/{conv}/members/{alan.id}")
    ada.ok("POST", f"/api/v1/conversations/{conv}/members", {"user_ids": [linus.id]})
    assert all(r[0] != conv for r in requests_of(alan))  # removed: not his to share
    assert "hold" in alan.refused("POST", url, share_body(alan, conv, 1, linus.id), 403)
    ada.ok("POST", f"/admin/users/{linus.id}/active", {"active": False})
    assert "is not in" in ada.refused("POST", url, share_body(ada, conv, 1, linus.id), 404)


def test_a_share_replaces_an_envelope_for_an_identity_since_replaced(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    ada.say(general, "before")
    ada.ok("POST", f"/admin/users/{grace.id}/password", {"auth": auth_for(app, grace.email, "fresh-pass1")})
    grace.keys.password = "fresh-pass1"
    grace.keys.login()
    assert grace.keys.version == 2 and grace.ok("GET", "/api/v1/keys")["keys"] == []
    assert requests_of(ada) == {(general, 1, grace.id, 2)}
    ada.keys.share_keys()
    (row,) = grace.ok("GET", "/api/v1/keys")["keys"]
    assert (
        row["epoch"] == 1 and grace.keys._open(general, 1, row["envelope"]) == ada.keys.secrets[(general, 1)]
    )


def test_deactivation_leaves_people_out_and_asks_for_a_new_epoch(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    ada.say(general, "all three")
    assert ada.keys.load_keys(general)["needs_rotation"] is False
    early = ada.sealed(general, "sealed before alan left")
    ada.ok("POST", f"/admin/users/{alan.id}/active", {"active": False})
    info = ada.keys.load_keys(general)
    assert info["needs_rotation"] is True
    assert {r["user_id"] for r in info["recipients"]} == {ada.id, grace.id}
    assert "new key" in ada.refused("POST", f"/api/v1/conversations/{general}/messages", early, 409)
    ada.say(general, "two of us")  # the app makes epoch 2 first
    assert ada.keys.load_keys(general)["needs_rotation"] is False
    assert {k["epoch"] for k in grace.ok("GET", "/api/v1/keys")["keys"]} == {1, 2}


def test_rotation_rules(app):
    ada, grace = team(app)
    barbara = unused_account(app)
    general = ada.channel("general")["id"]
    url = f"/api/v1/conversations/{general}/epochs"
    info = ada.keys.load_keys(general)
    assert {r["user_id"] for r in info["recipients"]} == {ada.id, grace.id}  # not Barbara, who has no keys
    assert barbara not in {r["user_id"] for r in info["recipients"]}
    envelopes = {
        str(r["user_id"]): ada.keys._wrap(b"k" * 32, general, 1, r["user_id"], 1) for r in info["recipients"]
    }
    assert "which epoch" in ada.refused("POST", url, {"epoch": "1", "envelopes": envelopes})
    assert ada.refused("POST", url, {"epoch": 2, "envelopes": envelopes}, 409)
    extra = {**envelopes, str(barbara): envelopes[str(grace.id)]}
    assert "members changed" in ada.refused("POST", url, {"epoch": 1, "envelopes": extra}, 409)
    assert ada.refused("POST", url, {"epoch": 1, "envelopes": list(envelopes.values())}, 409)
    stale = {**envelopes, str(ada.id): {**envelopes[str(ada.id)], "kv": 2}}
    assert "could not be read" in ada.refused("POST", url, {"epoch": 1, "envelopes": stale})
    long_ct = {**envelopes, str(ada.id): {**envelopes[str(ada.id)], "ct": "A" * 81}}
    assert "could not be read" in ada.refused("POST", url, {"epoch": 1, "envelopes": long_ct})
    assert ada.ok("POST", url, {"epoch": 1, "envelopes": envelopes}, 201) == {"epoch": 1}
    assert ada.refused("POST", url, {"epoch": 1, "envelopes": envelopes}, 409)  # someone else won


def test_strangers_and_people_without_keys_cant_make_epochs(app):
    ada, grace = team(app)
    secret = ada.ok("POST", "/api/v1/channels", {"name": "secret", "private": True})["conversation"]["id"]
    body = {"epoch": 1, "envelopes": {}}
    grace.refused("POST", f"/api/v1/conversations/{secret}/epochs", body, 404)
    grace.refused("GET", f"/api/v1/conversations/{secret}/keys", status=404)
    fresh = reset_without_keys(app, ada, grace)
    status, data, _ = fresh.call("POST", f"/api/v1/conversations/{ada.channel('general')['id']}/epochs", body)
    assert status == 409 and "keys are not set up" in data["error"]


def test_an_identity_is_never_replaced_and_its_keys_must_be_p256(app):
    ada, grace = team(app)
    other = grace.keys.identity.public_key
    body = {"public_key": other, "signing_key": other, "key_backup": "x" * 60}
    assert "already has its keys" in ada.refused("PUT", "/api/v1/keys/identity", body, 409)
    assert ada.ok("GET", "/api/v1/keys/identity")["public_key"] == ada.keys.identity.public_key
    fresh = reset_without_keys(app, ada, grace)
    p384 = tc.spki(ec.generate_private_key(ec.SECP384R1()).public_key())
    for bad in (
        {**body, "public_key": p384},
        {**body, "public_key": "not-a-key"},
        {**body, "signing_key": 5},
        {**body, "key_backup": "short"},
        {**body, "key_backup": "x" * 4001},
    ):
        assert fresh.call("PUT", "/api/v1/keys/identity", bad)[0] == 400


def test_unlock_needs_the_password_and_is_throttled(app):
    from flaq.auth import MAX_FAILURES

    ada, _grace = team(app)
    right, _ = ada.keys.auth()
    wrong, _ = ada.keys.auth("wrong-password")
    assert ada.ok("POST", "/api/v1/keys/unlock", {"auth": right})["key_backup"]
    assert "out of date" in ada.refused("POST", "/api/v1/keys/unlock", {"auth": "password1"})
    for _ in range(MAX_FAILURES):
        assert (
            ada.refused("POST", "/api/v1/keys/unlock", {"auth": wrong}, 401) == "That password is not right."
        )
    assert "Too many" in ada.refused("POST", "/api/v1/keys/unlock", {"auth": right}, 429)


def test_keys_history_keeps_every_identity(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    old = grace.say(general, "signed by the first identity")
    ada.ok("POST", f"/admin/users/{grace.id}/password", {"auth": auth_for(app, grace.email, "fresh-pass1")})
    grace.keys.password = "fresh-pass1"
    grace.keys.login()
    history = ada.ok("GET", f"/api/v1/users/{grace.id}/keys")["keys"]
    assert [k["version"] for k in history] == [1, 2]
    assert history[1]["public_key"] == grace.keys.identity.public_key != history[0]["public_key"]
    ada.keys.known.clear()
    assert ada.keys.text(old) == "signed by the first identity"  # checked against version 1
    assert ada.ok("GET", "/api/v1/users/999/keys")["keys"] == []


def test_a_reset_forgets_the_identity_and_announces_the_new_one(app):
    ada, grace, alan = team(app, 3)
    general = ada.channel("general")["id"]
    ada.say(general, "an epoch to share later")
    inbox = listen(app, alan.id)
    ada.ok("POST", f"/admin/users/{grace.id}/password", {"auth": auth_for(app, grace.email, "fresh-pass1")})
    (forgot,) = [e for e in drain(inbox) if e["type"] == "user.updated"]
    assert forgot["user"]["id"] == grace.id and forgot["user"]["public_key"] is None
    with app.app_context():
        user = db.session.get(User, grace.id)
        assert (user.public_key, user.signing_key, user.key_backup, user.keys_version) == (
            None,
            None,
            None,
            1,
        )
    grace.keys.password = "fresh-pass1"
    grace.keys.login()
    events = drain(inbox)
    (renewed,) = [e for e in events if e["type"] == "user.updated"]
    assert renewed["user"]["public_key"] == grace.keys.identity.public_key
    assert renewed["user"]["signing_key"] == grace.keys.identity.signing_key
    assert renewed["user"]["keys_version"] == 2
    assert {"type": "keys.needed"} in events  # alan's app holds #general's key and can share it


@pytest.mark.parametrize("member", [True, False])
def test_key_events_reach_whom_they_concern(app, member):
    ada, grace, alan = team(app, 3)
    conv = room(ada, *([grace] if member else []))
    inboxes = {p.id: listen(app, p.id) for p in (ada, grace, alan)}
    ada.say(conv, "first")
    seen = {uid: drain(inbox) for uid, inbox in inboxes.items()}
    added = {uid: [e for e in got if e["type"] == "keys.added"] for uid, got in seen.items()}
    assert [e["epoch"] for e in added[ada.id]] == [1]
    assert len(added[grace.id]) == (1 if member else 0) and added[alan.id] == []
    if member:
        assert added[grace.id][0]["envelope"]["by"] == ada.id
        assert added[grace.id][0]["conversation_id"] == conv
    epoch = {"type": "conversation.epoch", "conversation_id": conv, "epoch": 1}
    assert (epoch in seen[grace.id]) is member and epoch in seen[ada.id] and epoch not in seen[alan.id]
    order = [e["type"] for e in seen[ada.id]]
    assert order.index("keys.added") < order.index("conversation.epoch") < order.index("message.new")


def test_an_envelope_for_a_replaced_identity_is_turned_back(ada, people):
    """Made for an identity a reset has since replaced, it would never open and
    nobody would be asked for it again: the app must make it anew."""
    from .test_e2e import general

    grace = people("grace@example.com")
    gen = general(ada)
    info = ada.load_keys(gen)
    made = {
        str(r["user_id"]): ada._wrap(b"s" * 32, gen, 1, r["user_id"], r["keys_version"])
        for r in info["recipients"]
    }
    made[str(grace.id)]["rv"] = grace.version - 1
    status, data, _ = ada.call("POST", f"/api/v1/conversations/{gen}/epochs", {"epoch": 1, "envelopes": made})
    assert status == 409 and "Try again" in data["error"]
