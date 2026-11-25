"""Settings > Admin > People: the list, creating an account, resetting a
password, the admin flag, and deactivation."""

import pytest

from tack.models import ApiToken

from .test_admin import signs_in, user

# ———— users ————


@pytest.mark.parametrize("username", ["", "nope", "a@b", "a b@c.de", "x" * 75 + "@e.com", None])
def test_new_users_need_an_email(post, admin, username):
    resp = post("/admin/users", {"username": username, "password": "password1"})
    assert resp.status_code == 400 and resp.get_json() == {"error": "Enter a valid email address."}


def test_the_email_is_checked_before_the_password(post, admin):
    resp = post("/admin/users", {"username": "bad", "password": "x"})
    assert resp.get_json() == {"error": "Enter a valid email address."}


@pytest.mark.parametrize("password", ["", "1234567", None])
def test_new_users_need_a_long_password(post, admin, password):
    resp = post("/admin/users", {"username": "b@example.com", "password": password})
    assert resp.status_code == 400
    assert resp.get_json() == {"error": "Passwords need at least 8 characters."}


def test_emails_are_unique_whatever_the_case(post, admin):
    resp = post("/admin/users", {"username": "  ADMIN@Example.com ", "password": "password1"})
    assert resp.status_code == 409
    assert resp.get_json() == {"error": "An account with that email already exists."}


def test_creating_a_user(app, post, admin):
    resp = post(
        "/admin/users",
        {"username": "  New@Example.COM ", "password": "password1", "name": "  " + "n" * 130, "is_admin": 1},
    )
    body = resp.get_json()
    assert resp.status_code == 200 and body["ok"] is True
    created = user(app, "new@example.com")
    assert body["id"] == created.id
    assert created.name == "n" * 120 and created.is_admin is True
    assert signs_in(app, "new@example.com", "password1")


def test_a_created_user_without_a_name_or_admin_flag(app, post, admin):
    post("/admin/users", {"username": "plain@example.com", "password": "password1", "name": "  "})
    created = user(app, "plain@example.com")
    assert created.name is None and created.is_admin is False


def test_the_people_list(app, client, csrf, second_user):
    other, token = second_user
    general = other.get("/api/v1/conversations").get_json()["conversations"][0]["id"]
    other.post(f"/api/v1/conversations/{general}/messages", json={"text": "hi"}, headers={"X-CSRF": token})
    people = client.get("/admin/users").get_json()["users"]
    assert [p["email"] for p in people] == ["admin@example.com", "other@example.com"]
    grace = people[1]
    assert (grace["name"], grace["handle"], grace["is_admin"], grace["is_active"], grace["messages"]) == (
        "Grace Hopper",
        "other",
        False,
        True,
        1,
    )
    assert grace["created_at"].endswith("Z") and people[0]["messages"] == 0


def test_the_people_list_is_not_rendered_into_every_page(client, second_user):
    """It is fetched when the section opens, so ordinary page loads don't count messages."""
    html = client.get("/").data.decode()
    assert 'id="admin-people"' in html and "other@example.com" not in html


def test_a_created_person_is_announced(app, post, admin, monkeypatch):
    from tack import events

    seen = []
    monkeypatch.setattr(events, "publish", lambda ids, event: seen.append(event))
    body = post(
        "/admin/users", {"username": "new@example.com", "password": "password1", "name": "New"}
    ).get_json()
    assert body["user"]["email"] == "new@example.com" and body["user"]["messages"] == 0
    assert seen[-1]["type"] == "user.updated" and seen[-1]["user"]["display_name"] == "New"


# ———— reset a password ————


def test_resetting_a_password(app, client, post, second_user):
    other, token = second_user
    client.application.test_client().post(
        "/api/v1/auth/token", json={"email": "other@example.com", "password": "password1"}
    )
    assert post("/admin/users/2/password", {"new": "password9"}).get_json() == {"ok": True}
    assert signs_in(app, "other@example.com", "password9")
    # The user's own session ends with the old password, and their apps are signed out.
    assert other.get("/api/v1/me", headers={"Accept": "application/json"}).status_code == 401
    with app.app_context():
        assert ApiToken.query.count() == 0


@pytest.mark.parametrize("body", [{"new": "short"}, {}])
def test_a_reset_password_needs_eight_characters(post, second_user, body):
    resp = post("/admin/users/2/password", body)
    assert resp.status_code == 400
    assert resp.get_json() == {"error": "Passwords need at least 8 characters."}


def test_resetting_your_own_password_here_signs_you_out(client, post, admin):
    """Unlike Settings > Account, the admin route does not sign the session back in."""
    assert post("/admin/users/1/password", {"new": "password2"}).status_code == 200
    assert client.get("/api/v1/me", headers={"Accept": "application/json"}).status_code == 401


# ———— admin flag and deactivation ————


def test_toggling_admin(app, post, second_user):
    assert post("/admin/users/2/toggle-admin").get_json() == {"ok": True, "is_admin": True}
    assert user(app, "other@example.com").is_admin is True
    assert post("/admin/users/2/toggle-admin").get_json() == {"ok": True, "is_admin": False}


def test_an_admin_cannot_change_their_own_flag(post, admin):
    resp = post("/admin/users/1/toggle-admin")
    assert resp.status_code == 400
    assert resp.get_json() == {"error": "You can't change your own admin status."}


def test_an_admin_cannot_deactivate_themselves(post, admin):
    resp = post("/admin/users/1/active", {"active": False})
    assert resp.status_code == 400
    assert resp.get_json() == {"error": "You can't deactivate your own account."}


def test_deactivating_and_reactivating(app, client, post, second_user):
    other, token = second_user
    client.application.test_client().post(
        "/api/v1/auth/token", json={"email": "other@example.com", "password": "password1"}
    )
    general = other.get("/api/v1/conversations").get_json()["conversations"][0]["id"]
    other.post(
        f"/api/v1/conversations/{general}/messages", json={"text": "still here"}, headers={"X-CSRF": token}
    )

    assert post("/admin/users/2/active", {"active": False}).get_json() == {"ok": True, "active": False}
    assert user(app, "other@example.com").is_active is False
    # Signed out everywhere, and kept out; what they wrote stays.
    assert other.get("/", headers={"Accept": "text/html"}).status_code == 302
    assert not signs_in(app, "other@example.com", "password1")
    with app.app_context():
        assert ApiToken.query.count() == 0
    texts = [
        m["text"] for m in client.get(f"/api/v1/conversations/{general}/messages").get_json()["messages"]
    ]
    assert "still here" in texts

    assert post("/admin/users/2/active", {"active": True}).get_json() == {"ok": True, "active": True}
    assert signs_in(app, "other@example.com", "password1")


def test_the_old_delete_route_is_gone(post, second_user):
    assert post("/admin/users/2/delete").status_code in (404, 405)


@pytest.mark.parametrize(
    "url", ["/admin/users/99/password", "/admin/users/99/toggle-admin", "/admin/users/99/active"]
)
def test_a_missing_user_is_404(post, admin, url):
    assert post(url, {"new": "password1"}).status_code == 404
