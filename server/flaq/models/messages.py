"""Messages and what hangs off them: reactions, mentions, saves, thread
follows, and the blind search index."""

import json

from .base import db, utcnow


class Message(db.Model):
    __tablename__ = "messages"
    __table_args__ = (db.Index("ix_messages_conv_thread_id", "conversation_id", "thread_id", "id"),)

    id = db.Column(db.Integer, primary_key=True)
    conversation_id = db.Column(
        db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), nullable=False, index=True
    )
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"), index=True)
    # A reply names the message that started its thread; a top-level message has none.
    thread_id = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), index=True)
    # A reply also sent to the channel shows in both places.
    broadcast = db.Column(db.Boolean, default=False, nullable=False)
    # An inline reply, as Discord has them: the message it answers, in the
    # same conversation and thread.
    reply_to = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="SET NULL"))
    kind = db.Column(db.String(10), default="text", nullable=False)  # text|system|webhook
    # Shown only to this person and its author: a bot's ephemeral reply, or
    # a press on a bot's button, told to the bot alone.
    visible_to = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"))
    # A person's message is ciphertext the server can't read (docs/ENCRYPTION.md):
    # JSON {v, epoch, iv, ct, sig}. Only system lines ("joined") have text.
    cipher = db.Column(db.Text)
    # Link previews, sealed apart from the text by its author's app after
    # sending, so they neither hold the message up nor mark it edited.
    embed_cipher = db.Column(db.Text)
    # A webhook's message, sealed after it arrived by this member's app.
    sealed_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    text = db.Column(db.String(400), nullable=False, default="")
    # A system line's event as JSON, {"type": "renamed", "name": "plans"}: the
    # apps word it in their reader's language (system_events.py).
    event = db.Column(db.Text)
    # Who it calls on, as the sender's app declared: "here", "channel", or none.
    mention_all = db.Column(db.String(10))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    edited_at = db.Column(db.DateTime)
    deleted_at = db.Column(db.DateTime)
    # Thread roots only.
    reply_count = db.Column(db.Integer, default=0, nullable=False)
    last_reply_at = db.Column(db.DateTime)
    reply_users = db.Column(db.String(200), default="[]", nullable=False)  # JSON: up to 5 recent repliers
    pinned_at = db.Column(db.DateTime)
    pinned_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    # A thread as Discord has them (threads.py): its name, sealed by whoever
    # named it like a message (thread_by signs it), when it was archived, after
    # how many minutes without a reply it archives itself, and a forum post's
    # tags (ids of its channel's forum_tags, JSON).
    thread_name = db.Column(db.Text)
    thread_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    thread_archived_at = db.Column(db.DateTime)
    thread_archive_after = db.Column(db.Integer, default=4320, nullable=False)
    tag_ids = db.Column(db.String(200), default="[]", nullable=False)
    # A poll (polls.py): its question and answers are in the cipher; the
    # server keeps how many answers there are, whether several may be
    # chosen, and when it ends.
    poll_answers = db.Column(db.Integer)
    poll_multi = db.Column(db.Boolean, default=False, nullable=False)
    poll_ends_at = db.Column(db.DateTime)

    reactions = db.relationship("Reaction", backref="message", cascade="all, delete-orphan", lazy="selectin")
    # Who the message calls on, as its app declared: what badges count while
    # the text is still waiting for its key.
    mention_rows = db.relationship("Mention", lazy="selectin", viewonly=True)
    files = db.relationship("File", backref="message", lazy="selectin", order_by="File.id")

    @property
    def reply_user_ids(self) -> list[int]:
        try:
            return json.loads(self.reply_users or "[]")
        except ValueError:
            return []

    def note_reply(self, user_id: int, at) -> None:
        """Count a new reply on this thread root."""
        ids = [user_id] + [i for i in self.reply_user_ids if i != user_id]
        self.reply_users = json.dumps(ids[:5])
        self.reply_count = (self.reply_count or 0) + 1
        self.last_reply_at = at


class WebhookKey(db.Model):
    """A webhook message's key, wrapped for one member (webhook_crypto.py),
    until a member's app seals the message again; then they all go."""

    __tablename__ = "webhook_keys"

    message_id = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    wrapped = db.Column(db.Text, nullable=False)


class Reaction(db.Model):
    __tablename__ = "reactions"
    __table_args__ = (db.UniqueConstraint("message_id", "user_id", "emoji", name="uq_reaction"),)

    id = db.Column(db.Integer, primary_key=True)
    message_id = db.Column(
        db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), nullable=False, index=True
    )
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False)
    emoji = db.Column(db.String(64), nullable=False)  # the character itself, or :custom-name:
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class Mention(db.Model):
    """Someone named in a message, directly or by @channel and @here: what
    the red badge counts and the Activity view lists."""

    __tablename__ = "mentions"
    __table_args__ = (db.UniqueConstraint("message_id", "user_id", name="uq_mention"),)

    id = db.Column(db.Integer, primary_key=True)
    message_id = db.Column(
        db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), nullable=False, index=True
    )
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    conversation_id = db.Column(db.Integer, nullable=False, index=True)


class SavedItem(db.Model):
    """A message saved for later."""

    __tablename__ = "saved_items"
    __table_args__ = (db.UniqueConstraint("user_id", "message_id", name="uq_saved"),)

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    message_id = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    done = db.Column(db.Boolean, default=False, nullable=False)


class ThreadFollow(db.Model):
    """A thread someone takes part in: started it, replied, or was mentioned.
    It is what the Threads view lists, with its own read position."""

    __tablename__ = "thread_follows"
    __table_args__ = (db.UniqueConstraint("user_id", "thread_id", name="uq_thread_follow"),)

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    thread_id = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), nullable=False)
    last_read_id = db.Column(db.Integer, default=0, nullable=False)
    following = db.Column(db.Boolean, default=True, nullable=False)


class SearchToken(db.Model):
    """The blind index: a keyed hash of each word (and word prefix) of a
    message, so search finds words without the plaintext being stored."""

    __tablename__ = "search_tokens"
    __table_args__ = (db.Index("ix_search_token", "token", "message_id"),)

    id = db.Column(db.Integer, primary_key=True)
    message_id = db.Column(
        db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), nullable=False, index=True
    )
    conversation_id = db.Column(db.Integer, nullable=False)
    token = db.Column(db.String(16), nullable=False)


class PollVote(db.Model):
    """One person's choice of one of a poll's answers, by its number."""

    __tablename__ = "poll_votes"
    __table_args__ = (db.UniqueConstraint("message_id", "user_id", "answer", name="uq_poll_vote"),)

    id = db.Column(db.Integer, primary_key=True)
    message_id = db.Column(
        db.Integer, db.ForeignKey("messages.id", ondelete="CASCADE"), nullable=False, index=True
    )
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False)
    answer = db.Column(db.Integer, nullable=False)
