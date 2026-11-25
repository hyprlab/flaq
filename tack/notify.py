"""Notifications for people who aren't looking: Web Push to closed browsers.

The open web client decides for itself whether to show a notification, from
the socket's message.new events, with the same rules as ``wanted()`` here
(``static/js/notifyrules.js``). This module covers the rest: people with no
socket open get a push on every browser they subscribed.
"""

import json
import logging

from flask import current_app, url_for

from . import push, textparse
from .models import Membership, PushSubscription, ThreadFollow, User, db, utcnow

log = logging.getLogger(__name__)


def level(person: str, conversation: str | None) -> str:
    """The conversation's own level, or the person's when it says "default"."""
    return person if conversation in (None, "", "default") else conversation


def wanted(level: str, *, muted=False, dnd=False, named=False, called=False, **seen) -> bool:
    """Slack's rules for whether a message notifies one person.

    level: "all", "mentions" or "none". named: mentioned by name. called: by
    @channel or @here. seen: direct (a direct or group message, which counts
    as a mention), reply (a thread reply not also sent to the channel) and
    following (a reply in a thread the person follows).
    """
    if dnd or level == "none":
        return False
    if muted:
        return named
    if named or called or seen.get("direct") or seen.get("following"):
        return True
    return level == "all" and not seen.get("reply")


def message_posted(message, conversation, mentioned: set[int]) -> None:
    """Called after every new message is committed and published."""
    if message.kind == "system" or push.public_key() is None:
        return
    try:
        people = recipients(message, conversation, mentioned)
        if people:
            _send(message, conversation, people)
    except Exception:  # a notification is never worth failing the post over
        log.exception("could not prepare push notifications")


def recipients(message, conversation, mentioned: set[int]) -> list[tuple[User, Membership]]:
    """Members with a push subscription and no socket open who should hear
    of this message."""
    skip = current_app.extensions["broker"].online() | {message.user_id}
    subscribed = db.session.query(PushSubscription.user_id)
    rows = (
        db.session.query(User, Membership)
        .join(Membership, Membership.user_id == User.id)
        .filter(
            Membership.conversation_id == conversation.id,
            User.is_active.is_(True),
            User.id.notin_(skip),
            User.id.in_(subscribed),
        )
        .all()
    )
    following = _followers(message.thread_id)
    named = textparse.mentioned_users(message.text)
    now = utcnow()
    return [
        (user, mine)
        for user, mine in rows
        if wanted(
            level(user.notify, mine.notify),
            muted=mine.muted,
            dnd=bool(user.dnd_until and user.dnd_until > now),
            named=user.id in named,
            called=user.id in mentioned,
            direct=conversation.is_direct,
            reply=bool(message.thread_id and not message.broadcast),
            following=user.id in following,
        )
    ]


def _followers(thread_id) -> set[int]:
    if not thread_id:
        return set()
    rows = db.session.query(ThreadFollow.user_id).filter_by(thread_id=thread_id, following=True)
    return {uid for (uid,) in rows}


def _title(conversation, author: User, recipient: User, names: dict[int, str]) -> str:
    if conversation.is_channel:
        return "#" + conversation.name
    if conversation.kind == "dm":
        return author.display_name
    return ", ".join(sorted(n for uid, n in names.items() if uid != recipient.id))


def _send(message, conversation, people) -> None:
    members = db.session.query(User.id, User.name, User.handle, User.username).join(
        Membership, Membership.user_id == User.id
    )
    names = {
        uid: name or handle or username
        for uid, name, handle, username in members.filter(Membership.conversation_id == conversation.id)
    }
    author = db.session.get(User, message.user_id)
    text = textparse.preview(message.text, names) or ("shared a file" if message.files else "")
    path = f"/c/{conversation.id}" + (f"/t/{message.thread_id}" if message.thread_id else "")
    icon = (
        url_for("people.avatar", user_id=author.id, v=author.avatar_version)
        if author.avatar
        else url_for("static", filename="img/apple-touch-icon.png")
    )
    base = {
        "body": f"{author.display_name}: {text}",
        "url": path,
        "tag": f"conversation-{conversation.id}",
        "icon": icon,
        "message_id": message.id,
    }
    deliveries = []
    for user, _ in people:
        title = _title(conversation, author, user, names)
        payload = json.dumps({**base, "title": f"Thread in {title}" if message.thread_id else title})
        for sub in PushSubscription.query.filter_by(user_id=user.id):
            deliveries.append((sub.id, push.subscription_info(sub), payload))
    push.deliver(deliveries)
