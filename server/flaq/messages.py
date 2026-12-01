"""/api/v1 routes for messages: history, posting, threads, and what can be
done to one message."""

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required
from sqlalchemy import or_

from . import access, actions, commands, gates, messaging, moderation, permissions
from .i18n import _
from .models import Message, SavedItem, ThreadFollow, db
from .serialize import message_json
from .validation import json_body, refuse

bp = Blueprint("messages", __name__, url_prefix="/api/v1")

PAGE = 50
MAX_PAGE = 200


def _limit() -> int:
    return max(1, min(request.args.get("limit", PAGE, type=int) or PAGE, MAX_PAGE))


def _channel_view(conv_id: int):
    """The conversation as its main view shows it: no thread replies unless
    also sent to the channel, and no deleted messages that left nothing behind."""
    return Message.query.filter(
        Message.conversation_id == conv_id,
        or_(Message.thread_id.is_(None), Message.broadcast.is_(True)),
        or_(Message.deleted_at.is_(None), Message.reply_count > 0),
        gates.seen_by_me(),
    )


def _page(query, limit: int) -> tuple[list[Message], bool, bool]:
    """before / after / around a message id, or the newest. Returns oldest
    first, with whether there is more before and after."""
    before, after, around = (request.args.get(k, type=int) for k in ("before", "after", "around"))
    if around:
        # The message itself, half the rest before it and half after, and
        # one more each way to tell whether there is more.
        before_n = (limit - 1) // 2
        after_n = limit - 1 - before_n
        older = query.filter(Message.id <= around).order_by(Message.id.desc()).limit(before_n + 2).all()
        newer = query.filter(Message.id > around).order_by(Message.id).limit(after_n + 1).all()
        more_before, more_after = len(older) > before_n + 1, len(newer) > after_n
        return list(reversed(older[: before_n + 1])) + newer[:after_n], more_before, more_after
    if after is not None:
        rows = query.filter(Message.id > after).order_by(Message.id).limit(limit + 1).all()
        return rows[:limit], True, len(rows) > limit
    if before:
        query = query.filter(Message.id < before)
    rows = query.order_by(Message.id.desc()).limit(limit + 1).all()
    return list(reversed(rows[:limit])), len(rows) > limit, bool(before)


@bp.get("/conversations/<int:conv_id>/messages")
@login_required
def history(conv_id):
    access.visible_conversation(conv_id)
    rows, more_before, more_after = _page(_channel_view(conv_id), _limit())
    return jsonify(messages=[message_json(m) for m in rows], more_before=more_before, more_after=more_after)


@bp.post("/conversations/<int:conv_id>/messages")
@login_required
def send(conv_id):
    """A sealed message (docs/ENCRYPTION.md#messages): cipher, mentions,
    mention_all, tokens, thread_id, broadcast, file_ids, local_id."""
    conv, mine = access.writable_conversation(conv_id)
    data = json_body()
    need = "send_in_threads" if data.get("thread_id") else "send_messages"
    if not permissions.can(current_user, conv, need):
        refuse(_("You don't have permission to post here."), 403)
    msg = messaging.post(conv, mine, data)
    return jsonify(message=message_json(msg)), 201


@bp.post("/conversations/<int:conv_id>/commands")
@login_required
def command(conv_id):
    """A slash command other than /me and /shrug, which apps seal as messages."""
    conv, mine = access.writable_conversation(conv_id)
    data = json_body()
    return jsonify(commands.run(conv, mine, data.get("name"), data.get("args"), data.get("thread_id")))


@bp.get("/conversations/<int:conv_id>/pins")
@login_required
def pins(conv_id):
    access.visible_conversation(conv_id)
    rows = Message.query.filter(Message.conversation_id == conv_id, Message.pinned_at.isnot(None))
    return jsonify(messages=[message_json(m) for m in rows.order_by(Message.pinned_at.desc()).limit(200)])


@bp.get("/messages/<int:msg_id>")
@login_required
def detail(msg_id):
    msg, _conv, _mine = access.visible_message(msg_id)
    return jsonify(message=message_json(msg))


@bp.patch("/messages/<int:msg_id>")
@login_required
def edit(msg_id):
    msg, conv, _mine = access.visible_message(msg_id)
    access.writable_conversation(conv.id)
    return jsonify(message=message_json(messaging.edit(msg, conv, json_body())))


@bp.delete("/messages/<int:msg_id>")
@login_required
def delete(msg_id):
    msg, conv, _mine = access.visible_message(msg_id)
    messaging.delete(msg, conv)
    return jsonify(ok=True)


@bp.get("/messages/<int:msg_id>/replies")
@login_required
def replies(msg_id):
    root, _conv, _mine = access.visible_message(msg_id)
    if root.thread_id is not None:
        root = db.session.get(Message, root.thread_id)
    query = Message.query.filter(
        Message.thread_id == root.id, Message.deleted_at.is_(None), gates.seen_by_me()
    )
    after = request.args.get("after", type=int)
    if after:
        query = query.filter(Message.id > after)
    rows = query.order_by(Message.id).limit(1000).all()
    follow = ThreadFollow.query.filter_by(user_id=current_user.id, thread_id=root.id).first()
    return jsonify(
        root=message_json(root),
        replies=[message_json(m) for m in rows],
        following=bool(follow and follow.following),
        last_read_id=follow.last_read_id if follow else 0,
    )


@bp.post("/messages/<int:msg_id>/thread/read")
@login_required
def thread_read(msg_id):
    root, _conv, _mine = access.visible_message(msg_id)
    raw = json_body().get("message_id")
    if not isinstance(raw, int):
        refuse(_("Say which reply was read."))
    actions.mark_thread_read(root, raw)
    return jsonify(ok=True)


@bp.post("/messages/<int:msg_id>/follow")
@login_required
def follow(msg_id):
    root, _conv, _mine = access.visible_message(msg_id)
    actions.set_following(root, bool(json_body().get("following", True)))
    return jsonify(ok=True)


@bp.route("/messages/<int:msg_id>/reactions", methods=["POST", "DELETE"])
@login_required
def reactions(msg_id):
    msg, conv, _mine = access.visible_message(msg_id)
    access.member_conversation(conv.id)
    emoji = actions.clean_emoji(json_body().get("emoji"))
    if request.method == "POST" and not conv.is_direct:
        moderation.check_not_timed_out()
    adding_new = request.method == "POST" and emoji not in {r.emoji for r in msg.reactions}
    if adding_new and not permissions.can(current_user, conv, "add_reactions"):
        refuse(_("You can only add to the reactions already there."), 403)
    actions.react(msg, emoji, request.method == "POST")
    return jsonify(ok=True)


@bp.route("/messages/<int:msg_id>/pin", methods=["POST", "DELETE"])
@login_required
def pin(msg_id):
    msg, conv, _mine = access.visible_message(msg_id)
    access.writable_conversation(conv.id)
    if not (
        permissions.can(current_user, conv, "pin_messages")
        or permissions.can(current_user, conv, "manage_messages")
    ):
        refuse(_("You don't have permission to pin messages here."), 403)
    actions.pin(msg, request.method == "POST")
    return jsonify(ok=True)


@bp.route("/messages/<int:msg_id>/save", methods=["POST", "DELETE"])
@login_required
def save(msg_id):
    msg, _conv, _mine = access.visible_message(msg_id)
    actions.save(msg, request.method == "POST")
    return jsonify(ok=True)


def saved_ids(user_id: int) -> list[int]:
    return [mid for (mid,) in db.session.query(SavedItem.message_id).filter_by(user_id=user_id)]
