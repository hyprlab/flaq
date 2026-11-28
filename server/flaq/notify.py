"""Notifications for people who aren't looking: Web Push to closed browsers.

The open web client decides for itself whether to show a notification, from
the socket's message.new events, with the same rules as ``wanted()`` here
(``static/js/notifyrules.js``). This module covers the rest: people with no
socket open get a push on every browser they subscribed.
"""

import json
import logging

from flask import current_app, url_for

from . import push
from .models import Membership, PushSubscription, ThreadFollow, User, db, utcnow

log = logging.getLogger(__name__)

# Push services take about 4 KB of payload: a message sealed longer than this
# shows "New message", and the JSON is kept under MAX_PAYLOAD, which leaves
# room for the encryption the browser's push service adds (RFC 8291).
MAX_PUSH_CIPHER = 2800
MAX_PAYLOAD = 3800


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
            _send(message, conversation, people, mentioned)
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
    named = getattr(message, "named_ids", set() if message.mention_all else mentioned)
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


def _member_names(conversation) -> dict[int, str]:
    rows = db.session.query(User).join(Membership, Membership.user_id == User.id)
    return {u.id: u.display_name for u in rows.filter(Membership.conversation_id == conversation.id)}


def names_for(members: dict[int, str], author_id: int, mentioned: set[int], room: int) -> dict[str, str]:
    """The display names the sealed text may need, for the service worker to
    draw mention tokens with: the author's, then the people mentioned, then
    the other members', as many as fit in room bytes of JSON."""
    order = [author_id, *sorted(mentioned - {author_id}), *sorted(set(members) - mentioned - {author_id})]
    names, used = {}, 2
    for uid in order:
        if uid not in members:
            continue
        cost = len(json.dumps({str(uid): members[uid]}))
        if used + cost <= room:
            names[str(uid)], used = members[uid], used + cost
    return names


def _base(message, conversation, author: User) -> dict:
    """What every recipient's payload has in common. The text is sealed for
    the members' apps; a browser's service worker opens the cipher with the
    keys it holds (static/sw.js), and shows the body when it can't."""
    text = "Shared a file" if message.files else "New message"
    path = f"/app/c/{conversation.id}" + (f"/t/{message.thread_id}" if message.thread_id else "")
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
        "conversation_id": conversation.id,
        "sender_id": author.id,
    }
    if message.cipher and len(message.cipher) <= MAX_PUSH_CIPHER:
        base["cipher"] = json.loads(message.cipher)
    return base


def _send(message, conversation, people, mentioned: set[int]) -> None:
    members = _member_names(conversation)
    author = db.session.get(User, message.user_id)
    base = _base(message, conversation, author)
    titles = {}
    for user, _ in people:
        title = _title(conversation, author, user, members)
        titles[user.id] = f"Thread in {title}" if message.thread_id else title
    if "cipher" in base:
        longest = max(len(json.dumps(t)) for t in titles.values())
        room = MAX_PAYLOAD - len(json.dumps(base)) - longest - len(', "title": , "names": ')
        base["names"] = names_for(members, author.id, mentioned, room)
    deliveries = []
    for user, _ in people:
        payload = json.dumps({**base, "title": titles[user.id]})
        for sub in PushSubscription.query.filter_by(user_id=user.id):
            deliveries.append((sub.id, push.subscription_info(sub), payload))
    push.deliver(deliveries)
