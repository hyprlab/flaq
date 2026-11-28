"""Bearer tokens for the desktop and phone apps."""

from flaq.auth import MAX_FAILURES
from flaq.models import ApiToken, User, db

from .conftest import auth_for
from .core_support import PASSWORD, query, team


def sign_in(app, email: str, password: str = PASSWORD, device: str = "Phone"):
    """POST /api/v1/auth/token from a client with no session, as an app does:
    with the sign-in secret derived from the password, never the password."""
    body = {"email": email, "auth": auth_for(app, email, password), "device": device}
    return app.test_client().post("/api/v1/auth/token", json=body)


def new_token(app, person) -> str:
    resp = sign_in(app, person.email)
    assert resp.status_code == 201, resp.get_data(as_text=True)
    return resp.get_json()["token"]


def bearer(app, token: str, method: str, url: str, body=None):
    headers = {"Authorization": f"Bearer {token}"}
    return app.test_client().open(url, method=method, json=body, headers=headers)


def test_create_and_use_without_csrf(app):
    ada, _grace = team(app)
    resp = sign_in(app, "ADA@example.com ")
    assert resp.status_code == 201
    data = resp.get_json()
    assert data["token"].startswith("flaq_") and data["user"]["id"] == ada.id
    assert data["identity"]["public_key"] == ada.keys.identity.public_key  # the app opens its backup
    row = next(t for t in query(app, ApiToken, user_id=ada.id) if t.name == "Phone")
    assert row.name == "Phone" and row.token_hash == ApiToken.digest(data["token"])
    assert data["token"] not in row.token_hash
    assert bearer(app, data["token"], "GET", "/api/v1/me").get_json()["user"]["id"] == ada.id
    general = ada.channel("general")["id"]
    body = ada.sealed(general, "from phone")
    sent = bearer(app, data["token"], "POST", f"/api/v1/conversations/{general}/messages", body)
    assert sent.status_code == 201
    # The same post on a cookie session without the CSRF header is refused.
    assert ada.client.post(f"/api/v1/conversations/{general}/messages", json=body).status_code == 400
    row = next(t for t in query(app, ApiToken, user_id=ada.id) if t.name == "Phone")
    assert row.last_used_at is not None


def test_wrong_password_and_throttle(app):
    ada, _grace = team(app)
    assert sign_in(app, ada.email, "wrong-password").get_json()["error"] == "Wrong email or password."
    assert sign_in(app, "nobody@example.com").status_code == 401
    assert app.test_client().post("/api/v1/auth/token", json={}).status_code == 401
    # A password sent as it is (an outdated app) is refused, and never hashed.
    plain = {"email": ada.email, "auth": PASSWORD}
    assert "out of date" in app.test_client().post("/api/v1/auth/token", json=plain).get_json()["error"]
    for _ in range(MAX_FAILURES - 1):
        assert sign_in(app, ada.email, "wrong-password").status_code == 401
    assert sign_in(app, ada.email).status_code == 429  # even with the right password now
    assert sign_in(app, "grace@example.com").status_code == 201  # another account is not held up


def test_unknown_and_missing_tokens(app):
    team(app, 1)
    assert bearer(app, "flaq_not-a-token", "GET", "/api/v1/me").status_code == 401
    assert app.test_client().get("/api/v1/me", headers={"Authorization": "Bearer "}).status_code == 401


def test_query_token_only_on_the_socket_path(app):
    ada, _grace = team(app)
    token = new_token(app, ada)
    assert app.test_client().get(f"/api/v1/me?token={token}").status_code == 401


def test_revoke_the_current_token(app):
    ada, _grace = team(app)
    token, other = new_token(app, ada), new_token(app, ada)
    assert bearer(app, token, "DELETE", "/api/v1/auth/token").status_code == 200
    assert bearer(app, token, "GET", "/api/v1/me").status_code == 401
    assert bearer(app, other, "GET", "/api/v1/me").status_code == 200


def test_list_and_revoke_by_id(app):
    ada, grace = team(app)
    token, graces = new_token(app, ada), new_token(app, grace)
    # Each person's test app is signed in too, as "tests".
    listed = next(t for t in ada.ok("GET", "/api/v1/auth/tokens")["tokens"] if t["name"] == "Phone")
    assert listed["created_at"]
    graces_id = next(t.id for t in query(app, ApiToken, user_id=grace.id) if t.name == "Phone")
    ada.ok("DELETE", f"/api/v1/auth/tokens/{graces_id}")  # not hers: nothing happens
    assert bearer(app, graces, "GET", "/api/v1/me").status_code == 200
    ada.ok("DELETE", f"/api/v1/auth/tokens/{listed['id']}")
    assert bearer(app, token, "GET", "/api/v1/me").status_code == 401
    assert [t["name"] for t in ada.ok("GET", "/api/v1/auth/tokens")["tokens"]] == ["tests"]


def test_the_list_marks_the_app_asking(app):
    (ada,) = team(app, 1)
    phone, laptop = new_token(app, ada), new_token(app, ada)
    listed = bearer(app, laptop, "GET", "/api/v1/auth/tokens").get_json()["tokens"]
    assert [t["current"] for t in listed] == [True, False, False]  # newest first: the laptop
    console = ada.client.get("/api/v1/auth/tokens", headers={"X-CSRF": ada.csrf}).get_json()["tokens"]
    assert not any(t["current"] for t in console)  # the admin console's browser
    assert bearer(app, phone, "GET", "/api/v1/auth/tokens").get_json()["tokens"][1]["current"]


def test_deactivated_people_are_refused(app):
    ada, grace, alan = team(app, 3)
    graces, alans = new_token(app, grace), new_token(app, alan)
    ada.ok("POST", f"/admin/users/{grace.id}/active", {"active": False})
    assert bearer(app, graces, "GET", "/api/v1/me").status_code == 401
    # The right password learns why; a wrong one still learns nothing.
    refused = sign_in(app, grace.email)
    assert refused.status_code == 403 and "deactivated" in refused.get_json()["error"]
    with app.app_context():  # a token that outlived its account's deactivation
        db.session.get(User, alan.id).is_active = False
        db.session.commit()
    assert bearer(app, alans, "GET", "/api/v1/me").status_code == 401
