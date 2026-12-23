"""The admin console's sign-in and sign-out, the sign-in throttle's
messages, and deactivated accounts. Chat happens only in the apps, so only
admins sign in in a browser; the apps' own sign-in and sign-up are in
test_core_tokens.py and test_signup.py.

The page posts JSON with the secret the browser derived from the password
(docs/ENCRYPTION.md), never the password; these tests derive it the same way."""

import pytest

from .conftest import auth_for, person, token_for

WRONG = "Wrong email or password."
NO_SCRIPT = "Flaq needs JavaScript to sign in without sending your password. Turn it on and reload the page."
NOT_ADMIN = "This sign-in is for the server's admins. For your messages, use the Flaq app."


@pytest.fixture()
def stranger(app, admin):
    """A signed-out browser with a session token, after setup."""
    client = app.test_client()
    return client, token_for(client)


def login(client, token, username="admin@example.com", password="password1", query="", **extra):
    """Sign in as the page does: the secret derived from the password, as JSON."""
    auth = auth_for(client.application, username.strip(), password) if username.strip() else ""
    body = {"username": username, "auth": auth, **extra}
    return client.post("/admin/login" + query, json=body, headers={"X-CSRF": token})


def test_the_sign_in_page(stranger):
    client, _ = stranger
    html = client.get("/admin/login").data.decode()
    assert "<title>Sign in · Admin · Flaq</title>" in html
    assert 'name="username" required autofocus' in html and 'type="password"' in html
    assert '<input type="checkbox" name="remember" checked>' in html
    assert "cf-turnstile" not in html and "challenges.cloudflare.com" not in html
    assert "For your messages, use the Flaq app." in html
    assert 'src="/static/js/e2e-auth.js?v=' in html


def test_the_console_sends_a_stranger_to_sign_in(stranger):
    client, _ = stranger
    resp = client.get("/admin/people")
    assert resp.status_code == 302 and resp.headers["Location"] == "/admin/login?next=/admin/people"


def test_signing_in(stranger):
    client, token = stranger
    resp = login(client, token)
    assert resp.status_code == 200 and resp.get_json() == {"ok": True, "redirect": "/admin"}
    assert client.get_cookie(client.application.config["REMEMBER_COOKIE_NAME"]) is None
    assert client.get("/admin").status_code == 200


def test_only_admins_sign_in_here(app, second_user):
    client = app.test_client()
    resp = login(client, token_for(client), username="other@example.com")
    assert resp.status_code == 403 and resp.get_json()["error"] == NOT_ADMIN
    assert client.get("/admin").status_code == 302


def test_a_password_sent_as_is_is_refused(stranger):
    """An outdated page that sends the password itself gets told to reload."""
    client, token = stranger
    resp = client.post(
        "/admin/login", json={"username": "admin@example.com", "auth": "password1"}, headers={"X-CSRF": token}
    )
    assert resp.status_code == 400
    assert resp.get_json()["error"] == "This app is out of date. Please update it."


def test_a_plain_form_post_says_javascript_is_needed(stranger):
    client, token = stranger
    resp = client.post(
        "/admin/login", data={"_csrf": token, "username": "admin@example.com", "password": "password1"}
    )
    assert resp.status_code == 400
    assert f'<div class="flash flash--error">{NO_SCRIPT}</div>' in resp.data.decode()
    assert client.get("/admin").status_code == 302  # nobody was signed in


def test_keep_me_signed_in_sets_the_remember_cookie(stranger):
    client, token = stranger
    login(client, token, remember=True)
    assert client.get_cookie(client.application.config["REMEMBER_COOKIE_NAME"]) is not None


def test_the_username_ignores_case_and_spaces(stranger):
    client, token = stranger
    assert login(client, token, username="  ADMIN@Example.com ").status_code == 200


def test_sign_in_returns_to_the_page_asked_for(stranger):
    client, token = stranger
    resp = login(client, token, query="?next=/admin/people%3Fq%3Dada")
    assert resp.get_json()["redirect"] == "/admin/people?q=ada"


@pytest.mark.parametrize("dest", ["https://evil.example/", "//evil.example/", "/\\\\evil.example"])
def test_sign_in_never_leaves_the_site(stranger, dest):
    from urllib.parse import quote

    client, token = stranger
    assert login(client, token, query="?next=" + quote(dest)).get_json()["redirect"] == "/admin"


@pytest.mark.parametrize(
    "username, password", [("admin@example.com", "wrong"), ("nobody@example.com", "password1")]
)
def test_a_failed_sign_in(stranger, username, password):
    client, token = stranger
    resp = login(client, token, username=username, password=password)
    assert resp.status_code == 401 and resp.get_json() == {"error": WRONG}


def test_the_prelogin_answer_never_says_who_has_an_account(stranger):
    """An unknown address gets a salt too, the same one every time."""
    client, _ = stranger
    known = client.get("/api/v1/auth/prelogin?email=admin@example.com").get_json()
    unknown = client.get("/api/v1/auth/prelogin?email=nobody@example.com").get_json()
    assert set(known) == set(unknown) == {"salt", "iterations"}
    assert unknown == client.get("/api/v1/auth/prelogin?email=NOBODY@example.com").get_json()
    assert known["salt"] != unknown["salt"]


def test_a_signed_in_admin_skips_the_sign_in_page(client, admin):
    assert client.get("/admin/login").headers["Location"] == "/admin"


# ———— deactivated accounts ————

DEACTIVATED = "This account has been deactivated. Ask an admin of this server to reactivate it."


def test_a_deactivated_account_is_told_so(app, post, second_user):
    post("/admin/users/2/active", {"active": False})
    resp = app.test_client().post(
        "/api/v1/auth/token", json={"email": "other@example.com", "auth": auth_for(app, "other@example.com")}
    )
    assert resp.status_code == 403 and resp.get_json()["error"] == DEACTIVATED


def test_only_the_right_password_hears_it(app, post, second_user):
    """Otherwise the message would tell a stranger the account exists."""
    post("/admin/users/2/active", {"active": False})
    resp = app.test_client().post("/api/v1/auth/token", json={"email": "other@example.com", "auth": "x" * 43})
    assert resp.status_code == 401 and resp.get_json()["error"] == WRONG


def test_an_app_of_a_deactivated_account_is_refused(app, post, second_user):
    other, _ = second_user
    assert other.get("/api/v1/me").status_code == 200
    post("/admin/users/2/active", {"active": False})
    assert other.get("/api/v1/me", headers={"Accept": "application/json"}).status_code == 401


# ———— sign out ————


def test_signing_out(client, csrf, admin):
    resp = client.post("/admin/logout", data={"_csrf": csrf})
    assert resp.status_code == 302 and resp.headers["Location"] == "/admin/login"
    assert client.get("/admin").status_code == 302


def test_signing_in_again_opens_the_same_keys(app, ada):
    again = person(app, "admin@example.com").login()
    assert again.identity.public_key == ada.identity.public_key and again.version == ada.version
