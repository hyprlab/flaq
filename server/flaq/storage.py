"""Files on disk, as the sender's app sealed them.

The server never sees a file's plaintext (docs/ENCRYPTION.md): it stores the
uploaded bytes under FILES_DIR, two directory levels by key so no directory
grows huge, and serves them back, byte ranges included.
"""

import secrets
from collections.abc import Iterator
from pathlib import Path

from flask import current_app

BLOCK = 64 * 1024


def _path(storage_key: str, create: bool = False) -> Path:
    base = Path(current_app.config["FILES_DIR"]) / storage_key[:2]
    if create:
        base.mkdir(parents=True, exist_ok=True)
    return base / storage_key


def new_key() -> str:
    return secrets.token_hex(16)


def write(stream, storage_key: str, limit: int | None = None) -> int:
    """Copy stream into the store. Returns the size. Over limit, the partial
    file is removed and ValueError raised."""
    path, size = _path(storage_key, create=True), 0
    try:
        with open(path, "wb") as out:
            while block := stream.read(BLOCK):
                size += len(block)
                if limit is not None and size > limit:
                    raise ValueError("too large")
                out.write(block)
        return size
    except BaseException:
        path.unlink(missing_ok=True)
        raise


def read(storage_key: str, start: int = 0, end: int | None = None) -> Iterator[bytes]:
    """The bytes from start to end, inclusive, in blocks."""
    with open(_path(storage_key), "rb") as f:
        f.seek(start)
        left = None if end is None else end - start + 1
        while left is None or left > 0:
            block = f.read(BLOCK if left is None else min(BLOCK, left))
            if not block:
                return
            if left is not None:
                left -= len(block)
            yield block


def exists(storage_key: str) -> bool:
    return _path(storage_key).is_file()


def delete(storage_key: str) -> None:
    _path(storage_key).unlink(missing_ok=True)
