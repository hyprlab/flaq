"""Test fixtures.

Every test gets its own temporary data directory and database, so nothing
touches the developer's var/ and the tests run in any order. With
TEST_DATABASE_URL set (tools/check.sh postgres), the database is that
PostgreSQL one instead, emptied before each test.
"""

import os
import re

import pytest

CSRF_RE = re.compile(rb'name="csrf" content="([^"]+)"')


def _empty_postgres(url: str) -> None:
    from sqlalchemy import create_engine, text

    engine = create_engine(url.replace("postgresql://", "postgresql+psycopg2://", 1))
    with engine.begin() as conn:
        conn.execute(text("DROP SCHEMA public CASCADE; CREATE SCHEMA public"))
    engine.dispose()


@pytest.fixture()
def app(tmp_path, monkeypatch):
    if os.environ.get("TEST_DATABASE_URL"):
        monkeypatch.setenv("DATABASE_URL", os.environ["TEST_DATABASE_URL"])
        _empty_postgres(os.environ["TEST_DATABASE_URL"])
    monkeypatch.setenv("DATA_DIR", str(tmp_path))
    monkeypatch.setenv("WORKER_MINUTES", "0")
    monkeypatch.setenv("SECRET_KEY", "test-key")
    # Few rounds: the tests derive hundreds of sign-in secrets.
    monkeypatch.setenv("KDF_ITERATIONS", "1000")
    # Every test client is one address, and many tests make many accounts.
    monkeypatch.setenv("SIGN_UPS_PER_HOUR", "1000")

    # Config is read from the environment at import; rebuild it from the
    # variables above, for this test only.
    import flaq
    import flaq.config

    monkeypatch.setattr(flaq.config, "Config", flaq.config.from_environment())

    class TestConfig(flaq.config.Config):
        TESTING = True
        # Paused in releases, but its code stays tested (docs/CONNECT.md).
        FLAQ_CONNECT = True

    app = flaq.create_app(TestConfig)
    yield app
    with app.app_context():
        from flaq.models import db

        db.engine.dispose()  # close its SQLite connections now, not at exit


def token_for(client) -> str:
    """The session's CSRF token, read out of a page the way a browser would."""
    page = client.get("/admin/login", follow_redirects=True)
    return CSRF_RE.search(page.data).group(1).decode()


@pytest.fixture()
def client(app):
    return app.test_client()


@pytest.fixture()
def csrf(client):
    return token_for(client)


@pytest.fixture()
def post(client, csrf):
    """POST a JSON body with the session's CSRF header, the way api.js does."""

    def send(url, body=None):
        return client.post(url, json=body if body is not None else {}, headers={"X-CSRF": csrf})

    return send


def auth_for(app, email: str, password: str = "password1") -> str:
    """The sign-in secret an app derives from this password (docs/ENCRYPTION.md)."""
    from flaq import passwords

    with app.app_context():
        pre = passwords.prelogin(email)
        return passwords.auth_secret(password, pre["salt"], pre["iterations"])


@pytest.fixture()
def admin(app, client, csrf):
    """A signed-in admin, created through the setup wizard."""
    resp = client.post(
        "/setup",
        json={
            "username": "admin@example.com",
            "auth": auth_for(app, "admin@example.com"),
            "name": "Ada",
            "registration_open": True,
            "worker_minutes": 0,
        },
        headers={"X-CSRF": csrf},
    )
    assert resp.status_code == 200
    return {"username": "admin@example.com", "password": "password1"}


@pytest.fixture()
def second_user(app, admin):
    """A second, non-admin account, signed up from an app on a client of its
    own, keys and all; every request the client makes carries its token."""
    other = app.test_client()
    token = token_for(other)
    made = person(app, "other@example.com", client=other, csrf=token).register("Grace Hopper")
    other.environ_base["HTTP_AUTHORIZATION"] = f"Bearer {made.call.token}"
    return other, token


def person(app, email: str, password: str = "password1", client=None, csrf=None):
    """A Python client with end-to-end keys (tests/e2e_client.py), not yet signed in."""
    from .e2e_client import FlaskTransport, Person

    client = client or app.test_client()
    return Person(FlaskTransport(client, csrf or token_for(client)), email, password)


@pytest.fixture()
def ada(app, admin):
    """The admin, signed in through a client that holds keys."""
    return person(app, "admin@example.com").login()


@pytest.fixture()
def people(app, admin):
    """make(email, name): another person, registered and holding keys."""

    def make(email: str, name: str = ""):
        return person(app, email).register(name)

    return make


@pytest.fixture()
def livekit(monkeypatch):
    """What the server asks of LiveKit, recorded instead of sent."""
    from flaq import livekit_api

    asked: list[tuple[str, dict]] = []
    monkeypatch.setattr(livekit_api, "room_service", lambda method, payload: asked.append((method, payload)))
    return asked
