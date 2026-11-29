"""The smaller things done to a message or a conversation: reactions, pins,
saving for later, and read positions."""

from flask_login import current_user

from . import events, messaging
from .i18n import _
from .models import Membership, Message, Reaction, SavedItem, ThreadFollow, db, utcnow
from .validation import refuse

MAX_EMOJI_LENGTH = 64
MAX_DISTINCT_REACTIONS = 50


def clean_emoji(raw) -> str:
    emoji = (raw or "").strip() if isinstance(raw, str) else ""
    if not emoji or len(emoji) > MAX_EMOJI_LENGTH or any(c.isspace() for c in emoji):
        refuse(_("Choose an emoji."))
    return emoji


def react(msg: Message, emoji: str, add: bool) -> None:
    """Add or take back the user's reaction. Doing what is already done is
    not an error: two devices may race."""
    if msg.deleted_at is not None or msg.kind == "system":
        refuse(_("That message cannot take reactions."))
    mine = Reaction.query.filter_by(message_id=msg.id, user_id=current_user.id, emoji=emoji).first()
    if add == (mine is not None):
        return
    if add:
        if len({r.emoji for r in msg.reactions} | {emoji}) > MAX_DISTINCT_REACTIONS:
            refuse(_("That message has as many different reactions as it can take."))
        db.session.add(Reaction(message_id=msg.id, user_id=current_user.id, emoji=emoji))
    else:
        db.session.delete(mine)
    db.session.commit()
    events.to_conversation(
        msg.conversation_id,
        {
            "type": "reaction.added" if add else "reaction.removed",
            "conversation_id": msg.conversation_id,
            "message_id": msg.id,
            "thread_id": msg.thread_id,
            "emoji": emoji,
            "user_id": current_user.id,
        },
    )


def pin(msg: Message, pinned: bool) -> None:
    if msg.deleted_at is not None or msg.kind == "system":
        refuse(_("That message cannot be pinned."))
    if pinned == (msg.pinned_at is not None):
        return
    msg.pinned_at, msg.pinned_by = (utcnow(), current_user.id) if pinned else (None, None)
    db.session.commit()
    messaging.updated(msg)


def save(msg: Message, saved: bool) -> None:
    row = SavedItem.query.filter_by(user_id=current_user.id, message_id=msg.id).first()
    if saved and row is None:
        db.session.add(SavedItem(user_id=current_user.id, message_id=msg.id))
    elif not saved and row is not None:
        db.session.delete(row)
    else:
        return
    db.session.commit()
    events.to_user(current_user.id, {"type": "saved", "message_id": msg.id, "saved": saved})


def mark_read(mine: Membership, message_id: int) -> None:
    """Move the read position to message_id: forward to read, back to mark
    unread. Every device of the person follows."""
    if message_id < 0:
        refuse(_("That is not a message."))
    if mine.last_read_id == message_id:
        return
    mine.last_read_id = message_id
    db.session.commit()
    events.to_user(
        mine.user_id,
        {"type": "conversation.read", "conversation_id": mine.conversation_id, "last_read_id": message_id},
    )


def mark_thread_read(root: Message, message_id: int) -> None:
    messaging.follow(current_user.id, root, message_id)
    db.session.commit()
    events.to_user(current_user.id, {"type": "thread.read", "thread_id": root.id, "last_read_id": message_id})


def set_following(root: Message, following: bool) -> None:
    messaging.follow(current_user.id, root)
    db.session.flush()
    row = ThreadFollow.query.filter_by(user_id=current_user.id, thread_id=root.id).first()
    row.following = following
    db.session.commit()
    events.to_user(current_user.id, {"type": "thread.follow", "thread_id": root.id, "following": following})
