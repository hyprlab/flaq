"""Signing up from an app (POST /api/v1/auth/register): the app derives the
secret as for signing in, gets a token at once, then makes its keys."""

import pytest

from flaq.models import ApiToken, User

from .conftest import auth_for, token_for


@pytest.fixture()
def stranger(app, admin):
    return app.test_client()


def register(client, **fields):
    email = fields.pop("email", "new@example.com")
    auth = auth_for(client.application, email.strip(), fields.pop("password", "password1"))
    body = {"name": "New Person", "email": email, "auth": auth, "device": "Laptop", **fields}
    return client.post("/api/v1/auth/register", json=body)


def test_signing_up(app, stranger):
    resp = register(stranger, email="  New@Example.com ", name="  " + "z" * 130)
    data = resp.get_json()
    assert resp.status_code == 201 and data["token"].startswith("flaq_")
    assert data["user"]["email"] == "new@example.com"
    assert data["identity"] == {
        "public_key": None,
        "signing_key": None,
        "kem_key": None,
        "kem_sig": None,
        "key_backup": None,
        "keys_version": 0,
    }
    headers = {"Authorization": f"Bearer {data['token']}"}
    assert stranger.get("/api/v1/me", headers=headers).status_code == 200
    with app.app_context():
        created = User.query.filter_by(username="new@example.com").one()
        assert created.is_admin is False and created.name == "z" * 120
        assert created.check_password(auth_for(app, "new@example.com"))
        assert ApiToken.query.filter_by(user_id=created.id).one().name == "Laptop"


def test_signing_up_makes_keys_and_reads_history_once_shared(ada, people):
    general = ada.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    ada.send(general, "Said before Grace came")
    grace = people("grace@example.com", "Grace Hopper")
    assert grace.version == 1
    ada.share_keys()
    assert grace.history(general)[-1] == "Said before Grace came"


def test_people_choose_their_username_when_they_sign_up(app, stranger):
    resp = register(stranger, handle="@Grace.H")
    assert resp.status_code == 201 and resp.get_json()["user"]["handle"] == "grace.h"
    taken = register(stranger, email="other@example.com", handle="grace.h")
    assert taken.status_code == 409 and taken.get_json()["error"] == "@grace.h is taken."
    assert register(stranger, email="other@example.com", handle="here").status_code == 409
    assert register(stranger, email="other@example.com", handle="no spaces").status_code == 400
    made = register(stranger, email="other@example.com").get_json()
    assert made["user"]["handle"] == "other", "without one, the address gives it"


@pytest.mark.parametrize("name", ["", "   "])
def test_sign_up_needs_a_full_name(app, stranger, name):
    resp = register(stranger, name=name)
    assert resp.status_code == 400 and resp.get_json()["error"] == "Enter your full name."


@pytest.mark.parametrize(
    "fields, status, error",
    [
        ({"email": "not-an-email"}, 400, "Enter a valid email address."),
        ({"email": "x" * 75 + "@e.com"}, 400, "Enter a valid email address."),
        ({"email": "ADMIN@example.com"}, 409, "An account with that email already exists."),
        ({"auth": "password1"}, 400, "This app is out of date. Please update it."),
    ],
)
def test_sign_up_refusals(app, stranger, fields, status, error):
    resp = register(stranger, name="Keep me", **fields)
    assert resp.status_code == status and resp.get_json()["error"] == error
    with app.app_context():
        assert User.query.count() == 1


def test_a_closed_server_takes_no_one_new(stranger, post):
    post("/admin/registration", {"open": False})
    resp = register(stranger)
    assert resp.status_code == 403
    assert (
        resp.get_json()["error"]
        == "This server is not taking new accounts. Ask its admin for an invite link."
    )


def test_one_address_cant_sign_up_without_end(app, stranger):
    from flaq.auth import Throttle

    app.extensions["sign_up_throttle"] = Throttle(8, 3600)
    for n in range(8):
        assert register(stranger, email=f"p{n}@example.com").status_code == 201
    resp = register(stranger, email="p9@example.com")
    assert resp.status_code == 429


def test_a_new_account_is_announced(stranger, monkeypatch):
    from flaq import events

    seen = []
    monkeypatch.setattr(events, "publish", lambda ids, event: seen.append((ids, event)))
    register(stranger)
    ids, event = seen[-1]
    assert ids is None and event["type"] == "user.updated" and event["user"]["name"] == "New Person"


def test_the_first_account_on_a_server_is_its_admin(app):
    """Before setup the server answers 503; a server set up with no account
    (the CLI's) makes the first sign-up its admin."""
    client = app.test_client()
    resp = register(client)
    assert resp.status_code == 503
    assert "is not set up yet" in resp.get_json()["error"]
    app.extensions["setup_done"] = True
    assert register(client).status_code == 201
    with app.app_context():
        assert User.query.one().is_admin is True


def test_the_csrf_token_is_not_needed(stranger):
    assert token_for(stranger)  # a browser session exists, and isn't asked for
    assert register(stranger).status_code == 201
