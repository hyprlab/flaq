"""Sign in, sign up, sign out, the sign-in throttle and the proxy setting.

The pages post JSON with the secret the browser derived from the password
(docs/ENCRYPTION.md), never the password; these tests derive it the same way."""

import pytest

from flaq.models import User

from .conftest import auth_for, person, token_for

WRONG = "Wrong email or password."
NO_SCRIPT = "Flaq needs JavaScript to keep your messages encrypted. Turn it on and reload the page."


@pytest.fixture()
def stranger(app, admin):
    """A signed-out browser with a session token, after setup."""
    client = app.test_client()
    return client, token_for(client)


def login(client, token, username="admin@example.com", password="password1", query="", **extra):
    """Sign in as the page does: the secret derived from the password, as JSON."""
    auth = auth_for(client.application, username.strip(), password) if username.strip() else ""
    body = {"username": username, "auth": auth, **extra}
    return client.post("/login" + query, json=body, headers={"X-CSRF": token})


# ———— sign in ————


def test_the_sign_in_page(stranger):
    client, _ = stranger
    html = client.get("/login").data.decode()
    assert "<title>Sign in — Flaq</title>" in html
    assert 'name="username" required autofocus' in html and 'type="password"' in html
    assert '<input type="checkbox" name="remember" checked>' in html
    assert "cf-turnstile" not in html and "challenges.cloudflare.com" not in html
    assert '<a href="/register">Create an account</a>' in html
    # The page loads its own script, so nothing else failing can stop a sign-in.
    assert 'src="/static/js/e2e-auth.js?v=' in html


def test_the_sign_in_page_carries_next_to_sign_up_and_an_address(stranger):
    client, _ = stranger
    html = client.get("/login?next=/saved&email=ada@example.com").data.decode()
    assert '<a href="/register?next=/saved">Create an account</a>' in html
    assert 'value="ada@example.com"' in html


def test_signing_in(stranger):
    client, token = stranger
    resp = login(client, token)
    data = resp.get_json()
    assert resp.status_code == 200 and data["ok"] is True and data["redirect"] == "/app"
    assert data["identity"]["key_backup"] is None  # setup made no keys: the page makes them
    assert client.get_cookie("remember_token") is None
    assert client.get("/app").status_code == 200


def test_signing_in_hands_back_the_key_backup(app, stranger, ada):
    client, token = stranger
    data = login(client, token).get_json()
    assert data["user_id"] == ada.id
    assert data["identity"]["keys_version"] == 1 and data["identity"]["key_backup"]


def test_a_password_sent_as_is_is_refused(stranger):
    """An outdated page that sends the password itself gets told to reload."""
    client, token = stranger
    resp = client.post(
        "/login", json={"username": "admin@example.com", "auth": "password1"}, headers={"X-CSRF": token}
    )
    assert resp.status_code == 400
    assert resp.get_json()["error"] == "This app is out of date. Reload the page."


def test_a_plain_form_post_says_javascript_is_needed(stranger):
    client, token = stranger
    for path in ("/login", "/register"):
        resp = client.post(
            path, data={"_csrf": token, "username": "admin@example.com", "password": "password1"}
        )
        assert resp.status_code == 400
        assert f'<div class="flash flash--error">{NO_SCRIPT}</div>' in resp.data.decode()
    assert client.get("/app").status_code == 302  # nobody was signed in


def test_keep_me_signed_in_sets_the_remember_cookie(stranger):
    client, token = stranger
    login(client, token, remember=True)
    assert client.get_cookie("remember_token") is not None


def test_the_username_ignores_case_and_spaces(stranger):
    client, token = stranger
    assert login(client, token, username="  ADMIN@Example.com ").status_code == 200


def test_sign_in_returns_to_the_page_asked_for(stranger):
    client, token = stranger
    resp = login(client, token, query="?next=/%3Ffilter%3Ddone")
    assert resp.get_json()["redirect"] == "/?filter=done"


@pytest.mark.parametrize("dest", ["https://evil.example/", "//evil.example/", "/\\\\evil.example"])
def test_sign_in_never_leaves_the_site(stranger, dest):
    from urllib.parse import quote

    client, token = stranger
    assert login(client, token, query="?next=" + quote(dest)).get_json()["redirect"] == "/app"


