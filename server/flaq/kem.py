"""The quantum-safe half of a key exchange (docs/ENCRYPTION.md): ML-KEM-768
beside P-256's ECDH, never alone. Byte for byte as crates/flaq-core's
kem.rs. Plain Python and `cryptography`, nothing of Flask, so
tools/flaqcrypto.py loads this file as it is, and the server checks keys
and seals webhooks' keys with the same copy.

An identity's ML-KEM key is a 64-byte seed; its public key travels raw, in
base64url, signed by the identity (`LABEL` ‖ the key) so a server can't put
another in its place. Anything malformed raises ValueError.
"""

import base64

from cryptography.hazmat.primitives.asymmetric import mlkem

LABEL = b"flaq/kem|"
PUBLIC_BYTES = 1184
CIPHERTEXT_BYTES = 1088


def _e(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def _d(text: str) -> bytes:
    if not isinstance(text, str):
        raise ValueError("not base64url")
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def from_seed(seed: bytes) -> mlkem.MLKEM768PrivateKey:
    return mlkem.MLKEM768PrivateKey.from_seed_bytes(seed)


def public_key(private: mlkem.MLKEM768PrivateKey) -> str:
    return _e(private.public_key().public_bytes_raw())


def signed(kem_public: str) -> bytes:
    """What the identity signs to vouch for its ML-KEM key."""
    return LABEL + _d(kem_public)


def load_public(kem_public: str) -> mlkem.MLKEM768PublicKey:
    raw = _d(kem_public)
    if len(raw) != PUBLIC_BYTES:
        raise ValueError("not an ML-KEM-768 key")
    return mlkem.MLKEM768PublicKey.from_public_bytes(raw)


def encapsulate(kem_public: str) -> tuple[bytes, bytes]:
    """(ciphertext, shared secret) for the holder of `kem_public`."""
    shared, ciphertext = load_public(kem_public).encapsulate()
    return ciphertext, shared


def decapsulate(private: mlkem.MLKEM768PrivateKey, ciphertext: str) -> bytes:
    raw = _d(ciphertext)
    if len(raw) != CIPHERTEXT_BYTES:
        raise ValueError("not an ML-KEM-768 ciphertext")
    return private.decapsulate(raw)
