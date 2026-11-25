"""Configuration from the environment, and the small pieces around it: the
database URL, the keys, the service worker and the app manifest."""

import base64

from tack import config
from tack.models import Message, db
from tack.models.types import Encrypted


def test_a_bare_postgres_url_gets_the_cooperative_driver(monkeypatch, tmp_path):
    monkeypatch.setenv("DATABASE_URL", "postgres://tack:pw@db:5432/tack")
    assert config._database_url(tmp_path) == "postgresql+psycopg2://tack:pw@db:5432/tack"
    assert config._engine_options()["pool_size"] == 10
    monkeypatch.setenv("DATABASE_URL", "postgresql+psycopg2://x@y/z")
    assert config._database_url(tmp_path) == "postgresql+psycopg2://x@y/z"


def test_sqlite_is_the_default(monkeypatch, tmp_path):
    monkeypatch.delenv("DATABASE_URL", raising=False)
    assert config._database_url(tmp_path) == f"sqlite:///{tmp_path / 'tack.db'}"
    assert config._engine_options() == {"pool_pre_ping": True}


def test_the_master_key_comes_from_the_environment_or_is_made_once(monkeypatch, tmp_path):
    key = bytes(range(32))
    monkeypatch.setenv("TACK_MASTER_KEY", base64.urlsafe_b64encode(key).decode().rstrip("="))
    assert config._key_file(tmp_path, "TACK_MASTER_KEY", ".master_key") == key
    monkeypatch.delenv("TACK_MASTER_KEY")
    made = config._key_file(tmp_path, "TACK_MASTER_KEY", ".master_key")
    assert len(made) == 32 and config._key_file(tmp_path, "TACK_MASTER_KEY", ".master_key") == made
    assert oct((tmp_path / ".master_key").stat().st_mode)[-3:] == "600"


def test_an_unset_encrypted_value_stays_unset(app):
    column = Encrypted()
    with app.app_context():
        assert column.process_bind_param(None, None) is None
        assert column.process_result_value(None, None) is None


def test_a_damaged_list_of_repliers_reads_as_none():
    assert Message(reply_users="not json").reply_user_ids == []


def test_the_service_worker_is_served_for_the_whole_app(client, admin):
    resp = client.get("/sw.js")
    assert resp.status_code == 200 and resp.mimetype == "text/javascript"
    assert resp.headers["Service-Worker-Allowed"] == "/"
    assert resp.headers["Cache-Control"] == "no-cache"


def test_the_manifest_names_the_app(client, admin):
    data = client.get("/manifest.webmanifest").get_json()
    assert data["name"] == "Tack" and data["display"] == "standalone"
    assert data["icons"][0]["src"].startswith("/static/img/logo.svg")


def test_the_database_is_reachable(app):
    with app.app_context():
        assert db.session.execute(db.text("SELECT 1")).scalar() == 1


def test_the_first_writer_of_a_key_wins(tmp_path):
    """Workers starting together must all end up with the same key."""
    path = tmp_path / ".master_key"
    assert config.write_once(path, b"first") == b"first"
    assert config.write_once(path, b"second") == b"first"
    assert sorted(p.name for p in tmp_path.iterdir()) == [".master_key"]
