"""The sign-in secret, for the server's side of it.

Apps derive two values from a password (docs/ENCRYPTION.md): `auth`, which
they send instead of the password, and a key that seals the person's private
keys, which they never send. The server only hashes `auth`. This module gives
apps the salt and cost to derive with, and derives `auth` itself only where a
person typed the password into the server's own command line.
"""

import base64
import hashlib
import hmac

from flask import current_app

from .i18n import _
from .validation import refuse

AUTH_LENGTH = 43  # 32 bytes, unpadded base64url


def _b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def salt_for(email: str) -> str:
    """A 16-byte salt from the address and the server's secret: the same for
    an account and for an address nobody has, so the answer to "what is the
    salt for x" never tells whether x has an account."""
    key = current_app.config["SECRET_KEY"].encode()
    return _b64(hmac.new(key, b"flaq/salt|" + email.strip().lower().encode(), hashlib.sha256).digest()[:16])


def iterations() -> int:
    return current_app.config["KDF_ITERATIONS"]


def auth_secret(password: str, salt: str, rounds: int) -> str:
    salt_bytes = base64.urlsafe_b64decode(salt + "=" * (-len(salt) % 4))
    master = hashlib.pbkdf2_hmac("sha256", password.encode(), salt_bytes, rounds, 32)
    # HKDF-SHA256 with an empty salt and one output block: expand(extract(master)).
    prk = hmac.new(b"\0" * 32, master, hashlib.sha256).digest()
    return _b64(hmac.new(prk, b"flaq/auth\x01", hashlib.sha256).digest())


def clean_auth(raw) -> str:
    """The sign-in secret as an app sends it, or a refusal. A password sent
    as is (an outdated app) is refused, never hashed."""
    auth = raw.strip() if isinstance(raw, str) else ""
    if len(auth) != AUTH_LENGTH or not all(c.isalnum() or c in "-_" for c in auth):
        refuse(_("This app is out of date. Please update it."), 400)
    return auth


def prelogin(email: str) -> dict:
    from .models import User

    user = User.find(email) if email else None
    if user is not None:
        return {"salt": user.kdf_salt, "iterations": user.kdf_iterations}
    return {"salt": salt_for(email or ""), "iterations": iterations()}
