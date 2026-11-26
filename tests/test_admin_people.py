"""Settings > Admin > People: the list, creating an account, resetting a
password, the admin flag, and deactivation.

An admin's page derives the sign-in secret for the password they choose
(docs/ENCRYPTION.md) and sends that, never the password; so do these tests."""

import pytest

from tack.models import ApiToken

from .conftest import auth_for, person
from .test_admin import signs_in, user

OUTDATED = "This app is out of date. Reload the page."


def create(app, post, email, password="password1", **fields):
    return post("/admin/users", {"username": email, "auth": auth_for(app, email.strip(), password), **fields})


# ———— users ————


@pytest.mark.parametrize("username", ["", "nope", "a@b", "a b@c.de", "x" * 75 + "@e.com", None])
def test_new_users_need_an_email(app, post, admin, username):
    resp = post("/admin/users", {"username": username, "auth": auth_for(app, "a@example.com")})
    assert resp.status_code == 400 and resp.get_json() == {"error": "Enter a valid email address."}


def test_the_email_is_checked_before_the_secret(post, admin):
    resp = post("/admin/users", {"username": "bad", "auth": "x"})
    assert resp.get_json() == {"error": "Enter a valid email address."}


@pytest.mark.parametrize("body", [{"auth": ""}, {"auth": None}, {"password": "password1"}, {"auth": "short"}])
def test_a_password_itself_is_never_taken(app, post, admin, body):
    """The server never sees passwords: a page that sends one is out of date."""
    resp = post("/admin/users", {"username": "b@example.com", **body})
    assert resp.status_code == 400 and resp.get_json() == {"error": OUTDATED}
    assert user(app, "b@example.com") is None


def test_emails_are_unique_whatever_the_case(app, post, admin):
    resp = create(app, post, "  ADMIN@Example.com ")
    assert resp.status_code == 409
    assert resp.get_json() == {"error": "An account with that email already exists."}


def test_creating_a_user(app, post, admin):
    resp = create(app, post, "  New@Example.COM ", name="  " + "n" * 130, is_admin=1)
    body = resp.get_json()
    assert resp.status_code == 200 and body["ok"] is True
    created = user(app, "new@example.com")
    assert body["id"] == created.id
    assert created.name == "n" * 120 and created.is_admin is True
    assert created.public_key is None and created.keys_version == 0  # keys come with the first sign-in
    assert signs_in(app, "new@example.com", "password1")


def test_a_created_person_makes_keys_on_first_sign_in_and_reads_history(app, post, ada):
    general = ada.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    ada.send(general, "Welcome aboard")
    create(app, post, "new@example.com", "temporary1", name="New")
    new = person(app, "new@example.com", "temporary1").login()
    assert new.version == 1
    assert ada.share_keys() >= 1
    assert new.history(general)[-1] == "Welcome aboard"


def test_a_created_user_without_a_name_or_admin_flag(app, post, admin):
    create(app, post, "plain@example.com", name="  ")
    created = user(app, "plain@example.com")
    assert created.name is None and created.is_admin is False


def test_the_people_list(app, client, admin, people):
    grace = people("other@example.com", "Grace Hopper")
    general = grace.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    grace.send(general, "hi")
    listed = client.get("/admin/users").get_json()["users"]
    assert [p["email"] for p in listed] == ["admin@example.com", "other@example.com"]
    row = listed[1]
    assert (row["name"], row["handle"], row["is_admin"], row["is_active"], row["messages"]) == (
        "Grace Hopper",
        "other",
        False,
        True,
        1,
    )
    assert row["created_at"].endswith("Z") and listed[0]["messages"] == 0


def test_the_people_list_is_not_rendered_into_every_page(client, second_user):
    """It is fetched when the section opens, so ordinary page loads don't count messages."""
    html = client.get("/").data.decode()
    assert 'id="admin-people"' in html and "other@example.com" not in html


