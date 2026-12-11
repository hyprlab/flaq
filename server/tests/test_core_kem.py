"""Identities' ML-KEM keys (docs/ENCRYPTION.md): signed by the identity,
added once to one made before, and envelopes wrapped with them as well as
ECDH. A conversation's epoch gives way to a hybrid one once every member
has an ML-KEM key."""

import os

import pytest
from cryptography.hazmat.primitives.asymmetric import ec
from sqlalchemy import inspect, text

from flaq import kem, webhook_crypto
from flaq.migrations import migrate
from flaq.models import ConversationKey, User, UserKey, db

from .core_support import Person, drain, listen, register, team
from .e2e_client import tc


def without_kem(monkeypatch):
    """Identities made from here on are as apps made them before ML-KEM."""

    def generate(cls):
        return cls(ec.generate_private_key(ec.SECP256R1()), ec.generate_private_key(ec.SECP256R1()))

    monkeypatch.setattr(tc.Identity, "generate", classmethod(generate))


def older(app, monkeypatch, name: str = "Alan") -> Person:
    """Someone whose identity was made before ML-KEM."""
    with monkeypatch.context() as m:
        without_kem(m)
        who = Person(app, f"{name.lower()}@example.com", name)
        register(who)
    who.id = who.keys.id
    return who


def kem_body(who, seed: bytes | None = None, backupk: bytes | None = None) -> dict:
    """What an app sends to add an ML-KEM key to who's identity."""
    who.keys.identity.kem_seed = seed or os.urandom(64)
    identity = who.keys.identity
    backup = identity.backup(backupk or who.keys.auth()[1], who.id)
    return {"kem_key": identity.kem_key, "kem_sig": identity.kem_sig, "key_backup": backup}


def hybrid_rows(app, conv_id: int, epoch: int) -> dict[int, bool]:
    with app.app_context():
        rows = ConversationKey.query.filter_by(conversation_id=conv_id, epoch=epoch)
        return {k.user_id: k.hybrid for k in rows}


