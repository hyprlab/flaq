"""A webhook's message, sealed the moment it arrives (docs/ENCRYPTION.md#webhooks),
byte for byte as crates/flaq-core's webhook.rs. Plain Python and
`cryptography`, nothing of Flask, so tools/flaqcrypto.py loads this file as
it is and the reference is this copy.

The text is sealed under a fresh key; the key is wrapped for each member
with an identity, as an epoch's secret is, hybrid where the member has an
ML-KEM key, but unsigned: the server is the only one vouching for a
webhook's words until a member's app seals them again as a message of its
own.
"""

import base64
import json
import os

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, mlkem
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF


def _e(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def _d(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def _kek(private, public, label: str, kss: bytes = b"") -> bytes:
    shared = private.exchange(ec.ECDH(), public) + kss
    return HKDF(algorithm=hashes.SHA256(), length=32, salt=None, info=label.encode()).derive(shared)


def label(conv_id: int, msg_id: int) -> str:
    return f"flaq/webhook|{conv_id}|{msg_id}"


def key_label(conv_id: int, msg_id: int, user_id: int, version: int) -> str:
    return f"{label(conv_id, msg_id)}|{user_id}|{version}"


def _wrap(key: bytes, there: str, version: int, public_key: str, kem_key: str | None) -> dict:
    """`key` for one member, under both their keys where they have two."""
    kss, kct = mlkem.MLKEM768PublicKey.from_public_bytes(_d(kem_key)).encapsulate() if kem_key else (b"", b"")
    eph, iv = ec.generate_private_key(ec.SECP256R1()), os.urandom(12)
    kek = _kek(eph, serialization.load_der_public_key(_d(public_key)), there, kss)
    eph_spki = eph.public_key().public_bytes(
        serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo
    )
    wrapped = {
        "eph": _e(eph_spki),
        "iv": _e(iv),
        "ct": _e(AESGCM(kek).encrypt(iv, key, there.encode())),
        "rv": version,
    }
    return {**wrapped, "kem": _e(kct)} if kct else wrapped


def seal(said: dict, conv_id: int, msg_id: int, members: dict[int, tuple]) -> tuple[dict, dict]:
    """(sealed, {user id: wrapped key}) for `members`, {user id: (keys_version,
    ECDH public key in SPKI, ML-KEM public key or None)}. The key itself is
    kept nowhere."""
    key, nonce = os.urandom(32), os.urandom(12)
    ct = AESGCM(key).encrypt(nonce, json.dumps(said).encode(), label(conv_id, msg_id).encode())
    wrapped = {
        user_id: _wrap(key, key_label(conv_id, msg_id, user_id, version), version, public_key, kem_key)
        for user_id, (version, public_key, kem_key) in members.items()
    }
    return {"iv": _e(nonce), "ct": _e(ct)}, wrapped


def open_sealed(
    sealed: dict, wrapped: dict, conv_id: int, msg_id: int, me_id: int, ecdh_private, kem_private=None
) -> dict:
    """What a member's app does: the key unwrapped, then the words opened."""
    there = key_label(conv_id, msg_id, me_id, wrapped["rv"])
    kss = kem_private.decapsulate(_d(wrapped["kem"])) if "kem" in wrapped else b""
    kek = _kek(ecdh_private, serialization.load_der_public_key(_d(wrapped["eph"])), there, kss)
    key = AESGCM(kek).decrypt(_d(wrapped["iv"]), _d(wrapped["ct"]), there.encode())
    plain = AESGCM(key).decrypt(_d(sealed["iv"]), _d(sealed["ct"]), label(conv_id, msg_id).encode())
    return json.loads(plain)
