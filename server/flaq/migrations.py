"""Schema changes for databases created by older versions."""

import json
from contextlib import contextmanager

from flask import Flask
from sqlalchemy import text

from . import system_events
from .models import db

SCHEMA_LOCK = 0x7461636B  # "flaq"


@contextmanager
def schema_lock():
    """One process at a time sets up the schema. Every web worker starts at
    once, and on PostgreSQL two running create_all() together collide; an
    advisory lock makes the others wait and then find the tables made. SQLite
    serializes the writes itself."""
    if db.engine.dialect.name != "postgresql":
        yield
        return
    with db.engine.connect() as conn:
        conn.execute(text("SELECT pg_advisory_lock(:k)"), {"k": SCHEMA_LOCK})
        try:
            yield
        finally:
            conn.execute(text("SELECT pg_advisory_unlock(:k)"), {"k": SCHEMA_LOCK})
            conn.commit()


def migrate(app: Flask) -> None:
    """In-place migrations for databases created by older versions.

    Every step inspects the schema first, so it is safe to run on every boot
    and safe to run twice. Add new steps at the end and never edit an old one:
    an install that has already run it will not run it again. A step that makes
    the database unreadable to the previous version is a MAJOR release
    (docs/RELEASING.md).
    """
    from sqlalchemy import inspect

    inspector = inspect(db.engine)

    def columns(table: str) -> set[str]:
        return {c["name"] for c in inspector.get_columns(table)}

    # The steps stay byte for byte as they shipped, so the formatter is told
    # to leave them alone. New steps go at the end, before "fmt: on".
    # fmt: off

    # The shape every step takes, for the first one:
    #
    #   if "pronouns" not in columns("users"):
    #       db.session.execute(text("ALTER TABLE users ADD COLUMN pronouns VARCHAR(40) NOT NULL DEFAULT ''"))
    #       db.session.commit()
    #       app.logger.info("migrated: added users.pronouns")

    # 2.0: Web Push left with the web app.
    if inspector.has_table("push_subscriptions"):
        db.session.execute(text("DROP TABLE push_subscriptions"))
        db.session.commit()
        app.logger.info("migrated: dropped push_subscriptions")

    # 2.0: each app's route secret, for reaching the server through Flaq Connect.
    if "route_secret" not in columns("api_tokens"):
        db.session.execute(text("ALTER TABLE api_tokens ADD COLUMN route_secret VARCHAR(64) NOT NULL DEFAULT ''"))
        db.session.commit()
        app.logger.info("migrated: added api_tokens.route_secret")

    # 1.0: channel events as data, so each app words them in its reader's language.
    if "event" not in columns("messages"):
        db.session.execute(text("ALTER TABLE messages ADD COLUMN event TEXT"))
        for row in db.session.execute(text("SELECT id, text FROM messages WHERE kind = 'system'")).all():
            if (said := system_events.parse(row.text)) is not None:
                said = {"e": json.dumps(said), "id": row.id}
                db.session.execute(text("UPDATE messages SET event = :e WHERE id = :id"), said)
        db.session.commit()
        app.logger.info("migrated: added messages.event")
    # fmt: on
