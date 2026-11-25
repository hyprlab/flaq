"""Conversations (channels, private channels, direct and group messages) and
who is in them."""

from .base import db, utcnow

# channel: public, anyone may join. private: by invitation. dm: two people
# (or one, the note-to-self). group: three to nine people, fixed.
KINDS = ("channel", "private", "dm", "group")
NOTIFY_LEVELS = ("default", "all", "mentions", "none")


class Conversation(db.Model):
    __tablename__ = "conversations"

    id = db.Column(db.Integer, primary_key=True)
    kind = db.Column(db.String(10), nullable=False, index=True)
    # Channels only: unique among channels, lower case, no spaces.
    name = db.Column(db.String(80), index=True)
    topic = db.Column(db.String(250), default="", nullable=False)
    purpose = db.Column(db.String(250), default="", nullable=False)
    # Direct and group messages: the members' ids, sorted, joined by ":", so
    # the same people always find the same conversation.
    dm_key = db.Column(db.String(120), unique=True)
    is_default = db.Column(db.Boolean, default=False, nullable=False)  # everyone joins it
    created_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    archived_at = db.Column(db.DateTime)
    last_message_id = db.Column(db.Integer, default=0, nullable=False)
    last_message_at = db.Column(db.DateTime)

    memberships = db.relationship("Membership", backref="conversation", cascade="all, delete-orphan")

    @property
    def is_channel(self) -> bool:
        return self.kind in ("channel", "private")

    @property
    def is_direct(self) -> bool:
        return self.kind in ("dm", "group")


class Membership(db.Model):
    """One person in one conversation, with their read position and how the
    conversation notifies them."""

    __tablename__ = "memberships"
    __table_args__ = (db.UniqueConstraint("conversation_id", "user_id", name="uq_membership"),)

    id = db.Column(db.Integer, primary_key=True)
    conversation_id = db.Column(
        db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), nullable=False, index=True
    )
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    role = db.Column(db.String(10), default="member", nullable=False)  # owner|member
    joined_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    # The newest message read: everything after it, not by them, is unread.
    last_read_id = db.Column(db.Integer, default=0, nullable=False)
    notify = db.Column(db.String(10), default="default", nullable=False)  # NOTIFY_LEVELS
    muted = db.Column(db.Boolean, default=False, nullable=False)
    starred = db.Column(db.Boolean, default=False, nullable=False)
    # A direct message closed from the sidebar; the next message reopens it.
    hidden = db.Column(db.Boolean, default=False, nullable=False)

    user = db.relationship("User")
