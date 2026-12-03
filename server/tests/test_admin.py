"""The admin routes: instance settings, its numbers, and registration. The
people are test_admin_people.py; Turnstile has its own file."""

import pytest

from flaq.models import User, get_setting

from .conftest import auth_for


def setting(app, key):
    with app.app_context():
        return get_setting(key)


def user(app, username) -> User | None:
    with app.app_context():
        return User.query.filter_by(username=username).first()


def signs_in(app, username, password) -> bool:
    """Whether an app's sign-in with this password goes through."""
    body = {"email": username, "auth": auth_for(app, username, password)}
    return app.test_client().post("/api/v1/auth/token", json=body).status_code == 201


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


def test_the_settings_page_shows_the_saved_values(client, post, admin):
    post("/admin/instance", {"worker_minutes": 45, "max_upload_mb": 60})
    html = client.get("/admin/settings").data.decode()
    assert 'id="inst-worker" min="0" max="1440" step="1" value="45"' in html
    assert 'id="inst-upload" min="1" max="4096" step="1" value="60"' in html


def test_an_app_reads_what_the_console_shows(client, post, admin):
    post("/admin/instance", {"worker_minutes": 45, "max_upload_mb": 60})
    post("/admin/registration", {"open": True})
    state = client.get("/admin/state").get_json()
    assert (state["worker_minutes"], state["max_upload_mb"], state["registration_open"]) == (45, 60, True)
    assert state["database"] == "sqlite" and state["stats"]["people"] == 1 and state["address"]
    assert state["mail"]["has_password"] is False and "password" not in state["mail"]
    assert state["turnstile"]["on"] is False and "policy" in state["homes"] and state["version"]


def test_an_apps_console_link_opens_the_page_asked_for(client, post, admin):
    url = post("/api/v1/admin/session", {"page": "security"}).get_json()["url"]
    landed = client.get(url.removeprefix("http://localhost"))
    assert landed.status_code == 302 and landed.headers["Location"].endswith("/admin/security")
    other = post("/api/v1/admin/session", {"page": "nowhere"}).get_json()["url"]
    assert client.get(other.removeprefix("http://localhost")).headers["Location"].endswith("/admin")


def test_the_settings_page_defaults(client, admin):
    html = client.get("/admin/settings").data.decode()
    # The wizard stored worker_minutes 0; nothing stored an upload limit.
    assert 'id="inst-worker" min="0" max="1440" step="1" value="0"' in html
    assert 'id="inst-upload" min="1" max="4096" step="1" value="1024"' in html


def test_the_new_upload_limit_is_what_uploads_get(app, client, post, admin):
    post("/admin/instance", {"max_upload_mb": 5})
    assert client.get("/api/v1/bootstrap").get_json()["limits"]["upload_mb"] == 5


def stats(client) -> dict:
    return client.get("/admin/users", headers={"Accept": "application/json"}).get_json()["stats"]


def test_the_instance_numbers(app, client, ada, people, post):
    from flaq.models import File, db

    people("other@example.com", "Grace Hopper")
    general = ada.ok("GET", "/api/v1/conversations")["conversations"][0]["id"]
    for text in ("one", "two"):
        ada.send(general, text)
    with app.app_context():
        db.session.add(
            File(user_id=1, conversation_id=general, kind="file", size=3 * 1048576 // 2, storage_key="k" * 32)
        )
        db.session.commit()
    assert stats(client) == {"people": 2, "channels": 2, "messages": 2, "storage": "1.5 MB", "sockets": 0}
    post("/admin/users/2/active", {"active": False})
    assert stats(client)["people"] == 1


def test_the_numbers_render_on_the_overview(client, admin):
    html = client.get("/admin").data.decode()
    assert '<dt>People</dt><dd data-stat="people">1</dd>' in html
    assert '<dd data-stat="storage">0 MB</dd>' in html
    assert "built-in method" not in html


@pytest.mark.parametrize(
    "size, shown", [(0, "0 MB"), (1048576, "1 MB"), (1572864, "1.5 MB"), (5 * 1024**3 // 2, "2.5 GB")]
)
def test_file_sizes(size, shown):
    from flaq.formats import file_size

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
    assert ('id="reg-open" checked' in client.get("/admin/settings").data.decode()) is is_open


def test_registration_falls_back_to_the_environment(app, client, csrf, admin):
    """The wizard stores a choice, which wins; with nothing stored,
    ALLOW_REGISTRATION decides."""
    from flaq.models import Setting, db

    with app.app_context():
        db.session.delete(db.session.get(Setting, "registration_open"))
        db.session.commit()
    app.config["ALLOW_REGISTRATION"] = False
    assert client.get("/.well-known/flaq").get_json()["registration"] == "closed"
    app.config["ALLOW_REGISTRATION"] = True
    assert client.get("/.well-known/flaq").get_json()["registration"] == "open"


def test_numbers_dates_and_sizes_follow_the_page_language(monkeypatch):
    from datetime import datetime

    from flaq import formats

    monkeypatch.setattr(formats, "language", lambda: "de")
    assert formats.number(1234) == "1.234" and formats.number("12 MB") == "12 MB"
    assert formats.file_size(1572864) == "1,5 MB"
    assert formats.short_date(datetime(2026, 11, 3)) == "3. Nov."
    assert formats.short_date(datetime(2025, 11, 3), year=True) == "3. Nov. 2025"
