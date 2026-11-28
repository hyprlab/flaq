"""The admin console's cryptography against the reference implementation:
deriving the sign-in secret from a password in the browser must give what
tools/flaqcrypto.py gives (docs/ENCRYPTION.md), or an admin couldn't sign in
or set someone's password. Everything else is the apps', held to the same
reference by crates/flaq-core's vectors."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))

import flaqcrypto as tc  # noqa: E402

MODULES = """
  const codec = await import("/static/js/e2e-codec.js");
  const identity = await import("/static/js/e2e-identity.js");
"""


def run(page, body: str, arg=None):
    return page.evaluate(f"async (arg) => {{ {MODULES} {body} }}", arg)


def test_password_derivation_matches(page):
    salt = tc.b64e(b"0123456789abcdef")
    auth, backupk = tc.derive("correct horse", tc.b64d(salt), 1000)
    got = run(
        page,
        """
        const master = await codec.pbkdf2(arg.password, codec.b64d(arg.salt), 1000);
        return [codec.b64e(await codec.hkdf(master, "flaq/auth")), codec.b64e(await codec.hkdf(master, "flaq/backup"))];
        """,
        {"password": "correct horse", "salt": salt},
    )
    assert got == [auth, tc.b64e(backupk)]


def test_the_consoles_derive_signs_in(page, api):
    """derive() asks the server for the address's salt, as the apps do."""
    got = run(
        page,
        "return (await identity.derive(arg.email, arg.password)).auth;",
        {"email": "admin@example.com", "password": "password1"},
    )
    assert got == api.auth_for("admin@example.com")
