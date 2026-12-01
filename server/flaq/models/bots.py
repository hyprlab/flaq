"""Bots and webhooks (bots.py, webhooks.py): the slash commands a bot
registers, and the incoming webhooks that post into a channel. A bot is a
User with is_bot; its commands' names and descriptions are seen by the
server, like a channel's name. A webhook's messages arrive in plain text
from the service posting them, so they are stored as they come."""

import secrets

from .base import db, utcnow


class BotCommand(db.Model):
    __tablename__ = "bot_commands"
    __table_args__ = (db.UniqueConstraint("bot_id", "name", name="uq_bot_command"),)

    id = db.Column(db.Integer, primary_key=True)
    bot_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    name = db.Column(db.String(32), nullable=False)
    description = db.Column(db.String(100), default="", nullable=False)
    options = db.Column(db.Text, default="[]", nullable=False)  # [{name, description, type, required}]


class Webhook(db.Model):
    __tablename__ = "webhooks"

    id = db.Column(db.Integer, primary_key=True)
    conversation_id = db.Column(
        db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), nullable=False, index=True
    )
    name = db.Column(db.String(80), nullable=False)
    token = db.Column(db.String(64), nullable=False, default=lambda: secrets.token_urlsafe(32))
    created_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
