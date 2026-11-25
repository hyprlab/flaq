"""Encryption at rest: the sealed format, the blind index, the column type."""

import os

import pytest
from cryptography.exceptions import InvalidTag
from sqlalchemy import text

from tack.crypto import MAX_WORD, NONCE, VERSION, Keyring, words
from tack.models import Message, db

from .core_support import team, upload

MASTER = bytes(range(32))


@pytest.fixture()
def ring():
    return Keyring(MASTER)


def test_round_trip_and_format(ring):
    sealed = ring.encrypt("hello, café".encode())
    assert sealed[:1] == VERSION and len(sealed) == 1 + NONCE + len("hello, café".encode()) + 16
    assert ring.decrypt(sealed).decode() == "hello, café"
    assert ring.encrypt(b"same") != ring.encrypt(b"same")  # a fresh nonce each time
    assert ring.decrypt(b"") == b""


def test_master_key_must_be_32_bytes():
    with pytest.raises(ValueError):
        Keyring(b"short")


def test_tampering_fails(ring):
    sealed = bytearray(ring.encrypt(b"secret"))
    sealed[-1] ^= 1
    with pytest.raises(InvalidTag):
        ring.decrypt(bytes(sealed))
    with pytest.raises(InvalidTag):
        Keyring(os.urandom(32)).decrypt(ring.encrypt(b"secret"))
    with pytest.raises(ValueError, match="version"):
        ring.decrypt(b"\x02" + ring.encrypt(b"secret")[1:])


def test_blind_tokens_are_stable_and_keyed(ring):
    assert ring.token("hello") == Keyring(MASTER).token("hello")
    assert ring.token("hello") != Keyring(os.urandom(32)).token("hello")
    assert len(ring.token("hello")) == 16


def test_index_tokens_cover_words_and_prefixes(ring):
    tokens = ring.index_tokens("Deploying the Café <@12> a")
    for term in ("deploying", "dep", "deploy", "deployin", "the", "cafe", "caf"):
        assert ring.token(term) in tokens, term
    for term in ("de", "12", "a", "th"):
        assert ring.token(term) not in tokens, term
    # A query word matches the index of a longer word by its prefix.
    assert set(ring.query_tokens("deplo CAFÉ")) <= tokens
    long = "x" * 40
    assert ring.query_tokens(long) == [ring.token("x" * MAX_WORD)]
    assert ring.token("x" * MAX_WORD) in ring.index_tokens(long)


def test_query_tokens_one_per_distinct_word(ring):
    assert ring.query_tokens("Hello hello a hi") == [ring.token("hello"), ring.token("hi")]
    assert words("<#3> naïve <!here>") == ["naive"]


def test_text_and_file_names_are_ciphertext_in_the_tables(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    f = upload(ada, "plans-for-world.txt")
    msg = ada.say(general, "the launch code is swordfish", file_ids=[f["id"]])
    with app.app_context():
        raw = db.session.execute(text("SELECT text FROM messages WHERE id = :id"), {"id": msg["id"]}).scalar()
        name = db.session.execute(text("SELECT name FROM files WHERE id = :id"), {"id": f["id"]}).scalar()
        for sealed in (bytes(raw), bytes(name)):
            assert sealed[:1] == VERSION
            assert b"swordfish" not in sealed and b"plans" not in sealed
        assert db.session.get(Message, msg["id"]).text == "the launch code is swordfish"
        tokens = db.session.execute(text("SELECT token FROM search_tokens")).scalars().all()
        assert tokens and not any("sword" in t for t in tokens)
