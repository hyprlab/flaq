"""The reference implementation of Flaq's end-to-end encryption.

docs/ENCRYPTION.md is the specification; this follows it line by line, with
the `cryptography` package only, so that the web client, the tests and the
desktop and phone apps can all be checked against one implementation. The
tests use it to act as real clients, and tools/loadtest.py to post real
ciphertext.

    secret = new_secret()
    env = wrap(secret, 3, 1, bob_id, bob_version, bob_public, alice, alice_id, alice_version)
    cipher = seal({"text": "hi"}, secret, 3, 1, alice_id, alice, alice_version)
"""

import hashlib
import json
import os
import struct
from dataclasses import dataclass

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from flaqserver import server_module  # noqa: E402

# The encodings and signatures every format shares, from the server's copy.
passports = server_module("passports")
Refused, account_id, b64d, b64e = passports.Refused, passports.account_id, passports.b64d, passports.b64e
load_public, sign, spki, verify = passports.load_public, passports.sign, passports.spki, passports.verify
# Search's blind index, which needs nothing above (flaqsearch.py).
from flaqsearch import MAX_WORD, _token, index_tokens, query_tokens, words  # noqa: E402, F401

# ML-KEM-768, the quantum-safe half of every key exchange: the server's copy.
kem = server_module("kem")
# A webhook's message, sealed by the server as it arrives: the server's copy.
webhooks = server_module("webhook_crypto")
seal_webhook, open_webhook = webhooks.seal, webhooks.open_sealed

CHUNK = 65536
FILE_MAGIC = b"FLAQE1"


# ———— encoding and derivation ————


def hkdf(ikm: bytes, info: str, length: int = 32) -> bytes:
    return HKDF(algorithm=hashes.SHA256(), length=length, salt=None, info=info.encode()).derive(ikm)


def derive(password: str, salt: bytes, iterations: int) -> tuple[str, bytes]:
    """(auth, backupk): the sign-in secret as sent, and the backup key."""
    master = hashlib.pbkdf2_hmac("sha256", password.encode(), salt, iterations, 32)
    return b64e(hkdf(master, "flaq/auth")), hkdf(master, "flaq/backup")


def list_key(password: str, salt: bytes, iterations: int) -> bytes:
    """listk, which seals the list of an account's servers (docs/IDENTITY.md)."""
    return hkdf(hashlib.pbkdf2_hmac("sha256", password.encode(), salt, iterations, 32), "flaq/servers")


def _gcm_seal(key: bytes, plain: bytes, aad: bytes) -> tuple[bytes, bytes]:
    nonce = os.urandom(12)
    return nonce, AESGCM(key).encrypt(nonce, plain, aad)


def _gcm_open(key: bytes, nonce: bytes, ct: bytes, aad: bytes) -> bytes:
    try:
        return AESGCM(key).decrypt(nonce, ct, aad)
    except Exception as err:
        raise Refused("ciphertext does not open") from err


# ———— keys and signatures ————


@dataclass
class Identity:
    """A person's key pairs: ECDH and ML-KEM for receiving keys, ECDSA for
    signing. `kem_seed` is None for an identity made before ML-KEM."""

    ecdh: ec.EllipticCurvePrivateKey
    signing: ec.EllipticCurvePrivateKey
    kem_seed: bytes | None = None

    @classmethod
    def generate(cls) -> "Identity":
        return cls(
            ec.generate_private_key(ec.SECP256R1()), ec.generate_private_key(ec.SECP256R1()), os.urandom(64)
        )

    @property
    def kem(self):
        return kem.from_seed(self.kem_seed) if self.kem_seed else None

    @property
    def kem_key(self) -> str | None:
        return kem.public_key(self.kem) if self.kem_seed else None

    @property
    def kem_sig(self) -> str | None:
        """The identity's signature over its ML-KEM key, which apps check."""
        return sign(self.signing, kem.signed(self.kem_key)) if self.kem_seed else None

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
        if self.kem_seed:
            pkcs8["kem"] = b64e(self.kem_seed)
        nonce, ct = _gcm_seal(backupk, json.dumps(pkcs8).encode(), f"flaq/backup|{user_id}".encode())
        return b64e(nonce + ct)

    @classmethod
    def from_backup(cls, backup: str, backupk: bytes, user_id: int) -> "Identity":
        raw = b64d(backup)
        keys = json.loads(_gcm_open(backupk, raw[:12], raw[12:], f"flaq/backup|{user_id}".encode()))
        load = serialization.load_der_private_key
        seed = b64d(keys["kem"]) if "kem" in keys else None
        return cls(load(b64d(keys["ecdh"]), None), load(b64d(keys["sign"]), None), seed)


# ———— envelopes ————


def new_secret() -> bytes:
    return os.urandom(32)


def _wrap_label(conv_id: int, epoch: int, recipient_id: int, version: int) -> str:
    return f"flaq/wrap|{conv_id}|{epoch}|{recipient_id}|{version}"


def _signed_wrap(label: str, by: int, kv: int, eph: bytes, kct: bytes, nonce: bytes, ct: bytes) -> bytes:
    return label.encode() + f"|{by}|{kv}".encode() + eph + kct + nonce + ct


def check_kem(signing_key: str, kem_key: str, kem_sig: str) -> None:
    """Refused unless `kem_key` is an ML-KEM key the identity with
    `signing_key` signed."""
    try:
        kem.load_public(kem_key)
    except ValueError as err:
        raise Refused("not an ML-KEM-768 key") from err
    verify(signing_key, kem.signed(kem_key), kem_sig)


