"""Invite links an admin makes on the People page (invites.py). Each lets
people make an account here, sign-up closed or not, until it expires, is
used up or is revoked."""

import secrets

from sqlalchemy import and_, or_

from .base import db, utcnow


def new_code() -> str:
    """22 url-safe characters: 128 random bits, too many to guess."""
    return secrets.token_urlsafe(16)


class Invite(db.Model):
    __tablename__ = "invites"

    id = db.Column(db.Integer, primary_key=True)
    # Kept as it is, not hashed, so an admin can copy the link again later.
    code = db.Column(db.String(32), unique=True, nullable=False, index=True, default=new_code)
    label = db.Column(db.String(60), default="", nullable=False)  # the admin's note, such as "Book club"
    created_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    expires_at = db.Column(db.DateTime)  # null: never
    max_uses = db.Column(db.Integer)  # null: as many as come
    uses = db.Column(db.Integer, default=0, nullable=False)
    revoked_at = db.Column(db.DateTime)
    channel_id = db.Column(
        db.Integer, db.ForeignKey("conversations.id", ondelete="SET NULL")
    )  # where it lands

    maker = db.relationship("User")

    def state(self) -> str:
        """usable, or why not: revoked, expired or used_up."""
        if self.revoked_at is not None:
            return "revoked"
        if self.expires_at is not None and self.expires_at <= utcnow():
            return "expired"
        if self.max_uses is not None and self.uses >= self.max_uses:
            return "used_up"
        return "usable"

    @classmethod
    def usable_clause(cls):
        """state() == "usable" as SQL, so a use is counted only while it is."""
        return and_(
            cls.revoked_at.is_(None),
            or_(cls.expires_at.is_(None), cls.expires_at > utcnow()),
            or_(cls.max_uses.is_(None), cls.uses < cls.max_uses),
        )
