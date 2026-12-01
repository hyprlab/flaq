"""What stands between a member and posting, checked before every message
(messaging.post): a block between two people in a direct message; in a
channel, a timeout, the rules not yet accepted when screening is on, an
account newer than the server's verification wait, slowmode, and AutoMod's
limit on mentions, which the server can count without reading."""

from datetime import timedelta

from flask_login import current_user

from . import automod, community, friends, moderation, permissions
from .i18n import _, ngettext
from .models import Conversation, Membership, Message, utcnow
from .validation import refuse


def _slowmode(conv: Conversation, author: Membership) -> None:
    if not conv.slowmode or permissions.can(current_user, conv, "manage_messages"):
        return
    since = utcnow() - timedelta(seconds=conv.slowmode)
    last = (
        Message.query.filter(
            Message.conversation_id == conv.id, Message.user_id == author.user_id, Message.created_at > since
        )
        .order_by(Message.id.desc())
        .first()
    )
    if last is not None:
        wait = max(1, int((last.created_at - since).total_seconds()))
        refuse(
            ngettext("Slowmode is on. Wait %(n)s second.", "Slowmode is on. Wait %(n)s seconds.", wait)
            % {"n": wait},
            429,
        )


def check_post(conv: Conversation, author: Membership, data: dict) -> None:
    friends.check_not_blocked(conv, author.user_id)
    if conv.is_direct:
        return
    moderation.check_not_timed_out()
    community.check_screening(current_user)
    _slowmode(conv, author)
    automod.check_mentions(data)


def visible_to(conv: Conversation, raw) -> int | None:
    """Who alone sees a new message: a bot's ephemeral reply goes to any
    member, and anyone's press on a bot's button goes to that bot."""
    if raw is None:
        return None
    from .models import User, db

    target = db.session.get(User, raw) if type(raw) is int else None
    member = (
        target is not None and Membership.query.filter_by(conversation_id=conv.id, user_id=target.id).first()
    )
    if not member or not (current_user.is_bot or target.is_bot):
        refuse(_("Only a bot's messages, or messages to a bot, can be seen by one person."))
    return target.id


def publish(msg: Message, event: dict) -> None:
    """To everyone in the conversation, or to the one who sees it and its author."""
    from . import events

    if msg.visible_to is None:
        events.to_conversation(msg.conversation_id, event)
    else:
        events.publish(sorted({msg.visible_to, msg.user_id} - {None}), event)


def seen_by_me():
    """A filter on messages: those everyone sees, or this person does."""
    from sqlalchemy import or_

    return or_(
        Message.visible_to.is_(None),
        Message.visible_to == current_user.id,
        Message.user_id == current_user.id,
    )
