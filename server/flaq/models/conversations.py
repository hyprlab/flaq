"""Conversations (channels, private channels, direct and group messages), who
is in them, and the keys their messages are sealed with."""

from .base import db, utcnow

# channel: public, anyone may join. private: by invitation. dm: two people
# (or one, the note-to-self). group: three to nine people, fixed.
KINDS = ("channel", "private", "dm", "group")
# What a channel is for (docs/API.md#conversations): text; announcement, where
# only its owner or an admin starts a conversation; forum, whose every message
# starts a post, a thread with a title; media, a forum shown as pictures;
# voice, a call anyone allowed may join, with a chat beside it; stage, a call
# where a few speak and the rest listen.
CHANNEL_TYPES = ("text", "announcement", "forum", "media", "voice", "stage")
CALL_TYPES = ("voice", "stage")
NOTIFY_LEVELS = ("default", "all", "mentions", "none")


class Category(db.Model):
    """A named group of channels in the sidebar, in the order of position."""

    __tablename__ = "categories"

    id = db.Column(db.Integer, primary_key=True)
    name = db.Column(db.String(100), nullable=False)
    position = db.Column(db.Integer, default=0, nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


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
    # The key epoch messages are sealed under now (docs/ENCRYPTION.md); 0 until
    # the first app makes one. needs_rotation: someone left, so the next app
    # to send makes a new epoch they don't hold.
    current_epoch = db.Column(db.Integer, default=0, nullable=False)
    needs_rotation = db.Column(db.Boolean, default=False, nullable=False)
    # Channels: their category, if any, and their order within it.
    category_id = db.Column(db.Integer, db.ForeignKey("categories.id", ondelete="SET NULL"))
    position = db.Column(db.Integer, default=0, nullable=False)
    channel_type = db.Column(db.String(12), default="text", nullable=False)  # CHANNEL_TYPES
    slowmode = db.Column(db.Integer, default=0, nullable=False)  # seconds between one person's messages
    # A forum's tags, JSON [{id, name, emoji}]: names its managers chose,
    # server-visible like the channel's own name.
    forum_tags = db.Column(db.Text, default="[]", nullable=False)
    # Voice and stage channels: the audio bitrate in kbps, how many may join
    # (0: anyone), the camera quality (auto or full, 720p), and a status line.
    bitrate = db.Column(db.Integer, default=64, nullable=False)
    user_limit = db.Column(db.Integer, default=0, nullable=False)
    video_quality = db.Column(db.String(8), default="auto", nullable=False)
    voice_status = db.Column(db.String(500), default="", nullable=False)

    memberships = db.relationship("Membership", backref="conversation", cascade="all, delete-orphan")

    @property
    def is_channel(self) -> bool:
        return self.kind in ("channel", "private")

    @property
    def is_call_channel(self) -> bool:
        return self.is_channel and self.channel_type in CALL_TYPES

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
    muted_until = db.Column(db.DateTime)  # a mute for a while ends by itself
    starred = db.Column(db.Boolean, default=False, nullable=False)
    # A direct message closed from the sidebar; the next message reopens it.
    hidden = db.Column(db.Boolean, default=False, nullable=False)

    user = db.relationship("User")


class ConversationKey(db.Model):
    """An epoch's secret, wrapped for one person's identity by a member's
    app. The server can't open it; it stores and hands it out."""

    __tablename__ = "conversation_keys"
    __table_args__ = (db.UniqueConstraint("conversation_id", "epoch", "user_id", name="uq_conversation_key"),)

    id = db.Column(db.Integer, primary_key=True)
    conversation_id = db.Column(
        db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), nullable=False, index=True
    )
    epoch = db.Column(db.Integer, nullable=False)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    # The identity it was wrapped for: one made after a reset can't open it.
    keys_version = db.Column(db.Integer, nullable=False)
    envelope = db.Column(db.Text, nullable=False)  # JSON, as the wrapping app sent it
    # Wrapped with ML-KEM as well as ECDH (docs/ENCRYPTION.md).
    hybrid = db.Column(db.Boolean, nullable=False, default=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
