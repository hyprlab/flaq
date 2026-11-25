"""The admin routes: instance settings, its numbers, and registration. The
people are test_admin_people.py; Turnstile has its own file."""

import pytest

from tack.models import User, get_setting

from .conftest import token_for


def setting(app, key):
    with app.app_context():
        return get_setting(key)


def user(app, username) -> User | None:
    with app.app_context():
        return User.query.filter_by(username=username).first()


def signs_in(app, username, password) -> bool:
    other = app.test_client()
    token = token_for(other)
    return (
        other.post("/login", data={"_csrf": token, "username": username, "password": password}).status_code
        == 302
    )


# ———— instance ————


@pytest.mark.parametrize(
    "body, error",
    [
        ({"worker_minutes": "x"}, "The background interval must be a number."),
        ({"worker_minutes": None}, "The background interval must be a number."),
        ({"worker_minutes": [1]}, "The background interval must be a number."),
        ({"worker_minutes": -1}, "The background interval must be between 0 and 1440."),
        ({"worker_minutes": 1441}, "The background interval must be between 0 and 1440."),
        ({"max_upload_mb": "abc"}, "The largest upload must be a number."),
        ({"max_upload_mb": 0}, "The largest upload must be between 1 and 4096."),
        ({"max_upload_mb": 4097}, "The largest upload must be between 1 and 4096."),
    ],
)
def test_instance_settings_are_checked(app, post, admin, body, error):
    resp = post("/admin/instance", body)
    assert resp.status_code == 400 and resp.get_json() == {"error": error}


@pytest.mark.parametrize(
    "body, key, stored",
    [
        ({"worker_minutes": 0}, "worker_minutes", "0"),
        ({"worker_minutes": 1440}, "worker_minutes", "1440"),
        ({"worker_minutes": "30"}, "worker_minutes", "30"),
        ({"max_upload_mb": 1}, "max_upload_mb", "1"),
        ({"max_upload_mb": 4096}, "max_upload_mb", "4096"),
        ({"max_upload_mb": 20.7}, "max_upload_mb", "20"),
    ],
)
def test_instance_settings_are_saved(app, post, admin, body, key, stored):
    assert post("/admin/instance", body).get_json() == {"ok": True}
    assert setting(app, key) == stored


def test_unknown_instance_keys_are_ignored(app, post, admin):
    assert post("/admin/instance", {"colour": "red"}).get_json() == {"ok": True}
    assert setting(app, "colour") is None


def test_a_valid_setting_before_an_invalid_one_is_still_saved(app, post, admin):
    resp = post("/admin/instance", {"worker_minutes": 30, "max_upload_mb": 0})
    assert resp.status_code == 400
    assert setting(app, "worker_minutes") == "30" and setting(app, "max_upload_mb") is None


def test_the_admin_section_shows_the_saved_values(client, post, admin):
    post("/admin/instance", {"worker_minutes": 45, "max_upload_mb": 60})
    html = client.get("/").data.decode()
    assert 'id="inst-worker" min="0" max="1440" step="1" value="45"' in html
    assert 'id="inst-upload" min="1" max="4096" step="1" value="60"' in html


def test_the_admin_section_defaults(client, admin):
    html = client.get("/").data.decode()
    # The wizard stored worker_minutes 0; nothing stored an upload limit.
    assert 'id="inst-worker" min="0" max="1440" step="1" value="0"' in html
    assert 'id="inst-upload" min="1" max="4096" step="1" value="1024"' in html


def test_the_new_upload_limit_is_what_uploads_get(app, client, post, admin):
    post("/admin/instance", {"max_upload_mb": 5})
    assert '"upload_mb": 5' in client.get("/").data.decode()


def stats(client) -> dict:
    return client.get("/admin/users", headers={"Accept": "application/json"}).get_json()["stats"]


def test_the_instance_numbers(app, client, csrf, post, second_user):
    from tack.models import File, db

    general = client.get("/api/v1/conversations").get_json()["conversations"][0]["id"]
    for text in ("one", "two"):
        client.post(
            f"/api/v1/conversations/{general}/messages", json={"text": text}, headers={"X-CSRF": csrf}
        )
    with app.app_context():
        db.session.add(
            File(
                user_id=1,
                conversation_id=general,
                name="a.bin",
                mime="application/octet-stream",
                kind="file",
                size=3 * 1048576 // 2,
                storage_key="k" * 32,
            )
        )
        db.session.commit()
    assert stats(client) == {"people": 2, "channels": 2, "messages": 2, "storage": "1.5 MB", "sockets": 0}
    post("/admin/users/2/active", {"active": False})
    assert stats(client)["people"] == 1


def test_the_numbers_render_in_the_section(client, admin):
    html = client.get("/").data.decode()
    assert '<dt>People</dt><dd data-stat="people">1</dd>' in html
    assert '<dd data-stat="storage">0 MB</dd>' in html
    assert "built-in method" not in html


@pytest.mark.parametrize(
    "size, shown", [(0, "0 MB"), (1048576, "1 MB"), (1572864, "1.5 MB"), (5 * 1024**3 // 2, "2.5 GB")]
)
def test_file_sizes(size, shown):
    from tack.admin import file_size

    assert file_size(size) == shown


# ———— registration ————


@pytest.mark.parametrize(
    "body, is_open",
    [
        ({"open": True}, True),
        ({"open": False}, False),
        ({}, False),
        ({"open": "yes"}, True),
    ],
)
def test_registration(app, client, post, admin, body, is_open):
    assert post("/admin/registration", body).get_json() == {"ok": True, "open": is_open}
    assert setting(app, "registration_open") == ("1" if is_open else "0")
    assert ('id="reg-open" checked' in client.get("/").data.decode()) is is_open


def test_registration_falls_back_to_the_environment(app, client, csrf, admin):
    """The wizard stores a choice, which wins; with nothing stored,
    ALLOW_REGISTRATION decides."""
    from tack.models import Setting, db

    client.post("/logout", headers={"X-CSRF": csrf})
    with app.app_context():
        db.session.delete(db.session.get(Setting, "registration_open"))
        db.session.commit()
    app.config["ALLOW_REGISTRATION"] = False
    assert b"Create an account" not in client.get("/login").data
    assert client.get("/register").status_code == 302
    app.config["ALLOW_REGISTRATION"] = True
    assert b"Create an account" in client.get("/login").data
    assert client.get("/register").status_code == 200
