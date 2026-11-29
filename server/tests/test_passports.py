"""The account formats (passports.py): handles, passports and the proofs,
and everything malformed they refuse. tools/proto-vectors.py holds them to
crates/flaq-proto both ways; these are the edges."""

import json
from datetime import UTC, datetime, timedelta

import pytest
from cryptography.hazmat.primitives.asymmetric import ec

from flaq import passports as p

NOW = datetime(2026, 12, 1, 10, 0, tzinfo=UTC)


def key():
    return ec.generate_private_key(ec.SECP256R1())


@pytest.fixture()
def made():
    home, sign = key(), key()
    keys = {"ecdh": p.spki(key().public_key()), "sign": p.spki(sign.public_key())}
    account = p.account_id(keys["sign"])
    passport = p.issue(home, "@ana@home.example", account, keys, 1, now=NOW)
    return home, sign, keys, account, passport


@pytest.mark.parametrize("text", ["@ana@home.example", "ana@home.example", " @a.b-c_d@x.dev:8105 "])
def test_handles(text):
    assert p.parse_handle(text)[0] in ("ana", "a.b-c_d")


NOT_HANDLES = ["ana", "@Ana@x.dev", "@.ana@x.dev", "@ana@", "@ana@-x.dev", "@ana@x.dev:", "@ana@x.dev:123456"]


@pytest.mark.parametrize("text", NOT_HANDLES)
def test_what_is_not_a_handle(text):
    with pytest.raises(p.Refused):
        p.parse_handle(text)


def test_a_passport_opens_with_its_homes_key_only(made):
    home, _, keys, account, passport = made
    body = p.open_passport(passport, p.spki(home.public_key()), now=NOW)
    assert (body["account"], body["keys"]) == (account, keys)
    with pytest.raises(p.Refused):
        p.open_passport(passport, p.spki(key().public_key()), now=NOW)


def resigned(home, body: dict) -> dict:
    raw = json.dumps(body, separators=(",", ":")).encode()
    return {"body": p.b64e(raw), "sig": p.sign(home, p.LABEL + raw)}


@pytest.mark.parametrize(
    "change",
    [
        {"v": 2},
        {"account": "NOT-AN-ID"},
        {"handle": "nobody"},
        {"keys": {"ecdh": "AAAA", "sign": "AAAA"}},
        {"keys_version": "1"},
        {"issued_at": "yesterday"},
        {"expires_at": "2026-12-03T10:00:00Z"},
        {"issued_at": "2026-12-01T11:00:00Z"},
    ],
)
def test_a_passport_signed_by_its_home_must_still_be_well_formed_and_current(made, change):
    home, _, _, _, passport = made
    body = json.loads(p.b64d(passport["body"])) | change
    with pytest.raises(p.Refused):
        p.open_passport(resigned(home, body), p.spki(home.public_key()), now=NOW)


@pytest.mark.parametrize("passport", [None, {"body": 1, "sig": "x"}, {"body": "!!!", "sig": "x"}])
def test_what_is_not_a_passport(made, passport):
    home = made[0]
    with pytest.raises(p.Refused):
        p.open_passport(passport, p.spki(home.public_key()), now=NOW)


def test_too_large_or_not_json(made):
    home = made[0]
    big = {"body": p.b64e(b"x" * (p.MOST_BYTES + 1)), "sig": "x"}
    with pytest.raises(p.Refused, match="too large"):
        p.open_passport(big, p.spki(home.public_key()), now=NOW)
    raw = b"not json"
    with pytest.raises(p.Refused):
        p.open_passport(
            {"body": p.b64e(raw), "sig": p.sign(home, p.LABEL + raw)}, p.spki(home.public_key()), now=NOW
        )


def test_late_passports_are_refused(made):
    home, *_, passport = made
    with pytest.raises(p.Refused, match="expired"):
        p.open_passport(passport, p.spki(home.public_key()), now=NOW + timedelta(days=2))


def test_proofs_name_what_they_are_for(made):
    _, sign, keys, account, _ = made
    nonce = p.b64e(b"n" * 16)
    p.join_check(keys["sign"], "server", nonce, p.join_proof(sign, "server", nonce))
    with pytest.raises(p.Refused):
        p.join_check(keys["sign"], "other", nonce, p.join_proof(sign, "server", nonce))
    moved = p.move_proof(sign, account, "@ana@new.example")
    p.move_check(keys["sign"], account, "@ana@new.example", moved)
    with pytest.raises(p.Refused):
        p.move_check(keys["sign"], account, "@ana@evil.example", moved)
    with pytest.raises(p.Refused):
        p.verify(keys["sign"], b"x", "c2hvcnQ")


def test_keys_must_be_p256():
    other = ec.generate_private_key(ec.SECP384R1())
    with pytest.raises(p.Refused):
        p.load_public(p.spki(other.public_key()))
    with pytest.raises(p.Refused):
        p.load_public(p.b64e(b"not a key"))
