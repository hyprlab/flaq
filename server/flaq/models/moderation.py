"""Moderation and community (moderation.py, audit.py, automod.py,
scheduled.py): bans, the audit log, AutoMod's rules, and scheduled events
with who is interested. All of it is metadata the server already sees; the
words an AutoMod rule looks for are the admin's, enforced by the apps."""

from .base import db, utcnow


class Ban(db.Model):
    """Someone banned: their account stays deactivated, and an invite no
    longer lets them back in, until unbanned."""

    __tablename__ = "bans"

    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    reason = db.Column(db.String(512), default="", nullable=False)
    by_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class AuditEntry(db.Model):
    """Who did what to what: the kind of thing (user, channel, role...),
    its id, and a few details such as a reason or a new name."""

    __tablename__ = "audit_log"

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"), index=True)
    action = db.Column(db.String(40), nullable=False, index=True)
    target_type = db.Column(db.String(20), default="", nullable=False)
    target_id = db.Column(db.Integer)
    details = db.Column(db.Text, default="{}", nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False, index=True)


class AutoModRule(db.Model):
    """A rule: `kind` keyword (its words, hidden by the admin's app with
    `salt`), links (none, or only its words' domains), or mentions (at most
    `limit` people named in a message). Roles in `exempt_role_ids` (JSON)
    are let through."""

    __tablename__ = "automod_rules"

    id = db.Column(db.Integer, primary_key=True)
    name = db.Column(db.String(100), nullable=False)
    kind = db.Column(db.String(20), nullable=False)
    words = db.Column(db.Text, default="[]", nullable=False)
    salt = db.Column(db.String(64), default="", nullable=False)
    limit = db.Column(db.Integer, default=0, nullable=False)
    exempt_role_ids = db.Column(db.Text, default="[]", nullable=False)
    enabled = db.Column(db.Boolean, default=True, nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class ScheduledEvent(db.Model):
    """An event on the server: when, where (a channel, or a place in
    words), and what about. Its title and description are seen by the
    server, like a channel's name and topic."""

    __tablename__ = "scheduled_events"

    id = db.Column(db.Integer, primary_key=True)
    title = db.Column(db.String(100), nullable=False)
    description = db.Column(db.Text, default="", nullable=False)
    starts_at = db.Column(db.DateTime, nullable=False, index=True)
    ends_at = db.Column(db.DateTime)
    channel_id = db.Column(db.Integer, db.ForeignKey("conversations.id", ondelete="SET NULL"))
    location = db.Column(db.String(100), default="", nullable=False)
    created_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    # Told to the interested once, when it starts (the worker).
    started = db.Column(db.Boolean, default=False, nullable=False)


class EventInterest(db.Model):
    __tablename__ = "event_interest"

    event_id = db.Column(
        db.Integer, db.ForeignKey("scheduled_events.id", ondelete="CASCADE"), primary_key=True
    )
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
