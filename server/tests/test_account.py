"""Per-user preferences (POST /settings, which PATCH /api/v1/me shares) and
changing one's own password. The profile fields are test_settings_profile.py."""

import pytest

from flaq.models import User

from .conftest import auth_for, person, token_for
from .e2e_client import tc
from .test_admin import signs_in as signs_in_as


def me(app) -> User:
    with app.app_context():
        return User.query.filter_by(username="admin@example.com").one()


def test_settings_answers_ok_and_an_empty_body_changes_nothing(app, post, admin):
    before = me(app)
    assert post("/settings").get_json() == {"ok": True}
    after = me(app)
    fields = ("name", "handle", "title", "timezone", "theme", "compact", "enter_sends", "notify")
    assert [getattr(after, f) for f in fields] == [getattr(before, f) for f in fields]


@pytest.mark.parametrize(
    "sent, stored",
    [
        ("  Ada Lovelace  ", "Ada Lovelace"),
        ("x" * 130, "x" * 120),
    ],
)
def test_name(app, post, admin, sent, stored):
    post("/settings", {"name": sent})
    assert me(app).name == stored


@pytest.mark.parametrize("sent", ["", "   ", None, 7])
def test_a_full_name_cant_be_cleared(app, post, admin, sent):
    resp = post("/settings", {"name": sent})
    assert resp.status_code == 400 and resp.get_json() == {"error": "Enter your full name."}
    assert me(app).name == "Ada"


def test_the_sidebar_shows_the_name_and_handle(client, post, admin):
    post("/settings", {"name": "Ada Lovelace"})
    html = client.get("/app").data.decode()
    assert '<span class="user-name" id="user-name">Ada Lovelace</span>' in html
    assert '<span class="user-email" id="me-status">@admin</span>' in html


@pytest.mark.parametrize(
    "theme, stored",
    [
        ("dark", "dark"),
        ("light", "light"),
        ("system", "system"),
        ("blue", "system"),
        (None, "system"),
    ],
)
def test_theme(app, client, post, admin, theme, stored):
    post("/settings", {"theme": theme})
    assert me(app).theme == stored
    assert f'data-theme-pref="{stored}"' in client.get("/app").data.decode()


@pytest.mark.parametrize("flag", ["compact", "enter_sends", "notify_sound"])
@pytest.mark.parametrize(
    "sent, stored", [(False, False), (0, False), ("", False), (True, True), ("no", True)]
)
def test_flags(app, post, admin, flag, sent, stored):
    post("/settings", {flag: sent})
    assert getattr(me(app), flag) is stored


def test_preferences_render_in_their_section(client, post, admin):
    html = client.get("/app").data.decode()
    assert '<body class="is-app">' in html
    assert '<input type="radio" name="enter_sends" value="1" checked>' in html
    post("/settings", {"theme": "dark", "compact": True, "enter_sends": False})
    html = client.get("/app").data.decode()
    assert '<body class="is-app is-compact">' in html
    assert '<input type="radio" name="theme" value="dark" checked>' in html
    assert '<input type="checkbox" data-pref="compact" checked>' in html
    assert '<input type="radio" name="enter_sends" value="0" checked>' in html


# ———— password ————
# The page derives both secrets from the passwords and seals the same key
# backup under the new one (docs/ENCRYPTION.md); change() does what it does.

OUTDATED = "This app is out of date. Reload the page."
WRONG = "Your current password isn't right."


def change(p, old_password: str, new_password: str, **override):
    """Change a Person's password as Settings > Account does."""
    old_auth, old_key = p.auth(old_password)
    new_auth, new_key = p.auth(new_password)
    backup = p.ok("GET", "/api/v1/keys/identity")["key_backup"]
    sealed = tc.Identity.from_backup(backup, old_key, p.id).backup(new_key, p.id) if backup else None
    body = {"current": old_auth, "new": new_auth, "key_backup": sealed, **override}
    status, data, _ = p.call("POST", "/account/password", body)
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
    """A page that sends a password itself is out of date: refused, nothing changed."""
    assert change(ada, "password1", "password2", **{field: sent}) == (400, {"error": OUTDATED})
    assert signs_in(app, "password1")


@pytest.mark.parametrize("backup", [None, "", "short", 7])
def test_an_account_with_keys_must_send_its_backup(app, ada, backup):
    """All or nothing: a password whose backup didn't come along would lock the keys away."""
    status, data = change(ada, "password1", "password2", key_backup=backup)
    assert status == 400 and data == {"error": "That key backup is malformed."}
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
    assert post("/account/password", {"current": old, "new": new}).get_json() == {"ok": True}
    assert signs_in(app, "password2") and me(app).key_backup is None


def password_body(app, current="password1", new="password2"):
    return {
        "current": auth_for(app, "admin@example.com", current),
        "new": auth_for(app, "admin@example.com", new),
    }


def test_a_remembered_session_stays_remembered(app, csrf):
    client = app.test_client()
    token = token_for(client)
    body = {"username": "admin@example.com", "auth": auth_for(app, "admin@example.com")}
    client.post("/setup", json=body, headers={"X-CSRF": token})
    assert client.get_cookie("remember_token") is not None
    resp = client.post("/account/password", json=password_body(app), headers={"X-CSRF": token})
    assert resp.status_code == 200
    client.delete_cookie("session")
    # The new remember-me cookie alone signs the browser back in.
    assert client.get("/app", headers={"Accept": "text/html"}).status_code == 200


def test_a_session_without_remember_me_gets_no_cookie(app, client, csrf, admin):
    client.post("/logout", headers={"X-CSRF": csrf})
    body = {"username": "admin@example.com", "auth": auth_for(app, "admin@example.com")}
    client.post("/login", json=body, headers={"X-CSRF": csrf})
    client.delete_cookie("remember_token")
    resp = client.post("/account/password", json=password_body(app), headers={"X-CSRF": csrf})
    assert resp.status_code == 200
    assert client.get_cookie("remember_token") is None
