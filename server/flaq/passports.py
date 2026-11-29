"""Accounts across servers (docs/IDENTITY.md): an account's id and handle,
the passport a home signs, and the proofs an account's signing key makes.
Byte for byte as crates/flaq-proto's account.rs; tools/proto-vectors.py
holds the two to each other. Plain Python and `cryptography`, nothing of
Flask, so the tools load this file as it is.
"""

import base64
import hashlib
import json
import re
from datetime import UTC, datetime, timedelta

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import decode_dss_signature, encode_dss_signature

LONGEST = timedelta(hours=24)
MOST_BYTES = 4096
LABEL = b"flaq/passport|"
NAME_RE = re.compile(r"[a-z0-9][a-z0-9._-]{0,39}")
HOST_LABEL_RE = re.compile(r"(?!-)[a-z0-9-]{1,63}(?<!-)")
ID_RE = re.compile(r"[a-z2-7]{26}")


class Refused(Exception):
    """A passport or a proof that doesn't check out."""


def b64e(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def b64d(text: str) -> bytes:
    try:
        return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    except (ValueError, TypeError) as err:
        raise Refused("not base64url") from err


def spki(public) -> str:
    return b64e(
        public.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
    )


def load_public(text: str):
    try:
        key = serialization.load_der_public_key(b64d(text))
    except ValueError as err:
        raise Refused("not a public key") from err
    if not isinstance(key, ec.EllipticCurvePublicKey) or key.curve.name != "secp256r1":
        raise Refused("not a P-256 key")
    return key


def sign(private, data: bytes) -> str:
    r, s = decode_dss_signature(private.sign(data, ec.ECDSA(hashes.SHA256())))
    return b64e(r.to_bytes(32, "big") + s.to_bytes(32, "big"))


def verify(public_text: str, data: bytes, sig: str) -> None:
    raw = b64d(sig)
    if len(raw) != 64:
        raise Refused("bad signature")
    der = encode_dss_signature(int.from_bytes(raw[:32], "big"), int.from_bytes(raw[32:], "big"))
    try:
        load_public(public_text).verify(der, data, ec.ECDSA(hashes.SHA256()))
    except InvalidSignature as err:
        raise Refused("bad signature") from err


def id_for(spki_der: bytes) -> str:
    return base64.b32encode(hashlib.sha256(spki_der).digest()[:16]).decode().rstrip("=").lower()


def account_id(sign_spki: str) -> str:
    """The account's permanent id, from its first signing key."""
    return id_for(b64d(sign_spki))


def home_ok(home: str) -> bool:
    host, _, port = home.rpartition(":") if ":" in home else (home, "", "")
    port_ok = ":" not in home or (port.isdigit() and len(port) <= 5)
    return port_ok and 0 < len(host) <= 253 and all(HOST_LABEL_RE.fullmatch(p) for p in host.split("."))


def parse_handle(text: str) -> tuple[str, str]:
    """(name, home) of `@name@home`, or Refused."""
    name, _, home = str(text).strip().removeprefix("@").partition("@")
    if not (NAME_RE.fullmatch(name) and home_ok(home)):
        raise Refused("malformed handle")
    return name, home


def _stamp(t: datetime) -> str:
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def _when(text: str) -> datetime:
    try:
        return datetime.fromisoformat(str(text).replace("Z", "+00:00"))
    except ValueError as err:
        raise Refused("malformed time") from err


def issue(home_key, handle: str, account: str, keys: dict, keys_version: int, now=None, life=LONGEST) -> dict:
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
    return {"body": b64e(raw), "sig": sign(home_key, LABEL + raw)}


def open_passport(passport, home_key: str, now=None) -> dict:
    """The body, if the home holding `home_key` signed it and it is current."""
    if not isinstance(passport, dict) or not all(isinstance(passport.get(k), str) for k in ("body", "sig")):
        raise Refused("malformed passport")
    now = now or datetime.now(UTC)
    raw = b64d(passport["body"])
    if len(raw) > MOST_BYTES:
        raise Refused("passport too large")
    verify(home_key, LABEL + raw, passport["sig"])
    try:
        body = json.loads(raw)
        keys = body["keys"]
        parse_handle(body["handle"])
        load_public(keys["ecdh"]), load_public(keys["sign"])
        fine = body["v"] == 1 and ID_RE.fullmatch(body["account"]) and isinstance(body["keys_version"], int)
    except (ValueError, KeyError, TypeError) as err:
        raise Refused("malformed passport") from err
    if not fine:
        raise Refused("malformed passport")
    issued, expires = _when(body["issued_at"]), _when(body["expires_at"])
    if expires <= now or expires - issued > LONGEST or issued > now + timedelta(minutes=10):
        raise Refused("expired or out of date")
    return body


def join_proof(sign_key, server_id: str, nonce: str) -> str:
    return sign(sign_key, b"flaq/join|" + server_id.encode() + b64d(nonce))


def join_check(sign_spki: str, server_id: str, nonce: str, sig: str) -> None:
    verify(sign_spki, b"flaq/join|" + server_id.encode() + b64d(nonce), sig)


def move_proof(sign_key, account: str, handle: str) -> str:
    return sign(sign_key, b"flaq/move|" + account.encode() + handle.encode())


def move_check(sign_spki: str, account: str, handle: str, sig: str) -> None:
    verify(sign_spki, b"flaq/move|" + account.encode() + handle.encode(), sig)
