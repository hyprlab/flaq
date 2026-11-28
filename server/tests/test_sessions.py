"""Transactions and sessions: a savepoint rolls back instead of committing,
and a new password ends the account's other sessions."""

from flaq.models import Setting, db

from .conftest import auth_for, token_for


def test_a_savepoint_rolls_back_with_its_transaction(app):
    """The sqlite3 driver's own transaction handling commits a released
    savepoint; SQLAlchemy begins transactions itself so it doesn't."""
    with app.app_context():
        with db.session.begin_nested():
            db.session.add(Setting(key="kept-only-if-committed", value="1"))
        db.session.rollback()
        assert db.session.get(Setting, "kept-only-if-committed") is None
        try:
            with db.session.begin_nested():
                db.session.add(Setting(key="inner", value="1"))
                raise ValueError
        except ValueError:
            pass
        db.session.add(Setting(key="outer", value="1"))
        db.session.commit()
        assert db.session.get(Setting, "inner") is None and db.session.get(Setting, "outer").value == "1"


def test_a_new_password_ends_the_consoles_other_sessions(app, client, csrf, admin):
    """Another browser signed in to the admin console is signed out; the one
    that changed it carries on."""
    other = app.test_client()
    body = {"username": "admin@example.com", "auth": auth_for(app, "admin@example.com"), "remember": True}
    other.post("/admin/login", json=body, headers={"X-CSRF": token_for(other)})
    json = {"Accept": "application/json"}
    assert other.get("/api/v1/me", headers=json).status_code == 200
    secrets = {
        "current": auth_for(app, "admin@example.com"),
        "new": auth_for(app, "admin@example.com", "pw2"),
    }
    assert client.post("/api/v1/me/password", json=secrets, headers={"X-CSRF": csrf}).status_code == 200
    assert other.get("/api/v1/me", headers=json).status_code == 401  # that one ends, cookie and all
