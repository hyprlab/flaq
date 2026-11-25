"""Uploaded files. The bytes live encrypted under FILES_DIR (``storage.py``);
the row has what a client needs to show them."""

from .base import db, utcnow
from .types import Encrypted


class File(db.Model):
    __tablename__ = "files"

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"), index=True)
    # Set when the file is sent; an upload never sent is pruned after a day.
    conversation_id = db.Column(db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), index=True)
    message_id = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="SET NULL"), index=True)
    name = db.Column(Encrypted, nullable=False)
    mime = db.Column(db.String(120), nullable=False)
    size = db.Column(db.BigInteger, nullable=False)
    kind = db.Column(db.String(10), nullable=False)  # image|video|audio|file
    width = db.Column(db.Integer)
    height = db.Column(db.Integer)
    storage_key = db.Column(db.String(64), unique=True, nullable=False)
    has_thumb = db.Column(db.Boolean, default=False, nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
