"""How much each person hasn't read: the bold rows and the badges.

Unread is every top-level message (or reply sent to the channel too) after
the member's read position that someone else wrote. Mentions are the unread
ones that named them (a mention in a thread reply is the thread's to show,
not the channel's); in a direct message every unread message counts.
"""

from sqlalchemy import func, or_

from .models import Conversation, Membership, Mention, Message, ThreadFollow, db


def _visible():
    return [
        Message.deleted_at.is_(None),
        or_(Message.thread_id.is_(None), Message.broadcast.is_(True)),
        Message.kind != "system",
    ]


def counts(user_id: int) -> dict[int, tuple[int, int]]:
    """{conversation id: (unread, mentions)} for every conversation with any."""
    unread = dict(
        db.session.query(Message.conversation_id, func.count(Message.id))
        .join(Membership, Membership.conversation_id == Message.conversation_id)
        .filter(Membership.user_id == user_id, Message.id > Membership.last_read_id)
        .filter(or_(Message.user_id.is_(None), Message.user_id != user_id), *_visible())
        .group_by(Message.conversation_id)
        .all()
    )
    if not unread:
        return {}
    mentions = dict(
        db.session.query(Mention.conversation_id, func.count(Mention.id))
        .join(Membership, Membership.conversation_id == Mention.conversation_id)
        .join(Message, Message.id == Mention.message_id)
        .filter(Mention.user_id == user_id, Membership.user_id == user_id)
        .filter(Mention.message_id > Membership.last_read_id, *_visible())
        .group_by(Mention.conversation_id)
        .all()
    )
    direct = {
        cid
        for (cid,) in db.session.query(Conversation.id).filter(
            Conversation.id.in_(list(unread)), Conversation.kind.in_(("dm", "group"))
        )
    }
    return {cid: (n, n if cid in direct else mentions.get(cid, 0)) for cid, n in unread.items()}


def thread_unreads(user_id: int) -> dict[int, int]:
    """{thread id: unread replies} across the threads the person follows."""
    rows = (
        db.session.query(ThreadFollow.thread_id, func.count(Message.id))
        .join(Message, Message.thread_id == ThreadFollow.thread_id)
        .filter(ThreadFollow.user_id == user_id, ThreadFollow.following.is_(True))
        .filter(Message.id > ThreadFollow.last_read_id, Message.deleted_at.is_(None))
        .filter(or_(Message.user_id.is_(None), Message.user_id != user_id))
        .group_by(ThreadFollow.thread_id)
        .all()
    )
    return dict(rows)