def wrap(
    secret,
    conv_id,
    epoch,
    recipient_id,
    version,
    recipient_public,
    wrapper: Identity,
    wrapper_id,
    wrapper_kv,
    recipient_kem=None,
) -> dict:
    label = _wrap_label(conv_id, epoch, recipient_id, version)
    return wrap_labeled(
        label, secret, version, recipient_public, wrapper, wrapper_id, wrapper_kv, recipient_kem
    )


def wrap_labeled(
    label, secret, version, recipient_public, wrapper: Identity, wrapper_id, wrapper_kv, recipient_kem=None
) -> dict:
    """An envelope under any label: a conversation's (above) or a call's
    (flaqcall.py); hybrid when the recipient has an ML-KEM key."""
    eph = ec.generate_private_key(ec.SECP256R1())
    kct, kss = kem.encapsulate(recipient_kem) if recipient_kem else (b"", b"")
    kek = hkdf(eph.exchange(ec.ECDH(), load_public(recipient_public)) + kss, label)
    nonce, ct = _gcm_seal(kek, secret, label.encode())
    eph_spki = spki(eph.public_key())
    sig = sign(wrapper.signing, _signed_wrap(label, wrapper_id, wrapper_kv, b64d(eph_spki), kct, nonce, ct))
    env = {
        "eph": eph_spki,
        "iv": b64e(nonce),
        "ct": b64e(ct),
        "by": wrapper_id,
        "kv": wrapper_kv,
        "rv": version,
    }
    return {**env, "sig": sig, **({"kem": b64e(kct)} if kct else {})}


def unwrap(env: dict, conv_id, epoch, me_id, version, me: Identity, wrapper_signing_key: str) -> bytes:
    """wrapper_signing_key: the signing key of identity env["kv"] of env["by"]."""
    return unwrap_labeled(env, _wrap_label(conv_id, epoch, me_id, version), me, wrapper_signing_key)


def unwrap_labeled(env: dict, label: str, me: Identity, wrapper_signing_key: str) -> bytes:
    nonce, ct, kct = b64d(env["iv"]), b64d(env["ct"]), b64d(env.get("kem", ""))
    verify(
        wrapper_signing_key,
        _signed_wrap(label, env["by"], env["kv"], b64d(env["eph"]), kct, nonce, ct),
        env["sig"],
    )
    if kct and not me.kem_seed:
        raise Refused("this identity has no ML-KEM key")
    try:
        kss = kem.decapsulate(me.kem, env["kem"]) if kct else b""
    except ValueError as err:
        raise Refused("not an ML-KEM-768 ciphertext") from err
    kek = hkdf(me.ecdh.exchange(ec.ECDH(), load_public(env["eph"])) + kss, label)
    return _gcm_open(kek, nonce, ct, label.encode())


# ———— messages ————


def keys_for(secret: bytes, conv_id: int, epoch: int) -> tuple[bytes, bytes]:
    """(msgkey, searchkey) of an epoch."""
    return hkdf(secret, f"flaq/msg|{conv_id}|{epoch}"), hkdf(secret, f"flaq/search|{conv_id}|{epoch}")


def seal(
    payload: dict, secret: bytes, conv_id: int, epoch: int, sender_id: int, sender: Identity, sender_kv: int
) -> dict:
    aad = f"flaq/msg|{conv_id}|{epoch}|{sender_id}|{sender_kv}".encode()
    nonce, ct = _gcm_seal(keys_for(secret, conv_id, epoch)[0], json.dumps(payload).encode(), aad)
    sig = sign(sender.signing, aad + nonce + ct)
    return {"v": 1, "epoch": epoch, "kv": sender_kv, "iv": b64e(nonce), "ct": b64e(ct), "sig": sig}


def open_message(cipher: dict, secret: bytes, conv_id: int, sender_id: int, sender_signing_key: str) -> dict:
    """sender_signing_key: the signing key of identity cipher["kv"] of the sender."""
    epoch = cipher["epoch"]
    aad = f"flaq/msg|{conv_id}|{epoch}|{sender_id}|{cipher['kv']}".encode()
    nonce, ct = b64d(cipher["iv"]), b64d(cipher["ct"])
    verify(sender_signing_key, aad + nonce + ct, cipher["sig"])
    return json.loads(_gcm_open(keys_for(secret, conv_id, epoch)[0], nonce, ct, aad))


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
        raise Refused("not a Flaq file")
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


def _safety_half(account: str, public_key: str, signing_key: str) -> list[str]:
    digest = hashlib.sha256(
        f"flaq/safety|{account}|".encode() + b64d(public_key) + b64d(signing_key)
    ).digest()
    return [f"{int.from_bytes(digest[5 * i : 5 * i + 5], 'big') % 100000:05d}" for i in range(6)]


def safety_code(a: tuple[str, str, str], b: tuple[str, str, str]) -> list[str]:
    """Two people's security code: twelve groups of five digits, the lower
    account id's half first. Each argument is (account id, ecdh SPKI,
    signing SPKI); the account id is the same on every server
    (docs/IDENTITY.md)."""
    first, second = sorted([a, b], key=lambda p: p[0])
    return _safety_half(*first) + _safety_half(*second)
