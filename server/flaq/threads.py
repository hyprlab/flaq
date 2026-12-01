"""Threads as Discord has them: a name, sealed like a message by whoever gave
it, so the server never reads it; archiving, by hand or by itself after a
while without replies, which a new reply undoes; and in a forum or media
channel, where every message starts a post, the channel's tags and each
post's. The list of a channel's threads is here too.
"""

import json
from datetime import timedelta

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required
from sqlalchemy import func

from . import access, messaging, moderation, permissions
from .i18n import _
from .models import Conversation, Message, db, utcnow
from .serialize import message_json
from .validation import json_body, refuse

bp = Blueprint("threads", __name__, url_prefix="/api/v1")

# Discord's choices: an hour, a day, three days, a week.
ARCHIVE_AFTER = (60, 1440, 4320, 10080)
MAX_TAGS = 20
MAX_POST_TAGS = 5
FORUMS = ("forum", "media")


def tags_of(conv: Conversation) -> list[dict]:
    try:
        return json.loads(conv.forum_tags or "[]")
    except ValueError:
        return []


def clean_tag_ids(conv: Conversation, raw) -> str:
    """A post's tags, which must be its forum's, as JSON."""
    known = {t["id"] for t in tags_of(conv)}
    if raw is None:
        return "[]"
    if not isinstance(raw, list) or len(raw) > MAX_POST_TAGS or not all(t in known for t in raw):
        refuse(_("Choose up to %(n)d of this forum's tags.") % {"n": MAX_POST_TAGS})
    return json.dumps(sorted(set(raw)))


def clean_archive_after(raw) -> int:
    if raw not in ARCHIVE_AFTER:
        refuse(_("Threads archive after an hour, a day, three days or a week."))
    return raw


def start_post(msg: Message, conv: Conversation, data: dict) -> None:
    """A forum's new message is a post: it needs its title, sealed."""
    msg.thread_name = messaging.clean_cipher(data.get("thread_name"), conv)
    msg.thread_by = current_user.id
    msg.tag_ids = clean_tag_ids(conv, data.get("tag_ids"))


def reopened(root: Message) -> None:
    """A reply brings an archived thread back."""
    root.thread_archived_at = None


def _root(msg_id: int) -> tuple[Message, Conversation, object]:
    msg = db.session.get(Message, msg_id)
    if msg is None:
        refuse(_("That message does not exist."), 404)
    conv, mine = access.writable_conversation(msg.conversation_id)
    if (
        msg.thread_id is not None
        or msg.kind == "system"
        or msg.deleted_at is not None
        and not msg.reply_count
    ):
        refuse(_("Only a message in the conversation itself can start a thread."))
    return msg, conv, mine


def _may_change(msg: Message, conv: Conversation, mine) -> None:
    if msg.thread_by not in (None, current_user.id) and not permissions.can(
        current_user, conv, "manage_threads"
    ):
        refuse(_("Only whoever started the thread, the channel's owner or an admin can change it."), 403)


@bp.post("/messages/<int:msg_id>/thread")
@login_required
def name(msg_id):
    """{cipher, archive_after}: starts a thread with this name, or renames it."""
    msg, conv, mine = _root(msg_id)
    _may_change(msg, conv, mine)
    moderation.check_not_timed_out()
    data = json_body()
    msg.thread_name = messaging.clean_cipher(data.get("cipher"), conv)
    msg.thread_by = current_user.id
    if "archive_after" in data:
        msg.thread_archive_after = clean_archive_after(data["archive_after"])
    db.session.commit()
    messaging.updated(msg)
    return jsonify(message=message_json(msg))


@bp.patch("/messages/<int:msg_id>/thread")
@login_required
def change(msg_id):
    """{archived, archive_after, tag_ids}."""
    msg, conv, mine = _root(msg_id)
    _may_change(msg, conv, mine)
    data = json_body()
    if "archive_after" in data:
        msg.thread_archive_after = clean_archive_after(data["archive_after"])
    if "tag_ids" in data:
        if conv.channel_type not in FORUMS:
            refuse(_("Only a forum's posts have tags."))
        msg.tag_ids = clean_tag_ids(conv, data["tag_ids"])
    if "archived" in data:
        msg.thread_archived_at = utcnow() if data["archived"] else None
    db.session.commit()
    messaging.updated(msg)
    return jsonify(message=message_json(msg))


@bp.get("/conversations/<int:conv_id>/threads")
@login_required
def listing(conv_id):
    """The channel's threads, the most recently active first: `?archived=1`
    for the archived ones. In a forum, its posts."""
    conv, _mine = access.visible_conversation(conv_id)
    archived = request.args.get("archived") == "1"
    activity = func.coalesce(Message.last_reply_at, Message.created_at)
    rows = Message.query.filter(
        Message.conversation_id == conv.id,
        Message.thread_id.is_(None),
        (Message.thread_name.isnot(None)) | (Message.reply_count > 0),
        Message.thread_archived_at.isnot(None) if archived else Message.thread_archived_at.is_(None),
    )
    rows = rows.order_by(activity.desc()).limit(200).all()
    return jsonify(messages=[message_json(m) for m in rows])


@bp.put("/conversations/<int:conv_id>/tags")
@login_required
def set_tags(conv_id):
    """{tags: [{id?, name, emoji}]}: a forum's tags, in order; one without an
    id is new. The channel's owner or an admin."""
    conv, mine = access.visible_conversation(conv_id)
    access.require_manage(conv, mine)
    if conv.channel_type not in FORUMS:
        refuse(_("Only a forum has tags."))
    raw = json_body().get("tags")
    if not isinstance(raw, list) or len(raw) > MAX_TAGS or not all(isinstance(t, dict) for t in raw):
        refuse(_("A forum has up to %(n)d tags.") % {"n": MAX_TAGS})
    next_id = max((t["id"] for t in tags_of(conv)), default=0) + 1
    tags = []
    for t in raw:
        label = t.get("name").strip() if isinstance(t.get("name"), str) else ""
        emoji = t.get("emoji") if isinstance(t.get("emoji"), str) else ""
        if not label or len(label) > 30 or len(emoji) > 64:
            refuse(_("A tag's name has up to 30 characters."))
        tag_id = t.get("id") if type(t.get("id")) is int else None
        if tag_id is None:
            tag_id, next_id = next_id, next_id + 1
        tags.append({"id": tag_id, "name": label, "emoji": emoji})
    conv.forum_tags = json.dumps(tags)
    db.session.commit()
    from .channels import conversation_event

    conversation_event(conv)
    return jsonify(tags=tags)


def archive_quiet() -> int:
    """Archives the threads with no reply for longer than they were set to
    wait (worker.py). Returns how many."""
    now, count = utcnow(), 0
    open_threads = Message.query.filter(
        Message.thread_id.is_(None),
        Message.thread_archived_at.is_(None),
        (Message.thread_name.isnot(None)) | (Message.reply_count > 0),
    )
    for m in open_threads.limit(2000).all():
        quiet_since = m.last_reply_at or m.created_at
        if quiet_since < now - timedelta(minutes=m.thread_archive_after):
            m.thread_archived_at = now
            count += 1
    return count
