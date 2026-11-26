"""The reference implementation of Tack's end-to-end encryption.

docs/ENCRYPTION.md is the specification; this follows it line by line, with
the `cryptography` package only, so that the web client, the tests and the
desktop and phone apps can all be checked against one implementation. The
tests use it to act as real clients, and tools/loadtest.py to post real
ciphertext.

    secret = new_secret()
    env = wrap(secret, 3, 1, bob_id, bob_version, bob_public, alice, alice_id, alice_version)
    cipher = seal({"text": "hi"}, secret, 3, 1, alice_id, alice, alice_version)
"""

import base64
import hashlib
import hmac
import json
import os
import re
import struct
import unicodedata
from dataclasses import dataclass

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import decode_dss_signature, encode_dss_signature
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

CHUNK = 65536
FILE_MAGIC = b"TACKE1"
MIN_PREFIX = 3
MAX_WORD = 24
MAX_TOKENS = 400
MARKUP_RE = re.compile(r"<[@#!][^>]*>")
WORD_RE = re.compile(r"[^\W_]+")


class Refused(Exception):
    """A signature or a ciphertext that doesn't check out."""


# ———— encoding and derivation ————


def b64e(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def b64d(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def hkdf(ikm: bytes, info: str, length: int = 32) -> bytes:
    return HKDF(algorithm=hashes.SHA256(), length=length, salt=None, info=info.encode()).derive(ikm)


def derive(password: str, salt: bytes, iterations: int) -> tuple[str, bytes]:
    """(auth, backupk): the sign-in secret as sent, and the backup key."""
    master = hashlib.pbkdf2_hmac("sha256", password.encode(), salt, iterations, 32)
    return b64e(hkdf(master, "tack/auth")), hkdf(master, "tack/backup")


def _gcm_seal(key: bytes, plain: bytes, aad: bytes) -> tuple[bytes, bytes]:
    nonce = os.urandom(12)
    return nonce, AESGCM(key).encrypt(nonce, plain, aad)


def _gcm_open(key: bytes, nonce: bytes, ct: bytes, aad: bytes) -> bytes:
    try:
        return AESGCM(key).decrypt(nonce, ct, aad)
    except Exception as err:
        raise Refused("ciphertext does not open") from err


# ———— keys and signatures ————


def spki(public) -> str:
    return b64e(
        public.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
    )


def load_public(text: str):
    return serialization.load_der_public_key(b64d(text))


def sign(private, data: bytes) -> str:
    r, s = decode_dss_signature(private.sign(data, ec.ECDSA(hashes.SHA256())))
    return b64e(r.to_bytes(32, "big") + s.to_bytes(32, "big"))


def verify(public_text: str, data: bytes, sig: str) -> None:
    raw = b64d(sig)
    if len(raw) != 64:
        raise Refused("bad signature length")
    der = encode_dss_signature(int.from_bytes(raw[:32], "big"), int.from_bytes(raw[32:], "big"))
    try:
        load_public(public_text).verify(der, data, ec.ECDSA(hashes.SHA256()))
    except InvalidSignature as err:
        raise Refused("bad signature") from err


@dataclass
class Identity:
    """A person's two key pairs."""

    ecdh: ec.EllipticCurvePrivateKey
    signing: ec.EllipticCurvePrivateKey

    @classmethod
    def generate(cls) -> "Identity":
        return cls(ec.generate_private_key(ec.SECP256R1()), ec.generate_private_key(ec.SECP256R1()))

    @property
    def public_key(self) -> str:
        return spki(self.ecdh.public_key())

    @property
    def signing_key(self) -> str:
        return spki(self.signing.public_key())

    def backup(self, backupk: bytes, user_id: int) -> str:
        pkcs8 = {
            name: b64e(
                key.private_bytes(
                    serialization.Encoding.DER,
                    serialization.PrivateFormat.PKCS8,
                    serialization.NoEncryption(),
                )
            )
            for name, key in (("ecdh", self.ecdh), ("sign", self.signing))
        }
        nonce, ct = _gcm_seal(backupk, json.dumps(pkcs8).encode(), f"tack/backup|{user_id}".encode())
        return b64e(nonce + ct)

    @classmethod
    def from_backup(cls, backup: str, backupk: bytes, user_id: int) -> "Identity":
        raw = b64d(backup)
        keys = json.loads(_gcm_open(backupk, raw[:12], raw[12:], f"tack/backup|{user_id}".encode()))
        load = serialization.load_der_private_key
        return cls(load(b64d(keys["ecdh"]), None), load(b64d(keys["sign"]), None))


# ———— envelopes ————


def new_secret() -> bytes:
    return os.urandom(32)


def _wrap_label(conv_id: int, epoch: int, recipient_id: int, version: int) -> str:
    return f"tack/wrap|{conv_id}|{epoch}|{recipient_id}|{version}"


def _signed_wrap(label: str, by: int, kv: int, eph: bytes, nonce: bytes, ct: bytes) -> bytes:
    return label.encode() + f"|{by}|{kv}".encode() + eph + nonce + ct


def wrap(
    secret, conv_id, epoch, recipient_id, version, recipient_public, wrapper: Identity, wrapper_id, wrapper_kv
) -> dict:
    eph = ec.generate_private_key(ec.SECP256R1())
    label = _wrap_label(conv_id, epoch, recipient_id, version)
    kek = hkdf(eph.exchange(ec.ECDH(), load_public(recipient_public)), label)
    nonce, ct = _gcm_seal(kek, secret, label.encode())
    eph_spki = spki(eph.public_key())
    sig = sign(wrapper.signing, _signed_wrap(label, wrapper_id, wrapper_kv, b64d(eph_spki), nonce, ct))
    return {
        "eph": eph_spki,
        "iv": b64e(nonce),
        "ct": b64e(ct),
        "by": wrapper_id,
        "kv": wrapper_kv,
        "rv": version,
        "sig": sig,
    }


def unwrap(env: dict, conv_id, epoch, me_id, version, me: Identity, wrapper_signing_key: str) -> bytes:
    """wrapper_signing_key: the signing key of identity env["kv"] of env["by"]."""
    label = _wrap_label(conv_id, epoch, me_id, version)
    nonce, ct = b64d(env["iv"]), b64d(env["ct"])
    verify(
        wrapper_signing_key,
        _signed_wrap(label, env["by"], env["kv"], b64d(env["eph"]), nonce, ct),
        env["sig"],
    )
    kek = hkdf(me.ecdh.exchange(ec.ECDH(), load_public(env["eph"])), label)
    return _gcm_open(kek, nonce, ct, label.encode())


# ———— messages ————


def keys_for(secret: bytes, conv_id: int, epoch: int) -> tuple[bytes, bytes]:
    """(msgkey, searchkey) of an epoch."""
    return hkdf(secret, f"tack/msg|{conv_id}|{epoch}"), hkdf(secret, f"tack/search|{conv_id}|{epoch}")


def seal(
    payload: dict, secret: bytes, conv_id: int, epoch: int, sender_id: int, sender: Identity, sender_kv: int
) -> dict:
    aad = f"tack/msg|{conv_id}|{epoch}|{sender_id}|{sender_kv}".encode()
    nonce, ct = _gcm_seal(keys_for(secret, conv_id, epoch)[0], json.dumps(payload).encode(), aad)
    sig = sign(sender.signing, aad + nonce + ct)
    return {"v": 1, "epoch": epoch, "kv": sender_kv, "iv": b64e(nonce), "ct": b64e(ct), "sig": sig}


def open_message(cipher: dict, secret: bytes, conv_id: int, sender_id: int, sender_signing_key: str) -> dict:
    """sender_signing_key: the signing key of identity cipher["kv"] of the sender."""
    epoch = cipher["epoch"]
    aad = f"tack/msg|{conv_id}|{epoch}|{sender_id}|{cipher['kv']}".encode()
    nonce, ct = b64d(cipher["iv"]), b64d(cipher["ct"])
    verify(sender_signing_key, aad + nonce + ct, cipher["sig"])
    return json.loads(_gcm_open(keys_for(secret, conv_id, epoch)[0], nonce, ct, aad))


# ———— search ————


def words(text: str) -> list[str]:
    plain = unicodedata.normalize("NFKD", MARKUP_RE.sub(" ", text).lower())
    plain = "".join(c for c in plain if not unicodedata.combining(c))
    return WORD_RE.findall(plain)


def _token(searchkey: bytes, term: str) -> str:
    return hmac.new(searchkey, term.encode(), hashlib.sha256).hexdigest()[:16]


def index_tokens(text: str, searchkey: bytes) -> list[str]:
    terms: set[str] = set()
    for word in words(text):
        word = word[:MAX_WORD]
        if len(word) < 2:
            continue
        terms.add(word)
        terms.update(word[:n] for n in range(MIN_PREFIX, len(word)))
        if len(terms) >= MAX_TOKENS:
            break
    return sorted(_token(searchkey, t) for t in terms)


def query_tokens(query: str, searchkey: bytes) -> list[str]:
    return [_token(searchkey, w[:MAX_WORD]) for w in dict.fromkeys(words(query)) if len(w) >= 2]


# ———— files ————


def seal_file(data: bytes, filekey: bytes) -> bytes:
    prefix, out = os.urandom(8), [FILE_MAGIC]
    count = max(1, -(-len(data) // CHUNK))
    out.append(prefix)
    for i in range(count):
        aad = struct.pack(">I?", i, i == count - 1)
        out.append(
            AESGCM(filekey).encrypt(prefix + struct.pack(">I", i), data[i * CHUNK : (i + 1) * CHUNK], aad)
        )
    return b"".join(out)


def open_file(blob: bytes, filekey: bytes) -> bytes:
    if blob[:6] != FILE_MAGIC:
        raise Refused("not a Tack file")
    prefix, body, out = blob[6:14], blob[14:], []
    sealed = CHUNK + 16
    count = max(1, -(-len(body) // sealed))
    for i in range(count):
        aad = struct.pack(">I?", i, i == count - 1)
        out.append(
            _gcm_open(filekey, prefix + struct.pack(">I", i), body[i * sealed : (i + 1) * sealed], aad)
        )
    return b"".join(out)


# ———— trust ————


def _safety_half(user_id: int, public_key: str, signing_key: str) -> list[str]:
    digest = hashlib.sha256(
        f"tack/safety|{user_id}|".encode() + b64d(public_key) + b64d(signing_key)
    ).digest()
    return [f"{int.from_bytes(digest[5 * i : 5 * i + 5], 'big') % 100000:05d}" for i in range(6)]


def safety_code(a: tuple[int, str, str], b: tuple[int, str, str]) -> list[str]:
    """Two people's security code: twelve groups of five digits, the lower
    user id's half first. Each argument is (user id, ecdh SPKI, signing SPKI)."""
    first, second = sorted([a, b], key=lambda p: p[0])
    return _safety_half(*first) + _safety_half(*second)
