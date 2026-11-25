"""Encryption at rest.

Every message's text and every file's name is sealed with AES-256-GCM before
it reaches the database, and every file's bytes before they reach the disk
(``storage.py``). The keys are derived with HKDF from one master key
(``MASTER_KEY`` in config.py), so the database and the files volume are
unreadable without it. Search works through a blind index: a keyed hash of
each word and word prefix, which matches words without storing them.

The sealed format is one version byte, a 12-byte nonce, then the ciphertext
and its tag. A later key or algorithm takes a new version byte, and decrypt()
keeps reading the old ones. docs/ENCRYPTION.md has the whole design.
"""

import hashlib
import hmac
import os
import re
import unicodedata

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from flask import current_app

VERSION = b"\x01"
NONCE = 12
MIN_PREFIX = 3
MAX_WORD = 24
MAX_TOKENS = 400
MARKUP_RE = re.compile(r"<[@#!][^>]*>")
WORD_RE = re.compile(r"\w+", re.UNICODE)


def _derive(master: bytes, purpose: bytes) -> bytes:
    return HKDF(algorithm=hashes.SHA256(), length=32, salt=None, info=b"tack/" + purpose).derive(master)


def normalize(text: str) -> str:
    """Lower case without accents, so "Café" and "cafe" find each other."""
    decomposed = unicodedata.normalize("NFKD", text.casefold())
    return "".join(c for c in decomposed if not unicodedata.combining(c))


def words(text: str) -> list[str]:
    return WORD_RE.findall(normalize(MARKUP_RE.sub(" ", text)))


class Keyring:
    def __init__(self, master: bytes):
        if len(master) != 32:
            raise ValueError("The master key must be 32 bytes.")
        self._aead = AESGCM(_derive(master, b"aead"))
        self._index_key = _derive(master, b"index")
        self.file_key = _derive(master, b"files")

    def encrypt(self, plaintext: bytes) -> bytes:
        nonce = os.urandom(NONCE)
        return VERSION + nonce + self._aead.encrypt(nonce, plaintext, None)

    def decrypt(self, sealed: bytes) -> bytes:
        if not sealed:
            return b""
        if sealed[:1] != VERSION:
            raise ValueError("Unknown encryption version.")
        nonce, body = sealed[1 : 1 + NONCE], sealed[1 + NONCE :]
        return self._aead.decrypt(nonce, body, None)

    def token(self, term: str) -> str:
        """The blind index entry for one word or prefix."""
        return hmac.new(self._index_key, term.encode("utf-8"), hashlib.sha256).hexdigest()[:16]

    def index_tokens(self, text: str) -> set[str]:
        """Every word, and every prefix of three letters or more, hashed: what
        a message is found by."""
        terms: set[str] = set()
        for word in words(text):
            word = word[:MAX_WORD]
            if len(word) < 2:
                continue
            terms.add(word)
            terms.update(word[:n] for n in range(MIN_PREFIX, len(word)))
            if len(terms) >= MAX_TOKENS:
                break
        return {self.token(t) for t in terms}

    def query_tokens(self, query: str) -> list[str]:
        """The tokens a search must match, one per word typed."""
        return [self.token(w[:MAX_WORD]) for w in dict.fromkeys(words(query)) if len(w) >= 2]


def keyring() -> Keyring:
    """The running app's keyring, made once."""
    ring = current_app.extensions.get("keyring")
    if ring is None:
        ring = current_app.extensions["keyring"] = Keyring(current_app.config["MASTER_KEY"])
    return ring
