"""Files on disk, encrypted in chunks.

A file is stored as a sequence of chunks of CHUNK plaintext bytes, each
sealed with AES-256-GCM under the files key, with a nonce of the file's
random 8-byte prefix and the chunk's number. The chunk number and whether it
is the last are bound in as associated data, so chunks can't be reordered,
dropped or the file cut short without decryption failing. Fixed-size chunks
are what make a byte range (a video seeking, a download resuming) cheap: only
the chunks it touches are read.

    MAGIC (6) | prefix (8) | chunk 0 | chunk 1 | ... ; each chunk is CHUNK + 16 bytes, the last shorter
"""

import os
import secrets
import struct
from collections.abc import Iterator
from pathlib import Path

from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from flask import current_app

from .crypto import keyring

MAGIC = b"TACKF1"
PREFIX = 8
CHUNK = 64 * 1024
TAG = 16
HEADER = len(MAGIC) + PREFIX


def _path(storage_key: str, suffix: str = "", create: bool = False) -> Path:
    base = Path(current_app.config["FILES_DIR"]) / storage_key[:2]
    if create:
        base.mkdir(parents=True, exist_ok=True)
    return base / (storage_key + suffix)


def _nonce(prefix: bytes, index: int) -> bytes:
    return prefix + struct.pack(">I", index)


def _aad(index: int, last: bool) -> bytes:
    return struct.pack(">I?", index, last)


def new_key() -> str:
    return secrets.token_hex(16)


def _read_full(stream, n: int) -> bytes:
    """n bytes, or fewer only at the end: a network stream may return less."""
    parts, got = [], 0
    while got < n:
        part = stream.read(n - got)
        if not part:
            break
        parts.append(part)
        got += len(part)
    return b"".join(parts)


def write(stream, storage_key: str, suffix: str = "", limit: int | None = None) -> int:
    """Encrypt everything read from stream into the store. Returns the
    plaintext size. Over limit, the partial file is removed and ValueError raised."""
    aead, prefix = AESGCM(keyring().file_key), os.urandom(PREFIX)
    path, size, index = _path(storage_key, suffix, create=True), 0, 0
    try:
        with open(path, "wb") as out:
            out.write(MAGIC + prefix)
            chunk = _read_full(stream, CHUNK)
            while True:
                following = _read_full(stream, CHUNK) if len(chunk) == CHUNK else b""
                last = not following
                size += len(chunk)
                if limit is not None and size > limit:
                    raise ValueError("too large")
                out.write(aead.encrypt(_nonce(prefix, index), chunk, _aad(index, last)))
                if last:
                    return size
                chunk, index = following, index + 1
    except BaseException:
        path.unlink(missing_ok=True)
        raise


def write_bytes(data: bytes, storage_key: str, suffix: str = "") -> int:
    import io

    return write(io.BytesIO(data), storage_key, suffix)


def read(
    storage_key: str, size: int, start: int = 0, end: int | None = None, suffix: str = ""
) -> Iterator[bytes]:
    """The plaintext from start to end (inclusive), decrypting only the
    chunks the range touches."""
    end = size - 1 if end is None else min(end, size - 1)
    aead = AESGCM(keyring().file_key)
    chunks = max(1, -(-size // CHUNK))
    with open(_path(storage_key, suffix), "rb") as f:
        head = f.read(HEADER)
        if head[: len(MAGIC)] != MAGIC:
            raise ValueError("Not a Tack file.")
        prefix = head[len(MAGIC) :]
        for index in range(start // CHUNK, chunks):
            if index * CHUNK > end and size:
                break
            f.seek(HEADER + index * (CHUNK + TAG))
            plain = aead.decrypt(_nonce(prefix, index), f.read(CHUNK + TAG), _aad(index, index == chunks - 1))
            lo = max(start - index * CHUNK, 0)
            hi = min(end - index * CHUNK + 1, len(plain))
            if hi > lo:
                yield plain[lo:hi]


def exists(storage_key: str, suffix: str = "") -> bool:
    return _path(storage_key, suffix).is_file()


def read_all(storage_key: str, size: int, suffix: str = "") -> bytes:
    return b"".join(read(storage_key, size, suffix=suffix))


def delete(storage_key: str) -> None:
    for suffix in ("", ".thumb"):
        _path(storage_key, suffix).unlink(missing_ok=True)
