"""The server's own key, and the id made from it (docs/CONNECT.md, "Identity").

A P-256 key pair made on the first start and kept in the data directory,
readable only by the server. Apps pin the id, so a server that answers at the
same address with another key is noticed; the gate signs the server's record
and its connections with the key. Losing the file gives the server a new id.
"""

import base64
import hashlib
from functools import lru_cache
from pathlib import Path

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import ec
from flask import current_app

from .config import write_once

KEY_FILE = "server-key.pem"


@lru_cache(maxsize=4)
def _load(path: str) -> ec.EllipticCurvePrivateKey:
    file = Path(path)
    if not file.exists():
        made = ec.generate_private_key(ec.SECP256R1())
        pem = made.private_bytes(
            serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()
        )
        write_once(file, pem)  # another worker may have got there first; its key wins
    return serialization.load_pem_private_key(file.read_bytes(), password=None)


def make(data_dir) -> None:
    """At start-up: the gate (gate/) reads the key from the file."""
    _load(str(Path(data_dir) / KEY_FILE))


def private_key() -> ec.EllipticCurvePrivateKey:
    return _load(str(Path(current_app.config["DATA_DIR"]) / KEY_FILE))


def public_spki() -> bytes:
    return (
        private_key()
        .public_key()
        .public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
    )


def id_for(spki: bytes) -> str:
    """base32 of the first 16 bytes of SHA-256(SPKI), lower case, unpadded."""
    return base64.b32encode(hashlib.sha256(spki).digest()[:16]).decode().rstrip("=").lower()


def server_id() -> str:
    return id_for(public_spki())