def test_a_new_identity_has_a_signed_kem_key_and_hybrid_envelopes(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    ada.say(general, "under both keys")
    (mine,) = ada.ok("GET", f"/api/v1/users/{grace.id}/keys")["keys"]
    assert mine["kem_key"] == grace.keys.identity.kem_key
    tc.check_kem(mine["signing_key"], mine["kem_key"], mine["kem_sig"])
    assert ada.ok("GET", "/api/v1/keys/identity")["kem_key"] == ada.keys.identity.kem_key
    epoch = ada.keys.load_keys(general)["current_epoch"]
    assert set(hybrid_rows(app, general, epoch).values()) == {True}
    assert grace.history(general)["messages"][-1]["text"] == "under both keys"


def test_an_older_identity_takes_a_kem_key_once(app, monkeypatch):
    (ada,) = team(app, 1)
    alan = older(app, monkeypatch)
    assert alan.ok("GET", "/api/v1/keys/identity")["kem_key"] is None
    conn = listen(app, ada.id)
    body = kem_body(alan)
    made = alan.ok("PUT", "/api/v1/keys/kem", body)
    assert made["kem_key"] == body["kem_key"] and made["key_backup"] == body["key_backup"]
    assert "user.updated" in [e["type"] for e in drain(conn)]
    (row,) = ada.ok("GET", f"/api/v1/users/{alan.id}/keys")["keys"]
    assert (row["kem_key"], row["kem_sig"]) == (body["kem_key"], body["kem_sig"])
    reopened = tc.Identity.from_backup(made["key_backup"], alan.keys.auth()[1], alan.id)
    assert reopened.kem_key == body["kem_key"]
    alan.ok("PUT", "/api/v1/keys/kem", body)  # the same again changes nothing
    assert "already" in alan.refused("PUT", "/api/v1/keys/kem", kem_body(alan), 409)


def test_a_kem_key_must_be_the_identitys_own(app, monkeypatch):
    ada, grace = team(app)
    alan = older(app, monkeypatch)
    signed_by_ada = {**kem_body(alan), "kem_sig": tc.sign(ada.keys.identity.signing, b"flaq/kem|")}
    assert alan.refused("PUT", "/api/v1/keys/kem", signed_by_ada)
    graces = {
        **kem_body(alan),
        "kem_key": grace.keys.identity.kem_key,
        "kem_sig": grace.keys.identity.kem_sig,
    }
    assert alan.refused("PUT", "/api/v1/keys/kem", graces)
    assert alan.refused("PUT", "/api/v1/keys/kem", {**kem_body(alan), "kem_key": tc.b64e(b"short")})
    assert alan.refused("PUT", "/api/v1/keys/kem", {**kem_body(alan), "kem_key": 7})
    assert alan.refused("PUT", "/api/v1/keys/kem", {**kem_body(alan), "key_backup": None})
    with app.app_context():
        assert db.session.get(User, alan.id).kem_key is None


def test_kem_keys_need_an_identity_first(app):
    (ada,) = team(app, 1)
    with app.app_context():
        user = db.session.get(User, ada.id)
        user.forget_identity()
        db.session.commit()
    assert ada.refused("PUT", "/api/v1/keys/kem", {}, 409)


def test_a_server_without_the_backup_takes_the_key_alone(app, monkeypatch):
    """An account from another home: the backup is kept there, not here."""
    team(app, 1)
    alan = older(app, monkeypatch)
    with app.app_context():
        db.session.get(User, alan.id).key_backup = None
        db.session.commit()
    body = kem_body(alan)
    del body["key_backup"]
    assert alan.ok("PUT", "/api/v1/keys/kem", body)["key_backup"] is None
    with app.app_context():
        assert UserKey.query.filter_by(user_id=alan.id).one().kem_key == body["kem_key"]


def test_an_epoch_turns_hybrid_once_everyone_has_a_kem_key(app, monkeypatch):
    ada, grace = team(app)
    alan = older(app, monkeypatch)
    room = ada.ok(
        "POST", "/api/v1/channels", {"name": "room", "private": True, "member_ids": [grace.id, alan.id]}
    )
    conv = room["conversation"]["id"]
    ada.say(conv, "before")
    info = ada.keys.load_keys(conv)
    first = info["current_epoch"]
    assert hybrid_rows(app, conv, first) == {ada.id: True, grace.id: True, alan.id: False}
    assert info["classic"] is False  # Alan has no ML-KEM key yet: nothing to gain
    assert alan.history(conv)["messages"][-1]["text"] == "before"
    alan.ok("PUT", "/api/v1/keys/kem", kem_body(alan))
    ada.keys.known.clear()
    assert ada.keys.load_keys(conv)["classic"] is True
    ada.say(conv, "after")
    info = ada.keys.load_keys(conv)
    assert info["current_epoch"] == first + 1 and info["classic"] is False
    assert set(hybrid_rows(app, conv, first + 1).values()) == {True}
    assert alan.history(conv)["messages"][-1]["text"] == "after"


def test_envelopes_with_a_kem_ciphertext_are_checked_for_shape(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    info = ada.keys.load_keys(general)
    epoch = info["current_epoch"] + 1
    made = {
        str(r["user_id"]): ada.keys._wrap(b"s" * 32, general, epoch, r["user_id"], 1)
        for r in info["recipients"]
    }
    made[str(grace.id)]["kem"] = "A" * 2000
    assert "could not be read" in ada.refused(
        "POST", f"/api/v1/conversations/{general}/epochs", {"epoch": epoch, "envelopes": made}
    )


def test_webhook_keys_are_hybrid_where_the_member_has_a_kem_key():
    alan = tc.Identity(ec.generate_private_key(ec.SECP256R1()), ec.generate_private_key(ec.SECP256R1()))
    grace = tc.Identity.generate()
    said = {"webhook": {"id": 1, "name": "CI"}, "content": "built", "embeds": []}
    members = {1: (1, alan.public_key, None), 2: (1, grace.public_key, grace.kem_key)}
    sealed, wrapped = webhook_crypto.seal(said, 3, 9, members)
    assert "kem" not in wrapped[1] and "kem" in wrapped[2]
    assert webhook_crypto.open_sealed(sealed, wrapped[1], 3, 9, 1, alan.ecdh) == said
    assert webhook_crypto.open_sealed(sealed, wrapped[2], 3, 9, 2, grace.ecdh, grace.kem) == said


def test_the_migration_adds_the_kem_columns(app):
    team(app, 1)
    columns = {
        "users": ["kem_key", "kem_sig"],
        "user_keys": ["kem_key", "kem_sig"],
        "conversation_keys": ["hybrid"],
    }
    with app.app_context():
        if db.engine.dialect.name != "sqlite":
            pytest.skip("drops columns the SQLite way")
        for table, names in columns.items():
            for name in names:
                db.session.execute(text(f"ALTER TABLE {table} DROP COLUMN {name}"))
        db.session.commit()
        migrate(app)
        for table, names in columns.items():
            assert set(names) <= {c["name"] for c in inspect(db.engine).get_columns(table)}


def test_an_envelope_without_its_kem_ciphertext_does_not_open():
    """A server that drops the ML-KEM half breaks the wrapper's signature."""
    alice, bob = tc.Identity.generate(), tc.Identity.generate()
    env = tc.wrap(b"s" * 32, 3, 1, 2, 1, bob.public_key, alice, 1, 1, bob.kem_key)
    stripped = {k: v for k, v in env.items() if k != "kem"}
    with pytest.raises(tc.Refused):
        tc.unwrap(stripped, 3, 1, 2, 1, bob, alice.signing_key)
    with pytest.raises(tc.Refused):
        tc.unwrap(env, 3, 1, 2, 1, tc.Identity(bob.ecdh, bob.signing), alice.signing_key)
    assert tc.unwrap(env, 3, 1, 2, 1, bob, alice.signing_key) == b"s" * 32
    with pytest.raises(ValueError):
        kem.decapsulate(bob.kem, tc.b64e(b"short"))
