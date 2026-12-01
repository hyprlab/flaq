"""The 1.1 migration steps that add columns, run on a database that lacks
them: each column comes back, and what an older version stored carries
over (someone set away shows as idle)."""

import pytest
from sqlalchemy import inspect, text

from flaq.migrations import migrate
from flaq.models import User, db

from .core_support import team

# Newest first: SQLite drops a column only when nothing else needs it.
STEPS = [
    ("automod_rules", ["salt"]),
    ("users", ["nickname"]),
    ("users", ["presence", "pronouns", "bio", "accent_color", "banner", "banner_version"]),
    ("files", ["embed"]),
    ("messages", ["poll_answers", "poll_multi", "poll_ends_at"]),
]


@pytest.mark.parametrize(("table", "columns"), STEPS)
def test_a_step_adds_its_columns_again(app, table, columns):
    (ada,) = team(app, 1)
    with app.app_context():
        if db.engine.dialect.name != "sqlite":
            pytest.skip("drops columns the SQLite way")
        if "presence" in columns:
            db.session.execute(text("UPDATE users SET away = TRUE"))
        for column in columns:
            db.session.execute(text(f"ALTER TABLE {table} DROP COLUMN {column}"))
        db.session.commit()
        migrate(app)
        have = {c["name"] for c in inspect(db.engine).get_columns(table)}
        assert set(columns) <= have
        if "presence" in columns:
            db.session.expire_all()
            assert db.session.get(User, ada.id).presence == "idle"
