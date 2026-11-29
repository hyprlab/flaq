"""Flaq Connect's protocol (docs/CONNECT.md), as a reference: a server's id,
its signed record, admission and the control proof, byte for byte as
crates/flaq-proto does them. tools/proto-vectors.py holds the two to each
other. Built on tools/flaqcrypto.py's building blocks.
"""

import base64
import hashlib
import hmac
import json
import os
import re
from datetime import UTC, datetime, timedelta

import flaqcrypto as fc
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import ec

RECORD_LABEL = b"flaq/record|"
RECORD_MOST_BYTES = 4096
LONGEST = timedelta(hours=24)


def id_for(spki_der: bytes) -> str:
    return base64.b32encode(hashlib.sha256(spki_der).digest()[:16]).decode().rstrip("=").lower()


def _stamp(t: datetime) -> str:
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def make_record(
    key, seq: int, name: str, access: str = "invite", https=None, connect=(), now=None, life=LONGEST
):
    now = now or datetime.now(UTC)
    public = fc.spki(key.public_key())
    body = {
        "v": 1,
        "id": id_for(fc.b64d(public)),
        "key": public,
        "seq": seq,
        "issued_at": _stamp(now),
        "expires_at": _stamp(now + min(life, LONGEST)),
        "name": name,
        "access": access,
        "https": https,
        "connect": list(connect),
    }
    raw = json.dumps(body, separators=(",", ":"), ensure_ascii=False).encode()
    return {"body": fc.b64e(raw), "sig": fc.sign(key, RECORD_LABEL + raw)}


def _when(text: str) -> datetime:
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def open_record(record: dict, expect_id: str | None = None, min_seq: int = 0, now=None) -> dict:
    """The body, if the record checks out; otherwise fc.Refused."""
    now = now or datetime.now(UTC)
    raw = fc.b64d(record["body"])
    if len(raw) > RECORD_MOST_BYTES:
        raise fc.Refused("record too large")
    body = json.loads(raw)
    if body.get("v") != 1:
        raise fc.Refused("unknown record version")
    fc.verify(body["key"], RECORD_LABEL + raw, record["sig"])
    if id_for(fc.b64d(body["key"])) != body["id"]:
        raise fc.Refused("key and id differ")
    if expect_id is not None and body["id"] != expect_id:
        raise fc.Refused("another server's record")
    if body["seq"] < min_seq:
        raise fc.Refused("older than one already seen")
    issued, expires = _when(body["issued_at"]), _when(body["expires_at"])
    if expires <= now or expires - issued > LONGEST or issued > now + timedelta(minutes=10):
        raise fc.Refused("expired or out of date")
    return body


# ———— admission ————


def _proof(secret: bytes, server_id: str, eph: bytes, nonce: bytes) -> bytes:
    return hmac.new(secret, b"flaq/admit|" + server_id.encode() + eph + nonce, hashlib.sha256).digest()


def _admit_key(shared: bytes, server_id: str, nonce: str) -> bytes:
    return fc.hkdf(shared, f"flaq/admit|{server_id}|{nonce}")


def _ecdh(private, public_text: str) -> bytes:
    return private.exchange(ec.ECDH(), fc.load_public(public_text))


def ask(server_id: str, by: str = "public", secret: bytes | None = None, device: int | None = None):
    """(request, eph private key): what an app sends, and what opens the answer."""
    eph, nonce = ec.generate_private_key(ec.SECP256R1()), os.urandom(16)
    eph_spki = fc.spki(eph.public_key())
    request = {"id": server_id, "eph": eph_spki, "nonce": fc.b64e(nonce), "by": by}
    if device is not None:
        request["device"] = device
    if secret is not None:
        request["proof"] = fc.b64e(_proof(secret, server_id, fc.b64d(eph_spki), nonce))
    return request, eph


def proven(request: dict, secret: bytes | None) -> bool:
    if secret is None or "proof" not in request:
        return request["by"] == "public"
    want = _proof(secret, request["id"], fc.b64d(request["eph"]), fc.b64d(request["nonce"]))
    return request["by"] != "public" and hmac.compare_digest(want, fc.b64d(request["proof"]))


def seal_answer(server_key, request: dict, answer: dict) -> dict:
    key = _admit_key(_ecdh(server_key, request["eph"]), request["id"], request["nonce"])
    iv, ct = fc._gcm_seal(key, json.dumps(answer, separators=(",", ":")).encode(), b"flaq/admit")
    return {"iv": fc.b64e(iv), "ct": fc.b64e(ct)}


