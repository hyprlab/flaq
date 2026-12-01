"""Uploaded files. The bytes under FILES_DIR (``storage.py``) are what the
sender's app sealed; the file's name, type, preview and key travel inside the
encrypted message that carries it (docs/ENCRYPTION.md). The row has only what
the server needs: whose, where, how big, and what kind for search filters."""

from .base import db, utcnow


class File(db.Model):
    __tablename__ = "files"

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"), index=True)
    # Set when the file is sent; an upload never sent is pruned after a day.
    conversation_id = db.Column(db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), index=True)
    message_id = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="SET NULL"), index=True)
    size = db.Column(db.BigInteger, nullable=False)  # of the sealed blob
    kind = db.Column(db.String(10), nullable=False)  # image|video|audio|file, as the app declared
    # A link preview's picture, attached under Embed Links, not sent as a file.
    embed = db.Column(db.Boolean, nullable=False, default=False, server_default="0")
    storage_key = db.Column(db.String(64), unique=True, nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
