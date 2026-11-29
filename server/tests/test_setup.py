"""The first-run wizard: shown while there are no users, then never again."""

import pytest

from flaq.models import User, get_setting

from .conftest import auth_for


def submit(client, csrf, **fields):
    """The wizard's post: the page derives the sign-in secret, never sending the password."""
    good = {"username": "admin@example.com", "auth": auth_for(client.application, "admin@example.com")}
    return client.post("/setup", json={**good, **fields}, headers={"X-CSRF": csrf})


def test_the_wizard_page(client):
    html = client.get("/setup").data.decode()
    assert "<title>Set up Flaq</title>" in html
    assert 'data-step="3"' in html and 'id="wiz-worker" type="number" min="0" max="1440"' in html


@pytest.mark.parametrize(
    "fields, error",
    [
        ({"username": "nope"}, "Enter a valid email address."),
        ({"username": None}, "Enter a valid email address."),
        ({"username": "x" * 75 + "@e.com"}, "Enter a valid email address."),
        ({"auth": "password1"}, "This app is out of date. Please update it."),
        ({"auth": None}, "This app is out of date. Please update it."),
        ({"worker_minutes": "x"}, "The background interval must be a number."),
        ({"worker_minutes": None}, "The background interval must be a number."),
        ({"worker_minutes": -1}, "The background interval must be between 0 and 1440 minutes."),
        ({"worker_minutes": 1441}, "The background interval must be between 0 and 1440 minutes."),
    ],
)
def test_refusals_create_nothing(app, client, csrf, fields, error):
    resp = submit(client, csrf, **fields)
    assert resp.status_code == 400 and resp.get_json() == {"error": error}
    assert client.get("/admin").headers["Location"].endswith("/setup")
    with app.app_context():
        assert User.query.count() == 0


def test_setting_up(app, client, csrf):
    resp = submit(
        client,
        csrf,
        username="  Admin@Example.COM ",
        name="  Ada  ",
        registration_open=False,
        worker_minutes="30",
    )
    data = resp.get_json()
    # Signed in to the admin console; the admin's keys are made by the app.
    assert resp.status_code == 200 and data == {"ok": True, "user_id": 1}
    assert client.get_cookie("remember_token") is not None
    assert client.get("/admin").status_code == 200
    with app.app_context():
        admin = User.query.one()
        assert (admin.username, admin.name, admin.is_admin) == ("admin@example.com", "Ada", True)
        assert admin.check_password(auth_for(app, "admin@example.com"))
        assert get_setting("registration_open") == "0" and get_setting("worker_minutes") == "30"


def test_the_defaults(app, client, csrf):
    submit(client, csrf, name="   ")
    with app.app_context():
        assert User.query.one().name is None
        # The background interval is the WORKER_MINUTES the server runs with (0 in tests).
        assert get_setting("registration_open") == "1" and get_setting("worker_minutes") == "0"
        assert get_setting("max_upload_mb") is None


def test_the_wizard_runs_once(client, csrf):
    submit(client, csrf)
    again = submit(client, csrf, username="b@example.com")
    assert again.status_code == 409 and again.get_json() == {"error": "This server is already set up."}
    assert client.get("/setup").headers["Location"].endswith("/admin/login")


def test_after_setup_a_stranger_sees_sign_in(app, client, csrf):
    submit(client, csrf)
    stranger = app.test_client()
    assert stranger.get("/setup").headers["Location"].endswith("/admin/login")
    assert stranger.get("/admin").headers["Location"].startswith("/admin/login")


def test_the_apps_hear_the_server_isnt_set_up(client):
    for path in ("/.well-known/flaq", "/api/v1/bootstrap"):
        resp = client.get(path)
        assert resp.status_code == 503 and "is not set up yet" in resp.get_json()["error"]


def test_the_last_step_gives_the_address_for_the_apps(client):
    html = client.get("/setup").data.decode()
    assert '<code id="wiz-invite-url">http://localhost</code>' in html
    assert "Open the admin console" in html


def test_the_wizard_speaks_of_the_first_channels(client):
    html = client.get("/setup").data.decode()
    assert "#general" in html and "#random" in html
    assert 'id="wiz-upload" type="number" min="1" max="4096" step="1" value="1024"' in html


def test_the_upload_limit(app, client, csrf):
    assert submit(client, csrf, max_upload_mb="250").status_code == 200
    with app.app_context():
        assert get_setting("max_upload_mb") == "250"


@pytest.mark.parametrize("upload", [0, 4097, "lots"])
def test_a_bad_upload_limit_creates_nothing(app, client, csrf, upload):
    resp = submit(client, csrf, max_upload_mb=upload)
    assert resp.status_code == 400 and resp.get_json()["error"].startswith("The largest upload must be")
    with app.app_context():
        assert User.query.count() == 0


def test_setup_makes_the_first_channels_with_the_admin_in_them(client, csrf):
    submit(client, csrf)
    convs = client.get("/api/v1/conversations").get_json()["conversations"]
    assert sorted(c["name"] for c in convs) == ["general", "random"]
    assert all(c["membership"] is not None for c in convs)


def test_the_prelogin_answer_is_open_before_setup(client):
    """The wizard derives the admin's secret before any account exists."""
    resp = client.get("/api/v1/auth/prelogin?email=admin@example.com")
    assert resp.status_code == 200 and set(resp.get_json()) == {"salt", "iterations"}


def test_the_admin_made_by_setup_gets_keys_from_the_app(app, client, csrf):
    from .conftest import person

    submit(client, csrf)
    ada = person(app, "admin@example.com").login()
    general = ada.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    ada.send(general, "First words")
    assert ada.history(general)[-1] == "First words"