def open_answer(eph, server_key_text: str, request: dict, sealed: dict) -> dict:
    key = _admit_key(_ecdh(eph, server_key_text), request["id"], request["nonce"])
    return json.loads(fc._gcm_open(key, fc.b64d(sealed["iv"]), fc.b64d(sealed["ct"]), b"flaq/admit"))


# ———— the control proof ————


def control_proof(key, host: str, nonce: str) -> str:
    return fc.sign(key, b"flaq/control|" + host.encode() + fc.b64d(nonce))


def control_check(key_text: str, host: str, nonce: str, sig: str) -> None:
    fc.verify(key_text, b"flaq/control|" + host.encode() + fc.b64d(nonce), sig)


def pkcs8(key) -> str:
    return fc.b64e(
        key.private_bytes(
            serialization.Encoding.DER, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()
        )
    )


def load_pkcs8(text: str):
    return serialization.load_der_private_key(fc.b64d(text), password=None)


# ———— accounts across servers (docs/IDENTITY.md) ————

PASSPORT_LABEL = b"flaq/passport|"
NAME_RE = re.compile(r"[a-z0-9][a-z0-9._-]{0,39}")
LABEL_RE = re.compile(r"(?!-)[a-z0-9-]{1,63}(?<!-)")


def account_id(sign_spki: str) -> str:
    return id_for(fc.b64d(sign_spki))


def parse_handle(text: str) -> tuple[str, str]:
    """(name, home) of `@name@home`, or fc.Refused."""
    text = text.strip().removeprefix("@")
    name, _, home = text.partition("@")
    host, _, port = home.rpartition(":") if ":" in home else (home, "", "")
    ok_port = ":" not in home or (port.isdigit() and len(port) <= 5)
    ok_host = 0 < len(host) <= 253 and all(LABEL_RE.fullmatch(label) for label in host.split("."))
    if not (NAME_RE.fullmatch(name) and ok_host and ok_port):
        raise fc.Refused("malformed handle")
    return name, home


def issue_passport(
    home_key, handle: str, account: str, keys: dict, keys_version: int, now=None, life=LONGEST
):
    now = now or datetime.now(UTC)
    body = {
        "v": 1,
        "handle": handle,
        "account": account,
        "keys": {"ecdh": keys["ecdh"], "sign": keys["sign"]},
        "keys_version": keys_version,
        "issued_at": _stamp(now),
        "expires_at": _stamp(now + min(life, LONGEST)),
    }
    raw = json.dumps(body, separators=(",", ":"), ensure_ascii=False).encode()
    return {"body": fc.b64e(raw), "sig": fc.sign(home_key, PASSPORT_LABEL + raw)}


def open_passport(passport: dict, home_key: str, now=None) -> dict:
    """The body, if the home signed it and it is current; otherwise fc.Refused."""
    now = now or datetime.now(UTC)
    raw = fc.b64d(passport["body"])
    if len(raw) > RECORD_MOST_BYTES:
        raise fc.Refused("passport too large")
    fc.verify(home_key, PASSPORT_LABEL + raw, passport["sig"])
    body = json.loads(raw)
    if body.get("v") != 1:
        raise fc.Refused("unknown passport version")
    parse_handle(body["handle"])
    if not re.fullmatch(r"[a-z2-7]{26}", body["account"]):
        raise fc.Refused("malformed account id")
    fc.load_public(body["keys"]["ecdh"]), fc.load_public(body["keys"]["sign"])
    issued, expires = _when(body["issued_at"]), _when(body["expires_at"])
    if expires <= now or expires - issued > LONGEST or issued > now + timedelta(minutes=10):
        raise fc.Refused("expired or out of date")
    return body


def join_proof(sign_key, server_id: str, nonce: str) -> str:
    return fc.sign(sign_key, b"flaq/join|" + server_id.encode() + fc.b64d(nonce))


def join_check(sign_spki: str, server_id: str, nonce: str, sig: str) -> None:
    fc.verify(sign_spki, b"flaq/join|" + server_id.encode() + fc.b64d(nonce), sig)


def move_proof(sign_key, account: str, handle: str) -> str:
    return fc.sign(sign_key, b"flaq/move|" + account.encode() + handle.encode())


def move_check(sign_spki: str, account: str, handle: str, sig: str) -> None:
    fc.verify(sign_spki, b"flaq/move|" + account.encode() + handle.encode(), sig)


def seal_servers(listk: bytes, account: str, plain: bytes) -> str:
    nonce, ct = fc._gcm_seal(listk, plain, f"flaq/servers|{account}".encode())
    return fc.b64e(nonce + ct)


def open_servers(listk: bytes, account: str, sealed: str) -> bytes:
    raw = fc.b64d(sealed)
    return fc._gcm_open(listk, raw[:12], raw[12:], f"flaq/servers|{account}".encode())