def test_a_created_person_is_announced(app, post, admin, monkeypatch):
    from tack import events

    seen = []
    monkeypatch.setattr(events, "publish", lambda ids, event: seen.append(event))
    body = create(app, post, "new@example.com", name="New").get_json()
    assert body["user"]["email"] == "new@example.com" and body["user"]["messages"] == 0
    assert seen[-1]["type"] == "user.updated" and seen[-1]["user"]["display_name"] == "New"


# ———— reset a password ————


def reset(app, post, user_id, email, password="password9"):
    return post(f"/admin/users/{user_id}/password", {"auth": auth_for(app, email, password)})


def test_resetting_a_password(app, client, post, second_user):
    other, token = second_user
    app.test_client().post(
        "/api/v1/auth/token", json={"email": "other@example.com", "auth": auth_for(app, "other@example.com")}
    )
    assert reset(app, post, 2, "other@example.com").get_json() == {"ok": True}
    assert signs_in(app, "other@example.com", "password9")
    assert not signs_in(app, "other@example.com", "password1")
    # The user's own session ends with the old password, and their apps are signed out.
    assert other.get("/api/v1/me", headers={"Accept": "application/json"}).status_code == 401
    with app.app_context():
        assert ApiToken.query.count() == 0
    # Nobody can open the old key backup now, so the identity goes with it.
    gone = user(app, "other@example.com")
    assert (gone.public_key, gone.key_backup, gone.keys_version) == (None, None, 1)


@pytest.mark.parametrize("body", [{"new": "password9"}, {"auth": "short"}, {}])
def test_a_reset_takes_only_a_derived_secret(post, second_user, body):
    resp = post("/admin/users/2/password", body)
    assert resp.status_code == 400 and resp.get_json() == {"error": OUTDATED}


def test_after_a_reset_history_opens_once_a_teammate_is_online(app, post, ada, people):
    grace = people("grace@example.com", "Grace Hopper")
    general = ada.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    dm = ada.ok("POST", "/api/v1/dms", {"user_ids": [grace.id]})["conversation"]["id"]
    ada.send(general, "For everyone")
    grace.send(dm, "Signed before the reset")
    reset(app, post, grace.id, "grace@example.com")
    grace = person(app, "grace@example.com", "password9").login()
    assert grace.version == 2  # a new identity
    ada.share_keys()  # Ada's app comes online and shares with it
    assert grace.history(general)[-1] == "For everyone"
    assert grace.history(dm) == ["Signed before the reset"]
    # What Grace signed with her first identity still checks out for Ada.
    assert ada.history(dm) == ["Signed before the reset"]


def test_resetting_your_own_password_here_signs_you_out(app, client, post, admin):
    """Unlike Settings > Account, the admin route does not sign the session back in."""
    assert reset(app, post, 1, "admin@example.com", "password2").status_code == 200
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


def test_deactivating_and_reactivating(app, post, ada, people):
    grace = people("other@example.com", "Grace Hopper")
    app.test_client().post(
        "/api/v1/auth/token", json={"email": "other@example.com", "auth": auth_for(app, "other@example.com")}
    )
    general = grace.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    grace.send(general, "still here")

    assert post("/admin/users/2/active", {"active": False}).get_json() == {"ok": True, "active": False}
    assert user(app, "other@example.com").is_active is False
    # Signed out everywhere, and kept out; what they wrote stays.
    status, _, _ = grace.call("GET", "/api/v1/me")
    assert status == 401
    assert not signs_in(app, "other@example.com", "password1")
    with app.app_context():
        assert ApiToken.query.count() == 0
    assert "still here" in ada.history(general)

    assert post("/admin/users/2/active", {"active": True}).get_json() == {"ok": True, "active": True}
    assert signs_in(app, "other@example.com", "password1")


def test_the_old_delete_route_is_gone(post, second_user):
    assert post("/admin/users/2/delete").status_code in (404, 405)


@pytest.mark.parametrize(
    "url", ["/admin/users/99/password", "/admin/users/99/toggle-admin", "/admin/users/99/active"]
)
def test_a_missing_user_is_404(app, post, admin, url):
    assert post(url, {"auth": auth_for(app, "x@example.com"), "active": True}).status_code == 404
