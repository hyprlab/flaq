"""The database handle, the clock, and instance settings."""

from datetime import UTC, datetime

from flask_sqlalchemy import SQLAlchemy

from .. import database  # noqa: F401  (its SQLite connection listeners register on import)

db = SQLAlchemy()


def utcnow() -> datetime:
    """Naive UTC. SQLite has no timezone type, so everything stored is UTC and
    every comparison goes through this."""
    return datetime.now(UTC).replace(tzinfo=None)


def iso(dt: datetime | None) -> str | None:
    """A stored time as clients read it: ISO 8601 in UTC, with the Z."""
    return dt.isoformat(timespec="milliseconds") + "Z" if dt else None


class Setting(db.Model):
    """Instance-wide key/value settings an admin edits at runtime.

    A stored value always wins over the matching environment variable, which
    is only the fresh-install default.
    """

    __tablename__ = "settings"

    key = db.Column(db.String(50), primary_key=True)
    value = db.Column(db.String(500), nullable=False)


def get_setting(key: str) -> str | None:
    row = db.session.get(Setting, key)
    return row.value if row else None


def int_setting(key: str, fallback: int) -> int:
    raw = get_setting(key)
    if raw is not None:
        try:
            return int(raw)
        except ValueError:
            pass
    return fallback


def set_setting(key: str, value: str) -> None:
    row = db.session.get(Setting, key)
    if row:
        row.value = value
    else:
        db.session.add(Setting(key=key, value=value))
    db.session.commit()
