"""Per-user preferences (PATCH /api/v1/me) and changing one's own password
(POST /api/v1/me/password). The profile fields are test_settings_profile.py."""

import pytest

from flaq.models import ApiToken, User

from .conftest import auth_for, person
from .e2e_client import tc
from .test_admin import signs_in as signs_in_as


def me(app) -> User:
    with app.app_context():
        return User.query.filter_by(username="admin@example.com").one()


@pytest.fixture()
def patch(client, csrf):
    def send(body):
        return client.patch("/api/v1/me", json=body, headers={"X-CSRF": csrf})

    return send


def test_an_empty_body_changes_nothing(app, patch, admin):
    before = me(app)
    assert patch({}).status_code == 200
    after = me(app)
    fields = ("name", "handle", "title", "timezone", "theme", "compact", "enter_sends", "notify")
    assert [getattr(after, f) for f in fields] == [getattr(before, f) for f in fields]


@pytest.mark.parametrize("sent, stored", [("  Ada Lovelace  ", "Ada Lovelace"), ("x" * 130, "x" * 120)])
def test_name(app, patch, admin, sent, stored):
    patch({"name": sent})
    assert me(app).name == stored


@pytest.mark.parametrize("sent", ["", "   ", None, 7])
def test_a_full_name_cant_be_cleared(app, patch, admin, sent):
    resp = patch({"name": sent})
    assert resp.status_code == 400 and resp.get_json() == {"error": "Enter your full name."}
    assert me(app).name == "Ada"


@pytest.mark.parametrize(
    "theme, stored", [("dark", "dark"), ("light", "light"), ("system", "system"), ("blue", "system")]
)
def test_theme(app, client, patch, admin, theme, stored):
    """Kept on the account; the admin console's pages follow it."""
    patch({"theme": theme})
    assert me(app).theme == stored
    assert f'data-theme-pref="{stored}"' in client.get("/admin").data.decode()


@pytest.mark.parametrize("flag", ["compact", "enter_sends", "notify_sound"])
@pytest.mark.parametrize(
    "sent, stored", [(False, False), (0, False), ("", False), (True, True), ("no", True)]
)
def test_flags(app, patch, admin, flag, sent, stored):
    patch({flag: sent})
    assert getattr(me(app), flag) is stored


# ———— password ————
# The app derives both secrets from the passwords and seals the same key
# backup under the new one (docs/ENCRYPTION.md); change() does what it does.

OUTDATED = "This app is out of date. Please update it."
WRONG = "Your current password is not right."


def change(p, old_password: str, new_password: str, **override):
    """Change a Person's password as the app's Settings > Account does."""
    old_auth, old_key = p.auth(old_password)
    new_auth, new_key = p.auth(new_password)
    backup = p.ok("GET", "/api/v1/keys/identity")["key_backup"]
    sealed = tc.Identity.from_backup(backup, old_key, p.id).backup(new_key, p.id) if backup else None
    body = {"current": old_auth, "new": new_auth, "key_backup": sealed, **override}
    status, data, _ = p.call("POST", "/api/v1/me/password", body)
    return status, data


def signs_in(app, password: str) -> bool:
    return signs_in_as(app, "admin@example.com", password)


@pytest.mark.parametrize("current", ["wrong-password", "password2"])
def test_the_current_password_must_be_right(app, ada, current):
    assert change(ada, "password1", "password3", current=auth_for(app, "admin@example.com", current)) == (
        403,
        {"error": WRONG},
    )
    assert signs_in(app, "password1")


@pytest.mark.parametrize("field", ["current", "new"])
@pytest.mark.parametrize("sent", ["", None, "password2", "x" * 43 + "!"])
def test_only_derived_secrets_are_taken(app, ada, field, sent):
    """An app that sends a password itself is out of date: refused, nothing changed."""
    assert change(ada, "password1", "password2", **{field: sent}) == (400, {"error": OUTDATED})
    assert signs_in(app, "password1")


@pytest.mark.parametrize("backup", [None, "", "short", 7])
def test_an_account_with_keys_must_send_its_backup(app, ada, backup):
    """All or nothing: a password whose backup didn't come along would lock the keys away."""
    status, data = change(ada, "password1", "password2", key_backup=backup)
    assert status == 400 and data == {"error": "That key backup could not be read."}
    assert signs_in(app, "password1") and not signs_in(app, "password2")


def test_changing_the_password_keeps_the_keys_and_the_history(app, ada):
    general = ada.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    ada.send(general, "Written under the old password")
    assert change(ada, "password1", "password2") == (200, {"ok": True})
    assert not signs_in(app, "password1") and signs_in(app, "password2")
    again = person(app, "admin@example.com", "password2").login()
    # The same identity, opened with the new password: nothing to share again.
    assert (again.version, again.identity.public_key) == (ada.version, ada.identity.public_key)
    assert again.history(general)[-1] == "Written under the old password"
    with app.app_context():
        assert me(app).keys_version == 1


def test_an_account_without_keys_yet_changes_the_password_alone(app, post, admin):
    old, new = auth_for(app, "admin@example.com"), auth_for(app, "admin@example.com", "password2")
    assert post("/api/v1/me/password", {"current": old, "new": new}).get_json() == {"ok": True}
    assert signs_in(app, "password2") and me(app).key_backup is None


def test_the_other_apps_are_signed_out(app, ada):
    laptop = person(app, "admin@example.com").login()
    assert change(ada, "password1", "password2") == (200, {"ok": True})
    with app.app_context():
        assert ApiToken.query.count() == 1
    assert ada.call("GET", "/api/v1/me")[0] == 200
    assert laptop.call("GET", "/api/v1/me")[0] == 401


def test_the_admin_consoles_session_ends(app, client, admin, ada):
    """A browser signed in to the console with the old password is signed out."""
    assert client.get("/admin").status_code == 200
    assert change(ada, "password1", "password2") == (200, {"ok": True})
    assert client.get("/admin").status_code == 302
