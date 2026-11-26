"""The reference implementation (tools/tackcrypto.py) the tests and the load
tool act as apps with, checked against docs/ENCRYPTION.md, and what the
server's tables hold once apps have used it: ciphertext only."""

import json

import pytest
from sqlalchemy import text

from tack.models import Message, db

from .core_support import team, upload
from .e2e_client import tc

SECRET = bytes(range(32))


@pytest.fixture()
def pair():
    return tc.Identity.generate(), tc.Identity.generate()


def test_a_message_round_trip_and_its_cipher(pair):
    alice, _ = pair
    cipher = tc.seal({"text": "hello, café"}, SECRET, 3, 1, 7, alice, 2)
    assert set(cipher) == {"v", "epoch", "kv", "iv", "ct", "sig"} and (cipher["v"], cipher["kv"]) == (1, 2)
    assert len(tc.b64d(cipher["iv"])) == 12 and len(tc.b64d(cipher["sig"])) == 64
    assert tc.open_message(cipher, SECRET, 3, 7, alice.signing_key) == {"text": "hello, café"}
    assert (
        tc.seal({"t": 1}, SECRET, 3, 1, 7, alice, 2)["ct"]
        != tc.seal({"t": 1}, SECRET, 3, 1, 7, alice, 2)["ct"]
    )


def test_a_message_moved_or_forged_does_not_open(pair):
    alice, mallory = pair
    cipher = tc.seal({"text": "secret"}, SECRET, 3, 1, 7, alice, 2)
    with pytest.raises(tc.Refused):  # claimed to be from someone else
        tc.open_message(cipher, SECRET, 3, 8, alice.signing_key)
    with pytest.raises(tc.Refused):  # moved to another conversation
        tc.open_message(cipher, SECRET, 4, 7, alice.signing_key)
    with pytest.raises(tc.Refused):  # signed by another key
        tc.open_message(cipher, SECRET, 3, 7, mallory.signing_key)
    tampered = dict(cipher, ct=tc.b64e(tc.b64d(cipher["ct"])[:-1] + b"\0"))
    with pytest.raises(tc.Refused):
        tc.open_message(tampered, SECRET, 3, 7, alice.signing_key)
    resigned = dict(cipher, sig=tc.sign(alice.signing, b"other bytes"))
    with pytest.raises(tc.Refused):
        tc.open_message(resigned, SECRET, 3, 7, alice.signing_key)


def test_an_envelope_opens_only_for_its_recipient(pair):
    alice, bob = pair
    env = tc.wrap(SECRET, 3, 1, 8, 1, bob.public_key, alice, 7, 2)
    assert (env["by"], env["kv"]) == (7, 2)
    assert tc.unwrap(env, 3, 1, 8, 1, bob, alice.signing_key) == SECRET
    with pytest.raises(tc.Refused):  # bob's next identity version: another label
        tc.unwrap(env, 3, 1, 8, 2, bob, alice.signing_key)
    with pytest.raises(tc.Refused):  # someone else can't open it
        tc.unwrap(env, 3, 1, 8, 1, alice, alice.signing_key)
    with pytest.raises(tc.Refused):  # a wrapper who didn't sign it
        tc.unwrap(dict(env, by=9), 3, 1, 8, 1, bob, alice.signing_key)


def test_the_backup_opens_only_with_its_key_and_account(pair):
    alice, _ = pair
    auth, backupk = tc.derive("password1", b"s" * 16, 1000)
    assert len(auth) == 43 and auth != tc.derive("password2", b"s" * 16, 1000)[0]
    backup = alice.backup(backupk, 7)
    assert tc.Identity.from_backup(backup, backupk, 7).public_key == alice.public_key
    with pytest.raises(tc.Refused):
        tc.Identity.from_backup(backup, backupk, 8)
    with pytest.raises(tc.Refused):
        tc.Identity.from_backup(backup, tc.derive("password2", b"s" * 16, 1000)[1], 7)


def test_files_are_sealed_in_chunks():
    key = tc.new_secret()
    data = bytes(range(256)) * 600  # three chunks
    blob = tc.seal_file(data, key)
    assert blob[:6] == tc.FILE_MAGIC and len(blob) == 6 + 8 + len(data) + 3 * 16
    assert tc.open_file(blob, key) == data
    assert tc.open_file(tc.seal_file(b"", key), key) == b""
    with pytest.raises(tc.Refused):  # a chunk dropped from the end
        tc.open_file(blob[: -(len(data) % tc.CHUNK + 16)], key)
    with pytest.raises(tc.Refused):
        tc.open_file(b"NOTTACK" + blob[7:], key)


def test_index_tokens_cover_words_and_prefixes():
    key = tc.keys_for(SECRET, 3, 1)[1]
    tokens = set(tc.index_tokens("Deploying the Café <@12> a", key))
    for term in ("deploying", "dep", "deploy", "deployin", "the", "cafe", "caf"):
        assert tc._token(key, term) in tokens, term
    for term in ("de", "12", "a", "th"):
        assert tc._token(key, term) not in tokens, term
    assert all(len(t) == 16 for t in tokens)
    assert set(tc.query_tokens("deplo CAFÉ", key)) <= tokens
    assert tc.query_tokens("x" * 40, key) == [tc._token(key, "x" * tc.MAX_WORD)]
    assert tc.query_tokens("Hello hello a hi", key) == [tc._token(key, "hello"), tc._token(key, "hi")]
    assert tc.words("<#3> naïve <!here>") == ["naive"]
    # Each epoch hashes differently, so tokens can't be matched across them.
    assert tc.index_tokens("cafe", key) != tc.index_tokens("cafe", tc.keys_for(SECRET, 3, 2)[1])


def test_the_tables_hold_only_ciphertext(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    f = upload(ada, "plans-for-world.txt", b"the plans themselves")
    msg = ada.say(general, "the launch code is swordfish", files=[f])
    assert msg["text"] == "the launch code is swordfish"
    with app.app_context():
        row = db.session.execute(text("SELECT * FROM messages WHERE id = :id"), {"id": msg["id"]}).mappings()
        stored = json.dumps({k: str(v) for k, v in row.one().items()})
        assert "swordfish" not in stored and "plans" not in stored
        files = db.session.execute(text("SELECT * FROM files")).mappings().all()
        assert "plans" not in json.dumps([{k: str(v) for k, v in r.items()} for r in files])
        tokens = db.session.execute(text("SELECT token FROM search_tokens")).scalars().all()
        assert tokens and not any("sword" in t for t in tokens)
        assert db.session.get(Message, msg["id"]).text in ("", None)