@pytest.mark.parametrize(
    "username, password",
    [
        ("admin@example.com", "wrong-password"),
        ("nobody@example.com", "password1"),
    ],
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


def test_a_signed_in_visit_to_sign_in_or_up_goes_home(client, admin):
    assert client.get("/login").headers["Location"] == "/app"
    assert client.get("/register").headers["Location"] == "/app"


# ———— sign up ————


def register(client, token, **fields):
    """Sign up as the page does. The page checks the password's length and
    the confirmation itself, since the server never sees the password."""
    email = fields.pop("username", "new@example.com")
    auth = auth_for(client.application, email.strip(), fields.pop("password", "password1"))
    body = {"name": "New Person", "username": email, "auth": auth, **fields}
    return client.post("/register", json=body, headers={"X-CSRF": token})


def test_the_sign_up_page(stranger):
    client, _ = stranger
    html = client.get("/register").data.decode()
    assert "<title>Create account — Flaq</title>" in html
    assert 'name="confirm" type="password" required minlength="8"' in html
    assert '<span class="field-label">Full name</span>' in html and 'name="name" type="text" required' in html
    assert '<p class="auth-lede">Create an account to join the conversation.</p>' in html
    assert 'data-e2e="register"' in html


@pytest.mark.parametrize("name", ["", "   "])
def test_sign_up_needs_a_full_name(app, stranger, name):
    client, token = stranger
    resp = register(client, token, name=name)
    assert resp.status_code == 400 and resp.get_json()["error"] == "Enter your full name."
    with app.app_context():
        assert User.query.filter_by(username="new@example.com").first() is None


@pytest.mark.parametrize(
    "fields, error",
    [
        ({"username": "not-an-email"}, "Enter a valid email address."),
        ({"username": "x" * 75 + "@e.com"}, "Enter a valid email address."),
        ({"username": "ADMIN@example.com"}, "An account with that email already exists."),
        ({"auth": "password1"}, "This app is out of date. Reload the page."),
    ],
)
def test_sign_up_refusals(app, stranger, fields, error):
    client, token = stranger
    resp = register(client, token, name="Keep me", **fields)
    assert resp.status_code == 400 and resp.get_json()["error"] == error
    with app.app_context():
        assert User.query.count() == 1


def test_signing_up(app, stranger):
    client, token = stranger
    resp = register(client, token, username="  New@Example.com ", name="  " + "z" * 130)
    data = resp.get_json()
    assert resp.status_code == 200 and data["redirect"] == "/app"
    assert data["identity"] == {
        "public_key": None,
        "signing_key": None,
        "key_backup": None,
        "keys_version": 0,
    }
    assert client.get("/app").status_code == 200
    with app.app_context():
        created = User.query.filter_by(username="new@example.com").one()
        assert created.is_admin is False and created.name == "z" * 120
        assert created.check_password(auth_for(app, "new@example.com"))


def test_signing_up_makes_keys_and_reads_history_once_shared(ada, people):
    general = ada.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    ada.send(general, "Said before Grace came")
    grace = people("grace@example.com", "Grace Hopper")
    assert grace.version == 1
    ada.share_keys()
    assert grace.history(general)[-1] == "Said before Grace came"


def test_a_closed_sign_up_goes_back_to_sign_in(stranger, post):
    post("/admin/registration", {"open": False})
    client, token = stranger
    resp = client.get("/register", follow_redirects=True)
    assert b"Registration is closed on this server." in resp.data
    assert b"Create an account" not in resp.data
    resp = register(client, token)
    assert resp.status_code == 403 and resp.get_json()["error"] == "Registration is closed on this server."


def test_a_new_account_is_announced(stranger, monkeypatch):
    from flaq import events

    seen = []
    monkeypatch.setattr(events, "publish", lambda ids, event: seen.append((ids, event)))
    client, token = stranger
    register(client, token)
    ids, event = seen[-1]
    assert ids is None and event["type"] == "user.updated" and event["user"]["name"] == "New Person"


# ———— deactivated accounts ————

DEACTIVATED = "This account has been deactivated. Ask an admin of this server to reactivate it."


def test_a_deactivated_account_is_told_so(app, post, second_user):
    post("/admin/users/2/active", {"active": False})
    client = app.test_client()
    resp = login(client, token_for(client), username="other@example.com")
    assert resp.status_code == 403 and resp.get_json()["error"] == DEACTIVATED
    assert client.get("/app").status_code == 302


def test_only_the_right_password_hears_it(app, post, second_user):
    """Otherwise the message would tell a stranger the account exists."""
    post("/admin/users/2/active", {"active": False})
    client = app.test_client()
    resp = login(client, token_for(client), username="other@example.com", password="wrong-password")
    assert resp.status_code == 401 and resp.get_json()["error"] == WRONG


def test_an_app_of_a_deactivated_account_is_refused(app, post, second_user):
    resp = app.test_client().post(
        "/api/v1/auth/token", json={"email": "other@example.com", "auth": auth_for(app, "other@example.com")}
    )
    token = resp.get_json()["token"]
    post("/admin/users/2/active", {"active": False})
    headers = {"Authorization": f"Bearer {token}", "Accept": "application/json"}
    assert app.test_client().get("/api/v1/me", headers=headers).status_code == 401


# ———— sign out ————


def test_signing_out(client, csrf, admin):
    resp = client.post("/logout", data={"_csrf": csrf})
    assert resp.status_code == 302 and resp.headers["Location"] == "/login"
    assert client.get("/app").status_code == 302


def test_signing_in_again_opens_the_same_keys(app, ada):
    again = person(app, "admin@example.com").login()
    assert again.identity.public_key == ada.identity.public_key and again.version == ada.version
